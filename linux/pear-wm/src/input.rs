use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent, KeyState,
        KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    },
    desktop::layer_map_for_output,
    input::{
        keyboard::{FilterResult, Keysym},
        pointer::{AxisFrame, ButtonEvent, Focus, GrabStartData, MotionEvent},
    },
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, SERIAL_COUNTER, Serial},
    wayland::shell::wlr_layer::Layer,
};

use std::time::{Duration, Instant};

use crate::{
    deco::{self, Light, TITLE_H},
    element::WindowElement,
    grabs::{GrabKind, WindowGrab},
    state::PearWm,
};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

thread_local! {
    static CLIENTS: std::cell::RefCell<std::collections::HashMap<smithay::reexports::wayland_server::backend::ClientId, u32>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// A window's number in the list the Dock and the Stage Manager strip read. Wayland object numbers are only unique
/// per program (two programs can both have a "surface 16"), so the program's own number goes in front.
pub fn win_id(surface: &WlSurface) -> u32 {
    use smithay::reexports::wayland_server::Resource;
    let client = surface.client().map(|c| c.id());
    let n = client
        .map(|c| {
            CLIENTS.with(|m| {
                let mut m = m.borrow_mut();
                let next = m.len() as u32 + 1;
                *m.entry(c).or_insert(next)
            })
        })
        .unwrap_or(0);
    (n << 20) | (surface.id().protocol_id() & 0xF_FFFF)
}

/// Things a hotkey can ask the compositor to do.
pub enum Action {
    Spawn(&'static str),
    /// Start one of PearUI's own programs from next to this executable.
    SpawnPear(&'static str),
    /// Start one of PearUI's own programs with arguments.
    SpawnPearWith(&'static str, &'static [&'static str]),
    CloseFocused,
    RestoreMinimized,
    Quit,
    ToggleTerminal,
}

impl PearWm {
    /// Tells the Dock which windows exist: one line per window, `id TAB app_id TAB minimized TAB focused TAB title`,
    /// written to `$XDG_RUNTIME_DIR/pear/windows` whenever it changes.
    pub fn publish_windows(&mut self) {
        let active = self.active_toplevel.clone();
        let mut lines: Vec<String> = Vec::new();
        let mut add = |w: &WindowElement, minimized: bool| {
            let Some(top) = w.toplevel() else { return };
            let surface = top.wl_surface();
            let (app_id, title) = smithay::wayland::compositor::with_states(surface, |st| {
                let d = st.data_map.get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>().unwrap().lock().unwrap();
                (d.app_id.clone().unwrap_or_default(), d.title.clone().unwrap_or_default())
            });
            if app_id.is_empty() && title.is_empty() {
                return;
            }
            let focused = !minimized && active.as_ref() == Some(surface);
            use smithay::reexports::wayland_server::Resource;
            let clean = |t: String| t.replace(['\t', '\n'], " ");
            let id = crate::input::win_id(surface);
            let state = if minimized && self.tucked.contains(&id) { 2 } else { minimized as u8 };
            lines.push(format!("{}\t{}\t{}\t{}\t{}", id, clean(app_id), state, focused as u8, clean(title)));
        };
        for w in self.space.elements() {
            add(w, false);
        }
        for (w, _) in &self.minimized {
            if smithay::utils::IsAlive::alive(w) {
                add(w, true);
            }
        }
        let text = lines.join("\n");
        if text == self.published_windows {
            return;
        }
        self.published_windows = text.clone();
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let dir = std::path::Path::new(&dir).join("pear");
            let _ = std::fs::create_dir_all(&dir);
            let tmp = dir.join("windows.tmp");
            if std::fs::write(&tmp, &text).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join("windows"));
            }
        }
    }

    /// Tells Mission Control about the virtual desktops: `current TAB n`, then one line per window,
    /// `id TAB desktop TAB minimized TAB app_id TAB title`, in `$XDG_RUNTIME_DIR/pear/desktops`.
    pub fn publish_desktops(&mut self) {
        use smithay::reexports::wayland_server::Resource;
        let mut lines = vec![format!("current\t{}", self.desktop)];
        let clean = |t: String| t.replace(['\t', '\n'], " ");
        let mut add = |w: &WindowElement, desktop: usize, minimized: bool| {
            let Some(top) = w.toplevel() else { return };
            if !smithay::utils::IsAlive::alive(w) {
                return;
            }
            let (app_id, title) = smithay::wayland::compositor::with_states(top.wl_surface(), |st| {
                let d = st.data_map.get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>().unwrap().lock().unwrap();
                (d.app_id.clone().unwrap_or_default(), d.title.clone().unwrap_or_default())
            });
            if app_id.is_empty() && title.is_empty() {
                return;
            }
            lines.push(format!("{}\t{}\t{}\t{}\t{}", crate::input::win_id(top.wl_surface()), desktop, minimized as u8, clean(app_id), clean(title)));
        };
        let here = self.desktop;
        for w in self.space.elements() {
            add(w, here, false);
        }
        for (w, _) in &self.minimized {
            add(w, here, true);
        }
        for (w, _, n) in &self.parked {
            add(w, *n, false);
        }
        // Efficiency mode also follows a window in full screen (a game, a film): everything else keeps quiet.
        let fullscreen = self.space.elements().any(|w| w.toplevel().is_some_and(|t| t.with_pending_state(|s| s.states.contains(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Fullscreen))));
        if fullscreen != self.fullscreen_flag {
            self.fullscreen_flag = fullscreen;
            if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
                let file = std::path::Path::new(&dir).join("pear").join("fullscreen");
                if fullscreen {
                    let _ = std::fs::write(file, "1");
                } else {
                    let _ = std::fs::remove_file(file);
                }
            }
        }
        let text = lines.join("\n");
        if text == self.published_desktops {
            return;
        }
        self.published_desktops = text.clone();
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let dir = std::path::Path::new(&dir).join("pear");
            let _ = std::fs::create_dir_all(&dir);
            let tmp = dir.join("desktops.tmp");
            if std::fs::write(&tmp, &text).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join("desktops"));
            }
        }
    }

    /// Brings the window with this id (from `publish_windows`) to the front, un-minimizing it first.
    pub fn focus_window_id(&mut self, id: u32) {
        // A click on a card in the strip brings that app on stage and the strip goes back.
        if self.tucked.contains(&id) {
            self.set_stage_reveal(false);
            self.stage_edge_since = None;
        }
        use smithay::reexports::wayland_server::Resource;
        let matches = |w: &WindowElement| w.toplevel().is_some_and(|t| crate::input::win_id(t.wl_surface()) == id);
        if let Some(i) = self.minimized.iter().position(|(w, _)| matches(w)) {
            let (window, at) = self.minimized.remove(i);
            let was_tucked = self.tucked.contains(&id);
            self.untuck(id);
            // Out of the Dock icon with the genie (Stage Manager's tucked windows just come back).
            if !was_tucked && self.genie_restore(&window, at) {
                return;
            }
            self.space.map_element(window.clone(), at, true);
        }
        let Some(window) = self.space.elements().find(|w| matches(w)).cloned() else { return };
        self.space.raise_element(&window, true);
        if let (Some(top), Some(keyboard)) = (window.toplevel(), self.seat.get_keyboard()) {
            keyboard.set_focus(self, Some(top.wl_surface().clone()), SERIAL_COUNTER.next_serial());
        }
        self.needs_redraw = true;
        self.refresh_pointer_focus();
    }

    /// Runs one command the bar left in `$XDG_RUNTIME_DIR/pear/cmd` (close, minimize, zoom) on the focused window.
    pub fn run_commands(&mut self) {
        let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else { return };
        let path = std::path::Path::new(&dir).join("pear").join("cmd");
        let Ok(cmd) = std::fs::read_to_string(&path) else { return };
        let _ = std::fs::remove_file(&path);
        if cmd.trim() == "quit" {
            self.loop_signal.stop();
            return;
        }
        if cmd.trim() == "lock" {
            self.lock_screen();
            return;
        }
        if cmd.trim() == "unlock" {
            self.unlock_screen();
            return;
        }
        // Locked: nothing but unlocking is listened to.
        if self.locked {
            return;
        }
        // `thumb 12 14`: write a small picture of each of those windows for the Dock's previews.
        if let Some(ids) = cmd.trim().strip_prefix("thumb ") {
            use smithay::reexports::wayland_server::Resource;
            if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
                let dir = std::path::Path::new(&dir).join("pear").join("thumbs");
                let _ = std::fs::create_dir_all(&dir);
                for id in ids.split_whitespace().filter_map(|n| n.parse::<u32>().ok()) {
                    let hit = |w: &WindowElement| w.toplevel().is_some_and(|t| crate::input::win_id(t.wl_surface()) == id);
                    let found = self.space.elements().find(|w| hit(w)).cloned().or_else(|| self.minimized.iter().find(|(w, _)| hit(w)).map(|(w, _)| w.clone()));
                    let Some((w, h, rgb)) = found.and_then(|window| window.thumbnail(280, 180)) else { continue };
                    let mut file = format!("P6\n{w} {h}\n255\n").into_bytes();
                    file.extend_from_slice(&rgb);
                    let tmp = dir.join(format!("{id}.tmp"));
                    if std::fs::write(&tmp, &file).is_ok() {
                        let _ = std::fs::rename(&tmp, dir.join(format!("{id}.ppm")));
                    }
                }
            }
            return;
        }
        // `close 12 14`: ask those windows to close (the Dock's close buttons).
        if let Some(ids) = cmd.trim().strip_prefix("close ") {
            use smithay::reexports::wayland_server::Resource;
            for id in ids.split_whitespace().filter_map(|n| n.parse::<u32>().ok()) {
                let hit = |w: &WindowElement| w.toplevel().is_some_and(|t| crate::input::win_id(t.wl_surface()) == id);
                let found = self.space.elements().find(|w| hit(w)).cloned().or_else(|| self.minimized.iter().find(|(w, _)| hit(w)).map(|(w, _)| w.clone()));
                if let Some(window) = found {
                    window.close();
                }
            }
            self.needs_redraw = true;
            return;
        }
        // `open 12`: show that window in full (the Dock's previews): bring it back, to the front, and zoom it.
        if let Some(id) = cmd.trim().strip_prefix("open ").and_then(|n| n.trim().parse::<u32>().ok()) {
            use smithay::reexports::wayland_server::Resource;
            self.focus_window_id(id);
            let found = self.space.elements().find(|w| w.toplevel().is_some_and(|t| crate::input::win_id(t.wl_surface()) == id)).cloned();
            if let Some(window) = found {
                if window.restore_point().is_none() {
                    self.toggle_maximize(&window);
                }
            }
            return;
        }
        // `dragwindow`: the menu bar was pressed on a blank spot while the button is held down: move the window in front with it.
        if cmd.trim() == "dragwindow" {
            if let Some(window) = self.focused_window() {
                let pointer = self.seat.get_pointer().unwrap();
                // Only while the button is still down: a drag that started after the release would never end.
                if self.left_down {
                    let serial = SERIAL_COUNTER.next_serial();
                    let here = pointer.current_location();
                    // A maximized window comes down to its old size under the pointer, as it does when its title bar is dragged.
                    if let Some((_, size)) = window.restore_point() {
                        self.toggle_maximize(&window);
                        let at: Point<i32, Logical> = ((here.x as i32 - size.w / 2).max(0), (here.y as i32).max(28)).into();
                        self.space.map_element(window.clone(), at, true);
                    }
                    if let Some(initial_location) = self.space.element_location(&window) {
                        self.space.raise_element(&window, true);
                        self.begin_grab(window, GrabKind::Move { initial_location }, BTN_LEFT, serial);
                    }
                }
            }
            return;
        }
        // `snap 12 0 0 0.5 1`: put that window into that part of the free area of the screen (the layouts flyout).
        if let Some(rest) = cmd.trim().strip_prefix("snap ") {
            let f: Vec<&str> = rest.split_whitespace().collect();
            if let [id, x, y, w, h] = f[..] {
                if let (Ok(id), Ok(x), Ok(y), Ok(w), Ok(h)) = (id.parse::<u32>(), x.parse::<f64>(), y.parse::<f64>(), w.parse::<f64>(), h.parse::<f64>()) {
                    let found = self.space.elements().find(|win| win.toplevel().is_some_and(|t| crate::input::win_id(t.wl_surface()) == id)).cloned();
                    if let Some(window) = found {
                        let rect = self.zone_rect((x, y, w, h));
                        self.place_rect(&window, rect, true);
                        self.space.raise_element(&window, true);
                        if let (Some(top), Some(kb)) = (window.toplevel(), self.seat.get_keyboard()) {
                            kb.set_focus(self, Some(top.wl_surface().clone()), SERIAL_COUNTER.next_serial());
                        }
                    }
                }
            }
            self.snap_flyout_shown = false;
            self.snap_hover = None;
            return;
        }
        // `key Ctrl+Shift+T`: type that shortcut into the window in front (the menu bar's menus).
        if let Some(chord) = cmd.trim().strip_prefix("key ") {
            self.send_chord(chord.trim());
            return;
        }
        // `desk 2`: show virtual desktop 2 (Mission Control). `movewin 12 3`: send window 12 to desktop 3.
        if let Some(n) = cmd.trim().strip_prefix("desk ").and_then(|n| n.trim().parse::<usize>().ok()) {
            self.go_desktop(n);
            return;
        }
        if let Some(rest) = cmd.trim().strip_prefix("movewin ") {
            let f: Vec<&str> = rest.split_whitespace().collect();
            if let [id, n] = f[..] {
                if let (Ok(id), Ok(n)) = (id.parse::<u32>(), n.parse::<usize>()) {
                    self.move_window_id_to_desktop(id, n);
                }
            }
            return;
        }
        // `minimize 12 14`: hide those windows (a click on an app's Dock icon while its window is in front).
        if let Some(ids) = cmd.trim().strip_prefix("minimize ") {
            for id in ids.split_whitespace().filter_map(|n| n.parse::<u32>().ok()) {
                let found = self.space.elements().find(|w| w.toplevel().is_some_and(|t| crate::input::win_id(t.wl_surface()) == id)).cloned();
                if let Some(window) = found {
                    self.minimize(&window);
                }
            }
            return;
        }
        if let Some(id) = cmd.trim().strip_prefix("focus ").and_then(|n| n.trim().parse::<u32>().ok()) {
            self.focus_window_id(id);
            return;
        }
        let Some(active) = self.active_toplevel.clone() else { return };
        let Some(window) = self.space.elements().find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &active)).cloned() else { return };
        match cmd.trim() {
            "close" => window.close(),
            "minimize" => self.minimize(&window),
            "zoom" => self.toggle_maximize(&window),
            _ => {}
        }
        self.needs_redraw = true;
    }
}

impl PearWm {
    /// Tells the bar which app has focus: writes "app_id<TAB>title" to `$XDG_RUNTIME_DIR/pear/focus`
    /// whenever it changes. An empty line means the desktop.
    pub fn publish_focus(&mut self) {
        let focus = self.seat.get_keyboard().and_then(|k| k.current_focus());
        let line = match &focus {
            None => String::new(),
            Some(surface) => {
                let found = self.space.elements().find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == surface)).cloned();
                match found {
                    Some(w) => {
                        let top = w.toplevel().unwrap();
                        self.active_toplevel = Some(top.wl_surface().clone());
                        smithay::wayland::compositor::with_states(top.wl_surface(), |st| {
                            let d = st.data_map.get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>().unwrap().lock().unwrap();
                            format!("{}\t{}", d.app_id.clone().unwrap_or_default(), d.title.clone().unwrap_or_default())
                        })
                    }
                    // A panel or launcher has focus: the app underneath stays the active one.
                    None => return,
                }
            }
        };
        // Stage Manager: the app in front stays, the rest are tucked away (also when a window's name only just arrived).
        self.apply_stage();
        if line == self.published_focus {
            return;
        }
        self.published_focus = line.clone();
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let dir = std::path::Path::new(&dir).join("pear");
            let _ = std::fs::create_dir_all(&dir);
            let tmp = dir.join("focus.tmp");
            if std::fs::write(&tmp, &line).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join("focus"));
            }
        }
    }
}

impl PearWm {
    pub fn run_action(&mut self, action: Action) {
        tracing::info!(target: "pear_wm", "hotkey: {}", match &action {
            Action::Spawn(c) => format!("spawn {c}"),
            Action::SpawnPear(c) => format!("spawn {c}"),
            Action::SpawnPearWith(c, _) => format!("spawn {c}"),
            Action::CloseFocused => "close focused".into(),
            Action::ToggleTerminal => "toggle terminal".into(),
            Action::RestoreMinimized => "restore minimized".into(),
            Action::Quit => "quit".into(),
        });
        match action {
            Action::Spawn(cmd) => {
                if let Err(e) = std::process::Command::new(cmd).spawn() {
                    tracing::warn!("failed to start {cmd}: {e}");
                }
            }
            Action::SpawnPear(name) => pear_core::spawn_sibling(name),
            Action::SpawnPearWith(name, args) => pear_core::spawn_sibling_with(name, args),
            Action::CloseFocused => {
                let focused = self.seat.get_keyboard().and_then(|k| k.current_focus());
                if let Some(window) = focused.and_then(|s| {
                    self.space.elements().find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &s)).cloned()
                }) {
                    window.close();
                }
            }
            Action::RestoreMinimized => self.restore_minimized(),
            Action::Quit => self.loop_signal.stop(),
            Action::ToggleTerminal => self.toggle_terminal(),
        }
    }

    /// Start an interactive move/resize of `window` driven by the pointer.
    pub fn begin_grab(&mut self, window: WindowElement, kind: GrabKind, button: u32, serial: Serial) {
        tracing::info!(target: "pear_wm", "grab start: {}", match kind { GrabKind::Move { .. } => "move", GrabKind::Resize { .. } => "resize" });
        let pointer = self.seat.get_pointer().unwrap();
        let start_data = GrabStartData { focus: None, button, location: pointer.current_location() };
        pointer.set_grab(self, WindowGrab { start_data, window, kind, button }, serial, Focus::Clear);
    }

    /// Recomputes what is under the pointer and updates pointer focus, even though the pointer
    /// has not moved. Needed when a panel or window appears or vanishes under a stationary pointer:
    /// without it, the next click would still go to whatever had focus before.
    pub fn refresh_pointer_focus(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else { return };
        if pointer.is_grabbed() {
            return;
        }
        let location = pointer.current_location();
        let under = self.surface_under(location);
        let time = smithay::backend::input::InputTime::now();
        pointer.motion(self, under, &MotionEvent { location, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    /// Super+T: shows the terminal if it is hidden or behind other windows, hides it if it is in front, and
    /// starts it if it is not running. Its tabs keep running while it is hidden.
    pub fn toggle_terminal(&mut self) {
        self.toggle_app("org.pearui.terminal", "pear-terminal");
    }

    /// The same for any of PearUI's own apps (Super+E is Finder): show it, hide it when it is in front, start it when it is not running.
    pub fn toggle_app(&mut self, app: &str, program: &str) {
        #[allow(non_snake_case)]
        let TERMINAL: &str = app;
        let app_id = |w: &WindowElement| -> Option<String> {
            let top = w.toplevel()?;
            smithay::wayland::compositor::with_states(top.wl_surface(), |st| {
                st.data_map.get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()?.lock().ok()?.app_id.clone()
            })
        };
        // Hidden: bring it back.
        if let Some(i) = self.minimized.iter().position(|(w, _)| smithay::utils::IsAlive::alive(w) && app_id(w).as_deref() == Some(TERMINAL)) {
            let (window, at) = self.minimized.remove(i);
            // Stage Manager's tucked windows just come back; the others come out of the Dock icon with the genie.
            let tucked = window.toplevel().is_some_and(|t| self.tucked.contains(&crate::input::win_id(t.wl_surface())));
            if let Some(t) = window.toplevel() {
                self.untuck(crate::input::win_id(t.wl_surface()));
            }
            if !tucked && self.genie_restore(&window, at) {
                return;
            }
            self.space.map_element(window.clone(), at, true);
            if let (Some(top), Some(keyboard)) = (window.toplevel(), self.seat.get_keyboard()) {
                keyboard.set_focus(self, Some(top.wl_surface().clone()), SERIAL_COUNTER.next_serial());
            }
            self.needs_redraw = true;
            self.refresh_pointer_focus();
            return;
        }
        let shown = self.space.elements().find(|w| app_id(w).as_deref() == Some(TERMINAL)).cloned();
        match shown {
            Some(window) => {
                let surface = window.toplevel().map(|t| t.wl_surface().clone());
                let in_front = self.seat.get_keyboard().and_then(|k| k.current_focus()) == surface;
                if in_front {
                    self.minimize(&window);
                } else {
                    self.space.raise_element(&window, true);
                    if let Some(keyboard) = self.seat.get_keyboard() {
                        keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
                    }
                    self.needs_redraw = true;
                }
            }
            None => pear_core::spawn_sibling(program),
        }
    }

    /// Yellow light: hide the window (bring it back with Alt+Z), with the genie when it can.
    pub fn minimize(&mut self, window: &WindowElement) {
        if !self.genie_minimize(window) {
            self.minimize_now(window);
        }
    }

    pub fn minimize_now(&mut self, window: &WindowElement) {
        if let Some(top) = window.toplevel() {
            use smithay::reexports::wayland_server::Resource;
            self.untuck(crate::input::win_id(top.wl_surface()));
        }
        let at = self.space.element_location(window).unwrap_or_default();
        self.space.unmap_elem(window);
        self.minimized.push((window.clone(), at));
        let top = self.space.elements().last().and_then(|w| w.toplevel().map(|t| t.wl_surface().clone()));
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, top, SERIAL_COUNTER.next_serial());
        }
        self.needs_redraw = true;
        self.refresh_pointer_focus();
    }

    pub fn restore_minimized(&mut self) {
        while let Some((window, at)) = self.minimized.pop() {
            if smithay::utils::IsAlive::alive(&window) {
                if self.genie_restore(&window, at) {
                    break;
                }
                self.space.map_element(window.clone(), at, true);
                if let (Some(top), Some(keyboard)) = (window.toplevel(), self.seat.get_keyboard()) {
                    keyboard.set_focus(self, Some(top.wl_surface().clone()), SERIAL_COUNTER.next_serial());
                }
                self.needs_redraw = true;
                break;
            }
        }
    }

    /// Green light: fill the free area of the screen, or go back to the old size and place.
    pub fn toggle_maximize(&mut self, window: &WindowElement) {
        let Some(top) = window.toplevel().cloned() else { return };
        match window.restore_point() {
            Some((loc, size)) => {
                top.with_pending_state(|s| {
                    s.states.unset(xdg_toplevel::State::Maximized);
                    s.size = Some(size);
                });
                top.send_pending_configure();
                window.set_restore_point(None);
                self.space.map_element(window.clone(), loc, true);
            }
            None => {
                let Some(output) = self.space.outputs().next().cloned() else { return };
                let zone = layer_map_for_output(&output).non_exclusive_zone();
                let here = self.space.element_location(window).unwrap_or_default();
                window.set_restore_point(Some((here, window.client_geometry().size)));
                top.with_pending_state(|s| {
                    s.states.set(xdg_toplevel::State::Maximized);
                    s.size = Some((zone.size.w, (zone.size.h - TITLE_H).max(100)).into());
                });
                top.send_pending_configure();
                self.space.map_element(window.clone(), zone.loc, true);
            }
        }
        self.needs_redraw = true;
    }

    /// A left click on a window's title bar: a traffic light, a double-click to zoom, or a drag to move.
    fn title_bar_click(&mut self, window: WindowElement, at: Point<i32, Logical>, local: Point<f64, Logical>, serial: Serial) {
        match deco::light_at(local.x, local.y, window.client_geometry().size.w as f64) {
            Some(Light::Close) => window.close(),
            Some(Light::Minimize) => self.minimize(&window),
            Some(Light::Zoom) => self.toggle_maximize(&window),
            None => {
                let double = self.last_title_click.is_some_and(|t| t.elapsed() < Duration::from_millis(400));
                if double {
                    self.last_title_click = None;
                    self.toggle_maximize(&window);
                } else {
                    self.last_title_click = Some(Instant::now());
                    if window.restore_point().is_none() {
                        let initial_location = self.space.element_location(&window).unwrap_or(at);
                        self.begin_grab(window, GrabKind::Move { initial_location }, BTN_LEFT, serial);
                    }
                }
            }
        }
    }

    /// While the screen is locked, only the lock screen hears from the keyboard and the pointer: no shortcuts, no hot corners.
    fn locked_input<I: InputBackend>(&mut self, event: InputEvent<I>) {
        let (Some(pointer), Some(keyboard)) = (self.seat.get_pointer(), self.seat.get_keyboard()) else { return };
        let lock = self.lock_surface();
        if keyboard.current_focus() != lock {
            keyboard.set_focus(self, lock, SERIAL_COUNTER.next_serial());
        }
        match event {
            InputEvent::Keyboard { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                keyboard.input::<(), _>(self, event.key_code(), event.state(), serial, Event::time(&event), |_, _, _| FilterResult::Forward);
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let Some(output) = self.space.outputs().next() else { return };
                let Some(geo) = self.space.output_geometry(output) else { return };
                let pos = event.position_transformed(geo.size) + geo.loc.to_f64();
                let under = self.surface_under(pos);
                pointer.motion(self, under, &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time: event.time() });
                pointer.frame(self);
            }
            InputEvent::PointerButton { event, .. } => {
                pointer.button(self, &ButtonEvent { button: event.button_code(), state: event.state(), serial: SERIAL_COUNTER.next_serial(), time: event.time() });
                pointer.frame(self);
            }
            InputEvent::PointerAxis { event, .. } => {
                let mut frame = AxisFrame::new(event.time()).source(event.source());
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    if let Some(v) = event.amount(axis) {
                        frame = frame.value(axis, v);
                    }
                }
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            _ => {}
        }
        self.needs_redraw = true;
    }

    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        self.needs_redraw = true;
        if self.locked {
            self.locked_input(event);
            return;
        }
        match event {
            InputEvent::Keyboard { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                let time = Event::time(&event);
                // Compositor hotkeys are intercepted here and never reach clients.
                self.seat.get_keyboard().unwrap().input::<(), _>(
                    self,
                    event.key_code(),
                    event.state(),
                    serial,
                    time,
                    |state, mods, handle| {
                        let raw = handle.raw_syms().first().copied().unwrap_or(Keysym::NoSymbol);
                        let is_super = matches!(raw, Keysym::Super_L | Keysym::Super_R | Keysym::Meta_L | Keysym::Meta_R);
                        if event.state() == KeyState::Released {
                            // Letting go of Alt ends an Alt+Tab round.
                            if matches!(raw, Keysym::Alt_L | Keysym::Alt_R) {
                                state.switcher = None;
                            }
                            // Tapping the Windows key on its own opens All Apps (as in the Windows build).
                            if is_super && state.super_tap == Some(true) {
                                state.super_tap = None;
                                state.run_binding(&crate::keys::Binding {
                                    ctrl: false, alt: false, shift: false, logo: false, sym: raw,
                                    action: "allapps".into(), arg: String::new(),
                                });
                            } else if is_super {
                                state.super_tap = None;
                            }
                            return FilterResult::Forward;
                        }
                        if is_super {
                            state.super_tap = Some(true);
                            return FilterResult::Forward;
                        }
                        if state.super_tap.is_some() {
                            state.super_tap = Some(false); // used as a modifier: not a tap
                        }
                        // The shortcut table (keys.rs): the Windows build's shortcuts and the usual Win-key ones.
                        let found = crate::keys::find(&state.bindings, mods, raw).cloned();
                        if let Some(binding) = found {
                            state.run_binding(&binding);
                            return FilterResult::Intercept(());
                        }
                        FilterResult::Forward
                    },
                );
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let output = self.space.outputs().next().unwrap();
                let geo = self.space.output_geometry(output).unwrap();
                let pos = event.position_transformed(geo.size) + geo.loc.to_f64();
                self.hot_corner_motion(pos);
                // Show the glyphs on the traffic lights while the pointer is over them.
                let hovered = self.space.element_under(pos).and_then(|(w, l)| {
                    let local = w.bar_local(pos - l.to_f64());
                    (w.is_ssd() && deco::over_lights(local.x, local.y, w.client_geometry().size.w as f64)).then(|| w.clone())
                });
                // Resting on the green button for a moment brings up the snap layouts.
                let over_zoom = self.space.element_under(pos).and_then(|(w, l)| {
                    let local = w.bar_local(pos - l.to_f64());
                    (w.is_ssd() && deco::light_at(local.x, local.y, w.client_geometry().size.w as f64) == Some(deco::Light::Zoom)).then(|| w.clone())
                });
                match over_zoom {
                    Some(w) => {
                        if self.snap_hover.as_ref().map(|(_, h)| h != &w).unwrap_or(true) {
                            self.snap_hover = Some((Instant::now(), w));
                            self.snap_flyout_shown = false;
                        }
                    }
                    None => {
                        // The flyout takes the pointer once it is up, so only forget when none is showing.
                        if !self.snap_flyout_shown {
                            self.snap_hover = None;
                        } else if self.layer_surface_under(pos, &[Layer::Overlay, Layer::Top]).is_none() {
                            self.snap_hover = None;
                            self.snap_flyout_shown = false;
                        }
                    }
                }
                let mut changed = false;
                for w in self.space.elements() {
                    changed |= w.set_lights_hover(hovered.as_ref() == Some(w));
                }
                if changed {
                    self.needs_redraw = true;
                }

                if self.dnd_icon.is_some() {
                    self.needs_redraw = true; // the dragged icon follows the pointer
                }
                let under = self.surface_under(pos);
                let pointer = self.seat.get_pointer().unwrap();
                pointer.motion(
                    self,
                    under,
                    &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time: event.time() },
                );
                pointer.frame(self);
            }
            InputEvent::PointerButton { event, .. } => {
                let pointer = self.seat.get_pointer().unwrap();
                let keyboard = self.seat.get_keyboard().unwrap();
                let serial = SERIAL_COUNTER.next_serial();
                let state = event.state();
                if event.button_code() == BTN_LEFT {
                    self.left_down = state == ButtonState::Pressed;
                }

                // Clicks on the bar or Dock go to them untouched: no window focus change.
                let loc = pointer.current_location();
                let on_panel = self.layer_surface_under(loc, &[Layer::Overlay, Layer::Top]).is_some()
                    || (self.layer_surface_under(loc, &[Layer::Bottom]).is_some()
                        && self.space.element_under(loc).is_none());

                // The edges and corners of a window: drag to resize.
                if state == ButtonState::Pressed && event.button_code() == BTN_LEFT && !pointer.is_grabbed() && !on_panel {
                    if let Some((window, edges)) = self.resize_edges_at(loc) {
                        self.space.raise_element(&window, true);
                        if let Some(top) = window.toplevel() {
                            keyboard.set_focus(self, Some(top.wl_surface().clone()), serial);
                        }
                        let kind = GrabKind::Resize {
                            initial_size: window.client_geometry().size,
                            initial_location: self.space.element_location(&window).unwrap_or_default(),
                            edges,
                        };
                        self.begin_grab(window, kind, BTN_LEFT, serial);
                        return;
                    }
                }

                // Title bar of a window: traffic lights, drag to move, double-click to zoom.
                if state == ButtonState::Pressed && event.button_code() == BTN_LEFT && !pointer.is_grabbed() && !on_panel {
                    if let Some((window, at)) = self.space.element_under(loc).map(|(w, l)| (w.clone(), l)) {
                        let local = window.bar_local(loc - at.to_f64());
                        if window.is_ssd() && local.y >= 0.0 && local.y < TITLE_H as f64 {
                            self.space.raise_element(&window, true);
                            if let Some(top) = window.toplevel() {
                                keyboard.set_focus(self, Some(top.wl_surface().clone()), serial);
                            }
                            self.title_bar_click(window, at, local, serial);
                            return;
                        }
                    }
                }

                if state == ButtonState::Pressed && !pointer.is_grabbed() && !on_panel {
                    // Click-to-focus and raise.
                    if let Some((window, _)) =
                        self.space.element_under(pointer.current_location()).map(|(w, l)| (w.clone(), l))
                    {
                        self.space.raise_element(&window, true);
                        keyboard.set_focus(self, Some(window.toplevel().unwrap().wl_surface().clone()), serial);

                        // Alt + left drag moves, Alt + right drag resizes.
                        if keyboard.modifier_state().alt {
                            let kind = match event.button_code() {
                                BTN_LEFT => self
                                    .space
                                    .element_location(&window)
                                    .map(|initial_location| GrabKind::Move { initial_location }),
                                BTN_RIGHT => Some(GrabKind::Resize {
                                    initial_size: window.client_geometry().size,
                                    initial_location: self.space.element_location(&window).unwrap_or_default(),
                                    edges: (false, true, false, true),
                                }),
                                _ => None,
                            };
                            if let Some(kind) = kind {
                                self.begin_grab(window, kind, event.button_code(), serial);
                                return;
                            }
                        }
                    } else {
                        self.space.elements().for_each(|w| {
                            w.set_activated(false);
                            w.toplevel().unwrap().send_pending_configure();
                        });
                        keyboard.set_focus(self, Option::<WlSurface>::None, serial);
                    }
                    self.space.elements().for_each(|w| {
                        w.toplevel().unwrap().send_pending_configure();
                    });
                }

                pointer.button(
                    self,
                    &ButtonEvent { button: event.button_code(), state, serial, time: event.time() },
                );
                pointer.frame(self);

                // A panel clicked shut closes while the button is still down, so focus could not move then.
                // Now that the button is up, put pointer focus on whatever is really under the pointer.
                if state == ButtonState::Released {
                    self.refresh_pointer_focus();
                }
            }
            InputEvent::PointerAxis { event, .. } => {
                let source = event.source();
                let amount = |axis| {
                    event.amount(axis).unwrap_or_else(|| event.amount_v120(axis).unwrap_or(0.0) * 15.0 / 120.0)
                };
                let (h, v) = (amount(Axis::Horizontal), amount(Axis::Vertical));

                let mut frame = AxisFrame::new(event.time()).source(source);
                for (axis, value) in [(Axis::Horizontal, h), (Axis::Vertical, v)] {
                    if value != 0.0 {
                        frame = frame.value(axis, value);
                        if let Some(d) = event.amount_v120(axis) {
                            frame = frame.v120(axis, d as i32);
                        }
                    } else if source == AxisSource::Finger {
                        frame = frame.stop(axis);
                    }
                }
                let pointer = self.seat.get_pointer().unwrap();
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            _ => {}
        }
    }
}
