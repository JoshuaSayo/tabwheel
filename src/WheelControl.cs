using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows;
using System.Windows.Media;

namespace TabWheel;

/// <summary>
/// Draws the radial wheel and owns its animation state.
/// Everything is immediate-mode: the overlay calls <see cref="Update"/> then InvalidateVisual() every frame.
/// </summary>
internal sealed class WheelControl : FrameworkElement
{
    private const int MaxSlots = 16;

    public List<WheelItem> Items { get; private set; } = new();
    public int Selected { get; private set; } = -1;
    public int Tab { get; set; }
    public IReadOnlyList<string> TabNames { get; set; } = new[] { "APPS", "PINNED" };
    /// <summary>Draw a small screen-number badge on each icon (more than one monitor).</summary>
    public bool ShowScreenBadges { get; set; }
    public string EmptyText { get; set; } = "";
    public double Radius { get; set; } = 250;

    /// <summary>Raw open progress, 0..1.</summary>
    public double OpenProgress { get; private set; }
    public double OpenEase => EaseOutCubic(OpenProgress);

    public event Action? SelectionChanged;

    private readonly double[] _hover = new double[MaxSlots];
    private double _hlAngle;
    private bool _hlSnap = true;
    private int _lastMouseSlot = -1;
    private string? _toast;
    private double _toastTime;

    private Color _accent = Color.FromRgb(0x4F, 0xA3, 0xFF);
    private Pen _accentPen = null!;
    private static readonly Typeface Semibold = new(new FontFamily("Segoe UI Variable Display, Segoe UI"), FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal);
    private static readonly Typeface Regular = new(new FontFamily("Segoe UI Variable Text, Segoe UI"), FontStyles.Normal, FontWeights.Normal, FontStretches.Normal);
    private static readonly Typeface Bold = new(new FontFamily("Segoe UI Variable Display, Segoe UI"), FontStyles.Normal, FontWeights.Bold, FontStretches.Normal);

    private static readonly Brush BaseBrush = Frozen(new SolidColorBrush(Color.FromArgb(0xEC, 0x15, 0x16, 0x1A)));
    private static readonly Brush InnerBrush = Frozen(new SolidColorBrush(Color.FromArgb(0xF4, 0x0E, 0x0F, 0x12)));
    private static readonly Pen RimPen = Frozen(new Pen(new SolidColorBrush(Color.FromArgb(0x38, 0xFF, 0xFF, 0xFF)), 1));
    private static readonly Pen InnerRimPen = Frozen(new Pen(new SolidColorBrush(Color.FromArgb(0x24, 0xFF, 0xFF, 0xFF)), 1));
    private static readonly Pen SepPen = Frozen(new Pen(new SolidColorBrush(Color.FromArgb(0x1E, 0xFF, 0xFF, 0xFF)), 1));
    private static readonly Pen KeyPen = Frozen(new Pen(new SolidColorBrush(Color.FromArgb(0x55, 0xFF, 0xFF, 0xFF)), 1));
    private static readonly Brush White = Brushes.White;
    private static readonly Brush Dim = Frozen(new SolidColorBrush(Color.FromArgb(0xA0, 0xFF, 0xFF, 0xFF)));
    private static readonly Brush Faint = Frozen(new SolidColorBrush(Color.FromArgb(0x70, 0xFF, 0xFF, 0xFF)));
    private static readonly Brush BadgeBrush = Frozen(new SolidColorBrush(Color.FromArgb(0xF0, 0x1C, 0x1E, 0x24)));
    private static readonly Brush Ghost = Frozen(new SolidColorBrush(Color.FromArgb(0x22, 0xFF, 0xFF, 0xFF)));
    private static readonly Brush Shadow = Frozen(new RadialGradientBrush(new GradientStopCollection
    {
        new GradientStop(Color.FromArgb(0x90, 0, 0, 0), 0.0),
        new GradientStop(Color.FromArgb(0x70, 0, 0, 0), 0.80),
        new GradientStop(Color.FromArgb(0x00, 0, 0, 0), 1.0),
    }));

    public WheelControl()
    {
        SetAccent(_accent);
        IsHitTestVisible = false;
    }

    public void SetAccent(Color c)
    {
        _accent = c;
        _accentPen = Frozen(new Pen(new SolidColorBrush(c), 3) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round });
    }

    // ---------- layout of items onto pages ----------

    public int PageSize => Items.Count <= 10 ? Math.Max(Items.Count, 1) : 8;
    public int Slots => Items.Count <= 10 ? Math.Max(Items.Count, 4) : 8;
    public int Page => Selected < 0 ? 0 : Selected / PageSize;
    public int PageCount => Math.Max(1, (Items.Count + PageSize - 1) / PageSize);
    public WheelItem? SelectedItem => Selected >= 0 && Selected < Items.Count ? Items[Selected] : null;

    /// <summary>Start a fresh open animation with these items.</summary>
    public void Reset(List<WheelItem> items, int selected)
    {
        OpenProgress = 0;
        _toast = null;
        SetItems(items, selected);
    }

    /// <summary>Swap the item list (e.g. switching tabs) without replaying the open animation.</summary>
    public void SetItems(List<WheelItem> items, int selected)
    {
        Items = items;
        Selected = items.Count == 0 ? -1 : Math.Clamp(selected, 0, items.Count - 1);
        Array.Clear(_hover);
        _hlSnap = true;
        _lastMouseSlot = -1;
    }

    public void Step(int dir)
    {
        if (Items.Count == 0) return;
        int oldPage = Page;
        Selected = ((Selected + dir) % Items.Count + Items.Count) % Items.Count;
        if (Page != oldPage) { _hlSnap = true; Array.Clear(_hover); }
        SelectionChanged?.Invoke();
    }

    public void ChangePage(int dir)
    {
        if (PageCount <= 1) return;
        int p = ((Page + dir) % PageCount + PageCount) % PageCount;
        Selected = Math.Min(p * PageSize, Items.Count - 1);
        _hlSnap = true;
        Array.Clear(_hover);
        SelectionChanged?.Invoke();
    }

    public void ShowToast(string text)
    {
        _toast = text;
        _toastTime = 1.6;
    }

    /// <summary>Advance animations. dx/dy is the cursor offset from the wheel centre, in DIPs.</summary>
    public void Update(double dt, double dx, double dy, double deadzone)
    {
        OpenProgress = Math.Min(1, OpenProgress + dt / 0.16);
        int n = Slots;
        double span = 360.0 / n;

        // Mouse "flick": the direction of the cursor from the centre picks the slice.
        if (Items.Count > 0 && dx * dx + dy * dy > deadzone * deadzone)
        {
            double a = Math.Atan2(dx, -dy) * 180 / Math.PI;
            if (a < 0) a += 360;
            int slot = (int)(((a + span / 2) % 360) / span);
            if (slot != _lastMouseSlot)
            {
                _lastMouseSlot = slot;
                int idx = Page * PageSize + slot;
                if (slot < PageSize && idx < Items.Count && idx != Selected)
                {
                    Selected = idx;
                    SelectionChanged?.Invoke();
                }
            }
        }

        int sel = Selected < 0 ? -1 : Selected - Page * PageSize;
        double k = 1 - Math.Exp(-dt * 22);
        for (int i = 0; i < n && i < MaxSlots; i++)
            _hover[i] += ((i == sel ? 1 : 0) - _hover[i]) * k;

        if (sel >= 0)
        {
            double target = sel * span;
            if (_hlSnap) { _hlAngle = target; _hlSnap = false; }
            else
            {
                double d = ((target - _hlAngle + 540) % 360) - 180; // shortest way round
                _hlAngle += d * (1 - Math.Exp(-dt * 30));
                _hlAngle = (_hlAngle % 360 + 360) % 360;
            }
        }

        if (_toast != null && (_toastTime -= dt) <= 0) _toast = null;
    }

    // ---------- drawing ----------

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        if (w <= 0 || h <= 0) return;

        double ppd = VisualTreeHelper.GetDpi(this).PixelsPerDip;
        var c = new Point(Math.Round(w / 2), Math.Round(h / 2));
        double e = OpenEase;
        double scale = 0.86 + 0.14 * EaseOutBack(OpenProgress);
        double R = Radius, r = Radius * 0.42;
        int n = Slots;
        double span = 360.0 / n;
        int page = Page;
        int sel = Selected < 0 ? -1 : Selected - page * PageSize;

        dc.PushTransform(new ScaleTransform(scale, scale, c.X, c.Y));
        dc.PushOpacity(e);

        // Drop shadow and base disc.
        dc.DrawEllipse(Shadow, null, c, R + 70, R + 70);
        dc.DrawEllipse(BaseBrush, RimPen, c, R, R);

        // Highlighted wedge: slides between slices and pops out past the rim.
        if (sel >= 0)
        {
            double pop = 14 * e;
            double R1 = R + pop;
            double a0 = _hlAngle - span / 2 + 0.5, a1 = _hlAngle + span / 2 - 0.5;
            var brush = new RadialGradientBrush(new GradientStopCollection
            {
                new GradientStop(WithAlpha(_accent, 0x10), r / R1),
                new GradientStop(WithAlpha(_accent, 0x50), 0.78),
                new GradientStop(WithAlpha(_accent, 0xC8), 1.0),
            })
            {
                MappingMode = BrushMappingMode.Absolute,
                Center = c,
                GradientOrigin = c,
                RadiusX = R1,
                RadiusY = R1,
            };
            dc.DrawGeometry(brush, null, Wedge(c, r + 2, R1, a0, a1));
            dc.DrawGeometry(null, _accentPen, Arc(c, R1, a0 + 1, a1 - 1));
        }

        // Slice separators.
        for (int i = 0; i < n; i++)
        {
            double a = i * span - span / 2;
            dc.DrawLine(SepPen, Polar(c, r, a), Polar(c, R, a));
        }

        dc.DrawEllipse(InnerBrush, InnerRimPen, c, r, r);

        // Icons + "n/total" labels.
        for (int i = 0; i < n; i++)
        {
            int idx = page * PageSize + i;
            double a = i * span;
            if (i >= PageSize || idx >= Items.Count)
            {
                dc.DrawEllipse(Ghost, null, Polar(c, (r + R) / 2, a), 2.5, 2.5);
                continue;
            }

            var item = Items[idx];
            double hv = i < MaxSlots ? _hover[i] : 0;
            var p = Polar(c, (r + R) / 2 + hv * 8, a);
            double size = 38 + hv * 12;

            dc.PushOpacity(0.6 + 0.4 * hv);
            var iconRect = new Rect(p.X - size / 2, p.Y - size / 2 - 6, size, size);
            if (item.Icon != null)
            {
                dc.DrawImage(item.Icon, iconRect);
            }
            else
            {
                dc.DrawRoundedRectangle(new SolidColorBrush(WithAlpha(_accent, 0x90)), null, iconRect, size * 0.22, size * 0.22);
                var letter = Text(item.Name.Length > 0 ? item.Name[..1].ToUpperInvariant() : "?", Bold, size * 0.5, White, ppd);
                dc.DrawText(letter, new Point(p.X - letter.Width / 2, iconRect.Top + (size - letter.Height) / 2));
            }

            if (ShowScreenBadges && item.Screen > 0)
                DrawScreenBadge(dc, iconRect, item.Screen, ppd);

            var label = Text($"{idx + 1}/{Items.Count}", Regular, 9.5, hv > 0.5 ? White : Faint, ppd);
            dc.DrawText(label, new Point(p.X - label.Width / 2, iconRect.Bottom + 3));
            dc.Pop();
        }

        // Centre: app name, window title, tabs.
        double textW = r * 2 - 44;
        if (SelectedItem is { } s)
        {
            var name = Text(s.Name, Semibold, 19, White, ppd, textW);
            dc.DrawText(name, new Point(c.X - textW / 2, c.Y - 40));
            var sub = Text(s.Subtitle, Regular, 11.5, Dim, ppd, textW);
            dc.DrawText(sub, new Point(c.X - textW / 2, c.Y - 13));
        }
        else
        {
            var empty = Text(EmptyText, Regular, 12, Dim, ppd, textW, 3);
            dc.DrawText(empty, new Point(c.X - textW / 2, c.Y - 36));
        }

        DrawTabs(dc, c, ppd);

        if (PageCount > 1)
        {
            double dotsW = (PageCount - 1) * 10;
            for (int i = 0; i < PageCount; i++)
                dc.DrawEllipse(i == page ? White : Faint, null, new Point(c.X - dotsW / 2 + i * 10, c.Y + 62), 2.2, 2.2);
        }

        if (_toast != null)
        {
            var t = Text(_toast, Semibold, 11, new SolidColorBrush(_accent), ppd, textW);
            dc.PushOpacity(Math.Min(1, _toastTime / 0.3));
            dc.DrawText(t, new Point(c.X - textW / 2, c.Y - 66));
            dc.Pop();
        }

        dc.Pop();
        dc.Pop();
    }

    private void DrawTabs(DrawingContext dc, Point c, double ppd)
    {
        double y = c.Y + 24;
        double r = Radius * 0.42;
        int n = TabNames.Count;
        if (n == 0) return;

        var labels = new FormattedText[n];
        double total = 0, gap = 12;
        for (int i = 0; i < n; i++)
        {
            labels[i] = Text(ShortLabel(TabNames[i]), Bold, 9.5, i == Tab ? White : Faint, ppd);
            total += labels[i].Width;
        }
        total += gap * (n - 1);

        // Room inside the centre disc at this height, minus space for the Q / E key hints.
        double dy = 24 + labels[0].Height;
        double room = 2 * Math.Sqrt(Math.Max(0, r * r - dy * dy)) - 50;
        var accent = new SolidColorBrush(_accent);
        double h = labels[0].Height;

        double left, right;
        if (total <= room)
        {
            // All tabs in a row, active one underlined.
            double x = c.X - total / 2;
            left = x;
            for (int i = 0; i < n; i++)
            {
                dc.DrawText(labels[i], new Point(x, y));
                if (i == Tab)
                    dc.DrawRoundedRectangle(accent, null, new Rect(x, y + h + 3, labels[i].Width, 2), 1, 1);
                x += labels[i].Width + gap;
            }
            right = x - gap;
        }
        else
        {
            // Too many to fit: show the active tab, with a dot per tab underneath.
            var active = labels[Tab];
            left = c.X - active.Width / 2;
            right = c.X + active.Width / 2;
            dc.DrawText(active, new Point(left, y));
            dc.DrawRoundedRectangle(accent, null, new Rect(left, y + h + 3, active.Width, 2), 1, 1);
            double dotsW = (n - 1) * 8;
            for (int i = 0; i < n; i++)
                dc.DrawEllipse(i == Tab ? White : Faint, null, new Point(c.X - dotsW / 2 + i * 8, y + h + 13), 1.8, 1.8);
        }

        DrawKey(dc, "Q", new Point(left - 17, y + h / 2), ppd);
        DrawKey(dc, "E", new Point(right + 17, y + h / 2), ppd);
    }

    private static string ShortLabel(string name)
    {
        name = name.ToUpperInvariant();
        return name.Length <= 12 ? name : name[..11] + "…";
    }

    private void DrawScreenBadge(DrawingContext dc, Rect icon, int screen, double ppd)
    {
        var centre = new Point(icon.Right - 2, icon.Bottom - 2);
        dc.DrawEllipse(BadgeBrush, new Pen(new SolidColorBrush(_accent), 1.2), centre, 7, 7);
        var t = Text(screen.ToString(CultureInfo.InvariantCulture), Bold, 8.5, White, ppd);
        dc.DrawText(t, new Point(centre.X - t.Width / 2, centre.Y - t.Height / 2));
    }

    private static void DrawKey(DrawingContext dc, string key, Point centre, double ppd)
    {
        var rect = new Rect(centre.X - 8, centre.Y - 8, 16, 16);
        dc.DrawRoundedRectangle(null, KeyPen, rect, 3.5, 3.5);
        var t = Text(key, Bold, 9, Faint, ppd);
        dc.DrawText(t, new Point(centre.X - t.Width / 2, centre.Y - t.Height / 2));
    }

    // ---------- helpers ----------

    private static FormattedText Text(string s, Typeface tf, double size, Brush brush, double ppd, double maxWidth = 0, int maxLines = 1)
    {
        var ft = new FormattedText(s ?? "", CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, tf, size, brush, ppd)
        {
            MaxLineCount = maxLines,
            Trimming = TextTrimming.CharacterEllipsis,
        };
        if (maxWidth > 0)
        {
            ft.MaxTextWidth = maxWidth;
            ft.TextAlignment = TextAlignment.Center;
        }
        return ft;
    }

    /// <summary>Point at <paramref name="radius"/> from centre, angle in degrees clockwise from 12 o'clock.</summary>
    private static Point Polar(Point c, double radius, double deg)
    {
        double a = deg * Math.PI / 180;
        return new Point(c.X + Math.Sin(a) * radius, c.Y - Math.Cos(a) * radius);
    }

    private static Geometry Wedge(Point c, double r0, double r1, double a0, double a1)
    {
        bool large = a1 - a0 > 180;
        var g = new StreamGeometry();
        using (var ctx = g.Open())
        {
            ctx.BeginFigure(Polar(c, r0, a0), true, true);
            ctx.LineTo(Polar(c, r1, a0), true, true);
            ctx.ArcTo(Polar(c, r1, a1), new Size(r1, r1), 0, large, SweepDirection.Clockwise, true, true);
            ctx.LineTo(Polar(c, r0, a1), true, true);
            ctx.ArcTo(Polar(c, r0, a0), new Size(r0, r0), 0, large, SweepDirection.Counterclockwise, true, true);
        }
        g.Freeze();
        return g;
    }

    private static Geometry Arc(Point c, double radius, double a0, double a1)
    {
        var g = new StreamGeometry();
        using (var ctx = g.Open())
        {
            ctx.BeginFigure(Polar(c, radius, a0), false, false);
            ctx.ArcTo(Polar(c, radius, a1), new Size(radius, radius), 0, a1 - a0 > 180, SweepDirection.Clockwise, true, true);
        }
        g.Freeze();
        return g;
    }

    private static Color WithAlpha(Color c, byte a) => Color.FromArgb(a, c.R, c.G, c.B);

    private static T Frozen<T>(T f) where T : Freezable { f.Freeze(); return f; }

    private static double EaseOutCubic(double t) => 1 - Math.Pow(1 - t, 3);

    private static double EaseOutBack(double t)
    {
        const double c1 = 1.70158, c3 = c1 + 1;
        return 1 + c3 * Math.Pow(t - 1, 3) + c1 * Math.Pow(t - 1, 2);
    }
}
