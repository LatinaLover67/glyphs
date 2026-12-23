using System;
using System.Runtime.InteropServices;

/// <summary>
/// The same real glass as in the app (src/main/glass.ts): Windows 11 blurs what
/// is behind the window and we choose the shape. Nothing is captured.
/// </summary>
sealed class Glass
{
    [StructLayout(LayoutKind.Sequential)] struct Vec2 { public float X, Y; }
    [StructLayout(LayoutKind.Sequential)] struct Vec3 { public float X, Y, Z; }
    [StructLayout(LayoutKind.Sequential)] struct QueueOptions { public int Size, Thread, Apartment; }

    [DllImport("combase.dll", CharSet = CharSet.Unicode)] static extern int WindowsCreateString(string s, int n, out IntPtr h);
    [DllImport("combase.dll")] static extern int RoActivateInstance(IntPtr id, out IntPtr o);
    [DllImport("CoreMessaging.dll")] static extern int CreateDispatcherQueueController(QueueOptions o, out IntPtr c);
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr h, int a, ref int v, int n);

    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int GetFn(IntPtr self, out IntPtr o);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int TargetFn(IntPtr self, IntPtr window, int topmost, out IntPtr o);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int PointerFn(IntPtr self, IntPtr p);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int FloatFn(IntPtr self, float v);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int Vec2Fn(IntPtr self, Vec2 v);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int Vec3Fn(IntPtr self, Vec3 v);

    readonly IntPtr visual, clip;

    static T Method<T>(IntPtr o, int slot) where T : class
    {
        return (T)(object)Marshal.GetDelegateForFunctionPointer(Marshal.ReadIntPtr(Marshal.ReadIntPtr(o), slot * IntPtr.Size), typeof(T));
    }
    static void Ok(int hr) { if (hr < 0) Marshal.ThrowExceptionForHR(hr); }
    static IntPtr As(IntPtr o, string iid) { Guid g = new Guid(iid); IntPtr r; Ok(Marshal.QueryInterface(o, ref g, out r)); return r; }
    static IntPtr Get(IntPtr o, int slot) { IntPtr r; Ok(Method<GetFn>(o, slot)(o, out r)); return r; }
    static void Set(IntPtr o, int slot, IntPtr v) { Ok(Method<PointerFn>(o, slot)(o, v)); }
    static void Set(IntPtr o, int slot, float v) { Ok(Method<FloatFn>(o, slot)(o, v)); }
    static void Set(IntPtr o, int slot, float x, float y) { Ok(Method<Vec2Fn>(o, slot)(o, new Vec2 { X = x, Y = y })); }

    Glass(IntPtr window)
    {
        IntPtr queue, name, instance, target;
        // An error only means that this thread has one already.
        CreateDispatcherQueueController(new QueueOptions { Size = 12, Thread = 2, Apartment = 0 }, out queue);
        const string compositorName = "Windows.UI.Composition.Compositor";
        Ok(WindowsCreateString(compositorName, compositorName.Length, out name));
        Ok(RoActivateInstance(name, out instance));
        IntPtr compositor = As(instance, "b403ca50-7f8c-4e83-985f-cc45060036d8");
        int on = 1;
        Ok(DwmSetWindowAttribute(window, 17 /* host backdrop */, ref on, 4));
        IntPtr interop = As(compositor, "29e691fa-4567-4dca-b319-d0f207eb6807");
        Ok(Method<TargetFn>(interop, 3)(interop, window, 0 /* behind the content */, out target));
        IntPtr sprite = Get(compositor, 22);
        visual = As(sprite, "117e202d-a859-4c89-873b-c2aa566788e3");
        IntPtr brush = As(Get(As(compositor, "c9dd8ef0-6eb1-4e3c-a658-675d9c64d4ab"), 6), "ab0d7608-30c0-40e9-b568-b60a6bd1fb46");
        Set(As(sprite, "08e05581-1ad1-4f97-9757-402d76e4233b"), 7, brush);
        clip = As(Get(As(compositor, "d3483fad-9a12-53ba-bfc8-88b7ff7977c6"), 8), "b3e7549e-00b4-5b53-8be8-353f6c433101");
        Set(visual, 15, As(clip, "1ccd2a52-cfc7-4ace-9983-146bb8eb6a3c"));
        Set(visual, 23, 0f);
        Set(As(target, "a1bea8ba-d726-4663-8129-6b5e7927ffa6"), 7, visual);
    }

    /// <summary>In physical pixels of the window.</summary>
    public void Shape(double x, double y, double width, double height, double radius)
    {
        Ok(Method<Vec3Fn>(visual, 21)(visual, new Vec3 { X = (float)x, Y = (float)y }));
        Set(visual, 36, (float)width, (float)height);
        Set(clip, 15, (float)width);
        Set(clip, 7, (float)height);
        foreach (int corner in new[] { 9, 11, 19, 21 }) Set(clip, corner, (float)radius, (float)radius);
    }

    public void Opacity(double o) { Set(visual, 23, (float)Math.Max(0, Math.Min(1, o))); }

    /// <summary>Null where Windows cannot do it. The window is drawn solid then.</summary>
    public static Glass For(IntPtr window)
    {
        try { return new Glass(window); }
        catch (Exception) { return null; }
    }
}
