<div align="center">

<img src="docs/icon.png" alt="PearUI icon" width="120" height="120">

# PearUI

### A calm, Mac-style desktop for Windows and for Linux.

One slim menu bar, a Dock, instant search, All Apps, Control Center, Stage Manager, Mission Control and widgets, with the keyboard shortcuts and tweakability of Linux. On **Windows** it runs on top of the system you already have; on **Linux** it is the whole desktop. Free, open source, no account and no telemetry.

[![Latest release](https://img.shields.io/github/v/release/guruswarupa/PearUI?style=flat-square&color=4c8a3c)](https://github.com/guruswarupa/PearUI/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/guruswarupa/PearUI/total?style=flat-square&color=4c8a3c)](https://github.com/guruswarupa/PearUI/releases)
[![Stars](https://img.shields.io/github/stars/guruswarupa/PearUI?style=flat-square&color=4c8a3c)](https://github.com/guruswarupa/PearUI/stargazers)
[![License: MIT](https://img.shields.io/badge/license-MIT-4c8a3c?style=flat-square)](LICENSE)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-4c8a3c?style=flat-square)
![Linux: Debian, Fedora, Arch](https://img.shields.io/badge/Linux-Debian%20%7C%20Fedora%20%7C%20Arch-4c8a3c?style=flat-square)

[**⬇ Download for Windows**](https://github.com/guruswarupa/PearUI/releases/latest) &nbsp;·&nbsp; [**Install on Linux**](#install-linux) &nbsp;·&nbsp; [Features](#features) &nbsp;·&nbsp; [FAQ](#faq) &nbsp;·&nbsp; [Contribute](CONTRIBUTING.md)

<a href="https://trendshift.io/repositories/382261?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382261" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382261/daily?language=C%23" alt="guruswarupa%2FPearUI | Trendshift" width="250" height="55"/></a>

<br>

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/desktop-dark.png" alt="PearUI on Windows: menu bar on top and the Dock at the bottom" width="440"><br><sub><b>Windows</b></sub></td>
    <td align="center"><img src="docs/screenshots/linux-desktop.png" alt="PearUI on Linux: menu bar, Dock and desktop widgets" width="440"><br><sub><b>Linux</b></sub></td>
  </tr>
</table>

</div>

---

## Why PearUI?

Desktops can feel cluttered. PearUI gives them a calmer, more focused look: one slim bar on top, a Dock at the bottom, one place to search, and one page for all your apps. It takes the look and feel of a Mac and the keyboard-driven, tweak-everything spirit of Linux, for people who like both worlds.

- **Two editions, one design.** Same menu bar, Dock, search, Finder, Terminal and settings on both. On Windows it sits on top of the system you have; on Linux it is the desktop itself.
- **Windows: nothing is touched.** Your files, apps, drivers and games keep working. Turn any piece off in Settings, or uninstall and everything is put back.
- **Linux: one package.** It installs everything it needs, and updates arrive with your system's updates.
- **Native and light.** Real programs, not a theme or a web page.
- **Free and open source.** MIT licensed. No account, no ads, no telemetry.

> PearUI is an independent project. It is not affiliated with or endorsed by Apple. Mac and macOS are trademarks of Apple Inc.

---

## Two editions

| | **PearUI for Windows** | **PearUI for Linux** |
| --- | --- | --- |
| What it is | An app that gives Windows 10 and 11 a Mac-style desktop | A complete desktop session: its own compositor and shell programs |
| Built with | C# and WPF, plus a small native helper | Rust: a Smithay Wayland compositor and GTK4 layer-shell programs |
| Install | Installer, WinGet or Microsoft Store | `apt`, `dnf` or `pacman` from the project's package repositories |
| Lives in | [`windows/`](windows/) | [`linux/`](linux/) |

## Features

<a id="features"></a>

| | Windows | Linux |
| --- | :---: | :---: |
| Menu bar with per-app menus, status icons, clock | ✅ | ✅ |
| Dock: magnification, window previews, Downloads stack, Trash, bounce, auto-hide | ✅ | ✅ |
| Search with quick math, All Apps with folders | ✅ | ✅ |
| Control Center, notifications, Focus | ✅ | ✅ |
| Clipboard history | ✅ | ✅ |
| Finder and Quick Look | ✅ | ✅ |
| Terminal with tabs, history and `info` | ✅ | ✅ |
| Activity Monitor (`Ctrl` + `Shift` + `Esc`) | ✅ | ✅ |
| Stage Manager, hot corners | ✅ | ✅ |
| Mission Control and virtual desktops | ✅ | ✅ |
| Snap layouts and Snap Assist, resize and snap from the edges | Windows' own | ✅ |
| Desktop widgets (clock, calendar, weather, battery, storage, network, speed test…) | ✅ | ✅ |
| The Shelf | ✅ | ✅ |
| Lock screen, login screen, boot animation | uses Windows' own | ✅ |
| Accent colours, dark mode, frosted glass | ✅ | ✅ |
| Dynamic wallpaper and slideshow | ✅ | ✅ |
| Your own keyboard shortcuts | ✅ | ✅ |
| Efficiency mode | ✅ | ✅ |
| Icon packs | | ✅ |
| 16 languages | ✅ | ✅ |
| Several displays | ✅ | not yet |
| Blur behind windows, rounded corners, shadows | ✅ | not yet |

The Linux column is tracked line by line in [`linux/PARITY.md`](linux/PARITY.md).

### Windows

<a href="https://apps.microsoft.com/detail/9p3cn5t69jnr?hl=en-US&gl=IN"><img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get it from Microsoft Store"></a>

```powershell
winget install PearUI
```

Or download it yourself:

1. Download **`PearUI-Setup`** from the [latest release](https://github.com/guruswarupa/PearUI/releases/latest) and run it. No .NET and no administrator rights needed.
2. Pick what you'd like set up: start at sign-in, the Mac-style Terminal, Linux commands. The defaults are a good place to start.
3. PearUI opens a short tour. Press **`Alt` + `Space`** to search, or tap the **Windows key** to see all your apps.

To remove it, uninstall from *Settings → Apps*. The taskbar, Terminal settings, PATH and start-up entries are restored.

<a id="install-linux"></a>

### Linux

PearUI installs as one package, `pearui`, for Debian/Ubuntu, Fedora and Arch. It depends on everything the desktop uses (GTK, the compositor's helper `cage`, audio, Wi‑Fi and Bluetooth, fonts, icon themes…), so installing it is all it takes. Updates arrive with the rest of your system's updates.

```sh
# Debian, Ubuntu
echo "deb [trusted=yes] https://guruswarupa.github.io/PearUI/linux/apt ./" | sudo tee /etc/apt/sources.list.d/pearui.list
sudo apt update && sudo apt install pearui

# Fedora
sudo tee /etc/yum.repos.d/pearui.repo <<'REPO'
[pearui]
name=PearUI
baseurl=https://guruswarupa.github.io/PearUI/linux/rpm
enabled=1
gpgcheck=0
REPO
sudo dnf install pearui

# Arch
sudo tee -a /etc/pacman.conf <<'REPO'
[pearui]
SigLevel = Optional TrustAll
Server = https://guruswarupa.github.io/PearUI/linux/arch
REPO
sudo pacman -Syu pearui
```

Then choose **PearUI** at the login screen (or run `pearui-session` from a text console). Each [release](https://github.com/guruswarupa/PearUI/releases) carries the Linux packages next to the Windows installer: one tag builds both. They are not signed yet, which is why the commands skip signature checks. More in [`linux/packaging`](linux/packaging/README.md).

---

## Windows in detail

### Menu bar and Dock

A slim menu bar runs across the top of every display: the pear menu (Settings, Sleep, Restart, Shut Down, Lock…), the name of the app you're using with its File / Edit / View / Window / Help menus, and on the right your now-playing track, battery, Wi‑Fi, volume, search, Control Center and the clock.

- **Clock in the middle:** turn on "Show the clock in the middle of the menu bar" in Settings → Menu Bar to keep the date and time in the centre of the bar, as in elementary OS. When the items on the right leave it no room, it moves back to the right until there is.
- **Battery saver:** the battery menu has a switch that turns Windows' Energy Saver on or off. If Windows doesn't take the change, the row opens Windows' own battery saver page instead.

The Dock holds your pinned and running apps. Icons grow as you hover, bounce when an app starts, and a small dot marks the ones that are running. It slides away when you don't need it and returns when you push the pointer to the bottom edge.

- **Window previews:** hover an app to see live thumbnails and titles of all its windows, then click one to jump to it.
- **Drag and drop:** drop files on the Recycle Bin to recycle them, on Downloads to move them there, or on an app to open them with it.
- **Downloads stack:** your latest files with previews. Click to open, or drag them out.
- Right-click an icon for its windows, Keep in Dock, Show in File Explorer, Hide and Quit.

### Search

Press **`Alt` + `Space`** (or **`Win` + `S`**) to find apps, files, settings pages and commands, or just type a sum.

<img src="docs/screenshots/search-dark.png" alt="PearUI search: one box for apps, files, settings and quick math" width="560">

### All Apps

Tap the **Windows key** for every installed app on one full-screen page, over a soft blur of your wallpaper. Type to search, swipe with two fingers to change page, and pinch to close.

<img src="docs/screenshots/all-apps.png" alt="PearUI All Apps screen" width="860">

**Folders:** drag one app onto another to make a folder, drop more apps on it, and drag them back out. Duplicate shortcuts for the same program are merged, so VLC shows up once.

### Control Center

Volume, brightness, dark mode, media controls, Stage Manager and screen mirroring, all one click away from the menu bar.

<img src="docs/screenshots/control-center-dark.png" alt="PearUI Control Center" width="300">

- **Wi‑Fi and Bluetooth:** left-click turns them on or off. **Right-click** to pick a network (it asks for the password if needed) or connect to a paired audio device.
- **Dark Mode** switches the whole desktop, Windows included.

### Quick Look: preview a file with Space

Select a file in File Explorer or on the desktop and press `Space` to look at it without opening it. Images, text and code, PDFs (every page), video and audio play in a frosted card. Folders open inside it, so you can browse in with the arrow keys and go back with `Left`. Press `Space` or `Esc` to close.

<img src="docs/screenshots/quick-look-image.png" alt="Quick Look previewing a picture over File Explorer" width="860">

<p>
  <img src="docs/screenshots/quick-look-code.png" alt="Quick Look previewing a code file" width="49%">
  <img src="docs/screenshots/quick-look-folder.png" alt="Quick Look showing the inside of a folder" width="49%">
</p>

### A right-click menu like Finder

Right-click a file, folder or empty space in File Explorer or on the desktop for a simpler menu: Open, Quick Look, Move to Trash, Get Info, Rename, Compress, New Folder and more. "Show More Options" (or `Shift` + right-click) brings back the full Windows menu.

<p>
  <img src="docs/screenshots/right-click-file.png" alt="The right-click menu on a file" width="49%">
  <img src="docs/screenshots/right-click-folder.png" alt="The right-click menu on empty space in a folder" width="49%">
</p>

### Clipboard history

A clipboard icon in the menu bar (or `Win` + `Shift` + `V`) opens everything you copied. Type to search, filter by text, links or images, click or press `Enter` to paste, and pin the ones you keep using. History stays until you clear it and is saved encrypted for your Windows account. Copied images are kept only if you turn on **Keep copied images** in Settings → Menu Bar (off by default, since screenshots can be private).

<img src="docs/screenshots/clipboard-history.png" alt="Clipboard history: your recent copies, with a search box, pinning and delete" width="400">

### Music and sound in the menu bar

Click the song title for a small player with the cover, a seek bar and the transport buttons. Click the speaker for the volume and a mixer with a slider for every app that makes sound.

<p>
  <img src="docs/screenshots/media-popup.png" alt="The music popup" width="49%">
  <img src="docs/screenshots/volume-mixer.png" alt="The volume mixer" width="49%">
</p>

### Stage Manager and Hot Corners

Turn on **Stage Manager** to keep one app in focus: push the pointer to the left edge and your other recent apps slide in as previews.

**Hot Corners** run an action when you push the pointer into a corner: Mission Control, show the desktop, Notification Center, All Apps, Search, Stage Manager, the Shelf, lock, or display off.

### The Shelf

A place to hold files while you gather them. Drop files on the Shelf (or on the thin tab at the right edge of the screen), switch apps, then drag them all out together. It keeps links only, so nothing is copied or moved. Open it from a hot corner or your own shortcut, and use it from the keyboard too: `Ctrl` + `V` adds copied files, `Enter` opens, `Delete` takes one off the Shelf. Turn it on in Settings → Desktop & Stage.

### Widgets

A clock, a calendar with your next events, battery and system stats, right on the desktop. They sit behind your windows and never take the focus, and they pause while a game or a full-screen video is in front. Add them, pick small or medium, and put them back in place from Settings → Desktop & Stage; drag one to move it.

### PearUI Terminal

Press **`Win` + `T`** to show PearUI's own terminal, and press it again to hide it (your tabs keep running): a frosted-glass window that lets your wallpaper show through, with a Mac-style `user@pc folder %` prompt, tabs (`Ctrl` + `Shift` + `T`) and colors that follow light and dark mode. Choose how see-through it is in Settings.

<img src="docs/screenshots/terminal-info.png" alt="PearUI Terminal over the wallpaper, running the info command" width="780">

- **History that lasts:** every command is saved. Press the **Up arrow** in a new session to bring back what you typed days ago, or open the history panel (`Ctrl` + `Shift` + `H`) to search it and click a command to reuse it.
- **A Linux-style shell by default.** It starts with Bash when it's installed (the installer's Linux commands option adds it), with a `user@pc ~ %` prompt. It also finds **zsh, fish, sh, dash, PowerShell, Nushell and WSL** on your PC. Use the shell button in the top-right corner (or `Ctrl` + `Shift` + `N`) to open a tab with any of them.
- **It remembers your shell.** Type `zsh`, `fish`, `bash`, `pwsh`... at the prompt, or pick one from the menu, and the Terminal opens with that shell next time. You can also set it in Settings → General.
- Type **`info`** for a system summary beside the PearUI pear, in the style of fastfetch and neofetch.
- Copy and paste, text selection, scrollback and zoom (`Ctrl` + `+` / `-`).
- **Every key is yours to change** in Settings → Shortcuts: new tab, copy, paste, zoom, history and the rest, plus `Win` + `T` itself.

The installer can also add the everyday Linux commands to Command Prompt and style Windows Terminal to match.

<img src="docs/screenshots/terminal-tabs-history.png" alt="PearUI Terminal with the command history panel open, next to the wg winget shortcuts" width="780">

`ls`, `grep`, `cat`, `touch`, `head`, `tail`, `which`, `sed`, `awk`, `nano` and more work right in Command Prompt, with `ll`, `la`, `pwd` and `clear` as aliases. Windows' own commands keep priority, so nothing that relies on them breaks.

### About This PC

A detailed, tabbed look at your computer in the style of About This Mac: your wallpaper in a circle, the system name in large type, and tabs for the processor, memory (with every slot and module), graphics and displays, drives and volumes, battery, and Wi-Fi and Bluetooth. Open it from the pear menu.

<img src="docs/screenshots/about-this-pc.png" alt="About This PC, Overview tab" width="760">

### Make Windows lighter

The **Performance** page in Settings lists optional background services and privacy and bloat tweaks: telemetry, activity history, promoted apps, Edge and Brave nags, hibernation and more. Switch on only the ones you want. Each one explains what it does, and every one can be turned back off.

<img src="docs/screenshots/settings-performance.png" alt="Settings, Performance page" width="640">

### Frosted glass

PearUI's own windows (Settings, About This PC, the Terminal and the welcome tour) are frosted glass, so your wallpaper shows through softly, in both the light and the dark theme.

<img src="docs/screenshots/settings-general.png" alt="Settings, General page" width="640">

### Made to feel good from the first minute

A short welcome tour shows you around and lets you pick light or dark, an accent color, and whether the Windows key opens All Apps.

<p>
  <img src="docs/screenshots/welcome-1.png" alt="Welcome page" width="31%">
  <img src="docs/screenshots/welcome-2.png" alt="Control Center page" width="31%">
  <img src="docs/screenshots/welcome-3.png" alt="Make it yours page" width="31%">
</p>

### Your own shortcuts

Make keyboard shortcuts for almost anything, the way you would in a Linux window manager. Open **Settings → Shortcuts**, press **Record**, press your keys (the Windows key works too, for example `Win` + `Alt` + `Left`), and pick what it does:

- **Windows:** tile the window to a half or a corner, center it, maximize, minimize, close, or send it to the next display.
- **Apps:** open any app, file, folder or website, run a command, or **switch to an app if it's open and start it if it isn't**.
- **PearUI and system:** search, All Apps, Terminal, Control Center, Mission Control, Stage Manager, dark mode, lock, screenshot, volume, media keys and brightness.

Shortcuts work in every app and stay quiet in full-screen games and videos. `Win` + `S` (search) and `Win` + `T` (Terminal) are just shortcuts you can change.

<img src="docs/screenshots/settings-shortcuts.png" alt="Settings, Shortcuts page with your own shortcuts and the terminal's keys" width="640">

### And more

- **Real blur and rounded corners**, with a clean fallback if Windows' *Transparency effects* is off.
- **Your shortcuts still work:** `Win` + `E`, `Win` + `D`, `Win` + `Tab` and the rest are untouched. `Win` + `T` opens the Terminal.
- **Starts first at sign-in**, at high priority, so your desktop is ready quickly, then drops back to normal priority once it has settled.
- **Efficiency mode** (Settings → General) makes PearUI lighter on battery: it checks the network, battery and windows less often, refreshes widgets less often, skips window animations and asks Windows to run it on its most efficient cores. By default it follows Windows' Energy Saver; it can also be always on or off.
- **The Windows taskbar** can be hidden while PearUI runs. It always comes back when PearUI quits, even after a crash.
- **Stays out of the way** of games, movies and presentations: the Windows key and Hot Corners do nothing in a full-screen app.

---

## Linux in detail

<a id="linux"></a>

The Linux edition has the same design, built again from the ground up as a real desktop.

<img src="docs/screenshots/linux-desktop.png" alt="PearUI on Linux with desktop widgets" width="860">

**The desktop**
- **Compositor:** `pear-wm`, a Wayland compositor with title bars and traffic lights, rounded windows, window thumbnails, the **genie** effect, and resize or snap from any edge, with a glass preview and a snap layouts flyout (`Super` + `Z`).
- **Menu bar:** the pear menu, the active app with its own menus (drag the empty part to move the window), now playing, battery, Wi‑Fi, Bluetooth, volume, clipboard, notifications, Control Center and the clock. Every item can be hidden, and the bar can hide until you push the pointer to the top.
- **Dock:** magnifying icons that bounce on launch, window previews, a **Downloads stack**, Trash, drag-and-drop, auto-hide, and your choice of **ten icon packs** (WhiteSur, McMojave Circle, Tela, Colloid, Papirus and more).
- **Mission Control and virtual desktops:** `Super` + `Tab`, `Ctrl` + `Up`, `F3` or a hot corner; `Ctrl` + `Win` + arrows to move between desktops.
- **Stage Manager and hot corners**, **the Shelf** (`Super` + `Shift` + `Y`), **notifications** with Focus, **Control Center**.
- **Lock screen, login screen and boot animation:** a white pear with a progress bar, then a lock screen with your wallpaper (`Super` + `L`). `sudo pearui-boot-setup` turns it on.
- **Widgets:** clock, calendar, date, battery, system stats, storage, uptime, weather, year progress, network and a speed test, in one standard small and medium size. Drag to move, right-click to resize or remove.
- **Keyboard:** Windows-style shortcuts (`Super` taps open All Apps, `Super` + `1…0` goes to a desktop, `Alt` + `Tab`, `Super` + arrows to tile) and your own, edited in Settings or in `~/.config/pear/shortcuts`.
- **Efficiency mode** that follows the power-saver profile, a low battery or a full-screen window.

**The apps**
- **Finder:** sidebar with Recents, Applications and Trash, icon and list views, thumbnails, preview pane, Quick Look, copy and move, compress and extract.
- **All Apps**, **Search** with quick math, **Terminal** with tabs, history and `info`, **Clipboard history**, **Activity Monitor** (`Ctrl` + `Shift` + `Esc`), **Force Quit**.
- **System Settings:** Wi‑Fi, Bluetooth, sound, display, accounts, a **wallpaper gallery** with dynamic day and night pictures and a slideshow, eight accent colours, icon packs, shortcuts, language and more. **About This PC** and a **Welcome tour**.
- **16 languages**, light and dark themes, and frosted glass you can turn off.

**Where it stands.** The compositor runs on top of `cage` for now, which is what talks to the screen; a display backend of its own is next. Not built yet: several displays, blur behind windows, rounded corners and shadows from the compositor, and pinned apps in the menu bar. See [`linux/PARITY.md`](linux/PARITY.md) for the full list.

---

## FAQ

### Windows

**How do I update?**
PearUI checks for a new release a few times a day and offers to update with one click: it downloads the installer from this project's GitHub releases, verifies it, installs it and restarts. Your settings are kept. You can also use **Settings → About → Check for Updates**, or turn automatic checks off there.

**Is it safe?**
PearUI runs as a normal app with no administrator rights and doesn't change Windows system files. The few optional changes (Terminal, Linux commands, the Performance tweaks) are opt-in and reversible. The source is all here to read.

**Will it slow my PC down?**
It's a native app that starts quickly and stays light. The Performance page can also free memory and CPU by switching off background services you don't use.

**Windows shows a warning when I run the installer.**
The installer isn't code-signed yet. Choose *More info → Run anyway*. If *Smart App Control* is on, it blocks unsigned programs completely: turn it off in Windows Security → App & browser control.

**Does it replace File Explorer or the Start menu?**
No. File Explorer stays. You can choose whether the Windows key opens PearUI's All Apps or the normal Start menu.

**Does it work on Windows 10?**
Yes, on Windows 10 and 11. Some visual effects look best on Windows 11.

**Can I make every app translucent?**
Most classic Windows apps, yes. Apps built on Chrome-style engines (Chrome, Edge, VS Code, Discord…) and Store apps can't be made see-through from outside, so they stay solid.

### Known limitations on Windows

- Windows apps don't publish their menus, so File / Edit / View send the usual shortcuts instead of showing the app's own menu items.
- Three- and four-finger gestures belong to Windows. Set one to `Alt` + `F1` in *Settings → Bluetooth & devices → Touchpad* to open All Apps.
- Brightness only works on built-in laptop displays.
- Stage Manager works on the main display only.

### Linux

**How do I update?**
With your package manager: `sudo apt upgrade`, `sudo dnf upgrade` or `sudo pacman -Syu`. **Settings → Software Update** and the pear menu's **Check for Updates** also tell you when a new Linux release is out.

**Which distributions?**
The packages are built on Debian 13 (trixie), Fedora 42 and current Arch, so they need those or newer (for Ubuntu, a release with a new enough glibc and GTK 4, such as 25.04). Packages for other distributions are welcome.

**Does it work in a virtual machine?**
Yes. Put `PEARUI_SOFTWARE_RENDERING=1` in `~/.config/pear/session.env` if the machine has no GPU driver.

**Can I use it next to GNOME or KDE?**
Yes. Installing it adds a **PearUI** entry to the login screen's session list and changes nothing else.

---

## Join in

PearUI is young and moving quickly, and help is very welcome.

- ⭐ **Star the repo** to help others find it.
- 🐛 **Report a bug** or 💡 **suggest an idea** through [Issues](https://github.com/guruswarupa/PearUI/issues/new/choose).
- 🛠 **Send a pull request.** Start with [CONTRIBUTING.md](CONTRIBUTING.md), which covers building, the project layout and how to submit changes. Windows code lives in `windows/`, Linux code in `linux/`.
- 📣 **Tell a friend** who wishes Windows looked a little calmer.

### Building from source

```sh
# Windows: see CONTRIBUTING.md (the .NET SDK, then dotnet build windows/src/PearUI)

# Linux (Rust 1.85 or newer, GTK 4.12 or newer, gtk4-layer-shell and VTE for GTK4 with their headers)
cd linux
cargo build --release --workspace
sh packaging/stage.sh /tmp/pearui-root     # the same file layout the packages use
```

### Star history

<a href="https://star-history.com/#guruswarupa/PearUI&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=guruswarupa/PearUI&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=guruswarupa/PearUI&type=Date" />
    <img alt="Star history chart for PearUI" src="https://api.star-history.com/svg?repos=guruswarupa/PearUI&type=Date" />
  </picture>
</a>

Please read the [Code of Conduct](CODE_OF_CONDUCT.md) first, and see [SECURITY.md](SECURITY.md) if you've found a vulnerability.

## Privacy

PearUI has no accounts, ads or telemetry, and keeps your data on your PC. See the [Privacy Policy](PRIVACY.md) for exactly what it stores and which network requests it makes.

## License

PearUI is released under the [MIT License](LICENSE). © 2026 Guru Swarupa.
