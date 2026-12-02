using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using static TabWheel.Native;

namespace TabWheel;

/// <summary>
/// Full-screen overlay on the monitor under the cursor: a frozen, blurred, grayscale copy of the screen
/// with the wheel on top. It never takes focus, so the app you were in stays active until you switch.
/// </summary>
internal sealed class OverlayWindow : Window
{
    private const double FlickRadius = 140; // DIPs: cursor is kept inside this circle
    private const double DeadZone = 26;     // DIPs: smaller movements don't change the selection

    private readonly Image _sharp = new() { Stretch = Stretch.Fill };
    private readonly Image _blur = new() { Stretch = Stretch.Fill };
    private readonly Rectangle _dim = new() { Fill = new SolidColorBrush(Color.FromArgb(0x78, 0x05, 0x06, 0x08)) };
    private readonly WheelControl _wheel = new();
    private readonly KeyboardHook _hook;
    private readonly Settings _settings;

    private IntPtr _hwnd;
    private RECT _monitor;
    private POINT _savedCursor;
    private double _dpi = 1;
    private bool _open;
    private TimeSpan _lastFrame;
    private int _tab;
    private List<WheelItem> _windows = new();

    public OverlayWindow(KeyboardHook hook, Settings settings)
    {
        _hook = hook;
        _settings = settings;

        Title = "TabWheel overlay";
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

        _wheel.Radius = settings.Radius;
        try { _wheel.SetAccent((Color)ColorConverter.ConvertFromString(settings.Accent)); } catch { }
        _wheel.SelectionChanged += Sounds.Tick;

        var grid = new Grid();
        grid.Children.Add(_sharp);
        grid.Children.Add(_blur);
        grid.Children.Add(_dim);
        grid.Children.Add(_wheel);
        Content = grid;

        MouseLeftButtonDown += (_, _) => { if (_open) Commit(); };
        MouseRightButtonDown += (_, _) => { if (_open) Cancel(); };
        MouseWheel += (_, e) => { if (_open) _wheel.ChangePage(e.Delta > 0 ? -1 : 1); };

        _hook.Command += cmd => Dispatcher.InvokeAsync(() => Handle(cmd), DispatcherPriority.Send);
    }

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        _hwnd = new WindowInteropHelper(this).Handle;
        long ex = GetWindowLongPtr(_hwnd, GWL_EXSTYLE).ToInt64();
        ex |= WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        SetWindowLongPtr(_hwnd, GWL_EXSTYLE, new IntPtr(ex));
    }

    /// <summary>Create the window once up front so the first Alt+Tab is instant.</summary>
    public void Prewarm()
    {
        Left = -32000; Top = -32000; Width = 1; Height = 1;
        Show();
        Hide();
    }

    private void Handle(WheelCommand cmd)
    {
        switch (cmd)
        {
            case WheelCommand.Open: OpenWheel(false); break;
            case WheelCommand.OpenReverse: OpenWheel(true); break;
            case WheelCommand.Next: if (_open) _wheel.Step(+1); break;
            case WheelCommand.Prev: if (_open) _wheel.Step(-1); break;
            case WheelCommand.Commit: Commit(); break;
            case WheelCommand.Cancel: Cancel(); break;
            case WheelCommand.TabPrev: SwitchTab(-1); break;
            case WheelCommand.TabNext: SwitchTab(+1); break;
            case WheelCommand.TogglePin: TogglePin(); break;
        }
    }

    // ---------- open / close ----------

    private void OpenWheel(bool reverse)
    {
        if (_open) return;

        // The foreground app saw Alt go down; give it a harmless key so Alt-up doesn't open its menu bar.
        TapDummyKey();

        _windows = WindowList.GetWindows(_hwnd);
        int sel = _windows.Count > 1 ? (reverse ? _windows.Count - 1 : 1) : 0;

        // Quick tap (Alt already released): behave like classic Alt+Tab and jump to the previous window.
        if (!_hook.Active)
        {
            if (sel < _windows.Count) Equip(_windows[sel]);
            return;
        }

        _monitor = MonitorRectFromCursor(out _savedCursor);
        var shot = Capture(_monitor);
        _sharp.Source = shot;
        _blur.Source = shot != null ? Blurred(shot) : null;
        _blur.Opacity = 0;
        _dim.Opacity = 0;

        _tab = 0;
        _wheel.Tab = 0;
        _wheel.EmptyText = "No open windows";
        _wheel.Reset(_windows, sel);

        _open = true;
        PlaceOnMonitor();
        Show();
        PlaceOnMonitor(); // again, in case the move changed DPI and WPF resized us
        _dpi = VisualTreeHelper.GetDpi(this).DpiScaleX;
        SetCursorPos(CenterX, CenterY);

        _lastFrame = TimeSpan.Zero;
        CompositionTarget.Rendering += OnFrame;
        Sounds.Open();
    }

    private void Commit()
    {
        if (!_open) return;
        var item = _wheel.SelectedItem;
        CloseOverlay();
        if (item != null) Equip(item);
    }

    private void Cancel()
    {
        if (!_open) return;
        CloseOverlay();
    }

    private void CloseOverlay()
    {
        _open = false;
        _hook.Active = false;
        CompositionTarget.Rendering -= OnFrame;
        Hide();
        SetCursorPos(_savedCursor.X, _savedCursor.Y);
        _sharp.Source = null;
        _blur.Source = null;
    }

    private static void Equip(WheelItem item)
    {
        Sounds.Equip();
        if (item.Hwnd != IntPtr.Zero && IsWindow(item.Hwnd))
        {
            ActivateWindow(item.Hwnd);
        }
        else if (!string.IsNullOrEmpty(item.ExePath))
        {
            try { Process.Start(new ProcessStartInfo(item.ExePath) { UseShellExecute = true }); }
            catch { /* app was uninstalled or moved */ }
        }
    }

    // ---------- tabs & pinning ----------

    private void SwitchTab(int dir)
    {
        if (!_open) return;
        _tab = ((_tab + dir) % 2 + 2) % 2;
        _wheel.Tab = _tab;
        if (_tab == 0)
        {
            _wheel.EmptyText = "No open windows";
            _wheel.SetItems(_windows, _windows.Count > 1 ? 1 : 0);
        }
        else
        {
            _wheel.EmptyText = "No pinned apps yet.\nPress P on an app in APPS to pin it.";
            _wheel.SetItems(BuildPinned(), 0);
        }
        Sounds.Tick();
    }

    private List<WheelItem> BuildPinned()
    {
        var list = new List<WheelItem>();
        foreach (var p in _settings.Pinned)
        {
            var win = _windows.FirstOrDefault(w => string.Equals(w.ExePath, p.Path, StringComparison.OrdinalIgnoreCase));
            list.Add(new WheelItem
            {
                Hwnd = win?.Hwnd ?? IntPtr.Zero,
                ExePath = p.Path,
                Name = p.Name,
                Subtitle = win?.Subtitle ?? "Not running · release to launch",
                Icon = WindowList.GetIcon(p.Path),
            });
        }
        return list;
    }

    private void TogglePin()
    {
        if (!_open) return;
        var item = _wheel.SelectedItem;
        if (item?.ExePath == null)
        {
            _wheel.ShowToast("Can't pin this one");
            return;
        }

        var existing = _settings.Pinned.FirstOrDefault(p => string.Equals(p.Path, item.ExePath, StringComparison.OrdinalIgnoreCase));
        if (existing != null)
        {
            _settings.Pinned.Remove(existing);
            _wheel.ShowToast("Unpinned " + item.Name);
        }
        else
        {
            _settings.Pinned.Add(new PinnedApp { Path = item.ExePath, Name = item.Name });
            _wheel.ShowToast("Pinned " + item.Name);
        }
        _settings.Save();
        Sounds.Tick();

        if (_tab == 1)
            _wheel.SetItems(BuildPinned(), Math.Max(0, _wheel.Selected - 1));
    }

    // ---------- per-frame ----------

    private int CenterX => _monitor.Left + _monitor.Width / 2;
    private int CenterY => _monitor.Top + _monitor.Height / 2;

    private void OnFrame(object? sender, EventArgs e)
    {
        if (!_open) return;
        var now = ((RenderingEventArgs)e).RenderingTime;
        if (now == _lastFrame) return; // WPF can raise Rendering more than once per frame
        double dt = _lastFrame == TimeSpan.Zero ? 1 / 120.0 : Math.Clamp((now - _lastFrame).TotalSeconds, 0, 0.05);
        _lastFrame = now;

        GetCursorPos(out POINT p);
        double dx = (p.X - CenterX) / _dpi;
        double dy = (p.Y - CenterY) / _dpi;
        double len = Math.Sqrt(dx * dx + dy * dy);
        if (len > FlickRadius)
        {
            // Keep the (hidden) cursor near the centre so flicks always register, like a game wheel.
            double k = FlickRadius / len;
            dx *= k; dy *= k;
            SetCursorPos(CenterX + (int)Math.Round(dx * _dpi), CenterY + (int)Math.Round(dy * _dpi));
        }

        _wheel.Update(dt, dx, dy, DeadZone);
        double ease = _wheel.OpenEase;
        _blur.Opacity = ease;
        _dim.Opacity = ease;
        _wheel.InvalidateVisual();
    }

    private void PlaceOnMonitor()
    {
        if (_hwnd == IntPtr.Zero) return;
        SetWindowPos(_hwnd, HWND_TOPMOST, _monitor.Left, _monitor.Top, _monitor.Width, _monitor.Height, SWP_NOACTIVATE);
    }

    // ---------- screen capture ----------

    private static BitmapSource? Capture(RECT r)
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
