using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using static TabWheel.Native;

namespace TabWheel;

/// <summary>One slice on the wheel.</summary>
internal sealed class WheelItem
{
    public IntPtr Hwnd;            // window to switch to (zero = not running)
    public string? ExePath;        // used for icons, pinning and launching
    public string Name = "";       // big text in the centre
    public string Subtitle = "";   // window title in the centre
    public ImageSource? Icon;
    public Guid DesktopId;         // virtual desktop the window is on
    public int Screen;             // 1-based monitor number, 0 = unknown
}

internal static class WindowList
{
    private static readonly Dictionary<string, string> NameCache = new(StringComparer.OrdinalIgnoreCase);
    private static readonly Dictionary<string, ImageSource?> IconCache = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>
    /// App windows in Alt+Tab order (most recently used first), from every virtual desktop.
    /// Windows on the current desktop get <paramref name="currentDesktop"/> as their DesktopId.
    /// </summary>
    public static List<WheelItem> GetWindows(IntPtr exclude, Guid currentDesktop, ICollection<Guid> otherDesktops, List<ScreenInfo> screens)
    {
        var result = new List<WheelItem>();
        IntPtr shell = GetShellWindow();
        uint myPid = (uint)Environment.ProcessId;

        EnumWindows((h, _) =>
        {
            if (h == shell || h == exclude || !IsWindowVisible(h)) return true;

            long ex = GetWindowLongPtr(h, GWL_EXSTYLE).ToInt64();
            bool appWindow = (ex & WS_EX_APPWINDOW) != 0;
            if (!appWindow)
            {
                if ((ex & WS_EX_TOOLWINDOW) != 0 || (ex & WS_EX_NOACTIVATE) != 0) return true;
                if (GetWindow(h, GW_OWNER) != IntPtr.Zero) return true;
            }

            // Windows hides ("cloaks") windows on other virtual desktops. Keep those, skip anything else that's cloaked.
            Guid desktop = currentDesktop;
            int cloaked = GetCloaked(h);
            if (cloaked != 0)
            {
                if ((cloaked & DWM_CLOAKED_SHELL) == 0 || otherDesktops.Count == 0) return true;
                desktop = VirtualDesktops.GetWindowDesktop(h);
                if (desktop == currentDesktop || !otherDesktops.Contains(desktop)) return true;
            }

            int len = GetWindowTextLength(h);
            if (len == 0) return true;
            var sb = new StringBuilder(len + 1);
            GetWindowText(h, sb, sb.Capacity);
            string title = sb.ToString();

            GetWindowThreadProcessId(h, out uint pid);
            if (pid == myPid) return true;

            string? exe = GetProcessPath(pid);

            // Store apps live inside ApplicationFrameHost; find the real app process from a child window.
            if (exe != null && Path.GetFileName(exe).Equals("ApplicationFrameHost.exe", StringComparison.OrdinalIgnoreCase))
            {
                uint framePid = pid;
                uint realPid = 0;
                EnumChildWindows(h, (c, _) =>
                {
                    GetWindowThreadProcessId(c, out uint cp);
                    if (cp != framePid) { realPid = cp; return false; }
                    return true;
                }, IntPtr.Zero);
                if (realPid != 0) exe = GetProcessPath(realPid) ?? exe;
            }

            result.Add(new WheelItem
            {
                Hwnd = h,
                ExePath = exe,
                Name = exe != null ? GetAppName(exe, title) : title,
                Subtitle = title,
                Icon = exe != null ? GetIcon(exe) : null,
                DesktopId = desktop,
                Screen = screens.Count > 1 ? Screens.NumberOf(h, screens) : 0,
            });
            return true;
        }, IntPtr.Zero);

        return result;
    }

    public static string GetAppName(string exe, string fallback)
    {
        if (NameCache.TryGetValue(exe, out var cached)) return cached;
        string name;
        try
        {
            var info = FileVersionInfo.GetVersionInfo(exe);
            name = !string.IsNullOrWhiteSpace(info.FileDescription) ? info.FileDescription!.Trim()
                 : !string.IsNullOrWhiteSpace(info.ProductName) ? info.ProductName!.Trim()
                 : Path.GetFileNameWithoutExtension(exe);
        }
        catch
        {
            name = string.IsNullOrEmpty(fallback) ? Path.GetFileNameWithoutExtension(exe) : fallback;
        }
        if (name.Length > 28) name = Path.GetFileNameWithoutExtension(exe);
        NameCache[exe] = name;
        return name;
    }

    public static ImageSource? GetIcon(string exe)
    {
        if (IconCache.TryGetValue(exe, out var cached)) return cached;
        ImageSource? img = null;
        try { img = GetShellIcon(exe); } catch { }
        if (img == null)
        {
            try
            {
                using var ico = System.Drawing.Icon.ExtractAssociatedIcon(exe);
                if (ico != null)
                {
                    img = Imaging.CreateBitmapSourceFromHIcon(ico.Handle, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
                    img.Freeze();
                }
            }
            catch { }
        }
        IconCache[exe] = img;
        return img;
    }

    /// <summary>48x48 icon from the system image list (much crisper than the 32px associated icon).</summary>
    private static ImageSource? GetShellIcon(string path)
    {
        var sfi = new SHFILEINFO();
        if (SHGetFileInfo(path, 0, ref sfi, (uint)Marshal.SizeOf<SHFILEINFO>(), SHGFI_SYSICONINDEX) == IntPtr.Zero)
            return null;

        Guid iid = IID_IImageList;
        if (SHGetImageList(SHIL_EXTRALARGE, ref iid, out IntPtr himl) != 0 || himl == IntPtr.Zero)
            return null;

        IntPtr hIcon = ImageList_GetIcon(himl, sfi.iIcon, ILD_TRANSPARENT);
        if (hIcon == IntPtr.Zero) return null;
        try
        {
            var src = Imaging.CreateBitmapSourceFromHIcon(hIcon, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
            src.Freeze();
            return src;
        }
        finally { DestroyIcon(hIcon); }
    }
}
