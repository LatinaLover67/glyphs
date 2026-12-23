using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

/// <summary>A curve as browsers know it, so that things move here just as they do in the app.</summary>
sealed class Curve : IEasingFunction
{
    readonly double x1, y1, x2, y2;
    public Curve(double x1, double y1, double x2, double y2) { this.x1 = x1; this.y1 = y1; this.x2 = x2; this.y2 = y2; }
    static double At(double a, double b, double t) { return 3 * a * t * (1 - t) * (1 - t) + 3 * b * t * t * (1 - t) + t * t * t; }
    public double Ease(double x)
    {
        double from = 0, to = 1, t = x;
        for (int i = 0; i < 24; i++) { t = (from + to) / 2; if (At(x1, x2, t) < x) from = t; else to = t; }
        return x <= 0 ? 0 : x >= 1 ? 1 : At(y1, y2, t);
    }
}

/// <summary>The app's movements (src/renderer/motion.css): arriving is soft, leaving is about twice as fast.</summary>
static class Motion
{
    public static readonly IEasingFunction Out = new Curve(0.22, 1, 0.36, 1), Away = new Curve(0.5, 0, 0.9, 0.5), Settle = new Curve(0.3, 1.36, 0.5, 1), Line = new Curve(0.3, 0.3, 0.7, 0.7);
    /// <summary>The user wants nothing to move, or a picture is being taken.</summary>
    public static bool Still;

    /// <summary>Holds the first value until its turn has come.</summary>
    public static void Move(DependencyObject o, DependencyProperty p, double from, double to, int ms, IEasingFunction ease, int delay = 0, Action then = null)
    {
        IAnimatable a = (IAnimatable)o;
        if (Still) { a.BeginAnimation(p, null); o.SetValue(p, to); if (then != null) then(); return; }
        DoubleAnimationUsingKeyFrames k = new DoubleAnimationUsingKeyFrames();
        k.KeyFrames.Add(new DiscreteDoubleKeyFrame(from, KeyTime.FromTimeSpan(TimeSpan.Zero)));
        k.KeyFrames.Add(new DiscreteDoubleKeyFrame(from, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(delay))));
        k.KeyFrames.Add(new EasingDoubleKeyFrame(to, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(delay + ms)), ease));
        if (then != null) k.Completed += delegate { then(); };
        a.BeginAnimation(p, k);
    }

    sealed class Place { public TranslateTransform Shift = new TranslateTransform(); public ScaleTransform Size = new ScaleTransform(1, 1); public int Turn; }
    static readonly DependencyProperty PlaceProperty = DependencyProperty.RegisterAttached("Place", typeof(Place), typeof(Motion));
    static Place Of(FrameworkElement e)
    {
        Place p = (Place)e.GetValue(PlaceProperty);
        if (p != null) return p;
        e.SetValue(PlaceProperty, p = new Place());
        TransformGroup g = new TransformGroup();
        g.Children.Add(p.Size); g.Children.Add(p.Shift);
        e.RenderTransformOrigin = new Point(0.5, 0.5);
        e.RenderTransform = g;
        return p;
    }

    static void Go(FrameworkElement e, bool arriving, double y, double scale, double blur, int ms, IEasingFunction ease, int delay, Action then)
    {
        Place p = Of(e);
        int turn = ++p.Turn;
        if (Still) { e.Effect = null; e.BeginAnimation(UIElement.OpacityProperty, null); e.Opacity = arriving ? 1 : 0; p.Shift.X = p.Shift.Y = 0; if (then != null) then(); return; }
        BlurEffect b = new BlurEffect { Radius = arriving ? blur : 0, RenderingBias = RenderingBias.Performance };
        e.Effect = b;
        Move(b, BlurEffect.RadiusProperty, arriving ? blur : 0, arriving ? 0 : blur, ms, ease == Settle ? Out : ease, delay);
        Move(p.Shift, TranslateTransform.YProperty, arriving ? y : 0, arriving ? 0 : y, ms, ease, delay);
        foreach (DependencyProperty s in new[] { ScaleTransform.ScaleXProperty, ScaleTransform.ScaleYProperty }) Move(p.Size, s, arriving ? scale : 1, arriving ? 1 : scale, ms, ease, delay);
        Move(e, UIElement.OpacityProperty, arriving ? 0 : 1, arriving ? 1 : 0, ms, ease == Settle ? Out : ease, delay, delegate
        {
            if (p.Turn != turn) return;
            // Letters are sharper without it.
            if (arriving) e.Effect = null;
            if (then != null) then();
        });
    }

    // CSS counts a blur in half the radius that WPF does.
    public static void BlockIn(FrameworkElement e, int delay) { Go(e, true, 8, 1, 16, 320, Out, delay, null); }
    public static void BlockOut(FrameworkElement e) { Go(e, false, 4, 1, 12, 110, Out, 0, null); }
    public static void IconIn(FrameworkElement e) { Go(e, true, 0, 0.7, 8, 260, Settle, 50, null); }
    public static void IconOut(FrameworkElement e, Action then) { Go(e, false, 0, 0.7, 8, 130, Away, 0, then); }
    public static void SealIn(FrameworkElement e) { Go(e, true, 9, 0.8, 18, 400, Settle, 0, null); }

    /// <summary>Says no: a shake that dies out.</summary>
    public static void Shake(FrameworkElement e)
    {
        if (Still) return;
        DoubleAnimationUsingKeyFrames k = new DoubleAnimationUsingKeyFrames { Duration = TimeSpan.FromMilliseconds(380) };
        foreach (double x in new double[] { 0, -7, 6, -4, 3, -1, 0 }) k.KeyFrames.Add(new EasingDoubleKeyFrame(x, KeyTime.Uniform, new SineEase()));
        Of(e).Shift.BeginAnimation(TranslateTransform.XProperty, k);
    }

    /// <summary>Words settle into focus one after the other.</summary>
    public static void Words(TextBlock t, string text, int apart, int delay)
    {
        t.Text = text;
        t.TextEffects = null;
        Go(t, true, 0, 1, 7, 340, Out, delay, null);
        if (Still) return;
        SolidColorBrush ink = (SolidColorBrush)t.Foreground;
        int n = 0;
        TextEffectCollection all = new TextEffectCollection();
        foreach (Match m in Regex.Matches(text, "\\S+"))
        {
            SolidColorBrush b = new SolidColorBrush(ink.Color);
            TranslateTransform up = new TranslateTransform();
            int wait = delay + Math.Min(40, n++) * apart;
            Move(b, Brush.OpacityProperty, 0, 1, 340, Out, wait);
            Move(up, TranslateTransform.YProperty, 6, 0, 340, Out, wait);
            all.Add(new TextEffect { PositionStart = m.Index, PositionCount = m.Length, Foreground = b, Transform = up });
        }
        t.TextEffects = all;
        DispatcherTimer end = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(delay + Math.Min(40, n) * apart + 400) };
        end.Tick += delegate { end.Stop(); if (t.TextEffects == all) t.TextEffects = null; };
        end.Start();
    }

    /// <summary>Another text in the same place.</summary>
    public static void Swap(TextBlock t, string text)
    {
        if (t.Text == text) return;
        if (Still) { t.Text = text; return; }
        Go(t, false, -4, 1, 10, 120, Away, 0, delegate { t.TextEffects = null; t.Text = text; Go(t, true, 4, 1, 10, 240, Out, 0, null); });
    }
}

/// <summary>Numbers change digit by digit: the old one leaves upwards, the new one comes from below.</summary>
sealed class Digits
{
    readonly Panel row;
    readonly double digit;
    string shown = "";
    public Digits(Panel row, double digit) { this.row = row; this.digit = digit; }

    public void Set(string text)
    {
        if (text == shown) return;
        // Counted from the end, so that 9 becomes 10 without everything moving over.
        bool same = text.Length == shown.Length;
        string before = same ? shown : text.Length > shown.Length ? shown.PadLeft(text.Length, '\0') : shown.Substring(shown.Length - text.Length);
        while (row.Children.Count > text.Length) row.Children.RemoveAt(0);
        while (row.Children.Count < text.Length) row.Children.Insert(0, new Grid());
        for (int i = 0, n = 0; i < text.Length; i++)
        {
            if (text[i] == before[i]) continue;
            Grid cell = (Grid)row.Children[i];
            foreach (TextBlock old in cell.Children.OfType<TextBlock>().ToArray())
            {
                TextBlock gone = old;
                if (Motion.Still || gone.Tag != null) { cell.Children.Remove(gone); continue; }
                gone.Tag = "gone";
                Slide(gone, false, n * 28, delegate { cell.Children.Remove(gone); });
            }
            TextBlock t = new TextBlock { Text = text[i].ToString(), HorizontalAlignment = HorizontalAlignment.Center };
            cell.Width = char.IsDigit(text[i]) ? digit : text[i] == ' ' ? digit * 0.45 : double.NaN;
            cell.Children.Add(t);
            Slide(t, true, n++ * 28, null);
        }
        shown = text;
    }

    static void Slide(TextBlock t, bool arriving, int delay, Action then)
    {
        TranslateTransform m = new TranslateTransform();
        t.RenderTransform = m;
        Motion.Move(m, TranslateTransform.YProperty, arriving ? 12 : 0, arriving ? 0 : -12, arriving ? 240 : 160, arriving ? Motion.Settle : Motion.Away, delay);
        Motion.Move(t, UIElement.OpacityProperty, arriving ? 0 : 1, arriving ? 1 : 0, arriving ? 240 : 160, arriving ? Motion.Out : Motion.Away, delay, then);
    }
}

/// <summary>Light travelling around the edge of the glass, in the colour the user chose.</summary>
static class Light
{
    /// <summary>Changes a colour the way oklch() does in the app's styles: lighter by, stronger by, and further round the colour wheel.</summary>
    static double[] Turned(Color c, double light, double strong, double degrees, double alpha)
    {
        Func<byte, double> lin = delegate(byte v) { double x = v / 255.0; return x <= 0.04045 ? x / 12.92 : Math.Pow((x + 0.055) / 1.055, 2.4); };
        Func<double, double> back = delegate(double x) { x = Math.Max(0, Math.Min(1, x)); return x <= 0.0031308 ? 12.92 * x : 1.055 * Math.Pow(x, 1 / 2.4) - 0.055; };
        double r = lin(c.R), g = lin(c.G), b = lin(c.B), third = 1 / 3.0;
        double l = Math.Pow(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b, third), m = Math.Pow(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b, third), s = Math.Pow(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b, third);
        double L = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s + light, A = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s, B = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
        double C = Math.Sqrt(A * A + B * B) * strong, h = Math.Atan2(B, A) + degrees * Math.PI / 180;
        A = C * Math.Cos(h); B = C * Math.Sin(h);
        l = Math.Pow(L + 0.3963377774 * A + 0.2158037573 * B, 3); m = Math.Pow(L - 0.1055613458 * A - 0.0638541728 * B, 3); s = Math.Pow(L - 0.0894841775 * A - 1.2914855480 * B, 3);
        return new[] { back(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s) * alpha, back(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s) * alpha, back(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s) * alpha, alpha };
    }

    /// <summary>The same turning sheet of colour as in motion.css.</summary>
    public static ImageSource Sheet(Color ink)
    {
        const int n = 256;
        double[] none = { 0, 0, 0, 0 };
        double[] at = { 0, 0.08, 0.20, 0.30, 0.39, 0.52, 0.70, 0.82, 0.94, 1 };
        double[][] colour = { none, none, Turned(ink, 0, 1, -48, 1), Turned(ink, 0, 1, 0, 1), Turned(ink, 0.08, 1, 42, 1), none, none, Turned(ink, 0, 0.7, -80, 0.6), none, none };
        byte[] px = new byte[n * n * 4];
        for (int y = 0; y < n; y++) for (int x = 0; x < n; x++)
        {
            double turn = Math.Atan2(x - n / 2 + 0.5, n / 2 - y - 0.5) / (2 * Math.PI);
            if (turn < 0) turn += 1;
            int i = 1;
            while (at[i] < turn) i++;
            double part = (turn - at[i - 1]) / (at[i] - at[i - 1]);
            for (int c = 0; c < 4; c++) px[(y * n + x) * 4 + (c == 3 ? 3 : 2 - c)] = (byte)(255 * (colour[i - 1][c] + (colour[i][c] - colour[i - 1][c]) * part));
        }
        BitmapSource made = BitmapSource.Create(n, n, 96, 96, PixelFormats.Pbgra32, null, px, n * 4);
        made.Freeze();
        return made;
    }
}
