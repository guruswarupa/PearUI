//! What the keyboard shortcuts do (see `keys.rs` for the table). The ids are the Windows build's
//! ShortcutActions: search, terminal, win-left, desktop, slot-3, desktop-2, run ...

use smithay::{
    desktop::{layer_map_for_output, space::SpaceElement},
    reexports::{wayland_server::Resource, wayland_protocols::xdg::shell::server::xdg_toplevel},
    utils::{IsAlive, Logical, Point, SERIAL_COUNTER},
};

use crate::{deco::TITLE_H, element::WindowElement, keys::Binding, state::PearWm};

fn app_id_of(w: &WindowElement) -> String {
    w.toplevel()
        .and_then(|top| {
            smithay::wayland::compositor::with_states(top.wl_surface(), |st| {
                st.data_map.get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()?.lock().ok()?.app_id.clone()
            })
        })
        .unwrap_or_default()
}

fn id_of(w: &WindowElement) -> u32 {
    w.toplevel().map(|t| crate::input::win_id(t.wl_surface())).unwrap_or(0)
}

/// Runs a shell command without waiting for it.
fn shell(command: &str) {
    if let Err(e) = std::process::Command::new("sh").arg("-c").arg(command).spawn() {
        tracing::warn!("failed to run {command}: {e}");
    }
}

/// Asks the menu bar to open one of its panels (clipboard, control, calendar, notifications).
fn open_panel(name: &str) {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = std::path::Path::new(&dir).join("pear");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("panel"), name);
    }
}

impl PearWm {
    /// The window that has the keyboard, if it is an ordinary window.
    pub fn focused_window(&self) -> Option<WindowElement> {
        let focused = self.seat.get_keyboard().and_then(|k| k.current_focus()).and_then(|surface| {
            self.space.elements().find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &surface)).cloned()
        });
        // A panel (the menu bar, the dock) may hold the keyboard: then it is the front window the bar is showing.
        focused.or_else(|| self.space.elements().rev().find(|w| w.is_ssd()).cloned())
    }

    pub fn run_binding(&mut self, b: &Binding) {
        let arg = b.arg.as_str();
        tracing::info!(target: "pear_wm", "shortcut: {} {}", b.action, arg);
        match b.action.as_str() {
            "search" => pear_core::spawn_sibling("pear-search"),
            "allapps" => pear_core::spawn_sibling("pear-launcher"),
            "terminal" => self.toggle_terminal(),
            "terminal-tab" => pear_core::spawn_sibling("pear-terminal"),
            "clipboard" => open_panel("clipboard"),
            "controlcenter" => open_panel("control"),
            "notifications" => open_panel("notifications"),
            "calendar" => open_panel("calendar"),
            "explorer" | "finder" => self.toggle_app("org.pearui.finder", "pear-finder"),
            "taskmanager" => self.toggle_app("org.pearui.activitymonitor", "pear-activity"),
            "settings" => pear_core::spawn_sibling_with("pear-system", &["settings"]),
            "restore" => self.restore_minimized(),
            "lock" => self.lock_screen(),
            "shelf" => pear_core::spawn_sibling_with("pear-shelf", &["--toggle"]),
            "mission-control" => pear_core::spawn_sibling("pear-mission"),
            "desktop-next" => self.step_desktop(true),
            "desktop-prev" => self.step_desktop(false),
            "snap-layouts" => self.snap_layouts_for_focused(),
            "quit-pearui" => self.loop_signal.stop(),
            "desktop" => self.show_desktop(),
            "win-close" => {
                if let Some(w) = self.focused_window() {
                    w.close();
                }
            }
            "win-min" => {
                if let Some(w) = self.focused_window() {
                    self.minimize(&w);
                }
            }
            "win-max" => {
                if let Some(w) = self.focused_window() {
                    self.toggle_maximize(&w);
                }
            }
            "win-restore" => {
                if let Some(w) = self.focused_window() {
                    if w.restore_point().is_some() {
                        self.toggle_maximize(&w);
                    } else {
                        self.minimize(&w);
                    }
                }
            }
            "win-left" => self.place(0.0, 0.0, 0.5, 1.0),
            "win-right" => self.place(0.5, 0.0, 0.5, 1.0),
            "win-top" => self.place(0.0, 0.0, 1.0, 0.5),
            "win-bottom" => self.place(0.0, 0.5, 1.0, 0.5),
            "win-topleft" => self.place(0.0, 0.0, 0.5, 0.5),
            "win-topright" => self.place(0.5, 0.0, 0.5, 0.5),
            "win-bottomleft" => self.place(0.0, 0.5, 0.5, 0.5),
            "win-bottomright" => self.place(0.5, 0.5, 0.5, 0.5),
            "win-center" => self.center(),
            "screenshot" => shell("mkdir -p \"$HOME/Pictures\"; f=\"$HOME/Pictures/Screenshot $(date +'%Y-%m-%d %H-%M-%S').png\"; grim -g \"$(slurp)\" \"$f\" && (wl-copy < \"$f\" 2>/dev/null; true)"),
            "volume-up" => shell("wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 5%+ || pactl set-sink-volume @DEFAULT_SINK@ +5%"),
            "volume-down" => shell("wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%- || pactl set-sink-volume @DEFAULT_SINK@ -5%"),
            "volume-mute" => shell("wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle || pactl set-sink-mute @DEFAULT_SINK@ toggle"),
            "media-play" => shell("playerctl play-pause"),
            "media-next" => shell("playerctl next"),
            "media-prev" => shell("playerctl previous"),
            "brightness-up" => shell("brightnessctl set 10%+"),
            "brightness-down" => shell("brightnessctl set 10%-"),
            "open" => shell(&format!("xdg-open {arg:?} || {arg}")),
            "run" => shell(arg),
            "raise" => self.run_or_raise(arg),
            "next-app" => self.switch_app(1),
            "previous-app" => self.switch_app(-1),
            "next-window" => self.switch_window(1),
            "previous-window" => self.switch_window(-1),
            other => {
                if let Some(n) = other.strip_prefix("slot-").and_then(|n| n.parse::<usize>().ok()) {
                    self.focus_slot(n);
                } else if let Some(n) = other.strip_prefix("movedesktop-").and_then(|n| n.parse::<usize>().ok()) {
                    self.move_to_desktop(n);
                } else if let Some(n) = other.strip_prefix("desktop-").and_then(|n| n.parse::<usize>().ok()) {
                    self.go_desktop(n);
                } else {
                    tracing::warn!("unknown shortcut action {other}");
                }
            }
        }
        self.needs_redraw = true;
    }

    /// Puts the window in front into part of the free area of the screen (fractions of it), like Win+Left.
    fn place(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let Some(window) = self.focused_window() else { return };
        let Some(top) = window.toplevel().cloned() else { return };
        let Some(output) = self.space.outputs().next().cloned() else { return };
        let zone = layer_map_for_output(&output).non_exclusive_zone();
        if window.restore_point().is_none() {
            let here = self.space.element_location(&window).unwrap_or_default();
            window.set_restore_point(Some((here, window.client_geometry().size)));
        }
        let loc: Point<i32, Logical> = (zone.loc.x + (zone.size.w as f64 * x).round() as i32, zone.loc.y + (zone.size.h as f64 * y).round() as i32).into();
        let size = ((zone.size.w as f64 * w).round() as i32, ((zone.size.h as f64 * h).round() as i32 - TITLE_H).max(100));
        top.with_pending_state(|s| {
            s.states.unset(xdg_toplevel::State::Maximized);
            s.size = Some(size.into());
        });
        top.send_pending_configure();
        self.space.map_element(window, loc, true);
    }

    /// Centres the window in the free area of the screen.
    fn center(&mut self) {
        let Some(window) = self.focused_window() else { return };
        let Some(output) = self.space.outputs().next().cloned() else { return };
        let zone = layer_map_for_output(&output).non_exclusive_zone();
        let size = window.geometry().size;
        let loc: Point<i32, Logical> = (zone.loc.x + (zone.size.w - size.w) / 2, zone.loc.y + (zone.size.h - size.h).max(0) / 2).into();
        self.space.map_element(window, loc, true);
    }

    /// Win+D: hide every window; again, and they come back.
    fn show_desktop(&mut self) {
        let shown: Vec<WindowElement> = self.space.elements().cloned().collect();
        if shown.is_empty() {
            while !self.minimized.is_empty() {
                self.restore_minimized();
            }
            return;
        }
        for w in shown {
            let at = self.space.element_location(&w).unwrap_or_default();
            self.space.unmap_elem(&w);
            self.minimized.push((w, at));
        }
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        }
        self.refresh_pointer_focus();
    }

    /// Brings a window to the front and gives it the keyboard.
    fn bring_to_front(&mut self, window: &WindowElement) {
        let id = id_of(window);
        self.focus_window_id(id);
    }

    /// One window per app, most recently used first (what Alt+Tab steps through). Hidden apps follow.
    fn app_list(&self) -> Vec<WindowElement> {
        let mut seen: Vec<String> = Vec::new();
        let mut list = Vec::new();
        let visible = self.space.elements().rev().cloned();
        let hidden = self.minimized.iter().rev().map(|(w, _)| w.clone()).filter(|w| w.alive());
        for w in visible.chain(hidden) {
            let app = app_id_of(&w);
            if app.is_empty() || seen.contains(&app) {
                continue;
            }
            seen.push(app);
            list.push(w);
        }
        list
    }

    /// Alt+Tab: the next app (a tap goes to the one used before; holding Alt and pressing Tab again goes on).
    fn switch_app(&mut self, step: isize) {
        let (list, idx) = match self.switcher.take() {
            Some((list, idx)) => (list, idx),
            None => {
                let list = self.app_list();
                if list.len() < 2 {
                    return;
                }
                (list, 0)
            }
        };
        let idx = (idx as isize + step).rem_euclid(list.len() as isize) as usize;
        let target = list[idx].clone();
        self.switcher = Some((list, idx));
        self.bring_to_front(&target);
    }

    /// Alt+`: the next window of the same app.
    fn switch_window(&mut self, step: isize) {
        let (list, idx) = match self.switcher.take() {
            Some((list, idx)) => (list, idx),
            None => {
                let Some(current) = self.focused_window() else { return };
                let app = app_id_of(&current);
                let list: Vec<WindowElement> = self
                    .space
                    .elements()
                    .rev()
                    .cloned()
                    .chain(self.minimized.iter().rev().map(|(w, _)| w.clone()))
                    .filter(|w| w.alive() && app_id_of(w) == app)
                    .collect();
                if list.len() < 2 {
                    return;
                }
                (list, 0)
            }
        };
        let idx = (idx as isize + step).rem_euclid(list.len() as isize) as usize;
        let target = list[idx].clone();
        self.switcher = Some((list, idx));
        self.bring_to_front(&target);
    }

    /// Alt+1 ... Alt+0: the Nth window of this desktop (in the order they were opened).
    fn focus_slot(&mut self, n: usize) {
        let mut all: Vec<WindowElement> = self.space.elements().cloned().chain(self.minimized.iter().map(|(w, _)| w.clone())).filter(|w| w.alive()).collect();
        all.sort_by_key(id_of);
        if let Some(window) = all.get(n.wrapping_sub(1)).cloned() {
            self.bring_to_front(&window);
        }
    }

    /// "Run or raise": go to a running app whose id contains `app`, or start it.
    fn run_or_raise(&mut self, app: &str) {
        let wanted = app.trim().trim_end_matches(".desktop").to_lowercase();
        if wanted.is_empty() {
            return;
        }
        let found = self
            .space
            .elements()
            .cloned()
            .chain(self.minimized.iter().map(|(w, _)| w.clone()))
            .find(|w| w.alive() && app_id_of(w).to_lowercase().contains(&wanted));
        match found {
            Some(w) => self.bring_to_front(&w),
            None => shell(&format!("gtk-launch {app:?} || {app}")),
        }
    }

    // ---------- virtual desktops ----------

    /// Win+1 ... Win+0: show desktop N. The windows of the others are kept aside until you go back.
    pub fn go_desktop(&mut self, n: usize) {
        if n == self.desktop || n == 0 || n > 10 {
            return;
        }
        self.parked.retain(|(w, _, _)| w.alive());
        let here: Vec<WindowElement> = self.space.elements().cloned().collect();
        for w in here {
            let at = self.space.element_location(&w).unwrap_or_default();
            self.space.unmap_elem(&w);
            self.parked.push((w, at, self.desktop));
        }
        self.desktop = n;
        let mut i = 0;
        while i < self.parked.len() {
            if self.parked[i].2 == n {
                let (w, at, _) = self.parked.remove(i);
                self.space.map_element(w, at, false);
            } else {
                i += 1;
            }
        }
        self.focus_top();
    }

    /// How many desktops are in use: the one shown, and any that has a window.
    pub fn desktop_count(&self) -> usize {
        self.parked.iter().map(|(_, _, n)| *n).chain(std::iter::once(self.desktop)).max().unwrap_or(1)
    }

    /// Ctrl+Win+Left / Right: the neighbouring desktop (the one after the last in use is a new, empty one).
    pub fn step_desktop(&mut self, forward: bool) {
        let count = self.desktop_count();
        let n = if forward { (self.desktop + 1).min((count + 1).min(10)) } else { self.desktop.saturating_sub(1).max(1) };
        self.go_desktop(n);
    }

    /// Sends the window with this id (wherever it is) to desktop N.
    pub fn move_window_id_to_desktop(&mut self, id: u32, n: usize) {
        use smithay::reexports::wayland_server::Resource;
        if n == 0 || n > 10 {
            return;
        }
        let hit = |w: &WindowElement| w.toplevel().is_some_and(|t| crate::input::win_id(t.wl_surface()) == id);
        // on a desktop now parked: just re-label (or bring it here)
        if let Some(i) = self.parked.iter().position(|(w, _, _)| hit(w)) {
            if n == self.desktop {
                let (w, at, _) = self.parked.remove(i);
                self.space.map_element(w, at, false);
            } else {
                self.parked[i].2 = n;
            }
            self.needs_redraw = true;
            return;
        }
        if n == self.desktop {
            return;
        }
        let found = self.space.elements().find(|w| hit(w)).cloned();
        if let Some(w) = found {
            let at = self.space.element_location(&w).unwrap_or_default();
            self.space.unmap_elem(&w);
            self.parked.push((w, at, n));
        } else if let Some(i) = self.minimized.iter().position(|(w, _)| hit(w)) {
            let (w, at) = self.minimized.remove(i);
            self.parked.push((w, at, n));
        }
        self.focus_top();
    }

    /// Win+Shift+1 ... 0: send the window in front to desktop N.
    pub fn move_to_desktop(&mut self, n: usize) {
        if n == self.desktop || n == 0 || n > 10 {
            return;
        }
        let Some(w) = self.focused_window() else { return };
        let at = self.space.element_location(&w).unwrap_or_default();
        self.space.unmap_elem(&w);
        self.parked.push((w, at, n));
        self.focus_top();
    }

    fn focus_top(&mut self) {
        let top = self.space.elements().last().and_then(|w| w.toplevel().map(|t| t.wl_surface().clone()));
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, top, SERIAL_COUNTER.next_serial());
        }
        self.needs_redraw = true;
        self.refresh_pointer_focus();
    }
}
