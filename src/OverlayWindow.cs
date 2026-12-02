using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using static TabWheel.Native;

namespace TabWheel;

/// <summary>
/// The backdrop on the monitor under the cursor, with the wheel on top. Also runs the show:
/// other monitors get a plain <see cref="BackdropWindow"/>, tabs map to virtual desktops, and so on.
/// Nothing here ever takes focus, so the app you were in stays active until you switch.
/// </summary>
internal sealed class OverlayWindow : BackdropWindow
{
    private const double FlickRadius = 140; // DIPs: cursor is kept inside this circle
    private const double DeadZone = 26;     // DIPs: smaller movements don't change the selection
    private const string PinnedHint = "No pinned apps yet.\nPress P on an app to pin it.";

    private sealed class TabDef
    {
        public string Name = "";
        public Guid? Desktop;   // null = every window
        public bool Pinned;
    }

    private readonly WheelControl _wheel = new();
    private readonly KeyboardHook _hook;
    private readonly Settings _settings;
    private readonly List<BackdropWindow> _others = new(); // backdrops for the other monitors (pooled)
    private int _othersShown;

    private POINT _savedCursor;
    private double _dpi = 1;
    private bool _open;
    private TimeSpan _lastFrame;

    private List<WheelItem> _all = new();
    private List<DesktopInfo> _desktops = new();
    private Guid _currentDesktop;
    private List<TabDef> _tabs = new();
    private int _tab;
    private int _homeTab; // the tab for the desktop you're on

    public OverlayWindow(KeyboardHook hook, Settings settings)
    {
        _hook = hook;
        _settings = settings;
        Title = "TabWheel overlay";

        _wheel.Radius = settings.Radius;
        try { _wheel.SetAccent((Color)ColorConverter.ConvertFromString(settings.Accent)); } catch { }
        _wheel.SelectionChanged += Sounds.Tick;
        Root.Children.Add(_wheel);

        MouseLeftButtonDown += (_, _) => { if (_open) Commit(); };
        MouseRightButtonDown += (_, _) => { if (_open) Cancel(); };
        MouseWheel += (_, e) => { if (_open) _wheel.ChangePage(e.Delta > 0 ? -1 : 1); };

        _hook.Command += cmd => Dispatcher.InvokeAsync(() => Handle(cmd), DispatcherPriority.Send);
    }

    /// <summary>Create every window we'll need up front so the first Alt+Tab is instant.</summary>
    public void PrewarmAll()
    {
        Prewarm();
        int extra = Math.Max(0, Screens.GetAll().Count - 1);
        while (_others.Count < extra) NewOtherBackdrop().Prewarm();
    }

    private BackdropWindow NewOtherBackdrop()
    {
        var w = new BackdropWindow();
        w.MouseLeftButtonDown += (_, _) => { if (_open) Commit(); };
        w.MouseRightButtonDown += (_, _) => { if (_open) Cancel(); };
        _others.Add(w);
        return w;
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

        var screens = Screens.GetAll();
        LoadWindowsAndTabs(screens);

        var home = ItemsFor(_homeTab);
        int sel = home.Count > 1 ? (reverse ? home.Count - 1 : 1) : 0;

        // Quick tap (Alt already released): behave like classic Alt+Tab and jump to the previous window.
        if (!_hook.Active)
        {
            if (sel < home.Count) Equip(home[sel]);
            return;
        }

        RECT wheelScreen = MonitorRectFromCursor(out _savedCursor);

        // Grab every screen before any of our windows appear on top of them.
        var shots = new List<(RECT Bounds, BitmapSource? Shot)>();
        foreach (var s in screens)
            if (!SameRect(s.Bounds, wheelScreen))
                shots.Add((s.Bounds, Capture(s.Bounds)));
        SetScreenshot(Capture(wheelScreen));

        _tab = _homeTab;
        ApplyTab();
        _wheel.ShowScreenBadges = screens.Count > 1;
        _wheel.Reset(home, sel);

        _open = true;
        while (_others.Count < shots.Count) NewOtherBackdrop();
        _othersShown = shots.Count;
        for (int i = 0; i < shots.Count; i++)
        {
            _others[i].SetScreenshot(shots[i].Shot);
            _others[i].ShowOn(shots[i].Bounds);
        }
        ShowOn(wheelScreen); // last, so the wheel is on top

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
        HideAndClear();
        for (int i = 0; i < _othersShown; i++) _others[i].HideAndClear();
        _othersShown = 0;
        SetCursorPos(_savedCursor.X, _savedCursor.Y);
    }

    private void Equip(WheelItem item)
    {
        Sounds.Equip();
        if (item.Hwnd != IntPtr.Zero && IsWindow(item.Hwnd))
        {
            int from = _desktops.FindIndex(d => d.Id == _currentDesktop);
            int to = _desktops.FindIndex(d => d.Id == item.DesktopId);
            if (from >= 0 && to >= 0 && from != to)
            {
                // Slide over to the window's desktop the normal way, then focus it once we've arrived.
                int steps = VirtualDesktops.SwitchTo(from, to);
                var hwnd = item.Hwnd;
                var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(180 + 120 * steps) };
                timer.Tick += (_, _) => { timer.Stop(); ActivateWindow(hwnd); };
                timer.Start();
                return;
            }
            ActivateWindow(item.Hwnd);
        }
        else if (!string.IsNullOrEmpty(item.ExePath))
        {
            try { Process.Start(new ProcessStartInfo(item.ExePath) { UseShellExecute = true }); }
            catch { /* app was uninstalled or moved */ }
        }
    }

    // ---------- windows, desktops & tabs ----------

    private void LoadWindowsAndTabs(List<ScreenInfo> screens)
    {
        _desktops = VirtualDesktops.GetDesktops();
        _currentDesktop = _desktops.Count > 1 ? VirtualDesktops.CurrentDesktopId() : Guid.Empty;
        if (!_desktops.Any(d => d.Id == _currentDesktop))
            _desktops.Clear(); // couldn't work out where we are: fall back to just this desktop

        var others = new HashSet<Guid>(_desktops.Where(d => d.Id != _currentDesktop).Select(d => d.Id));
        _all = WindowList.GetWindows(Hwnd, _currentDesktop, others, screens);

        _tabs = new List<TabDef>();
        if (_desktops.Count > 1)
        {
            foreach (var d in _desktops)
                _tabs.Add(new TabDef { Name = d.Name, Desktop = d.Id });
            _homeTab = _desktops.FindIndex(d => d.Id == _currentDesktop);
        }
        else
        {
            _tabs.Add(new TabDef { Name = "Apps" });
            _homeTab = 0;
        }
        _tabs.Add(new TabDef { Name = "Pinned", Pinned = true });
        _wheel.TabNames = _tabs.Select(t => t.Name).ToList();
    }

    private List<WheelItem> ItemsFor(int tab)
    {
        var t = _tabs[tab];
        if (t.Pinned) return BuildPinned();
        if (t.Desktop is not { } id) return _all;
        return _all.Where(w => w.DesktopId == id).ToList();
    }

    private void ApplyTab()
    {
        var t = _tabs[_tab];
        _wheel.Tab = _tab;
        _wheel.EmptyText = t.Pinned ? PinnedHint : t.Desktop != null ? "No windows on this desktop" : "No open windows";
    }

    private void SwitchTab(int dir)
    {
        if (!_open) return;
        _tab = ((_tab + dir) % _tabs.Count + _tabs.Count) % _tabs.Count;
        var items = ItemsFor(_tab);
        // On your own desktop, start on the previous window (the first one is where you are now).
        int sel = _tab == _homeTab && items.Count > 1 ? 1 : 0;
        ApplyTab();
        _wheel.SetItems(items, sel);
        Sounds.Tick();
    }

    private List<WheelItem> BuildPinned()
    {
        var list = new List<WheelItem>();
        foreach (var p in _settings.Pinned)
        {
            // Prefer a window on the desktop you're on.
            var win = _all
                .Where(w => string.Equals(w.ExePath, p.Path, StringComparison.OrdinalIgnoreCase))
                .OrderBy(w => w.DesktopId == _currentDesktop ? 0 : 1)
                .FirstOrDefault();
            list.Add(new WheelItem
            {
                Hwnd = win?.Hwnd ?? IntPtr.Zero,
                ExePath = p.Path,
                Name = p.Name,
                Subtitle = win?.Subtitle ?? "Not running · release to launch",
                Icon = WindowList.GetIcon(p.Path),
                DesktopId = win?.DesktopId ?? _currentDesktop,
                Screen = win?.Screen ?? 0,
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

        if (_tabs[_tab].Pinned)
            _wheel.SetItems(BuildPinned(), Math.Max(0, _wheel.Selected - 1));
    }

    // ---------- per-frame ----------

    private int CenterX => Bounds.Left + Bounds.Width / 2;
    private int CenterY => Bounds.Top + Bounds.Height / 2;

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
        SetProgress(ease);
        for (int i = 0; i < _othersShown; i++) _others[i].SetProgress(ease);
        _wheel.InvalidateVisual();
    }

    private static bool SameRect(RECT a, RECT b) =>
        a.Left == b.Left && a.Top == b.Top && a.Right == b.Right && a.Bottom == b.Bottom;
}
