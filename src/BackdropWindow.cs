using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using static TabWheel.Native;

namespace TabWheel;

/// <summary>
/// A full-screen, never-focused, topmost window covering one monitor with a frozen copy of that monitor
/// that fades to blurred grayscale. The wheel's own window is one of these; every other monitor gets a plain one.
/// </summary>
internal class BackdropWindow : Window
{
    private readonly Image _sharp = new() { Stretch = Stretch.Fill };
    private readonly Image _blur = new() { Stretch = Stretch.Fill };
    private readonly Rectangle _dim = new() { Fill = new SolidColorBrush(Color.FromArgb(0x78, 0x05, 0x06, 0x08)) };

    protected readonly Grid Root = new();
    protected IntPtr Hwnd { get; private set; }
    public RECT Bounds { get; private set; }

    public BackdropWindow()
    {
        Title = "TabWheel backdrop";
        WindowStyle = WindowStyle.None;
        ResizeMode = ResizeMode.NoResize;
        ShowInTaskbar = false;
        ShowActivated = false;
        Topmost = true;
        AllowsTransparency = false; // opaque: we paint our own screenshot, which is much faster
        Background = Brushes.Black;
        Cursor = Cursors.None;
        WindowStartupLocation = WindowStartupLocation.Manual;

        _blur.Effect = new BlurEffect { Radius = 22, KernelType = KernelType.Gaussian, RenderingBias = RenderingBias.Performance };
        RenderOptions.SetBitmapScalingMode(_blur, BitmapScalingMode.Linear);
        RenderOptions.SetBitmapScalingMode(_sharp, BitmapScalingMode.NearestNeighbor);

        Root.Children.Add(_sharp);
        Root.Children.Add(_blur);
        Root.Children.Add(_dim);
        Content = Root;
    }

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        Hwnd = new WindowInteropHelper(this).Handle;
        long ex = GetWindowLongPtr(Hwnd, GWL_EXSTYLE).ToInt64();
        ex |= WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        SetWindowLongPtr(Hwnd, GWL_EXSTYLE, new IntPtr(ex));
    }

    /// <summary>Create the native window up front so the first Alt+Tab is instant.</summary>
    public void Prewarm()
    {
        Left = -32000; Top = -32000; Width = 1; Height = 1;
        Show();
        Hide();
    }

    public void SetScreenshot(BitmapSource? shot)
    {
        _sharp.Source = shot;
        _blur.Source = shot != null ? Blurred(shot) : null;
        SetProgress(0);
    }

    /// <summary>0 = sharp screenshot, 1 = fully blurred and dimmed.</summary>
    public void SetProgress(double t)
    {
        _blur.Opacity = t;
        _dim.Opacity = t;
    }

    public void ShowOn(RECT bounds)
    {
        Bounds = bounds;
        Place();
        Show();
        Place(); // again, in case moving to a monitor with another DPI made WPF resize us
    }

    public void HideAndClear()
    {
        Hide();
        _sharp.Source = null;
        _blur.Source = null;
    }

    private void Place()
    {
        if (Hwnd == IntPtr.Zero) return;
        SetWindowPos(Hwnd, HWND_TOPMOST, Bounds.Left, Bounds.Top, Bounds.Width, Bounds.Height, SWP_NOACTIVATE);
    }

    // ---------- screen capture ----------

    public static BitmapSource? Capture(RECT r)
    {
        try
        {
            using var bmp = new System.Drawing.Bitmap(r.Width, r.Height, System.Drawing.Imaging.PixelFormat.Format32bppRgb);
            using (var g = System.Drawing.Graphics.FromImage(bmp))
                g.CopyFromScreen(r.Left, r.Top, 0, 0, new System.Drawing.Size(r.Width, r.Height), System.Drawing.CopyPixelOperation.SourceCopy);

            var data = bmp.LockBits(new System.Drawing.Rectangle(0, 0, r.Width, r.Height),
                System.Drawing.Imaging.ImageLockMode.ReadOnly, System.Drawing.Imaging.PixelFormat.Format32bppRgb);
            try
            {
                var src = BitmapSource.Create(r.Width, r.Height, 96, 96, PixelFormats.Bgr32, null,
                    data.Scan0, data.Stride * r.Height, data.Stride);
                src.Freeze();
                return src;
            }
            finally { bmp.UnlockBits(data); }
        }
        catch
        {
            return null; // e.g. secure desktop; we just show a dark background
        }
    }

    /// <summary>A tiny grayscale copy. Stretched back up and blurred on the GPU it looks like frosted glass, almost for free.</summary>
    private static BitmapSource Blurred(BitmapSource src)
    {
        double s = Math.Min(1.0, 360.0 / src.PixelWidth);
        var small = new TransformedBitmap(src, new ScaleTransform(s, s));
        var gray = new FormatConvertedBitmap(small, PixelFormats.Gray8, null, 0);
        var wb = new WriteableBitmap(gray);
        wb.Freeze();
        return wb;
    }
}
