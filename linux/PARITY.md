# PearUI for Linux: parity with the Windows version

The Windows app is the reference. **Done** = works and was checked in the Arch VM. **Partial** = works but incomplete (says what
is missing). **Todo** = not started. **N/A** = a Windows-only idea with no Linux counterpart (the replacement is named).

## Programs

| Program | What it is | Windows counterpart |
|---|---|---|
| `pear-wm` | Wayland compositor: windows, shortcuts, Stage Manager, hot corners, snapping, virtual desktops, lock | window management + PearHook |
| `pear-bar` | Menu bar with per-app menus | MenuBarWindow |
| `pear-dock` | Dock | DockWindow |
| `pear-wallpaper` | Wallpaper | desktop background |
| `pear-launcher`, `pear-search` | All Apps, Search | AllApps, Launcher |
| `pear-system`, `pear-settings` | System Settings, power menu, welcome tour | SettingsWindow, Onboarding |
| `pear-finder` | Finder | Finder |
| `pear-terminal` | Terminal | Terminal |
| `pear-activity` | Activity Monitor (Ctrl+Shift+Esc) | ActivityMonitor |
| `pear-mission` | Mission Control and virtual desktops | VirtualDesktops, Task View |
| `pear-stage`, `pear-genie` | Stage Manager strip, genie minimise | StageManager |
| `pear-snap`, `pear-snapassist` | Snap layouts flyout, Snap Assist | snap layouts |
| `pear-shelf` | The Shelf | ShelfWindow |
| `pear-lock`, `pear-greeter` | Lock screen, login screen | (Windows lock screen) |
| `pear-widgets` | Desktop widgets | WidgetHost |
| `pear-notify`, `pear-clipd` | Notifications, clipboard history | NotificationService, ClipboardHistory |

## Shell

| Feature | Status | Notes |
|---|---|---|
| Menu bar: logo, status icons, clock, calendar | Done | |
| Menu bar: app name and per-app menus | Done | Finder, Terminal and Activity Monitor have their own menus; other apps get the usual Edit / Window / Help. A row types its shortcut into the app. |
| Menu bar: auto-hide | Done | |
| Control Center | Partial | Wi-Fi, Bluetooth, Dark Mode, sliders, media. Screen Mirroring is a placeholder. |
| Notifications | Done | Banners and history. |
| Clipboard history | Done | |
| Dock: magnification, Downloads stack, Trash, auto-hide, window previews, drag to reorder / remove, bounce on launch | Done | |
| All Apps (folders, search) | Done | Right-click menus (Move Earlier / Later) are Todo. |
| Search | Done | |
| Finder | Done | Icons and list views, preview pane, Quick Look (Space), Trash, Recents, Applications. |
| Terminal | Done | |
| Activity Monitor | Done | GPU numbers only on AMD GPUs; per-process disk needs the process to be yours. |
| Stage Manager, genie effect | Done | |
| Hot corners | Done | Includes Mission Control. |
| Mission Control, virtual desktops | Done | Win+1…0, Win+Shift+1…0, Ctrl+Win+Left / Right, Super+Tab, Ctrl+Up, F3. |
| Window resize (edges and corners), snap to edges / corners, snap layouts, Snap Assist | Done | Snap Assist is offered for half-screen snaps only. |
| Lock screen | Done | Super+L, Pear menu. The compositor draws only the lock screen while it is up. |
| Login screen and boot animation | Done | `sudo pearui-boot-setup`: a white pear with a progress bar (Plymouth), then the lock screen as the login screen (one user) or a greetd greeter. |
| The Shelf | Done | Off by default (Settings, Desktop & Stage). Super+Shift+Y. |
| Welcome tour, languages | Done | 16 languages. |
| Accent colours | Done | Eight colours, Settings, Personalization. Some hand-drawn pictures keep their own blue. |
| Widgets | Done | Clock, Calendar, Date, Battery, Stats, Storage and Uptime, small or medium; drag to move, right-click to resize or remove. Weather (Open-Meteo, the city is set in Settings), Year, Network and Speed Test too. |
| Quick Look outside Finder | Todo | |
| Background Apps popup, pinned apps in the menu bar | Todo | |
| Music in the menu bar | Todo | The now-playing popup exists. |
| Menu bar items: Wi-Fi, Bluetooth, Sound, removable disks, input source, privacy dots | Done | Each can be hidden or shown (Settings, Menu Bar). |
| Frosted glass on / off | Done | Off: panels are a plain, nearly solid colour. |
| Wallpaper: Dynamic (day and night pictures) and Slideshow | Done | Settings, Personalization, Automatic. |
| Launcher shortcuts, Search files, Folders first | Done | Rebinding search and All Apps; your own shortcuts can be added and removed in Settings, Shortcuts. |
| Icon packs | Done | Ten packs (WhiteSur, McMojave Circle, Tela, Tela Circle, Colloid, Qogir, Fluent, Vimix, Reversal, Papirus) in Settings, Dock and Personalization; Install runs the installer in Terminal. |
| Window buttons on the left or right | Done | Settings, Desktop & Stage, Windows. Snapped windows keep all four rounded corners; only a maximized or full-screen window is square. |
| Window animations on / off | Done | Settings, Performance. |
| Efficiency mode | Partial | Settings, PearUI, General: Auto / On / Off. While it is on the compositor naps longer when idle and the bar, Dock, notifications and widgets check things less often. Auto follows the power-saver profile or a battery at 20% or less. A window in full screen also counts as "on" in Auto. Todo: lowering other programs' priority. |
| Startup items, in-app updater | Todo | Updates come from the package repos. |
| Several displays | Todo | The "show on all displays" menu bar option is left out until then. |
| Blur behind windows, rounded window corners, shadows | Todo | Compositor features; panels use a denser tint meanwhile. |
| Real display backend (DRM) | Todo | Runs inside `cage` until then. |

## Packaging

Arch, Debian and Fedora packages and repositories are built by CI on every `v*` tag. They are unsigned. GitHub Pages must be turned
on for the repositories to be reachable.
