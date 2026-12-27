<p align="center">
  <a href="https://tabwheel.vercel.app">
    <img src=".github/assets/banner.svg" alt="TabWheel: Alt+Tab, but it's a weapon wheel. Hold Alt, tap Tab, flick, let go." width="100%">
  </a>
</p>

<p align="center">
  <a href="https://github.com/JoshuaSayo/tabwheel/releases/latest/download/TabWheel.exe"><img src=".github/assets/btn-download.svg" alt="Download for Windows" height="48"></a>&nbsp;
  <a href="https://github.com/JoshuaSayo/tabwheel/releases/latest/download/TabWheel-linux-x86_64.tar.gz"><img src=".github/assets/btn-download-linux.svg" alt="Download for Linux" height="48"></a>&nbsp;
  <a href="https://tabwheel.vercel.app/#demo"><img src=".github/assets/btn-demo.svg" alt="Try it in your browser" height="48"></a>&nbsp;
  <a href="https://ko-fi.com/deuswa"><img src=".github/assets/btn-kofi.svg" alt="Support on Ko-fi" height="48"></a>
</p>

<p align="center">
  <a href="https://github.com/JoshuaSayo/tabwheel/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/JoshuaSayo/tabwheel?style=for-the-badge&label=release&color=4FA3FF&labelColor=0B0D12"></a>
  <a href="https://github.com/JoshuaSayo/tabwheel/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/JoshuaSayo/tabwheel/total?style=for-the-badge&color=4FA3FF&labelColor=0B0D12"></a>
  <a href="https://github.com/JoshuaSayo/tabwheel/actions/workflows/build.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/JoshuaSayo/tabwheel/build.yml?branch=main&style=for-the-badge&label=build&labelColor=0B0D12"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/windows-10%20%7C%2011-4FA3FF?style=for-the-badge&labelColor=0B0D12">
  <a href="#linux"><img alt="Linux (X11)" src="https://img.shields.io/badge/linux-X11-4FA3FF?style=for-the-badge&labelColor=0B0D12"></a>
  <img alt="Free" src="https://img.shields.io/badge/price-free-4ADE80?style=for-the-badge&labelColor=0B0D12">
</p>

<h3 align="center">Hold <kbd>Alt</kbd> &nbsp;·&nbsp; tap <kbd>Tab</kbd> &nbsp;·&nbsp; flick &nbsp;·&nbsp; let go</h3>

<p align="center">
  <img src=".github/assets/demo.gif" alt="Screen recording of TabWheel on Windows 11: the screen goes gray and blurs, a radial wheel of open apps appears, the highlight slides from app to app, and letting go switches to the chosen window." width="800">
  <br>
  <sub>Real screen capture on Windows 11. Want to feel it first? <a href="https://tabwheel.vercel.app/#demo">Try the interactive version in your browser.</a></sub>
</p>

<img src=".github/assets/divider.svg" width="100%" alt="">

**TabWheel** is a game-style **weapon wheel for Alt+Tab** on Windows 10 and 11, and on Linux desktops running X11.

Hold **Alt** and press **Tab**: the screen freezes, goes gray and blurs, and a radial wheel of your open apps pops
up. Flick the mouse toward an app (or keep tapping Tab), let go of Alt, and you're switched. Crisp click sounds
included, and the wheel animates at your monitor's refresh rate.

It's **free**, it's **one small `.exe`** (about 1 MB) with nothing to install, it idles at around 16 MB of RAM, and
it's yours to tune: animation, speed, colours, backdrop and more, all with a live preview. It's written in Rust.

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
  <tr>
    <td valign="top"><img src=".github/assets/icons/sound.svg" width="40" align="left" alt="">&nbsp;<b>Make it yours</b><br>&nbsp;Pick the animation, its speed, the colour, size, backdrop, flick sensitivity and volume, and watch a live preview as you go.</td>
    <td valign="top"><img src=".github/assets/icons/tap.svg" width="40" align="left" alt="">&nbsp;<b>Stays up to date</b><br>&nbsp;Checks for a new version once a day and asks before installing it, or installs it for you if you tick the box.</td>
  </tr>
</table>

## Controls (while holding Alt)

| Input | Action |
| --- | --- |
| <kbd>Tab</kbd> / <kbd>Shift</kbd>+<kbd>Tab</kbd> | Next / previous app. Arrow keys also work. |
| Move the mouse | Point at a slice to select it (the cursor is hidden and kept near the centre) |
| Release <kbd>Alt</kbd> | Switch to the selected app ("equip") |
| Left click / <kbd>Enter</kbd> | Switch right away |
| <kbd>Q</kbd> / <kbd>E</kbd> | Switch tabs: one per virtual desktop (or **APPS** if you only use one), plus **PINNED** |
| <kbd>P</kbd> | Pin or unpin the selected app (pinned apps launch if they aren't running) |
| Mouse wheel or <kbd>Page Up</kbd> / <kbd>Page Down</kbd> | Previous / next page when you have more than 10 windows |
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

## Install on Windows

1. **Download** [`TabWheel.exe`](https://github.com/JoshuaSayo/tabwheel/releases/latest/download/TabWheel.exe) from the latest [release](../../releases/latest). It's standalone, so it needs nothing installed.
2. **[Check the download](#check-your-download)** before opening it. TabWheel is unsigned, so Windows SmartScreen
   may show a warning. Review the release and any antivirus alerts. If you're unsure, leave the file unopened.
3. **Set it up.** The first time, a welcome window opens where you choose whether TabWheel starts with Windows, how it
   updates, and how the wheel looks and moves. Then **hold Alt and press Tab**. A wheel icon sits in your system tray;
   click it any time to get back to the settings.

There's no installer, so there's nothing to uninstall: to remove TabWheel, turn off **Run as administrator** (if you
turned it on) and **Start with Windows** in its settings, right-click the tray icon, pick **Exit**, and delete
`TabWheel.exe`. Updates install themselves in place (see below), and your settings stay.

> [!TIP]
> Every release is built by [GitHub Actions](../../actions/workflows/build.yml) straight from this source code. No admin rights needed either.

### Check your download

Compare the **entire SHA-256** with the value for your exact filename and version in the
[release notes](../../releases). If they differ, don't run the file. From the download folder on Windows, run

```powershell
Get-FileHash .\TabWheel.exe -Algorithm SHA256
# Optional, if GitHub CLI is installed and the release includes an attestation
gh attestation verify .\TabWheel.exe --repo JoshuaSayo/tabwheel
```

On Linux, check the archive before extracting it.

```sh
sha256sum TabWheel-linux-x86_64.tar.gz
```

A matching hash confirms that the download matches the published file. It cannot establish that the software is safe.
Review any antivirus warnings and the VirusTotal report when available. You can also [build from source](#build-from-source).

The Windows app uses a keyboard hook for Alt+Tab and captures the screen for the frozen backdrop. The updater
starts the new copy after verifying the download. The optional administrator setting uses Windows Task Scheduler.
These features can trigger security warnings. If you see one, include the alert name, version and SHA-256 when
[reporting it](../../issues).

### What the website counts

The [website](https://tabwheel.vercel.app/) uses a redirect to count download clicks by country and by UTC day.
Vercel estimates the country from the connection's IP address. The counter uses the browser's user agent to filter
bots before redirecting to GitHub. The counter cannot tell whether anyone installed the app.

To skip this counter, use the [direct GitHub links](https://tabwheel.vercel.app/#direct-downloads) or the download
buttons in this README. The desktop updater also goes straight to GitHub.

## Linux

TabWheel runs on Linux desktops that use an **X11 session** (Xorg): GNOME on Xorg, KDE Plasma (X11), Cinnamon, MATE,
Xfce, i3, Openbox and so on. It has the same wheel, frozen gray backdrop, click sounds, desktop tabs, pinning and quick tap.

**Install**

```sh
tar xzf TabWheel-linux-x86_64.tar.gz
cd TabWheel-linux-x86_64
./install.sh
```

That copies `tabwheel` to `~/.local/bin`, adds a **TabWheel** entry to your app menu and starts it. No sudo needed.
`./install.sh --uninstall` removes it again. You can also just run `./tabwheel` from the folder.
The binary is built on Ubuntu 22.04 for x86-64 and only needs glibc and ALSA (`libasound2`), which every desktop has.

**Free up Alt+Tab first.** Your desktop's own switcher owns Alt+Tab, and X11 only lets one app have a shortcut.
If it's taken, TabWheel tells you so in a notification. Turn the desktop's shortcut off, then tick **Replace Alt+Tab**
in TabWheel's tray menu (or start TabWheel again):

| Desktop | How |
| --- | --- |
| GNOME | `gsettings set org.gnome.desktop.wm.keybindings switch-applications "['<Super>Tab']"` and `gsettings set org.gnome.desktop.wm.keybindings switch-applications-backward "['<Shift><Super>Tab']"`. Also check `switch-windows` and `switch-windows-backward` (Settings, Keyboard, View and Customise Shortcuts, Navigation). |
| Cinnamon | Settings, Keyboard, Shortcuts, Windows: clear **Switch between windows** and **Switch between windows backwards**. |
| KDE Plasma | System Settings, Shortcuts, KWin: clear **Walk Through Windows** and **Walk Through Windows (Reverse)**. |
| Xfce | Settings, Window Manager, Keyboard: clear **Cycle windows** and **Cycle windows (Reverse)**. |
| MATE | Keyboard Shortcuts, Window Management: disable **Move between windows**. |

**Why not Wayland?** Wayland deliberately stops apps from grabbing global shortcuts like Alt+Tab, capturing the screen
on their own, listing other apps' windows and raising them. Those are exactly the four things TabWheel needs, so on
Wayland it shows a message and exits. Pick the **Xorg / X11** session on your login screen (for example
"GNOME on Xorg" or "Plasma (X11)").

**Good to know**

* The tray icon uses StatusNotifierItem. KDE, Cinnamon, Xfce and most panels show it; stock GNOME needs the
  [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/). Without a tray, stop it
  with `tabwheel --quit`.
* The first run opens the same welcome window as on Windows. **Start at login** adds
  `~/.config/autostart/tabwheel.desktop`.
* Updates replace the `tabwheel` binary where it is (normally `~/.local/bin`). The update prompt comes as a desktop
  notification with an **Update now** button when your desktop supports that, and in the settings window otherwise.
  TabWheel downloads the archive over HTTPS using the system trust store and reads the executable in memory.
* Settings live in `~/.config/tabwheel/settings.json` (same format as on Windows, below).
* Desktop tabs follow your workspaces (`_NET_WM_DESKTOP`), so they work with any EWMH window manager.

## Settings

Click the tray icon (or start TabWheel again) to open the settings. Changes apply right away and show in the preview.

Use **Tab** and **Shift+Tab** to move between controls. **Space** or **Enter** activates a button or switch.
Use **Left** and **Right** to change colours, options and sliders. **Esc** closes settings and keeps your changes.

| Section | Settings |
| --- | --- |
| General | Start with Windows (Start at login on Linux), Replace Alt+Tab, Run as administrator\*, Show over fullscreen games\* |
| Sound | Click sounds, Volume |
| Look | Highlight colour, Wheel size, Backdrop: gray blur, colour blur, dim, or none |
| Motion | Animation: pop, fade, zoom, spin, or none; Animation speed; Highlight: slide or snap |
| Controls | Flick sensitivity |
| Updates | Check for updates, Install updates automatically, Check now |

\* Windows only; see [Games and admin apps](#games-and-admin-apps).

Right-click the tray icon for quick switches: **Settings**, **Replace Alt+Tab**, **Click sounds**, **Start with Windows**,
**Update to …** (when there's one), and **Exit**.

### Updates

With **Check for updates** on (the default), TabWheel asks GitHub for the latest release shortly after it starts and
then once a day. When there's a new version it shows a notification; click it to see what's new and choose **Update now**
or **Skip this version**. Tick **Install updates automatically** to skip the question. The download comes only from
this repository's releases, and it's checked against the size and SHA-256 checksum GitHub publishes before anything is
replaced. TabWheel then swaps the file and restarts itself. Turn **Check for updates** off to stop automatic checks.
The check sends nothing about you or your computer, just a plain request for the latest release.
**Check now** still contacts GitHub when you choose it. Disabling automatic checks or automatic installation before
an automatic download finishes prevents it from installing.

### Games and admin apps

**Fullscreen games.** A game in *exclusive* fullscreen owns the screen, and no other app can draw over it. With
**Show over fullscreen games** on (the default), TabWheel minimizes such a game first, the same way Windows' own
Alt+Tab switches away from it, then shows the wheel. Pick another app to switch, or press <kbd>Esc</kbd> (or right-click)
to go straight back into the game. Borderless and windowed games don't need this; the wheel draws right over them.
Turn the switch off if you'd rather TabWheel never minimizes a game.

**Apps running as administrator.** Windows keeps normal apps from seeing keys typed into an app that runs as
administrator (and from switching to it), so over those you'd get the regular Alt+Tab. Turn on **Run as administrator**
and Windows asks for permission once. TabWheel then copies itself to `C:\Program Files\TabWheel`, where only
administrators can change it, and adds a scheduled task, *TabWheel as administrator (your name)*, that starts that copy
with administrator rights. Starting TabWheel normally (at sign-in or from the Start menu) now starts the task and steps
aside, so there's no prompt each time. Apps you open from the wheel still start as normal apps. Turning the switch off
removes the task and the Program Files copy and goes back to the normal copy. Your Windows account has to be an
administrator for this.

### The settings file

Settings live in `%AppData%\TabWheel\settings.json` (on Linux, `~/.config/tabwheel/settings.json`). The settings
window covers all of it except pinned apps, which you pin from the wheel with <kbd>P</kbd>:

```json
{
  "Sounds": true,
  "Volume": 100,
  "Accent": "#4FA3FF",
  "Radius": 250,
  "Enabled": true,
  "Background": "Gray",
  "Animation": "Pop",
  "AnimationSpeed": 1.0,
  "Highlight": "Slide",
  "Sensitivity": 1.0,
  "CheckForUpdates": true,
  "InstallUpdatesAutomatically": false,
  "RunAsAdmin": false,
  "FullscreenGames": true,
  "Pinned": [ { "Path": "C:\\Program Files\\Mozilla Firefox\\firefox.exe", "Name": "Firefox" } ]
}
```

`Background` is `Gray`, `Color`, `Dim` or `Clear`; `Animation` is `Pop`, `Fade`, `Zoom`, `Spin` or `None`; `Highlight`
is `Slide` or `Snap`. If you edit the file by hand, restart TabWheel. Errors, if any, are logged to `error.log` in the
same folder.

## Build from source

TabWheel is plain Rust with no runtime to install. Get Rust from [rustup.rs](https://rustup.rs).

**Windows:** install the *Desktop development with C++* workload from the Visual Studio Build Tools (rustup offers to),
then double-click **`run.bat`** (or run `cargo run --release`). A wheel icon appears in the system tray.
Double-click **`publish.bat`** to get a standalone `TabWheel.exe` in `dist\`. No need to run it as administrator.

**Linux:** install the ALSA headers (`sudo apt install libasound2-dev`, `sudo dnf install alsa-lib-devel`, or
`sudo pacman -S alsa-lib`), then run `cargo run --release`. The binary is `target/release/tabwheel`.

`cargo test --locked --release` runs the app tests, including the release-only check that ignores local update
fixtures. Run `node --test tests/site.test.mjs` with Node.js 22.7+ to test the browser wheel and download metadata.
Pushes to main and pull requests build both versions. To check known dependency advisories, run
[`cargo audit`](https://rustsec.org/) and `npm audit --prefix site --package-lock-only --ignore-scripts`.

**Releasing:** bump `version` in `Cargo.toml` and merge to main. The build then creates a release `v<version>` with
`TabWheel.exe` and `TabWheel-linux-x86_64.tar.gz` attached.

**Website:** [tabwheel.vercel.app](https://tabwheel.vercel.app) lives in [`site/`](site/). From the repository root, run
`npm ci --prefix site --ignore-scripts` and `npm run build --prefix site`. Serve `site/dist/` as the web root.
The build copies the static page and bundles the 3D wheel with Three.js and its license. The preview wheel uses
SVG when motion is reduced or WebGL is unavailable. Vercel builds pull request previews and deploys from `main`
with `site` as the project root.

## How it works

The wheel, the frosted backdrop and the text are drawn on the CPU with [tiny-skia](https://github.com/linebender/tiny-skia)
and [ab_glyph](https://github.com/alexheretic/ab-glyph), so both platforms share one renderer and only the plumbing differs.

| Piece | File |
| --- | --- |
| The wheel itself: sliding highlight wedge, hover pop, icons, labels, tabs, pages, toast. | `src/wheel.rs` |
| What's in the wheel: tabs per desktop plus PINNED, pinning, quick tap, flick selection. | `src/session.rs` |
| Frozen backdrop: a tiny grayscale, blurred copy of the screen, cross-faded in and redrawn only where it changed. | `src/gfx.rs` |
| Click/equip/open sounds synthesised in code. No sound files. | `src/sounds.rs` |
| **Windows:** global low-level keyboard hook (`WH_KEYBOARD_LL`) on its own thread. Swallows Tab while Alt is held, so Windows' own switcher never appears. | `src/win/hook.rs` |
| **Windows:** Alt+Tab-eligible windows in most-recently-used order (skips tool windows, cloaked Store apps) with shell icons. | `src/win/winlist.rs` |
| **Windows:** never-focused topmost overlay per monitor, drawn with GDI and paced with `DwmFlush`. | `src/win/overlay.rs` |
| **Windows:** virtual desktops (documented `IVirtualDesktopManager` plus Explorer's registry key for names and order). | `src/win/desktops.rs` |
| **Windows:** tray icon, single instance, start with Windows, `PlaySound` from memory. | `src/win/mod.rs`, `src/win/tray.rs` |
| **Windows:** "Run as administrator": a protected copy in Program Files and a scheduled task that starts it. | `src/win/admin.rs` |
| **Linux:** passive X11 grab of Alt+Tab, then a keyboard and pointer grab while the wheel is open. | `src/linux/mod.rs` |
| **Linux:** window list, icons, workspaces and activation through EWMH; RandR for monitors. | `src/linux/x11.rs` |
| **Linux:** override-redirect overlay per monitor using MIT-SHM. | `src/linux/overlay.rs` |
| **Linux:** StatusNotifierItem tray, ALSA sound, app names and icons from `.desktop` files. | `src/linux/tray.rs`, `src/linux/audio.rs`, `src/linux/apps.rs` |

## Known limits

* If the window you're in runs **as administrator**, Windows won't send its keystrokes to a normal app,
  so the regular Alt+Tab shows instead. Turn on **Run as administrator** if you want the wheel everywhere.
* Exclusive-fullscreen games can't be drawn over, so TabWheel minimizes them before showing the wheel (see
  [Games and admin apps](#games-and-admin-apps)). Borderless and windowed games are fine as they are.
* Ctrl+Alt+Del, the lock screen and UAC prompts are off limits to every app, so the wheel won't show there.
* Some Store apps show a generic icon.
* **Linux:** X11 sessions only (see [why not Wayland](#linux)). Fullscreen games that bypass the compositor or grab
  the keyboard themselves won't show the wheel. Apps without an icon show a letter tile.

<img src=".github/assets/divider.svg" width="100%" alt="">

<p align="center">
  <b>TabWheel is free, and staying that way.</b><br>
  No ads, no pro version, no nagging. If it's saved you a few thousand Alt+Tabs, you can buy me a coffee.
  <br><br>
  <a href="https://ko-fi.com/deuswa"><img src=".github/assets/btn-kofi.svg" alt="Support on Ko-fi" height="48"></a>
  <br><br>
  <sub>Made by deuswa · <a href="https://tabwheel.vercel.app">tabwheel.vercel.app</a> · Not affiliated with Microsoft</sub>
</p>
