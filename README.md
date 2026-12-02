# TabWheel

A game-style **weapon wheel for Alt+Tab** on Windows 10/11.

Hold **Alt** and press **Tab**: the screen freezes, goes gray and blurs, and a radial wheel of your open
apps pops up. Flick the mouse toward an app (or keep tapping Tab), let go of Alt, and you're switched.
Crisp click sounds included, and the wheel animates at your monitor's refresh rate.

## Controls (while holding Alt)

| Input | Action |
| --- | --- |
| `Tab` / `Shift+Tab` | Next / previous app |
| Move the mouse | Point at a slice to select it (the cursor is hidden and kept near the centre) |
| Release `Alt` | Switch to the selected app ("equip") |
| Left click / `Enter` | Switch right away |
| `Q` / `E` | Switch tabs: one per virtual desktop (or **APPS** if you only use one), plus **PINNED** |
| `P` | Pin or unpin the selected app (pinned apps launch if they aren't running) |
| Mouse wheel | Next page, when you have more than 10 windows |
| `Esc` / right click | Close without switching |

A quick Alt+Tab tap (release before the wheel appears) jumps straight to your previous window, like normal.

### Multiple monitors

Every screen freezes and blurs, and the wheel opens on the screen your mouse is on. With more than one
screen, each icon gets a small badge (1, 2, ...) showing which screen that window is on, numbered left to right.

### Virtual desktops

If you use virtual desktops (Win+Tab, Ctrl+Win+Left/Right), each desktop gets its own tab, named after
the desktop. The wheel opens on the desktop you're on. Press `Q`/`E` to see the apps on another desktop.
Picking one slides you over to that desktop and focuses the app.

## Build and run

**Easiest:** download `TabWheel.exe` from the latest [Release](../../releases/latest). It's standalone,
so it needs nothing installed. (Every push to main also builds one; see the **Actions** tab.)

To publish a new release, bump `<Version>` in `src/TabWheel.csproj` and merge to main. The build
then creates a release `v<Version>` with the exe attached.

**From source:**

1. Install the **.NET 10 SDK** (x64): https://dotnet.microsoft.com/download/dotnet/10.0
2. Double-click **`run.bat`** (or run `dotnet run --project src\TabWheel.csproj -c Release`).
3. A wheel icon appears in the system tray. Hold Alt and press Tab. (No need to run it as administrator.)

To get a standalone `TabWheel.exe` that runs on any PC without .NET installed, double-click
**`publish.bat`**. The exe ends up in `dist\`. Copy it anywhere and use the tray menu's
**Start with Windows** to launch it at login.

## Tray menu

Right-click the tray icon for: **Replace Alt+Tab** (turn the wheel off and get the normal switcher back),
**Click sounds**, **Start with Windows**, **Open settings file**, and **Exit**.

Settings live in `%AppData%\TabWheel\settings.json`:

```json
{
  "Sounds": true,
  "Accent": "#4FA3FF",
  "Radius": 250,
  "Pinned": [ { "Path": "C:\\Program Files\\Mozilla Firefox\\firefox.exe", "Name": "Firefox" } ]
}
```

Change `Accent` for a different highlight colour or `Radius` for a bigger or smaller wheel, then restart
the app. Errors, if any, are logged to `%AppData%\TabWheel\error.log`.

## How it works

| Piece | File |
| --- | --- |
| Global low-level keyboard hook (`WH_KEYBOARD_LL`) on its own thread. Swallows Tab while Alt is held, so Windows' own switcher never appears. | `src/KeyboardHook.cs` |
| Lists Alt+Tab-eligible windows in most-recently-used order (skips tool windows, cloaked/suspended Store apps, etc.) and gets 48px shell icons. | `src/WindowList.cs` |
| Full-screen, never-focused backdrop per monitor: a screenshot that fades to a tiny grayscale copy stretched back up with a GPU blur. | `src/BackdropWindow.cs` |
| The wheel's backdrop. Builds tabs from virtual desktops and drives the per-frame loop from `CompositionTarget.Rendering`. | `src/OverlayWindow.cs` |
| Virtual desktops (documented `IVirtualDesktopManager` + Explorer's registry key for names/order) and monitor numbering. | `src/Desktops.cs` |
| The wheel itself, drawn immediate-mode each frame: sliding highlight wedge, hover pop, labels, tabs. | `src/WheelControl.cs` |
| Click/equip/open sounds synthesised in code and played from memory with `PlaySound`. | `src/Sounds.cs` |
| Tray icon, single instance, start-with-Windows. | `src/Program.cs` |

## Known limits

* If the window you're in runs **as administrator**, Windows won't send its keystrokes to a normal app,
  so the regular Alt+Tab shows instead. Run TabWheel as administrator if you want it everywhere.
* Exclusive-fullscreen games can't be drawn over; borderless/windowed games are fine.
* Ctrl+Alt+Del, the lock screen and UAC prompts are off limits to every app, so the wheel won't show there.
* Some Store apps show a generic icon.
