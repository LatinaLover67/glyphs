using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Security;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using Microsoft.Win32;

/// <summary>Something that can be said to the user as it is.</summary>
sealed class Trouble : Exception { public Trouble(string text) : base(text) { } }

/// <summary>
/// Puts Glyphs on the computer, brings it up to date, and takes it off again.
/// Only for this user, so it never asks for administrator rights. It notes every
/// file and shortcut it makes, and removes nothing else.
/// </summary>
sealed class Job
{
    public const string App = "Glyphs", Exe = "Glyphs.exe", Remover = "Uninstall Glyphs.exe", Note = "installed.txt";
    const string Uninstalls = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\", Run = @"Software\Microsoft\Windows\CurrentVersion\Run";

    public string Folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", App);
    /// <summary>What Windows lists it as. Only tests use another name.</summary>
    public string Key = App;
    public bool Desktop, Startup = true, Updates = true, Everything;
    /// <summary>A copy for tests: leaves the Glyphs that is in use alone, and puts its links here.</summary>
    public string Apart;
    public Action<double, string> Report = delegate { };
    public volatile bool Cancelled;
    /// <summary>From here on it is too late to stop.</summary>
    public volatile bool Settled;

    // ---- What is there already --------------------------------------------------------

    public static string Data = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), App);
    public static string Big { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), App); } }

    /// <summary>One of the user's settings in the app, or null.</summary>
    public static string Setting(string name)
    {
        try
        {
            Match m = Regex.Match(File.ReadAllText(Path.Combine(Data, "settings.json")), "\"" + name + "\"\\s*:\\s*\"([^\"]*)\"");
            return m.Success ? m.Groups[1].Value : null;
        }
        catch (Exception) { return null; }
    }
    public static bool Known { get { return File.Exists(Path.Combine(Data, "settings.json")); } }

    /// <summary>Where Windows says it is.</summary>
    string listed;
    /// <summary>The version that is installed, or null. Also when files of it are missing: then it can be repaired.</summary>
    public string Present()
    {
        using (RegistryKey k = Registry.CurrentUser.OpenSubKey(Uninstalls + Key))
        {
            string folder = k == null ? null : k.GetValue("InstallLocation") as string;
            if (folder == null || !(File.Exists(Path.Combine(folder, Exe)) || Ours(folder))) return null;
            Folder = listed = folder;
            return k.GetValue("DisplayVersion") as string ?? "";
        }
    }

    /// <summary>Makes a folder out of what was typed, or says what is wrong with it.</summary>
    public static string Tidy(string typed)
    {
        string p = Environment.ExpandEnvironmentVariables((typed ?? "").Trim().Trim('"'));
        try
        {
            if (p.Length < 4 || !Path.IsPathRooted(p) || p.StartsWith("\\") || p.IndexOf(':') != 1) throw new Trouble("Give the whole path, such as C:\\Apps\\Glyphs.");
            p = Path.GetFullPath(p).TrimEnd('\\');
        }
        catch (Trouble) { throw; }
        catch (Exception) { throw new Trouble("A folder cannot be called that."); }
        // Always a folder of its own, so that nothing gets mixed up.
        return string.Equals(Path.GetFileName(p), App, StringComparison.OrdinalIgnoreCase) ? p : Path.Combine(p, App);
    }

    static bool Ours(string folder) { return File.Exists(Path.Combine(folder, Note)); }
    /// <summary>Ours, even if the note in it is lost.</summary>
    bool Mine { get { return Ours(Folder) || string.Equals(listed, Folder, StringComparison.OrdinalIgnoreCase); } }
    static bool Within(string file, string folder) { return file != null && file.StartsWith(folder.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase); }

    // ---- Installing -------------------------------------------------------------------------

    public void Install(Parcel parcel)
    {
        Folder = Tidy(Folder);
        if (Directory.Exists(Folder) && Directory.EnumerateFileSystemEntries(Folder).Any() && !Mine) throw new Trouble("There are other things in " + Folder + " already. Choose another folder.");
        Room(parcel.Size);
        string fresh = Folder + ".new", old = Folder + ".old";
        try
        {
            Report(0, "Unpacking");
            Clear(fresh);
            Directory.CreateDirectory(fresh);
            parcel.Unpack(fresh, delegate(double p) { Report(p * 0.94, "Unpacking"); }, delegate { return Cancelled; });
            if (Cancelled) throw new OperationCanceledException();
            Settled = true;
            Report(0.95, "Putting it in place");
            List<string> links = Links();
            Write(fresh, parcel, links);

            Close(Path.Combine(fresh, Exe));
            Clear(old);
            bool before = Directory.Exists(Folder);
            HashSet<string> ours = new HashSet<string>(Noted("file").Concat(new[] { Note }), StringComparer.OrdinalIgnoreCase);
            if (before) Move(Folder, old);
            try { Move(fresh, Folder); }
            catch (Exception)
            {
                if (before) Directory.Move(old, Folder);
                throw;
            }
            Report(0.98, "Putting it in place");
            if (before) Keep(old, Folder, ours);
            Announce(parcel, links);
            if (!(Startup && Updates) && !Known && Apart == null)
            {
                Directory.CreateDirectory(Data);
                File.WriteAllText(Path.Combine(Data, "settings.json"), "{ \"startup\": " + (Startup ? "true" : "false") + ", \"autoUpdate\": " + (Updates ? "true" : "false") + " }", new UTF8Encoding(false));
            }
            try { Clear(old); } catch (Exception) { /* Something still reads in it. The next update takes it away. */ }
            Report(1, "Done");
        }
        catch (Exception e)
        {
            try { Clear(fresh); } catch (Exception) { }
            throw Plain(e);
        }
    }

    /// <summary>How many files Repair found broken. -1 when it did not look, because another version is put in place.</summary>
    public int Broken = -1;
    /// <summary>Looks at every file. If one is missing or changed, all are put in place anew, and otherwise only the shortcuts and the entry in Windows.</summary>
    public void Repair(Parcel parcel, bool same)
    {
        if (same)
        {
            Report(0, "Checking every file");
            Broken = parcel.Broken(Folder, delegate(double p) { Report(p * 0.4, "Checking every file"); }, delegate { return Cancelled; }).Count + (Ours(Folder) ? 0 : 1);
            if (Broken == 0)
            {
                try
                {
                    Settled = true;
                    Report(0.9, "Renewing the shortcuts");
                    List<string> links = Links();
                    Write(Folder, parcel, links);
                    Announce(parcel, links);
                    Report(1, "Done");
                }
                catch (Exception e) { throw Plain(e); }
                return;
            }
        }
        Install(parcel);
    }

    /// <summary>The shortcuts it has or should have.</summary>
    List<string> Links()
    {
        List<string> links = new List<string>();
        string programs = Apart ?? Environment.GetFolderPath(Environment.SpecialFolder.Programs), desktop = Apart == null ? Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory) : Path.Combine(Apart, "Desktop");
        links.Add(Path.Combine(programs, App + ".lnk"));
        string onDesktop = Path.Combine(desktop, App + ".lnk");
        // An update leaves a shortcut where it is.
        if (Desktop || Noted("link").Contains(onDesktop)) links.Add(onDesktop);
        return links;
    }
    void Write(string folder, Parcel parcel, List<string> links) { File.WriteAllLines(Path.Combine(folder, Note), new[] { "key\t" + Key }.Concat(links.Select(l => "link\t" + l)).Concat(parcel.Items.Select(i => "file\t" + i.Path))); }
    void Announce(Parcel parcel, List<string> links)
    {
        foreach (string l in links) { Directory.CreateDirectory(Path.GetDirectoryName(l)); Link.Make(l, Path.Combine(Folder, Exe), "Sees your screen and works alongside you"); }
        Register(parcel);
    }

    void Room(long size)
    {
        long free;
        try { free = new DriveInfo(Path.GetPathRoot(Folder)).AvailableFreeSpace; }
        catch (Exception) { throw new Trouble("There is no drive " + Path.GetPathRoot(Folder) + " on this computer."); }
        if (free < size + (200L << 20)) throw new Trouble("There is not enough room on " + Path.GetPathRoot(Folder).TrimEnd('\\') + " Glyphs needs " + ((size >> 20) + 200) + " MB.");
    }

    void Register(Parcel parcel)
    {
        string remover = Path.Combine(Folder, Remover);
        using (RegistryKey k = Registry.CurrentUser.CreateSubKey(Uninstalls + Key))
        {
            k.SetValue("DisplayName", Key);
            k.SetValue("DisplayVersion", parcel.Version);
            k.SetValue("DisplayIcon", Path.Combine(Folder, Exe));
            k.SetValue("Publisher", App);
            k.SetValue("InstallLocation", Folder);
            k.SetValue("InstallDate", DateTime.Now.ToString("yyyyMMdd"));
            k.SetValue("UninstallString", "\"" + remover + "\"");
            k.SetValue("QuietUninstallString", "\"" + remover + "\" --quiet");
            k.SetValue("EstimatedSize", (int)(parcel.Size >> 10), RegistryValueKind.DWord);
            k.SetValue("NoModify", 1, RegistryValueKind.DWord);
            k.SetValue("NoRepair", 1, RegistryValueKind.DWord);
        }
    }

    /// <summary>What was noted when it was installed: its files, or its links.</summary>
    string[] Noted(string what)
    {
        try { return File.ReadAllLines(Path.Combine(Folder, Note)).Where(l => l.StartsWith(what + "\t")).Select(l => l.Substring(what.Length + 1)).ToArray(); }
        catch (Exception) { return new string[0]; }
    }

    /// <summary>Asks a running Glyphs to close, waits, and only then closes what still runs out of our folder.</summary>
    void Close(string exe)
    {
        if (Apart == null && File.Exists(exe)) try { using (Process p = Process.Start(new ProcessStartInfo(exe, "--quit") { UseShellExecute = false })) p.WaitForExit(6000); } catch (Exception) { }
        for (int waited = 0; Running().Length > 0; waited += 100)
        {
            if (waited >= 6000) foreach (Process p in Running()) try { p.Kill(); } catch (Exception) { }
            if (waited >= 9000) throw new Trouble("Glyphs is still running. Close it, then try again.");
            Thread.Sleep(100);
        }
    }
    Process[] Running()
    {
        int self = Process.GetCurrentProcess().Id;
        return Process.GetProcesses().Where(p => { try { return p.Id != self && Within(p.MainModule.FileName, Folder); } catch (Exception) { return false; } }).ToArray();
    }

    /// <summary>Virus scanners look into new files for a moment and hold on to them.</summary>
    static void Move(string from, string to)
    {
        for (int i = 0; ; i++)
        {
            try { Directory.Move(from, to); return; }
            catch (Exception) { if (i >= 25) throw; }
            Thread.Sleep(200);
        }
    }

    /// <summary>What somebody else has put into the folder stays there.</summary>
    static void Keep(string old, string folder, HashSet<string> ours)
    {
        foreach (string f in Directory.GetFiles(old, "*", SearchOption.AllDirectories))
        {
            string name = f.Substring(old.Length + 1), to = Path.Combine(folder, name);
            if (ours.Contains(name) || File.Exists(to)) continue;
            Directory.CreateDirectory(Path.GetDirectoryName(to));
            File.Move(f, to);
        }
    }

    /// <summary>Removes one of our own working folders. What was not made by us is never handed to this.</summary>
    static void Clear(string folder)
    {
        if (!Directory.Exists(folder)) return;
        if ((File.GetAttributes(folder) & FileAttributes.ReparsePoint) != 0) { Directory.Delete(folder); return; }
        Directory.Delete(folder, true);
    }

    static Exception Plain(Exception e)
    {
        if (e is Trouble || e is OperationCanceledException) return e;
        if (e is UnauthorizedAccessException || e is SecurityException) return new Trouble("Windows does not allow Glyphs to be put there. Choose another folder.");
        return new Trouble(e.Message);
    }

    // ---- Taking it off again ------------------------------------------------------------------

    /// <summary>With the parcel at hand, also when the note of what was installed is lost.</summary>
    public void Remove(Parcel parcel)
    {
        bool lost = !Ours(Folder);
        if (lost && (parcel == null || !Mine)) throw new Trouble("Glyphs is not in " + Folder + " any more.");
        Settled = true;
        try
        {
            Report(0.05, "Closing Glyphs");
            string key = Noted("key").FirstOrDefault() ?? Key;
            string[] files = lost ? parcel.Items.Select(i => i.Path).ToArray() : Noted("file").Select(Parcel.Safe).ToArray(), links = lost ? Links().ToArray() : Noted("link");
            Close(Path.Combine(Folder, Exe));
            Report(0.2, "Removing");
            foreach (string l in links) if (Within(Link.Target(l), Folder)) File.Delete(l);
            int n = 0;
            foreach (string f in files.Concat(new[] { Note }))
            {
                string path = Path.Combine(Folder, f);
                for (int i = 0; File.Exists(path); i++)
                {
                    try { File.SetAttributes(path, FileAttributes.Normal); File.Delete(path); }
                    catch (Exception) { if (i >= 25) throw; Thread.Sleep(200); }
                }
                Report(0.2 + 0.6 * ++n / (files.Length + 1), "Removing");
            }
            // Deepest first, and only what is empty now.
            foreach (string d in files.Select(f => Path.GetDirectoryName(f)).SelectMany(Above).Distinct().OrderByDescending(d => d.Length)) Empty(Path.Combine(Folder, d));
            Empty(Folder);
            using (RegistryKey k = Registry.CurrentUser.OpenSubKey(Uninstalls + key))
                if (k != null && string.Equals(k.GetValue("InstallLocation") as string, Folder, StringComparison.OrdinalIgnoreCase)) Registry.CurrentUser.DeleteSubKeyTree(Uninstalls + key, false);
            using (RegistryKey k = Registry.CurrentUser.OpenSubKey(Run, true))
                if (k != null) foreach (string v in k.GetValueNames()) if ((k.GetValue(v) as string ?? "").IndexOf(Folder + "\\" + Exe, StringComparison.OrdinalIgnoreCase) >= 0) k.DeleteValue(v, false);
            if (Apart == null) try { Clear(Path.Combine(Big, "updates")); } catch (Exception) { }
            if (Everything && Apart == null)
            {
                Report(0.85, "Removing your settings");
                Clear(Data);
                Clear(Big);
            }
            Report(1, "Done");
        }
        catch (Exception e) { throw Plain(e); }
    }

    static IEnumerable<string> Above(string d) { for (; !string.IsNullOrEmpty(d); d = Path.GetDirectoryName(d)) yield return d; }
    static void Empty(string d) { try { if (Directory.Exists(d) && !Directory.EnumerateFileSystemEntries(d).Any()) Directory.Delete(d); } catch (IOException) { /* It is open in a window somewhere. */ } }

    /// <summary>Starts Glyphs again after an update that it asked for itself. Whatever came of it, the user has a Glyphs that runs.</summary>
    public void Again(bool hidden, string instead)
    {
        string[] other = (instead ?? "").Split('|');
        string exe = instead == null ? Path.Combine(Folder, Exe) : other[0];
        if ((Apart == null || instead != null) && File.Exists(exe)) Process.Start(new ProcessStartInfo(exe, (other.Length > 1 ? other[1] + " " : "") + (hidden ? "--hidden" : "")) { UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(exe) });
    }

    public void Open() { Process.Start(new ProcessStartInfo(Path.Combine(Folder, Exe)) { UseShellExecute = true, WorkingDirectory = Folder }); }
}

/// <summary>A shortcut, the way Windows makes them.</summary>
static class Link
{
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class ShellLink { }
    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellLinkW
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder file, int size, IntPtr data, uint flags);
        void GetIDList(out IntPtr list); void SetIDList(IntPtr list);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder text, int size); void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string text);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder dir, int size); void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string dir);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder args, int size); void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string args);
        void GetHotkey(out short key); void SetHotkey(short key); void GetShowCmd(out int show); void SetShowCmd(int show);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int size, out int index); void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int index);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, uint reserved); void Resolve(IntPtr window, uint flags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string file);
    }

    public static void Make(string at, string target, string text)
    {
        IShellLinkW link = (IShellLinkW)new ShellLink();
        link.SetPath(target);
        link.SetWorkingDirectory(Path.GetDirectoryName(target));
        link.SetDescription(text);
        ((IPersistFile)link).Save(at, true);
    }

    public static string Target(string at)
    {
        try
        {
            IShellLinkW link = (IShellLinkW)new ShellLink();
            ((IPersistFile)link).Load(at, 0);
            StringBuilder s = new StringBuilder(1024);
            link.GetPath(s, s.Capacity, IntPtr.Zero, 4 /* as it was written down */);
            return s.ToString();
        }
        catch (Exception) { return null; }
    }
}
