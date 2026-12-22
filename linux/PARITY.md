# PearUI for Linux: parity with the Windows version

The Windows app is the reference. This file lists every feature and setting it has and where the Linux
version stands. **Done** = works and was checked in the VM. **Partial** = works but incomplete (says what's
missing). **Todo** = not started. **N/A** = a Windows-only idea with no Linux equivalent (the Linux
replacement, if any, is named).

## Programs

| Program | Role | Windows equivalent |
|---|---|---|
| `pear-wm` | Wayland compositor | Win32 window management + PearHook |
| `pear-bar` | Menu bar | MenuBarWindow |
| `pear-dock` | Dock | DockWindow |
| `pear-wallpaper` | Wallpaper | (desktop background) |
| `pear-launcher` | All Apps + Search | AllApps, Launcher |
| `pear-settings` | Settings window | SettingsWindow |
| `pear-core`, `pear-ui` | Shared config, widgets, styles | Core, Themes |

## Shell features

| Feature | Status | Notes |
|---|---|---|
| Menu bar: logo, app name, status icons, clock | Done | Same metrics and colours as Windows (dark theme). |
| Menu bar: app menus (File/Edit/View/Window/Help) | Todo | Needs `foreign-toplevel` and app menu protocol support in `pear-wm`. |
| Menu bar: active app name | Todo | Needs `foreign-toplevel-management` in `pear-wm`. |
| Pear menu (About, Sleep, Restart, Shut Down, Log Out) | Done | "Lock" Todo (needs a screen locker). |
| Clock popup (calendar) | Done | Month grid, event dots, Upcoming list, iCal feeds (RRULE), add/remove calendar, refresh, + Event. |
| Wi-Fi / Bluetooth panels | Partial | Switch + network / paired-device list via NetworkManager and BlueZ when installed. Not visible in the test VM (it has neither), so only the "unavailable" state was checked. |
| Volume / brightness | Done | Sliders via `wpctl` / `brightnessctl`; per-app mixer via `pactl`. |
| Battery (bar + popup) | Done | From `/sys`; popup with picture, status, power source, health, cycles, Battery saver switch. Hidden when no battery. |
| Notifications | Todo | Needs a notification daemon (`org.freedesktop.Notifications`). |
| Clipboard history | Done | `pear-clipd` records text/images via `wlr-data-control`; popup with search, tabs, thumbnails, Ctrl+N, pin, delete, Clear History. Does not auto-paste. |
| Now-playing popup | Done | `playerctl`: art, title, artist, seek, transport; bar item hidden when idle. |
| Popup placement | Done | Windows rule: under the button, 6 px gap, kept 8 px inside the right edge. |
| Pointer focus after closing a panel | Done | Re-checked on button release and on window/panel destroy. |
| Music in the menu bar | Todo | MPRIS over D-Bus. |
| Background apps | Todo | Needs the window list. |
| Pinned apps in the menu bar | Todo | |
| Menu bar auto-hide, all displays | Todo | |
| Dock: tiles, wave magnification, plate, Downloads, Trash | Done | |
| Dock: running-app dots | Todo | Needs the window list. |
| Dock: bounce on launch | Todo | |
| Dock: window previews | Todo | Needs screencopy / toplevel capture. |
| Dock: drag and drop, reorder, right-click menu | Todo | |
| Dock: auto-hide | Todo | |
| Downloads stack | Todo | |
| All Apps: grid + search | Done | Launchpad layout: search pill, large icons, pages with dots (arrow keys, scroll wheel or dots), typing filters across pages. |
| All Apps: folders, drag to reorder, touch swipe | Todo | |
| Search (apps, files, settings, math) | Done | `pear-search`: Spotlight-style field with apps, a calculator, PearUI settings pages, files under your home folder, `> command` and a DuckDuckGo web fallback. Alt+Space or the bar's magnifier. Todo: recent files, folders as Quick Look targets. |
| Control Center (tiles, sliders, media) | Partial | Windows layout: Wi-Fi, Bluetooth, Dark Mode tiles; Display and Sound sliders; media card via `playerctl`. Focus, Stage Manager and Screen Mirroring are dimmed placeholders. |
| All Apps folders | Done | Drag an app onto another to make a folder, onto a folder to add, onto a tile's edge to reorder; open, rename, drag out; saved in `~/.config/pear/allapps`. Right-click menus (Move Earlier/Later, Remove Folder) are Todo. |
| Terminal (`pear-terminal`) | Partial | Tabs, history panel (Ctrl+Shift+H), shell menu, copy/paste, zoom, `user@pc ~ %` prompt, see-through window, `info` / `pm` / `update` commands, Super+T (or Alt+T) show/hide. Todo: real blur behind the window, Settings controls for opacity and default shell, WSL-style shell memory by typing the shell name. |
| Quick Look (Space to preview) | Todo | |
| Finder-style file manager and context menu | Todo | The Dock "Files" opens the default file manager. |
| Stage Manager | Todo | Compositor feature. |
| Hot Corners | Todo | Compositor feature. |
| Mission Control / app switcher | Todo | Compositor feature. |
| The Shelf | Todo | |
| Widgets (clock, calendar, stats) | Todo | |
| PearUI Terminal | Todo | Uses `foot` for now. |
| About This PC | Partial | Basic card (system, kernel, memory); the tabbed version Todo. |
| Activity Monitor | Todo | |
| Window tiling + shortcuts | Partial | Move/resize with Alt-drag; tiling Todo. |
| Window buttons (mac-style traffic lights) | Partial | Done: red close, yellow minimize, green zoom (and back), glyphs on hover, grey when unfocused, centred title, drag the bar to move, double-click to zoom; follows the theme. Todo: minimized windows have no Dock thumbnail (bring the last one back with Alt+Z until the Dock can list windows), rounded bottom corners and window shadows (need compositor shaders). |
| Blur ("frosted glass") | Todo | Compositor feature. Panels use a more opaque tint meanwhile. |
| Rounded window corners, shadows | Todo | Compositor feature. |
| Wallpaper | Done | Any image, or the built-in gradient. |
| Welcome tour | Todo | |
| Real display backend (DRM) | Todo | Runs inside `cage` in the VM until then. |
| Login session entry (`pear.desktop`) | Todo | |
| Packaging (Arch, Debian, Fedora, ISO) | Todo | |

## Settings pages (Windows → Linux)

Settings marked **Done** are wired: changing them in `pear-settings` (or the config file) changes the desktop
live.

### General
| Setting | Status |
|---|---|
| Theme: System / Light / Dark | Done (live; Control Center Dark Mode tile too) |
| Accent colour | Todo |
| Frosted glass (blur) | Todo |
| Efficiency mode | Todo |
| Language | Todo |
| Terminal shell, transparency | Todo (no PearUI Terminal yet) |
| Check for updates | Todo |
| Start at sign-in | N/A (the session starts PearUI) |
| Hide taskbar / replace Start menu | N/A |

### Menu Bar
| Setting | Status |
|---|---|
| Clock: show seconds | Done |
| Clock: show date | Done |
| Clock: 24-hour | Done |
| Clock: in the middle | Done |
| Battery percentage | Done |
| Show brightness | Done |
| Show notifications | Done |
| Show clipboard | Done |
| Show disks, input source, privacy indicators | Todo |
| Item order and hidden items | Todo |
| Auto-hide, reveal delay, all displays | Todo |
| Notification style | Todo |

### Dock
| Setting | Status |
|---|---|
| Icon size | Done |
| Magnification on/off | Done |
| Magnified size | Done |
| Corner radius | Done |
| Show All Apps icon | Done |
| Pinned apps (add / remove) | Done |
| Auto-hide | Todo |
| Show running apps | Todo |
| Icon style (Original / Big Sur / WhiteSur) | Todo |
| macOSicons library | Todo |

### Desktop & Stage
Stage Manager, strip at edge, keep windows, four Hot Corners, Shelf, Widgets, weather city and units: all Todo.

### Wallpaper
| Setting | Status |
|---|---|
| Choose image | Done |
| Reset to built-in gradient | Done |

### Launcher
Enable, hotkey, search files, All Apps hotkey, folders first: Todo.

### Shortcuts
| Setting | Status |
|---|---|
| Built-in compositor shortcuts shown | Done (read-only) |
| Record / edit shortcuts | Todo |
| Window tiling, app, and system actions | Todo |

### Performance
Linux has no telemetry/bloat services to toggle; this page becomes power and efficiency options. Todo.

### Support, About
Links and system information: Done.

## How the Linux config works

Settings are stored in `~/.config/pear/config` (`key = value`, one per line). `pear-settings` writes it;
`pear-bar`, `pear-dock` and `pear-wallpaper` watch it and update live.
