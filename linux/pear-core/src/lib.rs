//! Shared configuration for the PearUI desktop programs.
//!
//! Config lives in `$XDG_CONFIG_HOME/pear/config` (usually `~/.config/pear/config`), one
//! `key = value` per line, `#` for comments:
//!
//! ```text
//! wallpaper = /home/me/Pictures/wall.jpg
//! dock = org.pearui.terminal.desktop, firefox.desktop, org.gnome.Nautilus.desktop
//! ```

pub mod calc;
pub mod sysinfo;
pub mod clipboard;
pub mod loc;
pub mod folders;
pub mod ical;

use std::path::{Path, PathBuf};

/// Dock apps used when the config does not say otherwise. Entries that are not installed are skipped.
const DEFAULT_DOCK: &[&str] = &[
    "org.pearui.terminal.desktop",
    "org.mozilla.firefox.desktop",
    "firefox.desktop",
    "chromium.desktop",
    "org.gnome.Nautilus.desktop",
    "thunar.desktop",
    "org.gnome.TextEditor.desktop",
    "code.desktop",
];

/// The theme choice in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn parse(text: &str) -> Option<Theme> {
        match text.to_ascii_lowercase().as_str() {
            "system" | "auto" => Some(Theme::System),
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            _ => None,
        }
    }

    /// Whether the desktop should be drawn dark: Light and Dark are explicit; System asks the
    /// desktop (`color-scheme`), and falls back to dark, PearUI's native look.
    pub fn is_dark(self) -> bool {
        match self {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => system_prefers_dark().unwrap_or(true),
        }
    }
}

/// The desktop-wide dark/light preference, if something on this machine states one.
pub fn system_prefers_dark() -> Option<bool> {
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "color-scheme"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if text.contains("prefer-dark") {
        Some(true)
    } else if text.contains("prefer-light") {
        Some(false)
    } else {
        None
    }
}

/// Everything the user can change. Defaults match the Windows PearUI's defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub theme: Theme,
    pub wallpaper: Option<PathBuf>,
    /// The icon theme PearUI's programs use (a folder name under an icons directory); empty means automatic.
    pub icon_theme: String,
    /// Pictures chosen for single apps (desktop id -> image file), from Choose Icon or macOSicons.
    pub app_icons: std::collections::BTreeMap<String, PathBuf>,
    /// The person's own macOSicons.com API key (free; nothing is bundled or shared).
    pub macicons_key: String,
    pub dock: Vec<String>,

    // Menu bar
    pub clock_seconds: bool,
    pub clock_date: bool,
    pub clock_24h: bool,
    pub clock_centered: bool,
    pub battery_percent: bool,
    pub show_brightness: bool,
    pub show_notifications: bool,
    pub show_clipboard: bool,
    /// Slide the menu bar away until the pointer reaches the top edge.
    pub bar_autohide: bool,
    /// Record what you copy (the clipboard manager); images are kept only if `clipboard_images` is also on.
    pub clipboard_history: bool,
    pub clipboard_images: bool,

    // Terminal
    /// How opaque the terminal window is (0.5 .. 1.0); lower lets the wallpaper show through.
    pub terminal_opacity: f64,
    /// The shell new tabs start (a name such as `zsh` or a path); empty means your login shell.
    pub terminal_shell: String,

    // Dock
    pub dock_icon_size: f64,
    pub dock_magnification: bool,
    pub dock_magnified_size: f64,
    pub dock_corner_radius: f64,
    pub dock_show_all_apps: bool,
    /// A dot under each app that has a window open.
    pub dock_running_dots: bool,
    /// Slide the Dock away until the pointer reaches the bottom edge of the screen.
    pub dock_autohide: bool,

    // Desktop
    /// One app on stage at a time; the others wait in a strip at the left edge.
    pub stage_manager: bool,
    /// The accent colour's name (one of `ACCENTS`).
    pub accent: String,
    /// Panels show the blurred wallpaper (frosted glass); off makes them a plain, nearly solid colour.
    pub frosted_glass: bool,
    /// The city the Weather widget shows (only the name is sent, to Open-Meteo), and its units: "Auto", "Metric" or "Imperial".
    pub weather_city: String,
    pub weather_units: String,
    /// Which side of the title bar the close, minimize and zoom buttons are on: "Left" or "Right".
    pub window_buttons: String,
    /// Menu bar items that can be hidden or shown (Settings, Menu Bar).
    pub bar_show_wifi: bool,
    pub bar_show_bluetooth: bool,
    pub bar_show_sound: bool,
    pub bar_show_disks: bool,
    pub bar_show_input: bool,
    pub bar_show_privacy: bool,
    /// Search also looks for files and folders.
    pub search_files: bool,
    /// All Apps lists its folders before the apps.
    pub folders_first: bool,
    /// Animations of the desktop itself (the genie, the snap preview).
    pub window_animations: bool,
    /// "Fixed" (the chosen wallpaper), "Dynamic" (a day picture and a night picture) or "Slideshow" (a folder, one after another).
    pub wallpaper_mode: String,
    pub wallpaper_day: Option<PathBuf>,
    pub wallpaper_night: Option<PathBuf>,
    pub slideshow_folder: Option<PathBuf>,
    pub slideshow_minutes: f64,
    /// "Auto" (while the battery is low or the power-saver profile is on), "On" or "Off": while it is on PearUI checks things less often.
    pub efficiency_mode: String,
    /// The Shelf: a place to hold files while you gather them (a panel at the right edge).
    pub shelf_enabled: bool,
    /// Widgets on the desktop (the list is in the `widgets` file next to the config).
    pub widgets_enabled: bool,
    /// A thin tab at the right edge that opens the Shelf when you drag files onto it.
    pub shelf_edge_tab: bool,
    /// What pushing the pointer into each corner does: top left, top right, bottom left, bottom right.
    pub hot_corners: [String; 4],

    // Notifications and Focus
    /// Show notification banners at all.
    pub notification_banners: bool,
    /// Focus (do not disturb): banners stay away, notifications still collect in the bell.
    pub focus_mode: bool,
    /// When Focus ends by itself (seconds since 1970); 0 means it stays on until turned off.
    pub focus_until: i64,

    /// The language of PearUI's own text: a code such as `fr`, or `System` to follow the desktop.
    pub language: String,
    /// The Welcome tour has been through (it opens by itself the first time).
    pub welcome_done: bool,
}

/// What a hot corner can do (the first entry is "nothing").
/// The accent colours, as the Windows build has them: name and colour.
pub const ACCENTS: [(&str, &str); 8] = [
    ("Blue", "#0A84FF"),
    ("Purple", "#A05AE0"),
    ("Pink", "#F04F9A"),
    ("Red", "#F0443A"),
    ("Orange", "#F7821B"),
    ("Yellow", "#F5B400"),
    ("Green", "#34B84A"),
    ("Graphite", "#8C8C8C"),
];

/// The colour (as `#RRGGBB`) of an accent by name; blue when the name is not one of them.
pub fn accent_hex(name: &str) -> &'static str {
    ACCENTS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, h)| *h).unwrap_or(ACCENTS[0].1)
}

pub const CORNER_ACTIONS: [&str; 9] = ["None", "All Apps", "Desktop", "Search", "Terminal", "Notification Center", "Control Center", "Stage Manager", "Mission Control"];

impl Default for Config {
    fn default() -> Self {
        Config {
            theme: Theme::System,
            wallpaper: None,
            icon_theme: String::new(),
            app_icons: Default::default(),
            macicons_key: String::new(),
            dock: DEFAULT_DOCK.iter().map(|s| s.to_string()).collect(),
            clock_seconds: false,
            clock_date: true,
            clock_24h: false,
            clock_centered: false,
            battery_percent: true,
            show_brightness: true,
            show_notifications: true,
            show_clipboard: true,
            bar_autohide: false,
            clipboard_history: true,
            clipboard_images: false,
            terminal_opacity: 0.86,
            terminal_shell: String::new(),
            dock_icon_size: 48.0,
            dock_magnification: true,
            dock_magnified_size: 80.0,
            dock_corner_radius: 18.0,
            dock_show_all_apps: true,
            dock_running_dots: true,
            dock_autohide: false,
            stage_manager: false,
            accent: "Blue".into(),
            frosted_glass: true,
            weather_city: String::new(),
            weather_units: "Auto".into(),
            window_buttons: "Left".into(),
            bar_show_wifi: true,
            bar_show_bluetooth: true,
            bar_show_sound: true,
            bar_show_disks: true,
            bar_show_input: false,
            bar_show_privacy: true,
            search_files: true,
            folders_first: false,
            window_animations: true,
            wallpaper_mode: "Fixed".into(),
            wallpaper_day: None,
            wallpaper_night: None,
            slideshow_folder: None,
            slideshow_minutes: 30.0,
            efficiency_mode: "Auto".into(),
            shelf_enabled: false,
            widgets_enabled: false,
            shelf_edge_tab: true,
            hot_corners: ["None".into(), "None".into(), "None".into(), "None".into()],
            notification_banners: true,
            focus_mode: false,
            focus_until: 0,
            language: "System".into(),
            welcome_done: false,
        }
    }
}

impl Config {
    /// Whether Focus is on right now (turned on, and not past its end time).
    pub fn focus_active(&self) -> bool {
        if !self.focus_mode {
            return false;
        }
        if self.focus_until == 0 {
            return true;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        now < self.focus_until
    }

    pub fn path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("pear").join("config")
    }

    pub fn load() -> Self {
        let text = std::fs::read_to_string(Self::path()).unwrap_or_default();
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Self {
        let mut c = Config::default();
        let flag = |v: &str, default: bool| match v {
            "true" | "yes" | "on" | "1" => true,
            "false" | "no" | "off" | "0" => false,
            _ => default,
        };
        let number = |v: &str, default: f64, lo: f64, hi: f64| v.parse::<f64>().map(|n| n.clamp(lo, hi)).unwrap_or(default);
        let mut dock_set = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "theme" => c.theme = Theme::parse(value).unwrap_or(c.theme),
                "wallpaper" if !value.is_empty() => c.wallpaper = Some(expand_home(value)),
                "icon_theme" => c.icon_theme = value.trim().to_string(),
                "macicons_key" => c.macicons_key = value.trim().to_string(),
                k if k.starts_with("appicon.") && !value.is_empty() => {
                    c.app_icons.insert(k["appicon.".len()..].to_string(), expand_home(value));
                }
                "dock" => {
                    c.dock = value.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
                    dock_set = true;
                }
                "clock_seconds" => c.clock_seconds = flag(value, c.clock_seconds),
                "clock_date" => c.clock_date = flag(value, c.clock_date),
                "clock_24h" => c.clock_24h = flag(value, c.clock_24h),
                "clock_centered" => c.clock_centered = flag(value, c.clock_centered),
                "battery_percent" => c.battery_percent = flag(value, c.battery_percent),
                "show_brightness" => c.show_brightness = flag(value, c.show_brightness),
                "show_notifications" => c.show_notifications = flag(value, c.show_notifications),
                "show_clipboard" => c.show_clipboard = flag(value, c.show_clipboard),
                "bar_autohide" => c.bar_autohide = flag(value, c.bar_autohide),
                "clipboard_history" => c.clipboard_history = flag(value, c.clipboard_history),
                "clipboard_images" => c.clipboard_images = flag(value, c.clipboard_images),
                "terminal_opacity" => c.terminal_opacity = number(value, c.terminal_opacity, 0.5, 1.0),
                "terminal_shell" => c.terminal_shell = value.trim().to_string(),
                "dock_icon_size" => c.dock_icon_size = number(value, c.dock_icon_size, 24.0, 128.0),
                "dock_magnification" => c.dock_magnification = flag(value, c.dock_magnification),
                "dock_magnified_size" => c.dock_magnified_size = number(value, c.dock_magnified_size, 24.0, 160.0),
                "dock_corner_radius" => c.dock_corner_radius = number(value, c.dock_corner_radius, 0.0, 40.0),
                "dock_show_all_apps" => c.dock_show_all_apps = flag(value, c.dock_show_all_apps),
                "dock_running_dots" => c.dock_running_dots = flag(value, c.dock_running_dots),
                "dock_autohide" => c.dock_autohide = flag(value, c.dock_autohide),
                "stage_manager" => c.stage_manager = flag(value, c.stage_manager),
                "frosted_glass" => c.frosted_glass = flag(value, c.frosted_glass),
                "window_buttons" if matches!(value, "Left" | "Right") => c.window_buttons = value.to_string(),
                "weather_city" => c.weather_city = value.trim().to_string(),
                "weather_units" if matches!(value, "Auto" | "Metric" | "Imperial") => c.weather_units = value.to_string(),
                "bar_show_wifi" => c.bar_show_wifi = flag(value, c.bar_show_wifi),
                "bar_show_bluetooth" => c.bar_show_bluetooth = flag(value, c.bar_show_bluetooth),
                "bar_show_sound" => c.bar_show_sound = flag(value, c.bar_show_sound),
                "bar_show_disks" => c.bar_show_disks = flag(value, c.bar_show_disks),
                "bar_show_input" => c.bar_show_input = flag(value, c.bar_show_input),
                "bar_show_privacy" => c.bar_show_privacy = flag(value, c.bar_show_privacy),
                "search_files" => c.search_files = flag(value, c.search_files),
                "folders_first" => c.folders_first = flag(value, c.folders_first),
                "window_animations" => c.window_animations = flag(value, c.window_animations),
                "wallpaper_mode" if matches!(value, "Fixed" | "Dynamic" | "Slideshow") => c.wallpaper_mode = value.to_string(),
                "wallpaper_day" if !value.is_empty() => c.wallpaper_day = Some(expand_home(value)),
                "wallpaper_night" if !value.is_empty() => c.wallpaper_night = Some(expand_home(value)),
                "slideshow_folder" if !value.is_empty() => c.slideshow_folder = Some(expand_home(value)),
                "slideshow_minutes" => c.slideshow_minutes = value.parse().map(|v: f64| v.clamp(1.0, 1440.0)).unwrap_or(c.slideshow_minutes),
                "efficiency_mode" if matches!(value, "Auto" | "On" | "Off") => c.efficiency_mode = value.to_string(),
                "accent" if ACCENTS.iter().any(|(n, _)| n.eq_ignore_ascii_case(value)) => c.accent = ACCENTS.iter().find(|(n, _)| n.eq_ignore_ascii_case(value)).map(|(n, _)| n.to_string()).unwrap_or_default(),
                "shelf_enabled" => c.shelf_enabled = flag(value, c.shelf_enabled),
                "widgets_enabled" => c.widgets_enabled = flag(value, c.widgets_enabled),
                "shelf_edge_tab" => c.shelf_edge_tab = flag(value, c.shelf_edge_tab),
                "notification_banners" => c.notification_banners = flag(value, c.notification_banners),
                "focus_mode" => c.focus_mode = flag(value, c.focus_mode),
                "focus_until" => c.focus_until = value.parse().unwrap_or(0),
                "language" => c.language = value.to_string(),
                "welcome_done" => c.welcome_done = flag(value, c.welcome_done),
                k @ ("hot_corner_tl" | "hot_corner_tr" | "hot_corner_bl" | "hot_corner_br") => {
                    let at = ["hot_corner_tl", "hot_corner_tr", "hot_corner_bl", "hot_corner_br"].iter().position(|n| *n == k).unwrap_or(0);
                    if CORNER_ACTIONS.contains(&value) {
                        c.hot_corners[at] = value.to_string();
                    }
                }
                _ => {}
            }
        }
        if !dock_set || c.dock.is_empty() {
            c.dock = DEFAULT_DOCK.iter().map(|s| s.to_string()).collect();
        }
        // Magnified icons are never smaller than resting ones.
        c.dock_magnified_size = c.dock_magnified_size.max(c.dock_icon_size);
        c
    }

    /// Renders the config file text (every key, so the file documents the options).
    pub fn to_text(&self) -> String {
        let b = |v: bool| if v { "true" } else { "false" };
        let mut t = String::from("# PearUI configuration. Edited by Settings; safe to edit by hand.\n");
        t.push_str(&format!("theme = {}\n", self.theme.as_str()));
        if let Some(w) = &self.wallpaper {
            t.push_str(&format!("wallpaper = {}\n", w.display()));
        }
        t.push_str(&format!("icon_theme = {}\n", self.icon_theme));
        if !self.macicons_key.is_empty() {
            t.push_str(&format!("macicons_key = {}\n", self.macicons_key));
        }
        for (id, file) in &self.app_icons {
            t.push_str(&format!("appicon.{id} = {}\n", file.display()));
        }
        t.push_str(&format!("dock = {}\n\n", self.dock.join(", ")));
        t.push_str(&format!("clock_seconds = {}\nclock_date = {}\nclock_24h = {}\nclock_centered = {}\n", b(self.clock_seconds), b(self.clock_date), b(self.clock_24h), b(self.clock_centered)));
        t.push_str(&format!("battery_percent = {}\nshow_brightness = {}\nshow_notifications = {}\nshow_clipboard = {}\nbar_autohide = {}\n\n", b(self.battery_percent), b(self.show_brightness), b(self.show_notifications), b(self.show_clipboard), b(self.bar_autohide)));
        t.push_str(&format!("clipboard_history = {}\nclipboard_images = {}\n\n", b(self.clipboard_history), b(self.clipboard_images)));
        t.push_str(&format!("terminal_opacity = {}\nterminal_shell = {}\n\n", self.terminal_opacity, self.terminal_shell));
        t.push_str(&format!("dock_icon_size = {}\ndock_magnification = {}\ndock_magnified_size = {}\ndock_corner_radius = {}\ndock_show_all_apps = {}\ndock_running_dots = {}\ndock_autohide = {}\nstage_manager = {}\naccent = {}\nfrosted_glass = {}\nefficiency_mode = {}\nshelf_enabled = {}\nwidgets_enabled = {}\nshelf_edge_tab = {}\nnotification_banners = {}\nfocus_mode = {}\nfocus_until = {}\nhot_corner_tl = {}\nhot_corner_tr = {}\nhot_corner_bl = {}\nhot_corner_br = {}\nlanguage = {}\nwelcome_done = {}\n", self.dock_icon_size, b(self.dock_magnification), self.dock_magnified_size, self.dock_corner_radius, b(self.dock_show_all_apps), b(self.dock_running_dots), b(self.dock_autohide), b(self.stage_manager), self.accent, b(self.frosted_glass), self.efficiency_mode, b(self.shelf_enabled), b(self.widgets_enabled), b(self.shelf_edge_tab), b(self.notification_banners), b(self.focus_mode), self.focus_until, self.hot_corners[0], self.hot_corners[1], self.hot_corners[2], self.hot_corners[3], self.language, b(self.welcome_done)));
        t.push_str(&format!(
            "bar_show_wifi = {}\nbar_show_bluetooth = {}\nbar_show_sound = {}\nbar_show_disks = {}\nbar_show_input = {}\nbar_show_privacy = {}\nsearch_files = {}\nfolders_first = {}\nwindow_animations = {}\nwallpaper_mode = {}\nslideshow_minutes = {}\nweather_city = {}\nweather_units = {}\nwindow_buttons = {}\n",
            b(self.bar_show_wifi), b(self.bar_show_bluetooth), b(self.bar_show_sound), b(self.bar_show_disks), b(self.bar_show_input), b(self.bar_show_privacy),
            b(self.search_files), b(self.folders_first), b(self.window_animations), self.wallpaper_mode, self.slideshow_minutes, self.weather_city, self.weather_units, self.window_buttons
        ));
        for (key, value) in [("wallpaper_day", &self.wallpaper_day), ("wallpaper_night", &self.wallpaper_night), ("slideshow_folder", &self.slideshow_folder)] {
            if let Some(p) = value {
                t.push_str(&format!("{key} = {}\n", p.display()));
            }
        }
        t
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Write then rename, so a program reloading the file never reads half of it.
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(tmp, path)
    }
}

/// Holds an exclusive lock for as long as the returned file is alive, so a program can refuse to
/// run twice (a second bar, a second Dock). `None` means another copy already runs.
pub fn single_instance(name: &str) -> Option<std::fs::File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(dir.join(format!("pear-{name}.lock"))).ok()?;
    file.try_lock().ok().map(|_| file)
}

/// For programs that open and close with the same shortcut (search, All Apps): the first run takes
/// the lock and returns it; running again while it is open asks the first copy to quit and returns
/// `None`, so the shortcut toggles.
pub fn toggle_instance(name: &str) -> Option<std::fs::File> {
    use std::io::{Read, Seek, Write};
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("pear-{name}.toggle"));
    let mut file = std::fs::OpenOptions::new().create(true).read(true).write(true).truncate(false).open(&path).ok()?;
    if file.try_lock().is_ok() {
        let _ = file.set_len(0);
        let _ = file.rewind();
        let _ = write!(file, "{}", std::process::id());
        return Some(file);
    }
    // Someone holds it: read their process id and ask them to quit.
    let mut pid = String::new();
    let _ = file.read_to_string(&mut pid);
    if let Ok(pid) = pid.trim().parse::<u32>() {
        let _ = std::process::Command::new("kill").arg(pid.to_string()).status();
    }
    None
}

/// What the About pages show about the machine.
pub struct SystemInfo {
    pub os: String,
    pub kernel: String,
    pub memory: String,
}

pub fn system_info() -> SystemInfo {
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        .unwrap_or_else(|| "Linux".into());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().to_string();
    let memory = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemTotal:").map(|v| v.trim().to_string())))
        .and_then(|kb| kb.trim_end_matches("kB").trim().parse::<f64>().ok())
        .map(|kb| format!("{:.1} GB", kb / 1024.0 / 1024.0))
        .unwrap_or_else(|| "unknown".into());
    SystemInfo { os, kernel, memory }
}

/// Finds a bundled asset (icon, font) by its path under `assets/`, e.g. `icons/bin.png`.
///
/// Looked up, in order: `$PEAR_ASSETS`, `assets/` next to the source tree (development builds run from
/// `target/debug`), then the system install locations.
pub fn asset(relative: impl AsRef<Path>) -> Option<PathBuf> {
    let relative = relative.as_ref();
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os("PEAR_ASSETS") {
        roots.push(PathBuf::from(dir));
    }
    if let Ok(exe) = std::env::current_exe() {
        for up in 0..4 {
            if let Some(dir) = exe.ancestors().nth(up + 1) {
                roots.push(dir.join("assets"));
            }
        }
    }
    roots.push(PathBuf::from("/usr/local/share/pearui/assets"));
    roots.push(PathBuf::from("/usr/share/pearui/assets"));
    roots.into_iter().map(|r| r.join(relative)).find(|p| p.exists())
}

/// Starts another PearUI program (`pear-launcher`, ...) from next to the running executable,
/// falling back to `$PATH`. Failures are logged, never fatal.
pub fn spawn_sibling(name: &str) {
    let sibling = std::env::current_exe().ok().map(|exe| exe.with_file_name(name)).filter(|p| p.exists());
    let program = sibling.unwrap_or_else(|| PathBuf::from(name));
    if let Err(e) = std::process::Command::new(&program).spawn() {
        eprintln!("pear: could not start {}: {e}", program.display());
    }
}

/// Like [`spawn_sibling`], with arguments.
pub fn spawn_sibling_with(name: &str, args: &[&str]) {
    let sibling = std::env::current_exe().ok().map(|exe| exe.with_file_name(name)).filter(|p| p.exists());
    let program = sibling.unwrap_or_else(|| PathBuf::from(name));
    if let Err(e) = std::process::Command::new(&program).args(args).spawn() {
        eprintln!("pear: could not start {}: {e}", program.display());
    }
}

fn expand_home(value: &str) -> PathBuf {
    match (value.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(value),
    }
}

/// Icon themes installed on this computer: the folders under the usual icons directories that hold icons
/// (an `index.theme` listing directories), without the fallback `hicolor` and cursor-only themes. Sorted by name.
pub fn icon_themes() -> Vec<String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let roots = [PathBuf::from("/usr/share/icons"), PathBuf::from("/usr/local/share/icons"), home.join(".local/share/icons"), home.join(".icons")];
    let mut names: Vec<String> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(index) = std::fs::read_to_string(e.path().join("index.theme")) else { continue };
            if name == "hicolor" || name == "default" || !index.lines().any(|l| l.trim_start().starts_with("Directories=")) {
                continue;
            }
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// An icon pack that can be installed from the internet: macOS-like and other sets (all of them put a folder in
/// `~/.local/share/icons`, which then shows up in the icon theme lists).
pub struct IconPack {
    pub name: &'static str,
    pub about: &'static str,
    /// What the installed theme folders start with.
    pub prefix: &'static str,
    /// The shell command that installs it (run in Terminal, so progress and errors can be seen).
    pub command: &'static str,
}

macro_rules! from_git {
    ($repo:literal) => {
        concat!("rm -rf /tmp/pearui-icons && git clone --depth 1 https://github.com/", $repo, " /tmp/pearui-icons && /tmp/pearui-icons/install.sh -d \"$HOME/.local/share/icons\" && rm -rf /tmp/pearui-icons && echo && echo 'Done. Choose it in Settings, Dock, Icon pack.'")
    };
}

pub const ICON_PACKS: [IconPack; 10] = [
    IconPack { name: "WhiteSur", about: "The macOS Big Sur look (about 100 MB)", prefix: "WhiteSur", command: from_git!("vinceliuice/WhiteSur-icon-theme") },
    IconPack { name: "McMojave Circle", about: "Round macOS Mojave style icons", prefix: "McMojave-circle", command: from_git!("vinceliuice/McMojave-circle") },
    IconPack { name: "Tela", about: "Flat, colourful icons", prefix: "Tela", command: from_git!("vinceliuice/Tela-icon-theme") },
    IconPack { name: "Tela Circle", about: "Tela as round icons", prefix: "Tela-circle", command: from_git!("vinceliuice/Tela-circle-icon-theme") },
    IconPack { name: "Colloid", about: "Soft, rounded icons in the style of macOS", prefix: "Colloid", command: from_git!("vinceliuice/Colloid-icon-theme") },
    IconPack { name: "Qogir", about: "Clean, modern icons", prefix: "Qogir", command: from_git!("vinceliuice/Qogir-icon-theme") },
    IconPack { name: "Fluent", about: "Windows 11 Fluent style icons", prefix: "Fluent", command: from_git!("vinceliuice/Fluent-icon-theme") },
    IconPack { name: "Vimix", about: "Flat, material-like icons", prefix: "Vimix", command: from_git!("vinceliuice/Vimix-icon-theme") },
    IconPack { name: "Reversal", about: "Colourful rounded icons", prefix: "Reversal", command: from_git!("yeyushengfan258/Reversal-icon-theme") },
    IconPack { name: "Papirus", about: "A large, popular, colourful set", prefix: "Papirus", command: "wget -qO- https://git.io/papirus-icon-theme-install | env DESTDIR=\"$HOME/.local/share/icons\" sh && echo && echo 'Done. Choose it in Settings, Dock, Icon pack.'" },
];

/// The installed theme that belongs to this pack (the plain one before its -dark, -light variants), if any.
pub fn icon_pack_theme(pack: &IconPack, installed: &[String]) -> Option<String> {
    let p = pack.prefix.to_lowercase();
    let mut matching: Vec<&String> = installed.iter().filter(|t| t.to_lowercase() == p || t.to_lowercase().starts_with(&format!("{p}-")) || t.to_lowercase().starts_with(&p)).collect();
    matching.sort_by_key(|t| (t.to_lowercase() != p, t.len()));
    matching.first().map(|t| t.to_string())
}

/// Starts Terminal and runs `command` in it.
pub fn run_in_terminal(command: &str) {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = std::path::Path::new(&dir).join("pear");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("terminal-run"), command);
    }
    spawn_sibling("pear-terminal");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_theme_of_a_pack() {
        let installed = vec!["Adwaita".to_string(), "WhiteSur-dark".to_string(), "WhiteSur".to_string(), "Tela-circle-dark".to_string()];
        assert_eq!(icon_pack_theme(&ICON_PACKS[0], &installed).as_deref(), Some("WhiteSur"));
        assert_eq!(icon_pack_theme(&ICON_PACKS[3], &installed).as_deref(), Some("Tela-circle-dark"));
        assert_eq!(icon_pack_theme(&ICON_PACKS[7], &installed), None);
    }


    #[test]
    fn parses_keys_and_ignores_comments() {
        let c = Config::parse("# hi\nwallpaper = /a/b.jpg\ndock = a.desktop, b.desktop ,\nbogus\n");
        assert_eq!(c.wallpaper.unwrap().to_str().unwrap(), "/a/b.jpg");
        assert_eq!(c.dock, vec!["a.desktop", "b.desktop"]);
    }

    #[test]
    fn empty_config_gets_defaults() {
        let c = Config::parse("");
        assert_eq!(c, Config::default());
        assert!(c.wallpaper.is_none());
        assert!(c.dock.iter().any(|d| d == "org.pearui.terminal.desktop"));
    }

    #[test]
    fn round_trips_through_text() {
        let mut c = Config::default();
        c.wallpaper = Some(PathBuf::from("/a/b.jpg"));
        c.icon_theme = "WhiteSur".into();
        c.dock = vec!["x.desktop".into(), "y.desktop".into()];
        c.clock_seconds = true;
        c.clock_centered = true;
        c.clipboard_history = false;
        c.clipboard_images = true;
        c.terminal_opacity = 0.7;
        c.terminal_shell = "zsh".into();
        c.dock_icon_size = 64.0;
        c.dock_magnified_size = 100.0;
        assert_eq!(Config::parse(&c.to_text()), c);
    }

    #[test]
    fn numbers_are_clamped_and_magnified_not_smaller_than_resting() {
        let c = Config::parse("dock_icon_size = 500\ndock_magnified_size = 10\n");
        assert_eq!(c.dock_icon_size, 128.0);
        assert!(c.dock_magnified_size >= c.dock_icon_size);
    }

    #[test]
    fn save_writes_a_file_that_loads_back() {
        let dir = std::env::temp_dir().join(format!("pear-test-{}", std::process::id()));
        // SAFETY: this is the only test that touches the environment.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };
        let mut c = Config::default();
        c.clock_24h = true;
        c.dock_corner_radius = 7.0;
        c.save().expect("save");
        assert_eq!(Config::load(), c);
        assert!(!dir.join("pear").join("config.tmp").exists(), "temp file is renamed away");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn theme_parses_and_explicit_choices_are_not_system_dependent() {
        assert_eq!(Config::parse("theme = Light").theme, Theme::Light);
        assert_eq!(Config::parse("theme = dark").theme, Theme::Dark);
        assert_eq!(Config::parse("theme = purple").theme, Theme::System, "unknown names keep the default");
        assert!(!Theme::Light.is_dark());
        assert!(Theme::Dark.is_dark());
        let mut c = Config::default();
        c.theme = Theme::Light;
        assert_eq!(Config::parse(&c.to_text()).theme, Theme::Light);
    }

    #[test]
    fn bad_values_fall_back_to_defaults() {
        let c = Config::parse("clock_seconds = maybe\ndock_icon_size = big\n");
        assert_eq!(c.clock_seconds, Config::default().clock_seconds);
        assert_eq!(c.dock_icon_size, 48.0);
    }
}

/// The widgets on the desktop: what the Widgets section of Settings edits and `pear-widgets` shows.
pub mod widgets {
    use std::path::PathBuf;

    pub const KINDS: [&str; 11] = ["Clock", "Calendar", "Date", "Battery", "Stats", "Storage", "Uptime", "Weather", "Year", "Network", "SpeedTest"];

    /// One widget. `x` and `y` are its top-left corner as fractions of the screen; negative means "not placed yet".
    #[derive(Clone, Debug, PartialEq)]
    pub struct Placement {
        pub id: String,
        pub kind: String,
        pub size: String,
        pub x: f64,
        pub y: f64,
    }

    /// Both sizes are as wide as the Windows build's: small 170 x 170, medium 360 x 170.
    pub fn size_of(size: &str) -> (i32, i32) {
        if size == "Medium" { (360, 170) } else { (170, 170) }
    }

    pub fn file() -> PathBuf {
        crate::Config::path().with_file_name("widgets")
    }

    /// One line per widget: `kind TAB size TAB x TAB y TAB id`.
    pub fn parse(text: &str) -> Vec<Placement> {
        text.lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() < 5 || !KINDS.contains(&f[0]) {
                    return None;
                }
                Some(Placement {
                    kind: f[0].to_string(),
                    size: if f[1] == "Medium" { "Medium".into() } else { "Small".into() },
                    x: f[2].parse().unwrap_or(-1.0),
                    y: f[3].parse().unwrap_or(-1.0),
                    id: f[4].to_string(),
                })
            })
            .collect()
    }

    pub fn to_text(items: &[Placement]) -> String {
        items.iter().map(|p| format!("{}\t{}\t{:.5}\t{:.5}\t{}\n", p.kind, p.size, p.x, p.y, p.id)).collect()
    }

    pub fn load() -> Vec<Placement> {
        parse(&std::fs::read_to_string(file()).unwrap_or_default())
    }

    pub fn save(items: &[Placement]) {
        let path = file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, to_text(items)).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }

    /// Adds a widget that has no place yet; `pear-widgets` gives it the first free spot.
    pub fn add(kind: &str, size: &str) {
        let mut items = load();
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        items.push(Placement { id: format!("{nanos:x}"), kind: kind.to_string(), size: size.to_string(), x: -1.0, y: -1.0 });
        save(&items);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn round_trips() {
            let items = vec![
                Placement { id: "a1".into(), kind: "Clock".into(), size: "Medium".into(), x: 0.25, y: 0.5 },
                Placement { id: "b2".into(), kind: "Stats".into(), size: "Small".into(), x: -1.0, y: -1.0 },
            ];
            assert_eq!(parse(&to_text(&items)), items);
            assert!(parse("Nonsense\tSmall\t0\t0\tx\nbad line").is_empty());
        }
    }
}

/// Efficiency mode: while it is on, PearUI's programs check things less often (the Windows build's idea, on its own terms).
pub mod efficiency {
    use std::{cell::Cell, time::{Duration, Instant}};

    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }

    /// Is the battery low and not charging, or is power-saver on? (What "Auto" follows.)
    fn saver_on() -> bool {
        let profile = std::process::Command::new("powerprofilesctl").arg("get").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        if profile.as_deref() == Some("power-saver") {
            return true;
        }
        let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else { return false };
        for e in dir.flatten() {
            let read = |f: &str| std::fs::read_to_string(e.path().join(f)).unwrap_or_default().trim().to_string();
            if read("type") == "Battery" && read("status") == "Discharging" && read("capacity").parse::<u32>().is_ok_and(|c| c <= 20) {
                return true;
            }
        }
        false
    }

    /// The mode's answer, looked at most every five seconds.
    pub fn active() -> bool {
        if let Some((at, v)) = CACHE.with(Cell::get) {
            if at.elapsed() < Duration::from_secs(5) {
                return v;
            }
        }
        let mode = crate::Config::load().efficiency_mode;
        // A window in full screen (the compositor leaves a flag) counts as "on" unless the mode is Off.
        let fullscreen = std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| std::path::Path::new(&d).join("pear").join("fullscreen").exists());
        let v = match mode.as_str() {
            "On" => true,
            "Off" => false,
            _ => fullscreen || saver_on(),
        };
        CACHE.with(|c| c.set(Some((Instant::now(), v))));
        v
    }

    /// For a timer that fires often: true on the calls to skip while efficient (three in every four).
    pub fn skip(counter: &Cell<u32>) -> bool {
        if !active() {
            return false;
        }
        counter.set(counter.get().wrapping_add(1));
        counter.get() % 4 != 0
    }
}
