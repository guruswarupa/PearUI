//! Desktop behaviour: hot corners (push the pointer into a corner), and Stage Manager (one app in front,
//! the rest tucked away into a strip at the left edge, which the `pear-stage` program draws).

use std::time::{Duration, Instant};

use smithay::{reexports::wayland_server::Resource, utils::{IsAlive, Logical, Point, SERIAL_COUNTER}};

use crate::{element::WindowElement, state::PearWm};

const CORNER_PX: f64 = 2.0;
const DWELL: Duration = Duration::from_millis(180);

fn app_id_of(w: &WindowElement) -> String {
    w.toplevel()
        .and_then(|top| {
            smithay::wayland::compositor::with_states(top.wl_surface(), |st| {
                st.data_map.get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()?.lock().ok()?.app_id.clone()
            })
        })
        .unwrap_or_default()
}

impl PearWm {
    /// Reads what the desktop settings say (the config file changed).
    pub fn refresh_desktop_config(&mut self) {
        let cfg = pear_core::Config::load();
        self.corner_actions = cfg.hot_corners.clone();
        if cfg.stage_manager != self.stage_on {
            self.stage_on = cfg.stage_manager;
            if self.stage_on {
                self.apply_stage();
            } else {
                self.release_stage();
            }
        }
    }

    // ---------------------------------------------------------------- hot corners

    /// Called on every pointer move: which corner (if any) the pointer is pushed into.
    pub fn hot_corner_motion(&mut self, pos: Point<f64, Logical>) {
        self.pointer_pos = pos;
        if self.corner_actions.iter().all(|a| a == "None") {
            self.corner = None;
            return;
        }
        let Some(output) = self.space.outputs().next() else { return };
        let Some(geo) = self.space.output_geometry(output) else { return };
        let (w, h) = (geo.size.w as f64, geo.size.h as f64);
        let left = pos.x <= CORNER_PX;
        let right = pos.x >= w - 1.0 - CORNER_PX;
        let top = pos.y <= CORNER_PX;
        let bottom = pos.y >= h - 1.0 - CORNER_PX;
        let at = match (left, right, top, bottom) {
            (true, _, true, _) => Some(0),
            (_, true, true, _) => Some(1),
            (true, _, _, true) => Some(2),
            (_, true, _, true) => Some(3),
            _ => None,
        };
        match (at, self.corner) {
            (Some(i), Some((j, _, _))) if i == j => {}
            (Some(i), _) => self.corner = Some((i, Instant::now(), false)),
            // Away from the corner again: ready for the next time.
            (None, _) => self.corner = None,
        }
    }

    /// Fires the corner's action once the pointer has stayed there a moment (so a quick brush does nothing).
    pub fn hot_corner_tick(&mut self) {
        self.stage_tick();
        let Some((i, since, false)) = self.corner else { return };
        if since.elapsed() < DWELL {
            return;
        }
        self.corner = Some((i, since, true));
        let action = self.corner_actions.get(i).cloned().unwrap_or_default();
        tracing::info!(target: "pear_wm", "hot corner {i}: {action}");
        match action.as_str() {
            "All Apps" => pear_core::spawn_sibling("pear-launcher"),
            "Search" => pear_core::spawn_sibling("pear-search"),
            "Terminal" => self.toggle_terminal(),
            "Desktop" => self.run_binding(&crate::keys::Binding { ctrl: false, alt: false, shift: false, logo: false, sym: smithay::input::keyboard::Keysym::NoSymbol, action: "desktop".into(), arg: String::new() }),
            "Notification Center" => self.run_binding(&crate::keys::Binding { ctrl: false, alt: false, shift: false, logo: false, sym: smithay::input::keyboard::Keysym::NoSymbol, action: "notifications".into(), arg: String::new() }),
            "Control Center" => self.run_binding(&crate::keys::Binding { ctrl: false, alt: false, shift: false, logo: false, sym: smithay::input::keyboard::Keysym::NoSymbol, action: "controlcenter".into(), arg: String::new() }),
            "Stage Manager" => {
                let mut cfg = pear_core::Config::load();
                cfg.stage_manager = !cfg.stage_manager;
                let _ = cfg.save();
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- Stage Manager

    /// The strip comes out when the pointer is pushed against the left edge of the screen for a moment, and goes
    /// back when the pointer has been away from it for a moment (the timers are the Windows build's).
    fn stage_tick(&mut self) {
        let Some(output) = self.space.outputs().next() else { return };
        let Some(geo) = self.space.output_geometry(output) else { return };
        let (h, top) = (geo.size.h as f64, 28.0);
        let has_cards = self.stage_on && self.minimized.iter().any(|(w, _)| w.alive() && w.toplevel().is_some_and(|t| self.tucked.contains(&crate::input::win_id(t.wl_surface()))));
        let pos = self.pointer_pos;
        let pressed = self.seat.get_pointer().is_some_and(|p| p.is_grabbed());
        if !has_cards {
            self.set_stage_reveal(false);
            return;
        }
        if !self.stage_reveal {
            if pos.x <= 1.0 && pos.y > top && pos.y < h && !pressed {
                let since = *self.stage_edge_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(120) {
                    self.set_stage_reveal(true);
                    self.stage_away_since = None;
                }
            } else {
                self.stage_edge_since = None;
            }
        } else {
            let away = pos.x > 200.0 + 24.0 || pos.y < top || pos.y > h;
            if away {
                let since = *self.stage_away_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(350) {
                    self.set_stage_reveal(false);
                    self.stage_edge_since = None;
                }
            } else {
                self.stage_away_since = None;
            }
        }
    }

    /// Tells the strip (through a file) whether to be out.
    pub fn set_stage_reveal(&mut self, on: bool) {
        if on == self.stage_reveal {
            return;
        }
        self.stage_reveal = on;
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let dir = std::path::Path::new(&dir).join("pear");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("stage-reveal"), if on { "1" } else { "0" });
        }
    }

    /// The app in front stays; every other app's windows are tucked away (they show in the strip).
    pub fn apply_stage(&mut self) {
        if !self.stage_on {
            return;
        }
        let Some(active) = self.active_toplevel.clone() else { return };
        let Some(front) = self.space.elements().find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &active)).cloned() else { return };
        let stage_app = app_id_of(&front);
        if stage_app.is_empty() {
            return;
        }
        let others: Vec<WindowElement> = self.space.elements().filter(|w| app_id_of(w) != stage_app && w.toplevel().is_some()).cloned().collect();
        for w in others {
            let at = self.space.element_location(&w).unwrap_or_default();
            self.space.unmap_elem(&w);
            if let Some(top) = w.toplevel() {
                self.tucked.insert(crate::input::win_id(top.wl_surface()));
            }
            self.minimized.push((w, at));
        }
        self.needs_redraw = true;
    }

    /// Stage Manager is off: everything tucked away comes back.
    pub fn release_stage(&mut self) {
        let ids = std::mem::take(&mut self.tucked);
        let mut back = Vec::new();
        self.minimized.retain(|(w, at)| {
            let tucked = w.toplevel().is_some_and(|t| ids.contains(&crate::input::win_id(t.wl_surface())));
            if tucked && w.alive() {
                back.push((w.clone(), *at));
            }
            !tucked
        });
        for (w, at) in back {
            self.space.map_element(w, at, false);
        }
        self.needs_redraw = true;
        if let (Some(top), Some(kb)) = (self.space.elements().last().and_then(|w| w.toplevel().map(|t| t.wl_surface().clone())), self.seat.get_keyboard()) {
            kb.set_focus(self, Some(top), SERIAL_COUNTER.next_serial());
        }
    }

    /// A window that was tucked and has come back by itself (brought forward) is no longer tucked.
    pub fn untuck(&mut self, id: u32) {
        self.tucked.remove(&id);
    }
}
