//! Keyboard shortcuts, the same set and the same names as the Windows build's Shortcuts: a table of
//! `Keys = action [argument]` lines. The defaults are below; `~/.config/pear/shortcuts` adds to them and
//! overrides them (`Win+Alt+Left = win-left`, `Ctrl+Alt+K = open firefox`, `Super+F2 = run notify-send hi`,
//! a line with no action, `Super+T =`, turns a default off). `Win`, `Super` and `Meta` are the same key.

use smithay::input::keyboard::{Keysym, ModifiersState, xkb};

/// The Windows build's defaults, plus what a Windows PC does with its own keys (Win+Arrows, Win+D...).
const DEFAULTS: &str = "
Super+S = search
Alt+Space = search
Super+T = terminal
Alt+Return = terminal
Alt+T = terminal
Super+Shift+V = clipboard
Super+Shift+Y = shelf
Super+E = explorer
Alt+F1 = allapps
Ctrl+Shift+Escape = taskmanager
Super+A = controlcenter
Super+N = notifications
Super+I = settings
Alt+Q = win-close
Alt+F4 = win-close
Alt+Z = restore
Super+Z = snap-layouts
Super+L = lock
Super+Tab = mission-control
Ctrl+Up = mission-control
F3 = mission-control
Super+Ctrl+Left = desktop-prev
Super+Ctrl+Right = desktop-next
Super+D = desktop
Super+M = desktop
Super+Left = win-left
Super+Right = win-right
Super+Up = win-max
Super+Down = win-restore
Super+Alt+Left = win-left
Super+Alt+Right = win-right
Super+Alt+Up = win-top
Super+Alt+Down = win-bottom
Super+Alt+Home = win-topleft
Super+Alt+Prior = win-topright
Super+Alt+End = win-bottomleft
Super+Alt+Next = win-bottomright
Super+Alt+C = win-center
Super+Shift+S = screenshot
Print = screenshot
Alt+Tab = next-app
Alt+Shift+Tab = previous-app
Alt+grave = next-window
Alt+Shift+grave = previous-window
Alt+Escape = quit-pearui
XF86AudioRaiseVolume = volume-up
XF86AudioLowerVolume = volume-down
XF86AudioMute = volume-mute
XF86AudioPlay = media-play
XF86AudioPause = media-play
XF86AudioNext = media-next
XF86AudioPrev = media-prev
XF86MonBrightnessUp = brightness-up
XF86MonBrightnessDown = brightness-down
";

#[derive(Clone, Debug)]
pub struct Binding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
    pub sym: Keysym,
    pub action: String,
    pub arg: String,
}

/// The shortcuts in force: defaults, then the user's lines, then the number keys (windows and desktops).
pub fn load() -> Vec<Binding> {
    let mut table: Vec<Binding> = Vec::new();
    let mut add = |spec: &str, action: &str, arg: &str| {
        let Some(mut b) = parse_keys(spec) else { return };
        // The same keys again replace the earlier line; an empty action removes it.
        table.retain(|o| !(o.ctrl == b.ctrl && o.alt == b.alt && o.shift == b.shift && o.logo == b.logo && o.sym == b.sym));
        if !action.is_empty() {
            b.action = action.to_string();
            b.arg = arg.to_string();
            table.push(b);
        }
    };
    let lines = |text: &str, add: &mut dyn FnMut(&str, &str, &str)| {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((keys, rest)) = line.split_once('=') else { continue };
            let rest = rest.trim();
            let (action, arg) = rest.split_once(char::is_whitespace).map(|(a, b)| (a, b.trim())).unwrap_or((rest, ""));
            add(keys.trim(), action, arg);
        }
    };
    lines(DEFAULTS, &mut add);
    // Alt+1 ... Alt+0: window N. Super+1 ... Super+0: desktop N. Super+Shift+1 ... 0: move the window there.
    // (Added before the user's lines, so the user's own keys win.)
    for i in 1..=10usize {
        let key = i % 10;
        add(&format!("Alt+{key}"), &format!("slot-{i}"), "");
        add(&format!("Super+{key}"), &format!("desktop-{i}"), "");
        add(&format!("Super+Shift+{key}"), &format!("movedesktop-{i}"), "");
    }
    if let Some(home) = std::env::var_os("HOME") {
        if let Ok(text) = std::fs::read_to_string(std::path::Path::new(&home).join(".config/pear/shortcuts")) {
            lines(&text, &mut add);
        }
    }
    table
}

fn parse_keys(spec: &str) -> Option<Binding> {
    let mut b = Binding { ctrl: false, alt: false, shift: false, logo: false, sym: Keysym::NoSymbol, action: String::new(), arg: String::new() };
    for part in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "win" | "super" | "meta" | "cmd" => b.logo = true,
            "ctrl" | "control" => b.ctrl = true,
            "alt" => b.alt = true,
            "shift" => b.shift = true,
            _ => {
                let name = match part.to_ascii_lowercase().as_str() {
                    "enter" => "Return".to_string(),
                    "esc" => "Escape".to_string(),
                    "backspace" => "BackSpace".to_string(),
                    "pageup" => "Prior".to_string(),
                    "pagedown" => "Next".to_string(),
                    "`" => "grave".to_string(),
                    "-" => "minus".to_string(),
                    "=" => "equal".to_string(),
                    "," => "comma".to_string(),
                    "." => "period".to_string(),
                    "/" => "slash".to_string(),
                    ";" => "semicolon".to_string(),
                    "[" => "bracketleft".to_string(),
                    "]" => "bracketright".to_string(),
                    "\\" => "backslash".to_string(),
                    "'" => "apostrophe".to_string(),
                    _ => part.to_string(),
                };
                let sym = xkb::keysym_from_name(&name, xkb::KEYSYM_CASE_INSENSITIVE);
                if sym == Keysym::NoSymbol || b.sym != Keysym::NoSymbol {
                    return None;
                }
                b.sym = sym;
            }
        }
    }
    (b.sym != Keysym::NoSymbol).then_some(b)
}

/// The binding for this key press, if any. `raw` is the key without Shift applied (so Shift+1 is still "1").
pub fn find<'a>(table: &'a [Binding], mods: &ModifiersState, raw: Keysym) -> Option<&'a Binding> {
    let lower = |s: Keysym| char::from_u32(xkb::keysym_to_utf32(s)).filter(|c| *c != '\0').map(|c| c.to_ascii_lowercase());
    table.iter().find(|b| {
        b.ctrl == mods.ctrl
            && b.alt == mods.alt
            && b.shift == mods.shift
            && b.logo == mods.logo
            && (b.sym == raw || (lower(b.sym).is_some() && lower(b.sym) == lower(raw)))
    })
}
