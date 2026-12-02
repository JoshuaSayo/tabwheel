using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Windows;
using System.Windows.Threading;
using Microsoft.Win32;
using WinForms = System.Windows.Forms;
using Drawing = System.Drawing;

namespace TabWheel;

internal static class Program
{
    private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string RunValue = "TabWheel";

    private static KeyboardHook? _hook;
    private static WinForms.NotifyIcon? _tray;

    [STAThread]
    private static void Main()
    {
        using var mutex = new Mutex(true, @"Local\TabWheel.SingleInstance", out bool first);
        if (!first) return; // already running

        var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        app.DispatcherUnhandledException += OnUnhandled;

        var settings = Settings.Load();
        Sounds.Enabled = settings.Sounds;
        Sounds.Init();

        _hook = new KeyboardHook();
        var overlay = new OverlayWindow(_hook, settings);
        overlay.PrewarmAll();

        try { _hook.Start(); }
        catch (Exception ex)
        {
            MessageBox.Show(ex.Message, "TabWheel", MessageBoxButton.OK, MessageBoxImage.Error);
            return;
        }

        _tray = CreateTray(app, settings);
        _tray.ShowBalloonTip(2500, "TabWheel is running", "Hold Alt and press Tab to open the wheel.", WinForms.ToolTipIcon.None);

        app.Run();

        _tray.Visible = false;
        _tray.Dispose();
        _hook.Dispose();
    }

    private static WinForms.NotifyIcon CreateTray(Application app, Settings settings)
    {
        var menu = new WinForms.ContextMenuStrip();

        var title = new WinForms.ToolStripMenuItem("TabWheel") { Enabled = false };
        var enabled = new WinForms.ToolStripMenuItem("Replace Alt+Tab") { Checked = true, CheckOnClick = true };
        enabled.CheckedChanged += (_, _) => _hook!.Enabled = enabled.Checked;

        var sounds = new WinForms.ToolStripMenuItem("Click sounds") { Checked = settings.Sounds, CheckOnClick = true };
        sounds.CheckedChanged += (_, _) =>
        {
            settings.Sounds = Sounds.Enabled = sounds.Checked;
            settings.Save();
        };

        var startup = new WinForms.ToolStripMenuItem("Start with Windows") { Checked = IsStartupEnabled(), CheckOnClick = true };
        startup.CheckedChanged += (_, _) => SetStartup(startup.Checked);

        var openSettings = new WinForms.ToolStripMenuItem("Open settings file");
        openSettings.Click += (_, _) =>
        {
            settings.Save(); // make sure it exists
            try { Process.Start(new ProcessStartInfo(Settings.FilePath) { UseShellExecute = true }); } catch { }
        };

        var exit = new WinForms.ToolStripMenuItem("Exit");
        exit.Click += (_, _) => app.Shutdown();

        menu.Items.AddRange(new WinForms.ToolStripItem[]
        {
            title, new WinForms.ToolStripSeparator(), enabled, sounds, startup, openSettings,
            new WinForms.ToolStripSeparator(), exit,
        });

        return new WinForms.NotifyIcon
        {
            Icon = MakeTrayIcon(),
            Text = "TabWheel (Alt+Tab weapon wheel)",
            ContextMenuStrip = menu,
            Visible = true,
        };
    }

    /// <summary>A little wheel drawn in code, so there's no .ico file to ship.</summary>
    private static Drawing.Icon MakeTrayIcon()
    {
        using var bmp = new Drawing.Bitmap(32, 32);
        using (var g = Drawing.Graphics.FromImage(bmp))
        {
            g.SmoothingMode = Drawing.Drawing2D.SmoothingMode.AntiAlias;
            g.Clear(Drawing.Color.Transparent);
            using var disc = new Drawing.SolidBrush(Drawing.Color.FromArgb(255, 30, 32, 38));
            using var accent = new Drawing.SolidBrush(Drawing.Color.FromArgb(255, 0x4F, 0xA3, 0xFF));
            using var rim = new Drawing.Pen(Drawing.Color.FromArgb(200, 255, 255, 255), 1.5f);
            g.FillEllipse(disc, 1, 1, 30, 30);
            g.FillPie(accent, 1, 1, 30, 30, -112.5f, 45f);
            g.FillEllipse(disc, 10, 10, 12, 12);
            g.DrawEllipse(rim, 1, 1, 30, 30);
        }
        return Drawing.Icon.FromHandle(bmp.GetHicon());
    }

    private static bool IsStartupEnabled()
    {
        using var key = Registry.CurrentUser.OpenSubKey(RunKey);
        return key?.GetValue(RunValue) != null;
    }

    private static void SetStartup(bool on)
    {
        using var key = Registry.CurrentUser.CreateSubKey(RunKey);
        if (on) key.SetValue(RunValue, $"\"{Environment.ProcessPath}\"");
        else key.DeleteValue(RunValue, false);
    }

    private static void OnUnhandled(object sender, DispatcherUnhandledExceptionEventArgs e)
    {
        // Log and keep running: losing the app mid-Alt+Tab would be worse than a glitch.
        try
        {
            Directory.CreateDirectory(Settings.Folder);
            File.AppendAllText(Path.Combine(Settings.Folder, "error.log"), $"[{DateTime.Now:u}] {e.Exception}\n\n");
        }
        catch { }
        e.Handled = true;
    }
}
