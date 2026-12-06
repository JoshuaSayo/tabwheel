<p align="center">
  <a href="https://tabwheel.vercel.app">
    <img src=".github/assets/banner.svg" alt="TabWheel: Alt+Tab, but it's a weapon wheel. Hold Alt, tap Tab, flick, let go." width="100%">
  </a>
</p>

<p align="center">
  <a href="https://github.com/JoshuaSayo/tabwheel/releases/latest/download/TabWheel.exe"><img src=".github/assets/btn-download.svg" alt="Download for Windows" height="48"></a>&nbsp;
  <a href="https://tabwheel.vercel.app/#demo"><img src=".github/assets/btn-demo.svg" alt="Try it in your browser" height="48"></a>&nbsp;
  <a href="https://ko-fi.com/deuswa"><img src=".github/assets/btn-kofi.svg" alt="Support on Ko-fi" height="48"></a>
</p>

<p align="center">
  <a href="https://github.com/JoshuaSayo/tabwheel/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/JoshuaSayo/tabwheel?style=for-the-badge&label=release&color=4FA3FF&labelColor=0B0D12"></a>
  <a href="https://github.com/JoshuaSayo/tabwheel/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/JoshuaSayo/tabwheel/total?style=for-the-badge&color=4FA3FF&labelColor=0B0D12"></a>
  <a href="https://github.com/JoshuaSayo/tabwheel/actions/workflows/build.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/JoshuaSayo/tabwheel/build.yml?branch=main&style=for-the-badge&label=build&labelColor=0B0D12"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/windows-10%20%7C%2011-4FA3FF?style=for-the-badge&labelColor=0B0D12">
  <img alt="Free" src="https://img.shields.io/badge/price-free-4ADE80?style=for-the-badge&labelColor=0B0D12">
</p>

<h3 align="center">Hold <kbd>Alt</kbd> &nbsp;·&nbsp; tap <kbd>Tab</kbd> &nbsp;·&nbsp; flick &nbsp;·&nbsp; let go</h3>

<p align="center">
  <img src=".github/assets/demo.gif" alt="Screen recording of TabWheel on Windows 11: the screen goes gray and blurs, a radial wheel of open apps appears, the highlight slides from app to app, and letting go switches to the chosen window." width="800">
  <br>
  <sub>Real screen capture on Windows 11. Want to feel it first? <a href="https://tabwheel.vercel.app/#demo">Try the interactive version in your browser.</a></sub>
</p>

<img src=".github/assets/divider.svg" width="100%" alt="">

**TabWheel** is a game-style **weapon wheel for Alt+Tab** on Windows 10 and 11.

Hold **Alt** and press **Tab**: the screen freezes, goes gray and blurs, and a radial wheel of your open apps pops
up. Flick the mouse toward an app (or keep tapping Tab), let go of Alt, and you're switched. Crisp click sounds
included, and the wheel animates at your monitor's refresh rate.

It's **free**, it's **one `.exe`** with nothing to install, and it **never goes online**.

## Features

<table>
  <tr>
    <td width="50%" valign="top"><img src=".github/assets/icons/flick.svg" width="40" align="left" alt="">&nbsp;<b>Flick to switch</b><br>&nbsp;Point the mouse in a direction and that slice lights up. The cursor stays near the centre, so a small flick is enough.</td>
    <td width="50%" valign="top"><img src=".github/assets/icons/freeze.svg" width="40" align="left" alt="">&nbsp;<b>Freeze-frame backdrop</b><br>&nbsp;Every monitor freezes, fades to gray and blurs, so the wheel is the only thing in focus.</td>
  </tr>
  <tr>
    <td valign="top"><img src=".github/assets/icons/sound.svg" width="40" align="left" alt="">&nbsp;<b>Feels like a game</b><br>&nbsp;Refresh-rate animations and crisp clicks, synthesised in code. No sound files.</td>
    <td valign="top"><img src=".github/assets/icons/desktops.svg" width="40" align="left" alt="">&nbsp;<b>A tab per virtual desktop</b><br>&nbsp;Press <kbd>Q</kbd> / <kbd>E</kbd> to see another desktop's apps, and jump straight there.</td>
  </tr>
  <tr>
    <td valign="top"><img src=".github/assets/icons/monitors.svg" width="40" align="left" alt="">&nbsp;<b>Multi-monitor aware</b><br>&nbsp;Opens on the screen your mouse is on. Badges show which screen each window is on.</td>
    <td valign="top"><img src=".github/assets/icons/pin.svg" width="40" align="left" alt="">&nbsp;<b>Pin favourites</b><br>&nbsp;Press <kbd>P</kbd> to pin an app. Pinned apps launch if they aren't running.</td>
  </tr>
  <tr>
    <td valign="top"><img src=".github/assets/icons/tap.svg" width="40" align="left" alt="">&nbsp;<b>Quick tap still works</b><br>&nbsp;A fast Alt+Tab tap jumps to your previous window, exactly like before.</td>
    <td valign="top"><img src=".github/assets/icons/toggle.svg" width="40" align="left" alt="">&nbsp;<b>Off switch included</b><br>&nbsp;Turn the wheel off from the tray any time to get the classic switcher back.</td>
  </tr>
</table>

## Controls (while holding Alt)

| Input | Action |
| --- | --- |
| <kbd>Tab</kbd> / <kbd>Shift</kbd>+<kbd>Tab</kbd> | Next / previous app |
| Move the mouse | Point at a slice to select it (the cursor is hidden and kept near the centre) |
| Release <kbd>Alt</kbd> | Switch to the selected app ("equip") |
| Left click / <kbd>Enter</kbd> | Switch right away |
| <kbd>Q</kbd> / <kbd>E</kbd> | Switch tabs: one per virtual desktop (or **APPS** if you only use one), plus **PINNED** |
| <kbd>P</kbd> | Pin or unpin the selected app (pinned apps launch if they aren't running) |
| Mouse wheel | Next page, when you have more than 10 windows |
| <kbd>Esc</kbd> / right click | Close without switching |

A quick Alt+Tab tap (release before the wheel appears) jumps straight to your previous window, like normal.

<details>
<summary><b>Multiple monitors and virtual desktops</b></summary>

<br>

**Multiple monitors.** Every screen freezes and blurs, and the wheel opens on the screen your mouse is on. With more
than one screen, each icon gets a small badge (1, 2, ...) showing which screen that window is on, numbered left to right.

**Virtual desktops.** If you use virtual desktops (Win+Tab, Ctrl+Win+Left/Right), each desktop gets its own tab, named
after the desktop. The wheel opens on the desktop you're on. Press <kbd>Q</kbd>/<kbd>E</kbd> to see the apps on another
desktop. Picking one slides you over to that desktop and focuses the app.

</details>

## Install

1. **Download** [`TabWheel.exe`](https://github.com/JoshuaSayo/tabwheel/releases/latest/download/TabWheel.exe) from the latest [release](../../releases/latest). It's standalone, so it needs nothing installed.
2. **Run it.** Windows SmartScreen may show a blue *"Windows protected your PC"* box because the app isn't code-signed yet. Click **More info**, then **Run anyway**.
3. **Hold Alt and press Tab.** A wheel icon sits in your system tray. Right-click it and pick **Start with Windows** to launch it at login.

> [!TIP]
> Every release is built by [GitHub Actions](../../actions/workflows/build.yml) straight from this source code, and the app contains no networking code. No admin rights needed either.

## Tray menu and settings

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

## Build from source

1. Install the **.NET 10 SDK** (x64): https://dotnet.microsoft.com/download/dotnet/10.0
2. Double-click **`run.bat`** (or run `dotnet run --project src\TabWheel.csproj -c Release`).
3. A wheel icon appears in the system tray. Hold Alt and press Tab. (No need to run it as administrator.)

To get a standalone `TabWheel.exe` that runs on any PC without .NET installed, double-click
**`publish.bat`**. The exe ends up in `dist\`. (Every push to main also builds one; see the **Actions** tab.)

**Releasing:** bump `<Version>` in `src/TabWheel.csproj` and merge to main. The build then creates a
release `v<Version>` with the exe attached.

**Website:** the landing page at [tabwheel.vercel.app](https://tabwheel.vercel.app) lives in [`site/`](site/). It's plain
HTML, CSS and JavaScript with no build step. The Website workflow uploads it to Vercel with the Vercel CLI
(production from `main`, previews from other branches), because Vercel's Git integration can't clone a
SHA-256 repository. It needs a `VERCEL_TOKEN` repository secret.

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

<img src=".github/assets/divider.svg" width="100%" alt="">

<p align="center">
  <b>TabWheel is free, and staying that way.</b><br>
  No ads, no pro version, no nagging. If it's saved you a few thousand Alt+Tabs, you can buy me a coffee.
  <br><br>
  <a href="https://ko-fi.com/deuswa"><img src=".github/assets/btn-kofi.svg" alt="Support on Ko-fi" height="48"></a>
  <br><br>
  <sub>Made by deuswa · <a href="https://tabwheel.vercel.app">tabwheel.vercel.app</a> · Not affiliated with Microsoft</sub>
</p>
