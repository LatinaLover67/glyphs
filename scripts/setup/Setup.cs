using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Text;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Microsoft.Win32;
using Forms = System.Windows.Forms;

[assembly: TargetFramework(".NETFramework,Version=v4.8")]
[assembly: AssemblyCompany("Glyphs")]
[assembly: AssemblyProduct("Glyphs")]

/// <summary>
/// Installs Glyphs, and as "Uninstall Glyphs.exe", which carries no parcel, takes
/// it off again. After installing it lets the user choose the colour and the key to
/// talk, connects Claude and gets the voice, so that nothing is left to set up. It
/// looks like the app because it uses the same glass, colours, letters, buttons and
/// movements.
///
///   --quiet          no window; the exit code says whether it worked
///   --folder=...     where to
///   --again=hidden   with --quiet: starts Glyphs afterwards, in the tray (or =shown). Glyphs updates itself this way.
///   --log=file       with --quiet: what went wrong
/// For tests: --apart=folder --key=name (leave the real one and its settings alone),
/// --start=program|arguments (started in place of the installed app), --pictures=folder,
/// --for=seconds --at=x,y (show the window without taking the keyboard).
/// </summary>
static class Program
{
    static readonly Assembly Self = Assembly.GetExecutingAssembly();
    public static Stream Resource(string name) { return Self.GetManifestResourceStream(name); }

    [STAThread]
    static int Main(string[] args)
    {
        Func<string, string> given = delegate(string name) { string a = args.FirstOrDefault(x => x.StartsWith("--" + name + "=")); return a == null ? null : a.Substring(name.Length + 3); };
        bool quiet = args.Contains("--quiet"), removing = !Self.GetManifestResourceNames().Contains("parcel");
        Job job = new Job();
        try
        {
            if (given("key") != null) job.Key = given("key");
            job.Apart = given("apart");
            if (job.Apart != null) Job.Data = Path.Combine(job.Apart, "data");
            if (args.Contains("--pictures-of-removing")) removing = true;
            Parcel parcel = removing ? null : new Parcel(delegate { return Resource("parcel"); });
            string present = removing ? null : job.Present();
            if (removing) job.Folder = Path.GetDirectoryName(Self.Location);
            if (given("folder") != null) job.Folder = given("folder");
            if (args.Contains("--desktop")) job.Desktop = true;
            job.Everything = args.Contains("--everything");

            // A program cannot remove itself, so a copy of it does.
            if (removing && given("folder") == null && given("pictures") == null)
            {
                string temp = Path.Combine(Path.GetTempPath(), "Glyphs-" + Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(temp);
                string copy = Path.Combine(temp, Path.GetFileName(Self.Location));
                File.Copy(Self.Location, copy);
                Process.Start(new ProcessStartInfo(copy, string.Join(" ", args.Select(a => "\"" + a + "\"")) + " \"--folder=" + job.Folder + "\"") { UseShellExecute = false, WorkingDirectory = temp });
                return 0;
            }
            Mutex one = new Mutex(false, (removing ? "Glyphs.Remove" : "Glyphs.Setup") + (job.Apart == null ? "" : job.Key));
            if (given("pictures") == null && !one.WaitOne(0))
            {
                if (quiet) throw new Trouble("Another Glyphs installer is open.");
                return 0;
            }
            if (quiet)
            {
                try { if (removing) job.Remove(null); else job.Install(parcel); }
                finally { if (given("again") != null) job.Again(given("again") == "hidden", given("start")); }
                return 0;
            }
            new Screens(job, parcel, present, removing, given("start")).Run(given("pictures"), given("theme"), given("for"), given("at"));
            GC.KeepAlive(one);
            return 0;
        }
        catch (Exception e)
        {
            if (quiet) { if (given("log") != null) File.WriteAllText(given("log"), e.Message + "\r\n\r\n" + e); }
            else Forms.MessageBox.Show(e.Message, "Glyphs");
            return 1;
        }
        finally { if (removing && given("folder") != null && given("pictures") == null) Leave(); }
    }

    /// <summary>Takes away the copy that did the removing, once it has ended.</summary>
    static void Leave()
    {
        string temp = Path.GetDirectoryName(Self.Location);
        if (!Path.GetFileName(temp).StartsWith("Glyphs-") || !temp.StartsWith(Path.GetTempPath().TrimEnd('\\'), StringComparison.OrdinalIgnoreCase)) return;
        Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "cmd.exe"), "/d /c ping -n 4 127.0.0.1 >nul & rd /s /q \"" + temp + "\"") { UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = Path.GetTempPath() });
    }
}

/// <summary>
/// The bare window that holds the glass, as large as the card. What is seen on it
/// is a second window that belongs to it, since the glass covers its own content.
/// </summary>
sealed class Pane : Forms.Form
{
    [DllImport("user32.dll")] static extern IntPtr DefWindowProcW(IntPtr h, int m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr h);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int how);
    [DllImport("user32.dll")] static extern IntPtr BeginDeferWindowPos(int n);
    [DllImport("user32.dll")] static extern IntPtr DeferWindowPos(IntPtr d, IntPtr h, IntPtr after, int x, int y, int w, int t, uint flags);
    [DllImport("user32.dll")] static extern bool EndDeferWindowPos(IntPtr d);
    public IntPtr Content;
    public int Edge;
    public bool Quietly;

    protected override Forms.CreateParams CreateParams { get { Forms.CreateParams p = base.CreateParams; p.ExStyle |= 0x00200000 /* nothing of its own to show */; p.Style |= 0x00020000 /* can be minimised from the taskbar */; return p; } }
    protected override bool ShowWithoutActivation { get { return Quietly; } }
    protected override void WndProc(ref Forms.Message m)
    {
        // Windows would swap the glass for a flat colour while another window is in use.
        if (m.Msg == 0x0086 /* the frame becomes active or not */) { m.Result = DefWindowProcW(m.HWnd, m.Msg, (IntPtr)1, (IntPtr)(-1)); return; }
        base.WndProc(ref m);
        if (m.Msg == 0x0007 /* gets the keyboard */ && Content != IntPtr.Zero) SetFocus(Content);
    }
    public void Reveal() { Show(); ShowWindow(Content, 8 /* without activating it */); }
    /// <summary>Both windows in one go, or the glass would trail behind.</summary>
    public void To(System.Drawing.Point p)
    {
        const uint flags = 0x0001 | 0x0004 | 0x0010 /* only the place */;
        IntPtr d = BeginDeferWindowPos(2);
        d = DeferWindowPos(d, Handle, IntPtr.Zero, p.X, p.Y, 0, 0, flags);
        d = DeferWindowPos(d, Content, IntPtr.Zero, p.X - Edge, p.Y - Edge, 0, 0, flags);
        EndDeferWindowPos(d);
    }
}

/// <summary>What the window shows at one time: something to look at, words, perhaps something to choose, and at most two buttons.</summary>
sealed class Page
{
    public string Name, Stage = "Logo", Title = "", Words = "", Middle, Yes, No, Foot;
    /// <summary>Which sheet it is written on: the usual one, "Choose" (the options) or "Read" (the privacy policy).</summary>
    public string Sheet = "Say";
    /// <summary>The way to the privacy policy is beside the foot.</summary>
    public bool Policy;
    public Action OnYes = delegate { }, OnNo = delegate { }, OnBack;
    /// <summary>Which of the three steps after installing.</summary>
    public int Step = -1;
    /// <summary>Light goes round the edge.</summary>
    public bool Busy;
}

sealed class Screens
{
    const double Width = 400, Height = 500, Margin = 34, Radius = 27;
    const string Purple = "#8b3dff";
    readonly Job job;
    readonly Parcel parcel;
    string present;
    readonly string helper;
    readonly bool removing;
    Pane pane;
    Glass glass;
    FrameworkElement tree;
    Page page;
    Line line;
    Digits count;
    bool working, closing, turning, small;
    double wanted, bar, k = 1;
    string doing = "";

    public Screens(Job job, Parcel parcel, string present, bool removing, string helper) { this.job = job; this.parcel = parcel; this.present = present; this.removing = removing; this.helper = helper; }

    FrameworkElement Root { get { return (FrameworkElement)((System.Windows.Documents.AdornerDecorator)tree).Child; } }
    T Find<T>(string name) where T : class { return (T)Root.FindName(name); }
    FrameworkElement Part(string name) { return Find<FrameworkElement>(name); }
    TextBlock Text(string name) { return Find<TextBlock>(name); }
    Button Press(string name) { return Find<Button>(name); }
    static void After(int ms, Action what)
    {
        DispatcherTimer t = new DispatcherTimer(DispatcherPriority.Normal) { Interval = TimeSpan.FromMilliseconds(ms) };
        t.Tick += delegate { t.Stop(); what(); };
        t.Start();
    }

    // ---- How it looks ----------------------------------------------------------------------

    static bool Dark(string asked)
    {
        string theme = asked ?? Job.Setting("theme");
        if (theme == "dark" || theme == "light") return theme == "dark";
        object v = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", 1);
        return v is int && (int)v == 0;
    }

    static FrameworkElement Load(bool dark, bool clear)
    {
        Dictionary<string, string> c = new Dictionary<string, string> {
            { "tint", clear ? (dark ? "#B80E1218" : "#B8F8FAFC") : dark ? "#151A21" : "#F4F6F9" }, { "text", dark ? "#F5F8FB" : "#10161D" }, { "muted", dark ? "#D5DCE3" : "#36424E" },
            { "fill", dark ? "#17FFFFFF" : "#12101822" }, { "fillStrong", dark ? "#29FFFFFF" : "#1F101822" }, { "line", dark ? "#1AFFFFFF" : "#1A101822" }, { "track", dark ? "#38FFFFFF" : "#3D101822" },
            { "solid", dark ? "#FFFFFF" : "#10161D" }, { "onSolid", dark ? "#10161D" : "#FFFFFF" }, { "solidHover", dark ? "#1F10161D" : "#1FFFFFFF" }, { "key", dark ? "#FF323A45" : "#FFFFFFFF" },
            { "good", dark ? "#5FD9AA" : "#0A7350" }, { "onGood", dark ? "#06281B" : "#FFFFFF" }, { "sheen", dark ? "#12FFFFFF" : "#80FFFFFF" }, { "sheenEnd", "#00FFFFFF" },
            { "rimA", dark ? "#80FFFFFF" : "#F2FFFFFF" }, { "rimB", dark ? "#1FFFFFFF" : "#66FFFFFF" }, { "rimC", dark ? "#14FFFFFF" : "#1F101822" }, { "rimD", dark ? "#47FFFFFF" : "#B3FFFFFF" },
            { "margin", Margin.ToString(CultureInfo.InvariantCulture) }, { "shade", "0.42" } };
        string xaml;
        using (StreamReader r = new StreamReader(Program.Resource("window.xaml"), Encoding.UTF8)) xaml = r.ReadToEnd();
        foreach (KeyValuePair<string, string> p in c) xaml = xaml.Replace("{" + p.Key + "}", p.Value);
        System.Windows.Documents.AdornerDecorator made = (System.Windows.Documents.AdornerDecorator)XamlReader.Parse(xaml);
        FrameworkElement root = (FrameworkElement)made.Child;
        Uri here = new Uri("pack://application:,,,/");
        root.SetValue(System.Windows.Documents.TextElement.FontFamilyProperty, new FontFamily(here, "./fonts/#Glyphs Text, Segoe UI"));
        root.Resources["Strong"] = new FontFamily(here, "./fonts/#Glyphs Strong, Segoe UI Semibold");
        return made;
    }

    readonly RotateTransform turn = new RotateTransform(0, 0.5, 0.5);
    string ink = Purple;
    /// <summary>The colour of everything that is alive. It flows over into the new one.</summary>
    void Colour(string hex)
    {
        ink = hex;
        Color to = (Color)ColorConverter.ConvertFromString(hex);
        SolidColorBrush b = Root.Resources["Ink"] as SolidColorBrush;
        if (b == null || Motion.Still) Root.Resources["Ink"] = new SolidColorBrush(to);
        else b.BeginAnimation(SolidColorBrush.ColorProperty, new ColorAnimation(to, TimeSpan.FromMilliseconds(260)));
        TransformGroup round = new TransformGroup();
        // Large enough for the corners as well.
        round.Children.Add(new ScaleTransform(1.5, 1.5, 0.5, 0.5));
        round.Children.Add(turn);
        ImageBrush sheet = new ImageBrush(Light.Sheet(to)) { Stretch = Stretch.UniformToFill, RelativeTransform = round };
        Find<Border>("Edge").BorderBrush = sheet;
        Find<Border>("Bloom").BorderBrush = sheet;
    }

    /// <summary>What is drawn on a small button stirs while the mouse is there.</summary>
    void Stir(string name, Transform t, DependencyProperty what, double to)
    {
        Button b = Press(name);
        ((FrameworkElement)b.Content).RenderTransform = t;
        b.MouseEnter += delegate { Motion.Move(t, what, (double)t.GetValue(what), to, 320, Motion.Settle); };
        b.MouseLeave += delegate { Motion.Move(t, what, (double)t.GetValue(what), 0, 260, Motion.Out); };
    }

    void Build(bool dark, bool clear)
    {
        tree = Load(dark, clear);
        string own = Job.Setting("ink");
        Colour(own != null && System.Text.RegularExpressions.Regex.IsMatch(own, "^#[0-9a-fA-F]{6}$") ? own : Purple);
        BitmapImage logo = new BitmapImage();
        logo.BeginInit(); logo.StreamSource = Program.Resource("icon.png"); logo.CacheOption = BitmapCacheOption.OnLoad; logo.EndInit();
        Find<Image>("LogoImage").Source = logo;
        count = new Digits(Find<StackPanel>("Count"), 8);
        // The shadow lies around the glass and not under it, where it would shine through.
        Rect all = new Rect(-Margin, -Margin, Width + 2 * Margin, Height + 2 * Margin);
        Find<Border>("Shade").Clip = new CombinedGeometry(GeometryCombineMode.Exclude, new RectangleGeometry(all), new RectangleGeometry(new Rect(0, 0, Width, Height), Radius, Radius));

        Grid card = Find<Grid>("Card");
        card.Background = Brushes.Transparent;
        System.Drawing.Point mouse = new System.Drawing.Point(), at = mouse;
        card.MouseLeftButtonDown += delegate { if (pane == null) return; mouse = Forms.Cursor.Position; at = pane.Location; card.CaptureMouse(); };
        card.MouseMove += delegate { if (card.IsMouseCaptured) pane.To(new System.Drawing.Point(at.X + Forms.Cursor.Position.X - mouse.X, at.Y + Forms.Cursor.Position.Y - mouse.Y)); };
        card.MouseLeftButtonUp += delegate { card.ReleaseMouseCapture(); };
        Stir("Shut", new RotateTransform(), RotateTransform.AngleProperty, 90);
        Stir("Less", new TranslateTransform(), TranslateTransform.YProperty, 3);
        Stir("Back", new TranslateTransform(), TranslateTransform.XProperty, -2.5);
        Press("Shut").Click += delegate { Close(); };
        Press("Less").Click += delegate { Shrink(); };
        // While one page gives way to the next, a second click is meant for neither.
        Press("First").Click += delegate { if (!turning) page.OnYes(); };
        Press("Second").Click += delegate { if (!turning) page.OnNo(); };
        Press("Good").Click += delegate { if (!turning) page.OnYes(); };
        Press("Back").Click += delegate { if (!turning && page.OnBack != null) page.OnBack(); };
        Press("Browse").Click += delegate { Browse(); };
        Press("Policy").Click += delegate { if (!turning) Policy(); };
        Press("Fine").Click += delegate { if (!turning) page.OnYes(); };
        Press("Web").Click += delegate { Process.Start(new ProcessStartInfo("https://getglyphs.vercel.app/privacy") { UseShellExecute = true }); };
        ScrollViewer read = Find<ScrollViewer>("ReadAll");
        read.PreviewMouseWheel += delegate(object o, MouseWheelEventArgs e) { Glide(-e.Delta * 0.8); e.Handled = true; };
        read.ScrollChanged += delegate { Fade(read); };
        Find<TextBox>("Where").TextChanged += delegate { Text("WhereWords").Text = Look(); };
        foreach (RadioButton r in Find<Panel>("Inks").Children) { RadioButton one = r; one.Checked += delegate { Picked(((SolidColorBrush)one.Background).Color); }; }
        foreach (RadioButton r in Find<Panel>("Keys").Children) { RadioButton one = r; one.Checked += delegate { Hold((string)one.Tag); }; }
        tree.PreviewKeyDown += Typed;
    }

    void Typed(object o, KeyEventArgs e)
    {
        Key key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (e.Key == Key.Escape)
        {
            // Not out of the middle of setting it up.
            if (page.OnBack != null) page.OnBack(); else if (page.Step < 0) Close();
            e.Handled = true;
        }
        else if (page.Sheet == "Read")
        {
            double by = key == Key.Down ? 60 : key == Key.Up ? -60 : key == Key.PageDown ? 260 : key == Key.PageUp ? -260 : key == Key.End ? 1e5 : key == Key.Home ? -1e5 : 0;
            if (by != 0) { Glide(by); e.Handled = true; }
        }
        else if (page.Name == "options") { if (key == Key.Enter && Keyboard.FocusedElement is TextBox) { page.OnYes(); e.Handled = true; } }
        else if (page.Name == "key" && !(key == Key.F4 && (Keyboard.Modifiers & ModifierKeys.Alt) != 0))
        {
            string name = key == Key.RightCtrl ? "ControlRight" : key == Key.Scroll ? "ScrollLock" : key == Key.Insert || key == Key.Pause || (key >= Key.F1 && key <= Key.F24) ? key.ToString() : null;
            if (name != null) { Hold(name); e.Handled = true; }
            // Those move around in the window, or belong to another key.
            else if (!new[] { Key.Tab, Key.Enter, Key.Space, Key.Left, Key.Right, Key.Up, Key.Down, Key.LeftShift, Key.RightShift, Key.LeftAlt, Key.LWin, Key.RWin }.Contains(key))
            {
                Motion.Shake(Part("Cap"));
                page.Words = "That one is needed for other things. " + Fitting;
                Motion.Swap(Text("SayWords"), page.Words);
            }
        }
    }

    // ---- Going from page to page ---------------------------------------------------------------

    IEnumerable<FrameworkElement> Blocks(Page p)
    {
        if (p.Sheet == "Read") return new[] { "ReadTitle", "ReadAll", "ReadButtons" }.Select(Part);
        if (p.Sheet == "Say") return new[] { "SayTitle", "SayWords", "Middle", "Extra", "Buttons", "FootRow" }.Select(Part);
        return Find<Panel>("ChooseRows").Children.Cast<FrameworkElement>().Concat(new[] { Part("Good") });
    }

    void Show(Page p)
    {
        Page last = page;
        page = p;
        Stage(p.Stage);
        Glow(p.Busy);
        Dots(p.Step);
        Button back = Press("Back");
        if (p.OnBack != null && (last == null || last.OnBack == null)) { back.Visibility = Visibility.Visible; Motion.IconIn(back); }
        if (p.OnBack == null && last != null && last.OnBack != null) Motion.IconOut(back, delegate { back.Visibility = Visibility.Collapsed; });
        // One that is on its way shows whatever is newest by then.
        if (turning) return;
        if (last != null && last.Name == p.Name) { Fill(); Again(); return; }
        if (last == null || Motion.Still) { Fill(); Arrive(); return; }
        foreach (FrameworkElement e in Blocks(last)) Motion.BlockOut(e);
        turning = true;
        After(125, delegate { turning = false; Fill(); Arrive(); });
    }

    void Fill()
    {
        foreach (string s in new[] { "Say", "Choose", "Read" }) Part(s).Visibility = page.Sheet == s ? Visibility.Visible : Visibility.Collapsed;
        Press("Policy").Visibility = page.Policy ? Visibility.Visible : Visibility.Collapsed;
        foreach (string m in new[] { "Inks", "Keys", "Load" }) Part(m).Visibility = page.Middle == m ? Visibility.Visible : Visibility.Collapsed;
        Part("Extra").Visibility = page.Middle == "Extra" ? Visibility.Visible : Visibility.Collapsed;
        Press("First").Content = page.Yes; Press("Second").Content = page.No;
        Press("First").Visibility = page.Yes == null ? Visibility.Collapsed : Visibility.Visible;
        Press("Second").Visibility = page.No == null ? Visibility.Collapsed : Visibility.Visible;
    }

    void Arrive()
    {
        int i = 0;
        if (page.Sheet != "Say") foreach (FrameworkElement e in Blocks(page)) Motion.BlockIn(e, 40 * i++);
        else
        {
            Motion.Words(Text("SayTitle"), page.Title, 34, 20);
            Motion.Words(Text("SayWords"), page.Words, 12, 90);
            Text("Foot").Text = page.Foot ?? "";
            foreach (string n in new[] { "Middle", "Extra", "Buttons", "FootRow" }) Motion.BlockIn(Part(n), 130 + 55 * i++);
        }
        Button main = Press(page.Sheet == "Choose" ? "Good" : page.Sheet == "Read" ? "Fine" : page.Yes == null ? "Second" : "First");
        if (main.Visibility == Visibility.Visible) main.Focus();
    }

    void Again()
    {
        Motion.Swap(Text("SayTitle"), page.Title);
        Motion.Swap(Text("SayWords"), page.Words);
        Motion.Swap(Text("Foot"), page.Foot ?? "");
    }

    string stage;
    void Stage(string name)
    {
        if (name == stage) return;
        if (stage != null) { FrameworkElement old = Part(stage); Motion.IconOut(old, delegate { old.Visibility = Visibility.Collapsed; }); }
        stage = name;
        if (name == null) return;
        FrameworkElement next = Part(name);
        next.Visibility = Visibility.Visible;
        if (name != "Seal") { Motion.IconIn(next); return; }
        Motion.SealIn(next);
        Motion.Move(Find<System.Windows.Shapes.Path>("Tick"), System.Windows.Shapes.Shape.StrokeDashOffsetProperty, 8, 0, 340, Motion.Out, 200);
    }

    bool lit;
    void Glow(bool on)
    {
        if (on == lit) return;
        lit = on;
        FrameworkElement g = Part("Glow");
        g.Visibility = Visibility.Visible;
        Motion.Move(g, UIElement.OpacityProperty, g.Opacity, on ? 1 : 0, on ? 600 : 450, Motion.Out, 0, delegate { if (!lit) g.Visibility = Visibility.Collapsed; });
    }

    void Dots(int step)
    {
        Panel dots = Find<Panel>("Dots");
        Motion.Move(dots, UIElement.OpacityProperty, dots.Opacity, step < 0 ? 0 : 1, 240, Motion.Out);
        if (step < 0) return;
        for (int i = 0; i < 3; i++)
        {
            Grid g = (Grid)dots.Children[i];
            Border on = (Border)g.Children[1];
            foreach (Border b in g.Children) Motion.Move(b, FrameworkElement.WidthProperty, b.Width, i == step ? 20 : 6, 380, Motion.Out);
            Motion.Move(on, UIElement.OpacityProperty, on.Opacity, i <= step ? 1 : 0, 260, Motion.Out);
        }
    }

    // ---- Installing ------------------------------------------------------------------------------

    static bool Newer(string a, string b)
    {
        Version x, y;
        return Version.TryParse(a, out x) && (!Version.TryParse(b, out y) || x > y);
    }

    /// <summary>Windows 11 still calls itself Windows 10 in the registry. The build number tells them apart.</summary>
    static string OwnWindows()
    {
        const string at = @"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        int build;
        int.TryParse(Convert.ToString(Registry.GetValue(at, "CurrentBuildNumber", "")), out build);
        return build >= 22000 ? "Windows 11" : build >= 10240 ? "Windows 10" : "Windows";
    }

    void Welcome()
    {
        string size = (parcel.Size >> 20) + " MB", now = parcel.Version;
        if (present == null) Show(new Page { Name = "welcome", Title = "Glyphs", Words = "It sees your screen and does things for you, with your own mouse and keyboard.\nYou're on " + OwnWindows() + "." + (job.Startup && !Job.Known ? " Glyphs starts with it, see Options." : ""), Yes = "Install", OnYes = Install, No = "Options", OnNo = Options, Policy = true, Foot = "Version " + now + ", " + size });
        else if (Newer(now, present)) Show(new Page { Name = "welcome", Title = "Update Glyphs", Words = "This brings you from version " + present + " to " + now + ". Your settings stay as they are.", Yes = "Update", OnYes = Install, No = "Uninstall", OnNo = Removal, Policy = true, Foot = "Updating also repairs broken files." });
        else Show(new Page { Name = "welcome", Title = "Glyphs is installed", Words = present == now ? "Repair checks every file and replaces the broken ones. Your settings stay as they are." : "You have version " + present + ", this installer has " + now + ". Repair goes back to " + now + ". Your settings stay as they are.", Yes = "Repair", OnYes = Fix, No = "Uninstall", OnNo = Removal, Policy = true, Foot = "Version " + present });
    }

    // ---- The privacy policy ------------------------------------------------------------------

    /// <summary>The same text as on the website. It is packed into this file, so it can be read without a connection.</summary>
    void Policy()
    {
        StackPanel all = Find<StackPanel>("ReadLines");
        if (all.Children.Count == 0)
        {
            string[] lines;
            using (StreamReader r = new StreamReader(Program.Resource("privacy.txt"), Encoding.UTF8)) lines = r.ReadToEnd().Split('\n');
            foreach (string l in lines)
            {
                bool head = l.StartsWith("# "), point = l.StartsWith("- ");
                TextBlock t = new TextBlock { Text = head || point ? l.Substring(2) : l, Style = (Style)Root.FindResource(head ? "Label" : "Small"), Margin = new Thickness(point ? 14 : 0, head ? 16 : point ? 5 : 7, 0, 0) };
                if (!point) { all.Children.Add(t); continue; }
                Grid g = new Grid();
                g.Children.Add(new System.Windows.Shapes.Ellipse { Width = 4, Height = 4, Fill = t.Foreground, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(2, 13, 0, 0) });
                g.Children.Add(t);
                all.Children.Add(g);
            }
        }
        glide = null;
        Find<ScrollViewer>("ReadAll").ScrollToTop();
        Show(new Page { Name = "privacy", Sheet = "Read", Stage = null, OnYes = Welcome, OnBack = Welcome });
    }

    /// <summary>Where the text is on its way to, while the wheel or a key moves it.</summary>
    double? glide;
    void Glide(double by)
    {
        ScrollViewer s = Find<ScrollViewer>("ReadAll");
        double to = Math.Max(0, Math.Min(s.ScrollableHeight, (glide ?? s.VerticalOffset) + by));
        if (Motion.Still) s.ScrollToVerticalOffset(to); else glide = to;
    }
    /// <summary>The text fades out where there is more of it.</summary>
    void Fade(ScrollViewer s)
    {
        GradientStopCollection g = ((LinearGradientBrush)s.OpacityMask).GradientStops;
        byte top = (byte)(255 - Math.Min(255, s.VerticalOffset * 10)), end = (byte)(255 - Math.Min(255, (s.ScrollableHeight - s.VerticalOffset) * 10));
        g[0].Color = Color.FromArgb(top, 0, 0, 0);
        g[3].Color = Color.FromArgb(end, 0, 0, 0);
    }

    void Options()
    {
        TextBox where = Find<TextBox>("Where");
        where.Text = job.Folder;
        // The end of it says more than the beginning.
        where.CaretIndex = where.Text.Length;
        where.Dispatcher.BeginInvoke(new Action(delegate { where.ScrollToHorizontalOffset(double.MaxValue); }), DispatcherPriority.Loaded);
        Find<CheckBox>("Desk").IsChecked = job.Desktop;
        Find<CheckBox>("Start").IsChecked = job.Startup;
        Find<CheckBox>("Fresh").IsChecked = job.Updates;
        // With settings of its own, the app knows already whether it should.
        Part("StartRow").Visibility = Job.Known ? Visibility.Collapsed : Visibility.Visible;
        Show(new Page { Name = "options", Sheet = "Choose", Stage = null, OnYes = Chosen, OnBack = Chosen });
    }
    string Look()
    {
        try { string f = Job.Tidy(Find<TextBox>("Where").Text); return f == Find<TextBox>("Where").Text.Trim() ? "" : "It goes into " + f; }
        catch (Trouble e) { return e.Message; }
    }
    void Chosen()
    {
        TextBox where = Find<TextBox>("Where");
        try { job.Folder = Job.Tidy(where.Text); }
        catch (Trouble e) { Text("WhereWords").Text = e.Message; Motion.Shake(where); where.Focus(); return; }
        job.Desktop = Find<CheckBox>("Desk").IsChecked == true;
        job.Startup = Find<CheckBox>("Start").IsChecked == true;
        job.Updates = Find<CheckBox>("Fresh").IsChecked == true;
        Welcome();
    }
    sealed class Holder : Forms.IWin32Window { public IntPtr Handle { get; set; } }
    void Browse()
    {
        using (Forms.FolderBrowserDialog d = new Forms.FolderBrowserDialog { Description = "Where should Glyphs go?", ShowNewFolderButton = true })
            if (d.ShowDialog(new Holder { Handle = pane.Content }) == Forms.DialogResult.OK) Find<TextBox>("Where").Text = Job.Tidy(d.SelectedPath);
    }

    /// <summary>Was here before, with settings of its own.</summary>
    bool known;
    void Install()
    {
        known = Job.Known;
        Do(present == null ? "Installing" : "Updating", delegate { job.Install(parcel); }, Start, Install);
    }
    bool repaired;
    void Fix()
    {
        known = repaired = true;
        Do("Repairing", delegate { job.Repair(parcel, present == parcel.Version); }, Start, Fix);
    }
    void Start()
    {
        // A copy for tests leaves the real one alone, unless there is something to start in its place.
        if (job.Apart != null && helper == null) { Done(); return; }
        // Somebody who repairs it wants to see how it went, and not to set it up once more.
        Call();
        if (repaired) { Done(); return; }
        if (known) { catching = true; doing = "Starting Glyphs"; } else Tint();
    }

    void Removal()
    {
        Text("ExtraLabel").Text = "Remove my settings, too";
        Text("ExtraWords").Text = "Also what it downloaded, and the connection to Claude.";
        // Opened from the installer, there is a page to go back to.
        Show(new Page { Name = "removal", Title = "Uninstall Glyphs?", Words = "It is closed and taken off this computer.", Middle = "Extra", Yes = "Uninstall", No = "Keep it", OnNo = removing ? (Action)Close : Welcome, OnBack = removing ? null : (Action)Welcome, OnYes = delegate
        {
            job.Everything = Find<CheckBox>("ExtraOn").IsChecked == true;
            Do("Uninstalling", delegate { job.Remove(parcel); }, delegate { Show(new Page { Name = "gone", Title = "Glyphs is gone", Words = job.Everything ? "Nothing of it is left on this computer." : "Your settings are still here, in case you come back.", Yes = "Close", OnYes = Close }); }, Removal);
        } });
    }

    void Do(string title, Action work, Action then, Action again)
    {
        doing = "One moment"; wanted = bar = 0;
        working = true;
        job.Cancelled = job.Settled = false;
        job.Report = delegate(double p, string what) { wanted = Math.Max(wanted, p); doing = what; };
        Show(new Page { Name = "work", Title = title, Words = doing, Middle = "Load", Busy = true });
        Dispatcher ui = Dispatcher.CurrentDispatcher;
        new Thread(delegate()
        {
            Exception failed = null;
            try { work(); } catch (Exception e) { failed = e; }
            // Long enough to see the end of it.
            for (int i = 0; failed == null && !job.Cancelled && bar < 0.995 && i < 60; i++) Thread.Sleep(20);
            ui.BeginInvoke(new Action(delegate
            {
                working = false;
                if (failed is OperationCanceledException) End();
                else if (failed == null) { Pop(); then(); }
                else Show(new Page { Name = "failed", Title = "That did not work", Words = failed.Message, Yes = "Try again", OnYes = again, No = removing || present != null ? null : "Options", OnNo = Options });
            }));
        }) { IsBackground = true }.Start();
    }

    // ---- Setting it up -------------------------------------------------------------------------------
    // The app does what is asked here, and tells how it is going. See Line.cs.

    string claude = "", plan = "", claudeError = "", voice = "", voiceError = "", key = "ControlRight";
    double claudeDone, claudeTotal, voiceDone, voiceTotal;
    bool catching, wantsVoice, inkChosen, keyChosen;

    void Call()
    {
        line = new Line { Heard = Heard, Lost = delegate
        {
            line = null;
            if (page.Step >= 0 || catching) { catching = false; Show(new Page { Name = "lost", Title = "Glyphs is installed", Words = "It closed before everything was set up. You find the rest in its settings.", Yes = "Open Glyphs", OnYes = OpenIt, No = "Close", OnNo = Close }); }
        } };
        string[] other = (helper ?? "").Split('|');
        if (helper == null) line.Open(Path.Combine(job.Folder, Job.Exe), "", job.Folder);
        else line.Open(other[0], other.Length > 1 ? other[1] : "", Path.GetDirectoryName(other[0]));
    }
    void Tell(string what) { if (line != null) line.Say(what); }

    void Heard(string[] p)
    {
        Func<int, double> number = delegate(int i) { double v; return p.Length > i && double.TryParse(p[i], NumberStyles.Float, CultureInfo.InvariantCulture, out v) ? v : 0; };
        Func<int, string> word = delegate(int i) { return p.Length > i ? p[i] : ""; };
        if (p[0] == "look")
        {
            if (!inkChosen && word(1).Length == 7) { Colour(word(1)); Mark(); }
            if (!keyChosen && word(2) != "") Put(word(2));
        }
        if (p[0] == "voice")
        {
            voice = word(1); voiceDone = number(2); voiceTotal = number(3); voiceError = word(4);
            if (page.Name == "key") HoldToTalk();
            if (page.Name == "done") Done();
        }
        if (p[0] == "claude")
        {
            string before = claude;
            claude = word(1); claudeDone = number(2); claudeTotal = number(3); plan = word(4); claudeError = word(5);
            // The user was in the browser until now.
            if (before == "signing-in" && claude != before) Raise();
            if (page.Name.StartsWith("claude") && page.Name != "claude-ok") Brain();
            else if (catching && claude != "" && claude != "checking") { catching = false; if (claude == "ready" || claude == "unsupported") Done(); else Brain(); }
        }
    }

    /// <summary>1: the colour.</summary>
    void Tint()
    {
        Mark();
        Show(new Page { Name = "colour", Step = 0, Busy = true, Stage = "Show", Title = "Choose your colour", Words = "For its cursor and its light.", Middle = "Inks", Yes = "Next", OnYes = HoldToTalk });
    }
    bool marking;
    void Mark()
    {
        marking = true;
        foreach (RadioButton r in Find<Panel>("Inks").Children) r.IsChecked = ((SolidColorBrush)r.Background).Color == (Color)ColorConverter.ConvertFromString(ink);
        marking = false;
    }
    void Picked(Color c)
    {
        if (marking) return;
        inkChosen = true;
        Colour("#" + c.R.ToString("x2") + c.G.ToString("x2") + c.B.ToString("x2"));
        Tell("ink " + ink);
        shown = 0.6; // and it goes and presses something
    }

    /// <summary>2: the key that is held to talk, and what writes down the words.</summary>
    const string Fitting = "Right Ctrl, F1 to F24, Insert, Pause and Scroll Lock can be used.";
    static string Named(string code) { return code == "ControlRight" ? "Right Ctrl" : code == "ScrollLock" ? "Scroll Lock" : code; }
    static string Mb(double bytes) { return Math.Round(bytes / 1e6).ToString(CultureInfo.InvariantCulture); }
    void HoldToTalk()
    {
        if (voice == "unsupported") { Brain(); return; }
        Put(key);
        bool here = voice == "ready", coming = voice == "downloading";
        Show(new Page { Name = "key", Step = 1, OnBack = Tint, Stage = "Cap", Title = "Hold a key to talk", Words = "Press the one you want. You hold it down in any app while you speak.", Middle = "Keys", Yes = "Next", OnYes = delegate
        {
            Tell("key " + key);
            wantsVoice = true;
            if (voice != "ready" && voice != "downloading") Tell("voice");
            Brain();
        }, No = here || coming ? null : "Without voice", OnNo = delegate { wantsVoice = false; Brain(); },
            Foot = here || coming ? null : "Next also downloads the voice" + (voiceTotal > 0 ? ", " + Mb(voiceTotal) + " MB" : "") + ", to this computer." });
    }
    void Hold(string code)
    {
        if (marking) return;
        keyChosen = true;
        Motion.Move(Find<TranslateTransform>("CapDown"), TranslateTransform.YProperty, 7, 0, 340, Motion.Settle);
        Put(code);
    }
    void Put(string code)
    {
        key = code;
        marking = true;
        foreach (RadioButton r in Find<Panel>("Keys").Children) r.IsChecked = (string)r.Tag == code;
        marking = false;
        Motion.Swap(Text("CapText"), Named(code));
    }

    /// <summary>3: Claude, which does the thinking. The user signs in in the browser, on the page from Anthropic.</summary>
    void Brain()
    {
        Page p = new Page { Name = "claude", Step = 2, OnBack = HoldToTalk };
        switch (claude)
        {
            case "ready":
                p.Name = "claude-ok"; p.Stage = "Seal"; p.OnBack = null; p.Title = "Claude is connected"; p.Words = plan == "" ? "" : "With your " + char.ToUpperInvariant(plan[0]) + plan.Substring(1) + " plan.";
                Show(p);
                if (!Motion.Still) After(1900, delegate { if (page == p) Done(); });
                return;
            case "unsupported": Done(); return;
            case "installing":
                bool all = claudeDone >= claudeTotal;
                p.Name = "claude-get"; p.OnBack = null; p.Busy = true; p.Title = "Getting Claude"; p.Words = all ? "Unpacking it." : "Straight from Anthropic, and only once."; p.Middle = "Load"; p.No = "Cancel"; p.OnNo = delegate { Tell("cancel"); };
                if (page.Name != p.Name) bar = 0;
                wanted = claudeTotal > 0 ? claudeDone / claudeTotal : 0;
                break;
            case "signing-in":
                p.Name = "claude-sign"; p.OnBack = null; p.Busy = true; p.Title = "Sign in with your browser"; p.Words = "Finish on the page from Anthropic that just opened. It goes on here by itself."; p.No = "Cancel"; p.OnNo = delegate { Tell("cancel"); };
                break;
            case "": case "checking":
                p.Name = "claude-wait"; p.Busy = true; p.Title = "One moment"; p.Words = "Looking whether Claude is here already.";
                break;
            default:
                p.Title = claudeError == "" ? "Connect Claude" : "That did not work";
                p.Words = claudeError != "" ? claudeError : "It does the thinking, with your own Claude plan. What you ask, files you give it and pictures of your screen during a task go to Anthropic.";
                p.Yes = claudeError != "" ? "Try again" : claude == "absent" ? "Connect" : "Sign in"; p.OnYes = delegate { claudeError = ""; Tell("connect"); };
                p.No = "Later"; p.OnNo = Done;
                p.Foot = claude == "absent" ? "Downloads Claude Code once, " + Mb(claudeTotal) + " MB." : null;
                break;
        }
        Show(p);
    }

    void Done()
    {
        bool thinks = claude == "ready" || line == null, coming = wantsVoice && voice != "ready" && voiceError == "", failed = wantsVoice && voice != "ready" && voiceError != "";
        if (coming) { if (page.Name != "done") bar = 0; wanted = voiceTotal > 0 ? voiceDone / voiceTotal : 0; }
        Text("LoadWords").Text = "Voice is on its way, ";
        string type = (Job.Setting("shortcut") ?? "CommandOrControl+Shift+Space").Replace("CommandOrControl", "Ctrl").Replace("Control", "Ctrl"), talk = voice == "ready" || coming ? "Hold " + Named(key) + " and talk, or press\n" + type + " to type." : "Press " + type + " whenever you need it.";
        Page p = new Page { Name = "done", Title = !thinks ? "Glyphs is ready" : known || present != null ? "Glyphs is up to date" : line == null ? "Glyphs is ready" : "Everything is set up",
            Words = thinks ? talk + "\nIt waits beside the clock." : "Connect Claude in its settings, and it can do things for you. It waits beside the clock.",
            Middle = coming ? "Load" : null, Yes = "Open Glyphs", OnYes = OpenIt, No = "Close", OnNo = Close, Foot = coming ? "It goes on when you close this." : null };
        if (repaired)
        {
            p.Title = job.Broken == 0 ? "Nothing is broken" : "Glyphs is repaired";
            p.Words = (job.Broken == 0 ? "Every file is as it should be, and the shortcuts are new." : job.Broken == 1 ? "One file was broken. It is whole again." : job.Broken > 1 ? job.Broken + " files were broken. They are whole again." : "Every file is new.") + " Your settings stayed as they are.";
        }
        if (failed) { p.Foot = voiceError; p.No = "Try again"; p.OnNo = delegate { voiceError = ""; Tell("voice"); Done(); }; }
        else if (known && line != null) { p.No = "Change setup"; p.OnNo = delegate { repaired = false; Tint(); }; }
        bool first = page.Name != "done";
        Show(p);
        if (first) Pop();
    }

    [DllImport("user32.dll")] static extern bool AllowSetForegroundWindow(int process);
    void OpenIt()
    {
        AllowSetForegroundWindow(-1);
        if (line == null) job.Open(); else { Tell("open"); }
        End();
    }

    // ---- How it moves ------------------------------------------------------------------------

    /// <summary>The logo is glad.</summary>
    void Pop()
    {
        foreach (DependencyProperty p in new[] { ScaleTransform.ScaleXProperty, ScaleTransform.ScaleYProperty }) Motion.Move(Find<ScaleTransform>("LogoZoom"), p, 0.8, 1, 620, Motion.Settle);
    }

    readonly Stopwatch clock = Stopwatch.StartNew();
    double sway, before, counted, shown;
    void Frame(object o, EventArgs e)
    {
        double t = clock.Elapsed.TotalSeconds, passed = Math.Min(0.05, t - before);
        before = t;
        if (lit && !Motion.Still) turn.Angle = t / 3.8 * 360 % 360;
        // Like a cursor on its way: it rises and falls a little while there is work to do.
        sway += ((lit ? 1 : 0) - sway) * 0.05;
        if (!Motion.Still && stage == "Logo") { Find<TranslateTransform>("LogoMove").Y = Math.Sin(t * 2.4) * 5 * sway; Find<RotateTransform>("LogoTurn").Angle = Math.Sin(t * 1.7) * 4 * sway; }
        if (stage == "Show") { shown = (shown + passed) % 3.6; Demo(shown); }
        if (glide != null)
        {
            ScrollViewer s = Find<ScrollViewer>("ReadAll");
            double at = s.VerticalOffset + (glide.Value - s.VerticalOffset) * (1 - Math.Pow(0.82, passed * 60));
            if (Math.Abs(glide.Value - at) < 0.5) { at = glide.Value; glide = null; }
            s.ScrollToVerticalOffset(at);
        }
        if (page.Middle != "Load") return;
        bar += (wanted - bar) * (1 - Math.Pow(0.86, passed * 60));
        if (Math.Abs(wanted - bar) < 0.004) bar = wanted;
        Find<Border>("Bar").Width = Find<Grid>("Track").Width * Math.Max(0, Math.Min(1, bar));
        if (page.Name == "work" && !turning) Motion.Swap(Text("SayWords"), page.Words = doing);
        // Digits that are still rolling are let finish.
        if (t - counted < 0.13) return;
        counted = t;
        if (page.Name != "done") Text("LoadWords").Text = "";
        count.Set(page.Name == "claude-get" ? Mb(bar * claudeTotal) + " of " + Mb(claudeTotal) + " MB" : Math.Floor(bar * 100 + 0.001) + "%");
    }

    /// <summary>The cursor goes from one button to the other and presses it.</summary>
    void Demo(double t)
    {
        const double ax = 62, ay = 26, bx = 176, by = 68;
        bool there = t < 1.8;
        double u = t % 1.8, p = Motion.Out.Ease(Math.Max(0, Math.Min(1, (u - 0.1) / 0.75))), way = there ? p : 1 - p;
        TranslateTransform tip = Find<TranslateTransform>("Tip");
        tip.X = ax + (bx - ax) * way;
        tip.Y = ay + (by - ay) * way + Math.Sin(way * Math.PI) * (there ? -10 : 10);
        double since = u - 0.8, press = since < 0 || since > 0.3 ? 0 : Math.Sin(since / 0.3 * Math.PI);
        ScaleTransform click = Find<ScaleTransform>("Click"), size = Find<ScaleTransform>("RippleSize");
        click.ScaleX = click.ScaleY = 1 - 0.2 * press;
        double r = Math.Max(0, Math.Min(1, (since - 0.06) / 0.46)), wide = Motion.Out.Ease(r);
        size.ScaleX = size.ScaleY = 0.12 + 0.88 * wide;
        Part("Ripple").Opacity = r <= 0 || r >= 1 ? 0 : 1 - wide;
        double after = since < 0.05 ? 0 : Math.Min(1, (since - 0.05) / 0.12), old = since < 0.05 ? 1 : Math.Max(0, 1 - (since - 0.05) / 0.3);
        Part("PressB").Opacity = 0.85 * (there ? after : old);
        Part("PressA").Opacity = 0.85 * (there ? old : after);
    }

    // ---- The window ----------------------------------------------------------------------------

    [DllImport("gdi32.dll")] static extern int GetDeviceCaps(IntPtr dc, int what);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint flags);

    public void Run(string pictures, string theme, string seconds, string at)
    {
        new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        if (pictures != null) { Pictures(pictures, theme); return; }
        // As in the app: things move unless the user has said there that they should not.
        string motion = Job.Setting("motion");
        Motion.Still = motion == "off" || (motion == "system" && !SystemParameters.ClientAreaAnimation);
        IntPtr dc = GetDC(IntPtr.Zero);
        k = GetDeviceCaps(dc, 88) / 96.0;
        ReleaseDC(IntPtr.Zero, dc);
        int w = (int)Math.Round(Width * k), h = (int)Math.Round(Height * k), edge = (int)Math.Round(Margin * k);
        System.Drawing.Rectangle area = Forms.Screen.FromPoint(Forms.Cursor.Position).WorkingArea;
        quietly = seconds != null;
        pane = new Pane { Text = removing ? "Remove Glyphs" : "Glyphs", FormBorderStyle = Forms.FormBorderStyle.None, StartPosition = Forms.FormStartPosition.Manual, AutoScaleMode = Forms.AutoScaleMode.None, Quietly = quietly, Icon = new System.Drawing.Icon(Program.Resource("icon.ico")) };
        pane.Bounds = new System.Drawing.Rectangle(area.X + (area.Width - w) / 2, area.Y + (area.Height - h) / 2, w, h);
        if (at != null) pane.Location = new System.Drawing.Point(int.Parse(at.Split(',')[0]), int.Parse(at.Split(',')[1]));
        glass = Glass.For(pane.Handle);
        Build(Dark(theme), glass != null);
        HwndSource source = new HwndSource(new HwndSourceParameters(pane.Text, w + 2 * edge, h + 2 * edge) { ParentWindow = pane.Handle, WindowStyle = unchecked((int)0x80000000), ExtendedWindowStyle = seconds == null ? 0 : 0x08000000, UsesPerPixelTransparency = true, PositionX = pane.Left - edge, PositionY = pane.Top - edge });
        source.RootVisual = tree;
        pane.Content = source.Handle;
        pane.Edge = edge;
        source.AddHook(delegate(IntPtr hw, int m, IntPtr wp, IntPtr lp, ref bool handled) { if (m == 0x0010 /* Alt+F4 */) { handled = true; Close(); } return IntPtr.Zero; });
        pane.FormClosing += delegate(object o, Forms.FormClosingEventArgs e) { if (!closing) { e.Cancel = true; Close(); } };
        pane.Resize += delegate
        {
            bool now = pane.WindowState == Forms.FormWindowState.Minimized;
            if (now == small || closing) return;
            small = now;
            // Also when it was the taskbar that made it small.
            if (small) Root.Opacity = 0; else Appear(true, 0.88, null);
        };
        if (removing) Removal(); else Welcome();
        Root.Opacity = 0;
        pane.Reveal();
        if (seconds == null) pane.Activate();
        CompositionTarget.Rendering += Frame;
        Appear(true, 0.94, null);
        if (seconds != null) After((int)(1000 * double.Parse(seconds, CultureInfo.InvariantCulture)), End);
        Dispatcher.Run();
    }

    int comings;
    /// <summary>Glass and content come and go together.</summary>
    void Appear(bool on, double from, Action then)
    {
        ScaleTransform zoom = Find<ScaleTransform>("Zoom");
        Stopwatch since = Stopwatch.StartNew();
        double ms = Motion.Still ? 1 : on ? 420 : 170;
        int mine = ++comings;
        EventHandler step = null;
        step = delegate
        {
            if (mine != comings) { CompositionTarget.Rendering -= step; return; }
            double t = Math.Min(1, since.Elapsed.TotalMilliseconds / ms), e = on ? Motion.Out.Ease(t) : t * t, o = on ? Math.Min(1, e * 1.2) : 1 - e, z = on ? from + (1 - from) * e : 1 - (1 - from) * e;
            Root.Opacity = o;
            zoom.ScaleX = zoom.ScaleY = z;
            if (glass != null)
            {
                glass.Shape(Width / 2 * (1 - z) * k, Height / 2 * (1 - z) * k, Width * z * k, Height * z * k, Radius * z * k);
                glass.Opacity(o);
            }
            if (t < 1) return;
            CompositionTarget.Rendering -= step;
            if (then != null) then();
        };
        CompositionTarget.Rendering += step;
    }

    void Shrink()
    {
        if (closing || small) return;
        Appear(false, 0.88, delegate { small = true; pane.WindowState = Forms.FormWindowState.Minimized; });
    }

    bool quietly;
    /// <summary>Comes back to the front without taking the keyboard from anybody.</summary>
    void Raise()
    {
        if (quietly) return;
        if (small) pane.WindowState = Forms.FormWindowState.Normal;
        const uint flags = 0x0001 | 0x0002 | 0x0010 /* only the order */;
        foreach (int order in new[] { -1, -2 }) SetWindowPos(pane.Handle, (IntPtr)order, 0, 0, 0, 0, flags);
    }

    void Close()
    {
        if (closing) return;
        if (working)
        {
            // Unpacking can be broken off. Afterwards it only takes another second.
            if (!job.Settled) { job.Cancelled = true; doing = "Stopping"; }
            return;
        }
        End();
    }
    void End()
    {
        if (closing) return;
        closing = true;
        Appear(false, 0.97, delegate { if (line != null) line.Close(); pane.Close(); Dispatcher.CurrentDispatcher.BeginInvokeShutdown(DispatcherPriority.Normal); });
    }

    // ---- For looking at it without a window --------------------------------------------------------

    void Pictures(string folder, string theme)
    {
        Directory.CreateDirectory(folder);
        Motion.Still = true;
        Build(Dark(theme), true);
        Colour(Purple);
        double w = Width + 2 * Margin, h = Height + 2 * Margin;
        Grid scene = new Grid { Width = w, Height = h, Background = new LinearGradientBrush(Color.FromRgb(0x7f, 0xa8, 0xd8), Color.FromRgb(0xd9, 0xa7, 0xb0), 60) };
        scene.Children.Add(tree);
        Action<string> take = delegate(string name)
        {
            counted = -1; turn.Angle = 40;
            Frame(null, null);
            scene.Measure(new Size(w, h)); scene.Arrange(new Rect(0, 0, w, h));
            // Long enough for what fades in by itself, such as the ring around a colour.
            DispatcherFrame wait = new DispatcherFrame();
            After(420, delegate { wait.Continue = false; });
            Dispatcher.PushFrame(wait);
            scene.UpdateLayout();
            RenderTargetBitmap b = new RenderTargetBitmap((int)(w * 1.5), (int)(h * 1.5), 144, 144, PixelFormats.Pbgra32);
            b.Render(scene);
            PngBitmapEncoder e = new PngBitmapEncoder();
            e.Frames.Add(BitmapFrame.Create(b));
            using (FileStream f = File.Create(Path.Combine(folder, name + ".png"))) e.Save(f);
        };
        if (removing) { Removal(); take("remove"); return; }
        string was = present;
        foreach (string v in new[] { parcel.Version, "0.1.0", "99.0.0" }) { present = v; Welcome(); take(v == parcel.Version ? "here" : v == "0.1.0" ? "older" : "newer"); }
        Removal(); take("remove");
        repaired = true; job.Broken = 3; Done(); take("repaired"); job.Broken = 0; Done(); take("nothing"); repaired = false;
        present = was;
        Welcome(); take("welcome");
        Options(); Part("StartRow").Visibility = Visibility.Visible; take("options");
        Policy(); take("privacy"); Find<ScrollViewer>("ReadAll").ScrollToVerticalOffset(210); take("privacy-further"); Find<ScrollViewer>("ReadAll").ScrollToEnd(); take("privacy-end");
        doing = "Unpacking"; wanted = bar = 0.62; Show(new Page { Name = "work", Title = "Installing", Words = doing, Middle = "Load", Busy = true }); take("work");
        line = new Line();
        Tint(); shown = 0.95; take("colour");
        voice = "absent"; voiceTotal = 504e6; HoldToTalk(); take("key");
        claude = "absent"; claudeTotal = 168.6e6; Brain(); take("claude");
        claudeError = "The sign-in was not finished. Try again."; Brain(); take("claude-error"); claudeError = "";
        claude = "installing"; claudeDone = 85e6; Brain(); bar = wanted; take("claude-get");
        claude = "signing-in"; Brain(); take("claude-sign");
        claude = "ready"; plan = "pro"; Brain(); take("claude-ok");
        wantsVoice = true; voice = "downloading"; voiceDone = 230e6; Done(); bar = wanted; take("done-voice");
        voice = "ready"; Done(); take("done");
        Show(new Page { Name = "failed", Title = "That did not work", Words = "There is not enough room on C: Glyphs needs 561 MB.", Yes = "Try again", No = "Options" }); take("failed");
    }
}
