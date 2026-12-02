using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Win32;
using static TabWheel.Native;

namespace TabWheel;

internal sealed class DesktopInfo
{
    public Guid Id;
    public string Name = "";
    public int Index;
}

/// <summary>
/// Windows virtual desktops (Win+Tab / Ctrl+Win+Left/Right).
/// Which desktop a window is on comes from the documented IVirtualDesktopManager;
/// the list of desktops and their names come from Explorer's registry key.
/// </summary>
internal static class VirtualDesktops
{
    private const string Key = @"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

    [ComImport, Guid("a5cd92ff-29be-454c-8d04-d82879fb3f1b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IVirtualDesktopManager
    {
        [PreserveSig] int IsWindowOnCurrentVirtualDesktop(IntPtr topLevelWindow, out int onCurrentDesktop);
        [PreserveSig] int GetWindowDesktopId(IntPtr topLevelWindow, out Guid desktopId);
        [PreserveSig] int MoveWindowToDesktop(IntPtr topLevelWindow, ref Guid desktopId);
    }

    private static readonly Guid ClsidVirtualDesktopManager = new("aa509086-5ca9-4c25-8f95-589d3c07b48a");
    private static IVirtualDesktopManager? _manager;
    private static bool _managerFailed;

    private static IVirtualDesktopManager? Manager
    {
        get
        {
            if (_manager == null && !_managerFailed)
            {
                try
                {
                    var type = Type.GetTypeFromCLSID(ClsidVirtualDesktopManager);
                    _manager = type == null ? null : (IVirtualDesktopManager?)Activator.CreateInstance(type);
                }
                catch { }
                _managerFailed = _manager == null;
            }
            return _manager;
        }
    }

    /// <summary>Desktops in the order Task View shows them. Empty if Windows has never had more than one.</summary>
    public static List<DesktopInfo> GetDesktops()
    {
        var list = new List<DesktopInfo>();
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(Key);
            if (key?.GetValue("VirtualDesktopIDs") is not byte[] ids) return list;

            for (int i = 0; i + 16 <= ids.Length; i += 16)
            {
                var id = new Guid(ids.AsSpan(i, 16));
                string? name = null;
                using (var sub = key.OpenSubKey(@"Desktops\" + id.ToString("B")))
                    name = sub?.GetValue("Name") as string;

                list.Add(new DesktopInfo
                {
                    Id = id,
                    Index = list.Count,
                    Name = string.IsNullOrWhiteSpace(name) ? $"Desk {list.Count + 1}" : name.Trim(),
                });
            }
        }
        catch { }
        return list;
    }

    /// <summary>The desktop you're looking at right now.</summary>
    public static Guid CurrentDesktopId()
    {
        try
        {
            // Windows 11 keeps it here...
            using (var key = Registry.CurrentUser.OpenSubKey(Key))
                if (key?.GetValue("CurrentVirtualDesktop") is byte[] b && b.Length == 16)
                    return new Guid(b);

            // ...Windows 10 keeps it per logon session.
            int session = Process.GetCurrentProcess().SessionId;
            using (var key = Registry.CurrentUser.OpenSubKey($@"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\VirtualDesktops"))
                if (key?.GetValue("CurrentVirtualDesktop") is byte[] b && b.Length == 16)
                    return new Guid(b);
        }
        catch { }
        return Guid.Empty;
    }

    public static Guid GetWindowDesktop(IntPtr hwnd)
    {
        try
        {
            var m = Manager;
            if (m != null && m.GetWindowDesktopId(hwnd, out Guid id) == 0) return id;
        }
        catch { }
        return Guid.Empty;
    }

    /// <summary>
    /// Move to another desktop the same way you would by hand (Ctrl+Win+Arrow), so Windows plays its normal
    /// slide animation. Returns how many steps it took.
    /// </summary>
    public static int SwitchTo(int fromIndex, int toIndex)
    {
        int steps = toIndex - fromIndex;
        for (int i = 0; i < Math.Abs(steps); i++)
            TapSwitchDesktop(steps > 0);
        return Math.Abs(steps);
    }
}

internal sealed class ScreenInfo
{
    public IntPtr Handle;
    public RECT Bounds;
    public int Number; // 1-based, numbered left to right
}

internal static class Screens
{
    public static List<ScreenInfo> GetAll()
    {
        var list = new List<ScreenInfo>();
        EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (IntPtr h, IntPtr _, ref RECT r, IntPtr _) =>
        {
            list.Add(new ScreenInfo { Handle = h, Bounds = r });
            return true;
        }, IntPtr.Zero);

        list.Sort((a, b) => a.Bounds.Left != b.Bounds.Left ? a.Bounds.Left.CompareTo(b.Bounds.Left) : a.Bounds.Top.CompareTo(b.Bounds.Top));
        for (int i = 0; i < list.Count; i++) list[i].Number = i + 1;
        return list;
    }

    /// <summary>Which screen (1-based) a window is on, or 0 if unknown.</summary>
    public static int NumberOf(IntPtr hwnd, List<ScreenInfo> screens)
    {
        IntPtr mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        foreach (var s in screens)
            if (s.Handle == mon) return s.Number;
        return 0;
    }
}
