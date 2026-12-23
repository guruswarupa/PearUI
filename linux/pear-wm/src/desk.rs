//! Desktop behaviour: hot corners (push the pointer into a corner), and Stage Manager (one app in front,
//! the rest tucked away into a strip at the left edge, which the `pear-stage` program draws).

use std::time::{Duration, Instant};

use smithay::{
    reexports::{wayland_protocols::xdg::shell::server::xdg_toplevel, wayland_server::Resource},
    utils::{IsAlive, Logical, Point, SERIAL_COUNTER},
};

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
        self.window_animations = cfg.window_animations;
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
        self.reload_shortcuts_if_changed();
        if self.locked {
            self.lock_tick();
            return;
        }
        self.stage_tick();
        self.snap_flyout_tick();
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
            "Mission Control" => pear_core::spawn_sibling("pear-mission"),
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

// ---------------------------------------------------------------- resizing from the edges, and snapping

use smithay::{desktop::space::SpaceElement, utils::Rectangle};

/// How far outside a window's edge still counts as the edge for resizing, and how far inside.
const GRIP_OUT: i32 = 6;
const GRIP_IN: i32 = 3;
/// How close to a screen edge the pointer must be to snap a dragged window, and how far along an edge a corner reaches.
const SNAP_EDGE: f64 = 6.0;
const SNAP_CORNER: f64 = 90.0;

impl PearWm {
    /// The window whose edge or corner is under `loc`, and which edges: (left, right, top, bottom).
    pub fn resize_edges_at(&self, loc: Point<f64, Logical>) -> Option<(WindowElement, (bool, bool, bool, bool))> {
        let area = self.zone_rect((0.0, 0.0, 1.0, 1.0));
        for w in self.space.elements().rev() {
            if !w.is_ssd() {
                continue;
            }
            let Some(at) = self.space.element_location(w) else { continue };
            let g = SpaceElement::geometry(w);
            let rect = Rectangle::new(at + g.loc, g.size);
            // Snapped windows can still be resized; only a maximized one (filling the area) cannot.
            if w.restore_point().is_some() && rect.size.w >= area.size.w && rect.size.h >= area.size.h {
                continue;
            }
            let (x, y) = (loc.x as i32, loc.y as i32);
            let (rx, ry, rw, rh) = (rect.loc.x, rect.loc.y, rect.size.w, rect.size.h);
            if x < rx - GRIP_OUT || x >= rx + rw + GRIP_OUT || y < ry - GRIP_OUT || y >= ry + rh + GRIP_OUT {
                continue;
            }
            let left = x < rx + GRIP_IN;
            let right = x >= rx + rw - GRIP_IN;
            let top = y < ry + GRIP_IN;
            let bottom = y >= ry + rh - GRIP_IN;
            // The top edge must not fight the traffic lights: only the very top few pixels, and not over a light.
            if left || right || top || bottom {
                return Some((w.clone(), (left, right, top, bottom)));
            }
            // Inside the window: it is the one under the pointer.
            return None;
        }
        None
    }

    /// The area a window dragged to `p` would snap to (left or right half, top: the whole area, corners: quarters).
    pub fn snap_zone_at(&self, p: Point<f64, Logical>) -> Option<Rectangle<i32, Logical>> {
        let output = self.space.outputs().next()?;
        let geo = self.space.output_geometry(output)?;
        let (w, h) = (geo.size.w as f64, geo.size.h as f64);
        let left = p.x <= SNAP_EDGE;
        let right = p.x >= w - 1.0 - SNAP_EDGE;
        let top = p.y <= SNAP_EDGE;
        let bottom = p.y >= h - 1.0 - SNAP_EDGE;
        let fractions = if (left || p.x <= SNAP_CORNER) && top || (left && p.y <= SNAP_CORNER) {
            (0.0, 0.0, 0.5, 0.5)
        } else if (right || p.x >= w - SNAP_CORNER) && top || (right && p.y <= SNAP_CORNER) {
            (0.5, 0.0, 0.5, 0.5)
        } else if left && (bottom || p.y >= h - SNAP_CORNER) || (bottom && p.x <= SNAP_CORNER) {
            (0.0, 0.5, 0.5, 0.5)
        } else if right && (bottom || p.y >= h - SNAP_CORNER) || (bottom && p.x >= w - SNAP_CORNER) {
            (0.5, 0.5, 0.5, 0.5)
        } else if left {
            (0.0, 0.0, 0.5, 1.0)
        } else if right {
            (0.5, 0.0, 0.5, 1.0)
        } else if top {
            (0.0, 0.0, 1.0, 1.0)
        } else {
            return None;
        };
        Some(self.zone_rect(fractions))
    }

    /// A part of the free area of the screen (fractions of it: x, y, width, height).
    pub fn zone_rect(&self, f: (f64, f64, f64, f64)) -> Rectangle<i32, Logical> {
        let zone = self
            .space
            .outputs()
            .next()
            .map(|o| smithay::desktop::layer_map_for_output(o).non_exclusive_zone())
            .unwrap_or_else(|| Rectangle::new((0, 0).into(), (1280, 720).into()));
        let (x0, y0) = (zone.loc.x as f64, zone.loc.y as f64);
        let (zw, zh) = (zone.size.w as f64, zone.size.h as f64);
        let x = (x0 + zw * f.0).round() as i32;
        let y = (y0 + zh * f.1).round() as i32;
        let right = (x0 + zw * (f.0 + f.2)).round() as i32;
        let bottom = (y0 + zh * (f.1 + f.3)).round() as i32;
        Rectangle::new((x, y).into(), ((right - x).max(1), (bottom - y).max(1)).into())
    }

    /// Shows (or, with None, hides) the snap area. `from` is where it starts when it first appears: the dragged window.
    pub fn set_snap_preview(&mut self, rect: Option<Rectangle<i32, Logical>>, from: Rectangle<i32, Logical>) {
        if self.snap_preview == rect {
            return;
        }
        match (rect, self.snap_current()) {
            // It moves on from wherever it has got to.
            (Some(_), Some((now, _))) => self.snap_from = now,
            (Some(_), None) => self.snap_from = from,
            _ => {}
        }
        if rect.is_some() {
            self.snap_t0 = Instant::now();
        }
        self.snap_preview = rect;
        self.needs_redraw = true;
    }

    /// The snap area as it is drawn now: where it is on its way, and how see-through (it fades in as it glides out).
    pub fn snap_current(&self) -> Option<(Rectangle<i32, Logical>, f32)> {
        let target = self.snap_preview?;
        let t = if self.window_animations { (self.snap_t0.elapsed().as_secs_f64() / 0.22).min(1.0) } else { 1.0 };
        let e = 1.0 - (1.0 - t).powi(3);
        let lerp = |a: i32, b: i32| (a as f64 + (b - a) as f64 * e).round() as i32;
        let f = self.snap_from;
        let rect = Rectangle::new(
            (lerp(f.loc.x, target.loc.x), lerp(f.loc.y, target.loc.y)).into(),
            (lerp(f.size.w, target.size.w).max(8), lerp(f.size.h, target.size.h).max(8)).into(),
        );
        Some((rect, (t * 1.8).min(1.0) as f32))
    }

    pub fn snap_animating(&self) -> bool {
        self.window_animations && self.snap_preview.is_some() && self.snap_t0.elapsed() < Duration::from_millis(260)
    }

    /// The glass: a light, see-through panel with a bright edge, drawn for this size.
    pub fn snap_glass_buffer(&mut self, w: i32, h: i32) -> &smithay::backend::renderer::element::memory::MemoryRenderBuffer {
        use smithay::{backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer}, utils::{Buffer, Transform}};
        let dark = crate::state::dark_theme();
        let stale = self.snap_glass.as_ref().map(|(size, d, _)| *size != (w, h) || *d != dark).unwrap_or(true);
        if stale {
            let buffer = MemoryRenderBuffer::new(Fourcc::Argb8888, (w, h), 1, Transform::Normal, None);
            if let Ok(mut surface) = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h) {
                if let Ok(cr) = cairo::Context::new(&surface) {
                    paint_glass(&cr, w as f64, h as f64, dark);
                }
                surface.flush();
                if let Ok(data) = surface.data() {
                    let mut b = buffer.clone();
                    let mut ctx = b.render();
                    let damage = Rectangle::<i32, Buffer>::from_size((w, h).into());
                    let _ = ctx.draw(|mem| {
                        let n = mem.len().min(data.len());
                        mem[..n].copy_from_slice(&data[..n]);
                        Ok::<_, ()>(vec![damage])
                    });
                }
            }
            self.snap_glass = Some(((w, h), dark, buffer));
        }
        &self.snap_glass.as_ref().expect("made above").2
    }

    /// Puts a window exactly into `rect` (its title bar included). `zoom` says a whole-area rectangle is a maximize.
    pub fn place_rect(&mut self, window: &WindowElement, rect: Rectangle<i32, Logical>, zoom: bool) {
        let Some(top) = window.toplevel().cloned() else { return };
        let area = self.zone_rect((0.0, 0.0, 1.0, 1.0));
        if zoom && rect == area && window.restore_point().is_none() {
            self.toggle_maximize(window);
            return;
        }
        if window.restore_point().is_none() {
            let here = self.space.element_location(window).unwrap_or_default();
            window.set_restore_point(Some((here, window.client_geometry().size)));
        }
        top.with_pending_state(|s| {
            s.states.unset(xdg_toplevel::State::Maximized);
            s.size = Some((rect.size.w, (rect.size.h - crate::deco::TITLE_H).max(100)).into());
        });
        top.send_pending_configure();
        self.space.map_element(window.clone(), rect.loc, true);
        self.needs_redraw = true;
        self.offer_snap_assist(window, rect, area);
    }

    /// After a window is snapped to one half of the screen, offer the other open windows for the other half (Snap Assist,
    /// drawn by `pear-snapassist`): the request is `seq id x y w h fx fy fw fh` in `$XDG_RUNTIME_DIR/pear/snap-assist`, the
    /// pixel area to cover and the same area as fractions of the free area, which is what `snap` takes.
    fn offer_snap_assist(&mut self, window: &WindowElement, rect: Rectangle<i32, Logical>, area: Rectangle<i32, Logical>) {
        use smithay::reexports::wayland_server::Resource;
        if rect.size.h < area.size.h || rect.size.w >= area.size.w || rect.size.w <= 0 {
            return;
        }
        let free = if rect.loc.x <= area.loc.x {
            Rectangle::new((rect.loc.x + rect.size.w, area.loc.y).into(), (area.size.w - rect.size.w, area.size.h).into())
        } else if rect.loc.x + rect.size.w >= area.loc.x + area.size.w {
            Rectangle::new(area.loc, (rect.loc.x - area.loc.x, area.size.h).into())
        } else {
            return;
        };
        if free.size.w < 240 {
            return;
        }
        let Some(top) = window.toplevel() else { return };
        let id = crate::input::win_id(top.wl_surface());
        // nothing to offer when it is the only window
        let others = self.space.elements().filter(|w| w.toplevel().is_some_and(|t| crate::input::win_id(t.wl_surface()) != id)).count()
            + self.minimized.iter().filter(|(w, _)| w.alive()).count();
        if others == 0 {
            return;
        }
        self.snap_seq += 1;
        let (aw, ah) = (area.size.w as f64, area.size.h as f64);
        let line = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}",
            self.snap_seq, id, free.loc.x, free.loc.y, free.size.w, free.size.h,
            (free.loc.x - area.loc.x) as f64 / aw, (free.loc.y - area.loc.y) as f64 / ah, free.size.w as f64 / aw, free.size.h as f64 / ah
        );
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let dir = std::path::Path::new(&dir).join("pear");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("snap-assist"), line);
        }
        pear_core::spawn_sibling("pear-snapassist");
    }
}

// ---------------------------------------------------------------- the snap layouts flyout

impl PearWm {
    /// The flyout opens when the pointer has rested on a window's green button for a moment.
    fn snap_flyout_tick(&mut self) {
        let Some((since, window)) = self.snap_hover.clone() else { return };
        if self.snap_flyout_shown || since.elapsed() < Duration::from_millis(450) || !window.alive() {
            return;
        }
        if let Some(at) = self.space.element_location(&window) {
            // Under the green button.
            self.show_snap_flyout(&window, (at.x + 54) as f64, (at.y + crate::deco::TITLE_H) as f64);
            self.snap_flyout_shown = true;
        }
    }

    pub fn show_snap_flyout(&mut self, window: &WindowElement, x: f64, y: f64) {
        let Some(top) = window.toplevel() else { return };
        self.snap_seq += 1;
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let dir = std::path::Path::new(&dir).join("pear");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("snap"), format!("{}\t{}\t{x}\t{y}", self.snap_seq, crate::input::win_id(top.wl_surface())));
        }
    }

    /// Super+Z: the layouts for the window in front, hung from the top middle of it.
    pub fn snap_layouts_for_focused(&mut self) {
        let Some(w) = self.focused_window() else { return };
        let Some(at) = self.space.element_location(&w) else { return };
        let width = SpaceElement::geometry(&w).size.w;
        self.show_snap_flyout(&w, (at.x + width / 2) as f64, (at.y + crate::deco::TITLE_H) as f64);
    }
}

/// The look of the snap area: frosted glass. Soft light fills it, a bright thin edge and a faint inner line outline it,
/// and a bluish glow spreads a little outside.
fn paint_glass(cr: &cairo::Context, w: f64, h: f64, dark: bool) {
    use std::f64::consts::{FRAC_PI_2, PI};
    let rr = |cr: &cairo::Context, inset: f64, r: f64| {
        let (x, y, rw, rh) = (inset, inset, w - 2.0 * inset, h - 2.0 * inset);
        cr.new_sub_path();
        cr.arc(x + rw - r, y + r, r, -FRAC_PI_2, 0.0);
        cr.arc(x + rw - r, y + rh - r, r, 0.0, FRAC_PI_2);
        cr.arc(x + r, y + rh - r, r, FRAC_PI_2, PI);
        cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
        cr.close_path();
    };
    // The glow, outside the edge.
    for (width, alpha) in [(10.0, 0.05), (6.0, 0.07), (3.0, 0.10)] {
        rr(cr, 6.0, 14.0);
        cr.set_source_rgba(0.30, 0.58, 1.0, alpha);
        cr.set_line_width(width);
        let _ = cr.stroke();
    }
    // The pane.
    rr(cr, 6.0, 14.0);
    let g = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
    if dark {
        g.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.26);
        g.add_color_stop_rgba(1.0, 0.70, 0.82, 1.0, 0.12);
    } else {
        g.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.46);
        g.add_color_stop_rgba(1.0, 0.80, 0.90, 1.0, 0.24);
    }
    let _ = cr.set_source(&g);
    let _ = cr.fill();
    // The edge and a second, fainter line inside it.
    rr(cr, 6.0, 14.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.62);
    cr.set_line_width(1.5);
    let _ = cr.stroke();
    rr(cr, 9.0, 11.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
}

// ---------------------------------------------------------------- the lock screen

impl PearWm {
    /// The surface of the lock screen program, when it is up.
    pub fn lock_surface(&self) -> Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface> {
        let output = self.space.outputs().next()?;
        let map = smithay::desktop::layer_map_for_output(output);
        map.layers().find(|l| l.namespace() == "pear-lock").map(|l| l.wl_surface().clone())
    }

    /// Locks the screen: `pear-lock` covers everything and takes the keyboard; nothing else hears from the user until it unlocks.
    pub fn lock_screen(&mut self) {
        if self.locked {
            return;
        }
        tracing::info!(target: "pear_wm", "screen locked");
        self.locked = true;
        self.lock_at = Some(Instant::now());
        self.snap_hover = None;
        self.snap_flyout_shown = false;
        self.set_snap_preview(None, smithay::utils::Rectangle::default());
        pear_core::spawn_sibling("pear-lock");
        self.needs_redraw = true;
    }

    pub fn unlock_screen(&mut self) {
        if !self.locked {
            return;
        }
        tracing::info!(target: "pear_wm", "screen unlocked");
        self.locked = false;
        self.lock_at = None;
        let top = self.space.elements().rev().find(|w| w.is_ssd()).and_then(|w| w.toplevel().map(|t| t.wl_surface().clone()));
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, top, SERIAL_COUNTER.next_serial());
        }
        self.needs_redraw = true;
        self.focus_dirty = true;
    }

    /// While locked: if the lock program is gone (it crashed), start it again; the screen stays locked.
    fn lock_tick(&mut self) {
        // The lock screen leaves right after writing `unlock`: that is not a crash, do not start it again.
        let unlocking = std::env::var_os("XDG_RUNTIME_DIR")
            .and_then(|d| std::fs::read_to_string(std::path::Path::new(&d).join("pear").join("cmd")).ok())
            .is_some_and(|c| c.trim() == "unlock");
        if unlocking {
            return;
        }
        if self.lock_surface().is_none() && self.lock_at.is_some_and(|t| t.elapsed() > Duration::from_secs(3)) {
            tracing::info!(target: "pear_wm", "lock screen program is not running: starting it");
            self.lock_at = Some(Instant::now());
            pear_core::spawn_sibling("pear-lock");
        }
    }
}

/// What the screen shows between the boot animation and the lock screen, so there is no black gap: the same white pear and a
/// full progress bar, where the boot animation had them (`packaging/plymouth/pearui/pearui.script`).
pub fn boot_picture(w: i32, h: i32) -> smithay::backend::renderer::element::memory::MemoryRenderBuffer {
    use smithay::{backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer}, utils::{Buffer, Transform}};
    let buffer = MemoryRenderBuffer::new(Fourcc::Argb8888, (w, h), 1, Transform::Normal, None);
    if let Ok(mut surface) = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h) {
        if let Ok(cr) = cairo::Context::new(&surface) {
            cr.set_source_rgb(0.0, 0.0, 0.0);
            let _ = cr.paint();
            let side = h as f64 * 0.14;
            let s = side / 16.0;
            let _ = cr.save();
            cr.translate(w as f64 / 2.0 - side / 2.0, h as f64 * 0.42 - side / 2.0);
            cr.scale(s, s);
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.move_to(8.0, 3.0);
            cr.curve_to(9.3, 3.0, 10.0, 4.2, 10.3, 5.6);
            cr.curve_to(10.6, 7.0, 13.2, 8.6, 13.2, 11.4);
            cr.curve_to(13.2, 14.2, 10.9, 15.6, 8.0, 15.6);
            cr.curve_to(5.1, 15.6, 2.8, 14.2, 2.8, 11.4);
            cr.curve_to(2.8, 8.6, 5.4, 7.0, 5.7, 5.6);
            cr.curve_to(6.0, 4.2, 6.7, 3.0, 8.0, 3.0);
            cr.close_path();
            let _ = cr.fill();
            let _ = cr.save();
            cr.set_operator(cairo::Operator::Clear);
            cr.arc(13.7, 9.8, 2.3, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            let _ = cr.restore();
            // paint the bite black (the picture is opaque, so "clear" would leave a hole)
            cr.set_source_rgb(0.0, 0.0, 0.0);
            cr.arc(13.7, 9.8, 2.3, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.move_to(7.75, 3.3);
            cr.line_to(8.05, 1.1);
            cr.line_to(8.55, 1.15);
            cr.line_to(8.3, 3.3);
            cr.close_path();
            let _ = cr.fill();
            cr.move_to(8.5, 2.6);
            cr.curve_to(8.9, 1.2, 10.5, 0.5, 11.8, 0.8);
            cr.curve_to(11.4, 2.2, 9.9, 2.9, 8.5, 2.6);
            cr.close_path();
            let _ = cr.fill();
            let _ = cr.restore();
            // the progress bar, full
            let bw = h as f64 * 0.22;
            let bh = (h as f64 * 0.006).max(4.0);
            let (bx, by) = (w as f64 / 2.0 - bw / 2.0, h as f64 * 0.56);
            let r = bh / 2.0;
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.arc(bx + r, by + r, r, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
            cr.arc(bx + bw - r, by + r, r, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
            cr.close_path();
            let _ = cr.fill();
        }
        surface.flush();
        if let Ok(data) = surface.data() {
            let mut b = buffer.clone();
            let mut ctx = b.render();
            let damage = Rectangle::<i32, Buffer>::from_size((w, h).into());
            let _ = ctx.draw(|mem| {
                let n = mem.len().min(data.len());
                mem[..n].copy_from_slice(&data[..n]);
                Ok::<_, ()>(vec![damage])
            });
        }
    }
    buffer
}

// ---------------------------------------------------------------- typing shortcuts for the menu bar

/// The Linux key code (as in `linux/input-event-codes.h`) of a key named in a menu's shortcut, e.g. `n`, `Tab`, `F2`.
fn key_code(name: &str) -> Option<u32> {
    const LETTERS: [u32; 26] = [30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44];
    let lower = name.to_lowercase();
    if lower.len() == 1 {
        let c = lower.as_bytes()[0];
        match c {
            b'a'..=b'z' => return Some(LETTERS[(c - b'a') as usize]),
            b'1'..=b'9' => return Some(2 + (c - b'1') as u32),
            b'0' => return Some(11),
            b',' => return Some(51),
            b'.' => return Some(52),
            b'/' => return Some(53),
            b'-' => return Some(12),
            b'=' => return Some(13),
            _ => {}
        }
    }
    Some(match lower.as_str() {
        "tab" => 15,
        "enter" | "return" => 28,
        "escape" | "esc" => 1,
        "space" => 57,
        "backspace" => 14,
        "delete" => 111,
        "left" => 105,
        "right" => 106,
        "up" => 103,
        "down" => 108,
        "home" => 102,
        "end" => 107,
        "minus" => 12,
        "equal" | "plus" => 13,
        "comma" => 51,
        "period" => 52,
        f if f.starts_with('f') => match f[1..].parse::<u32>().ok()? {
            n @ 1..=10 => 58 + n,
            11 => 87,
            12 => 88,
            _ => return None,
        },
        _ => return None,
    })
}

impl PearWm {
    /// Types a shortcut (`Ctrl+Shift+T`) into the window in front, as if it had been pressed on the keyboard.
    pub fn send_chord(&mut self, chord: &str) {
        use smithay::{backend::input::KeyState, input::keyboard::{FilterResult, Keycode}};
        let (mut ctrl, mut shift, mut alt, mut logo, mut key) = (false, false, false, false, None);
        for part in chord.split('+') {
            match part.trim().to_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "shift" => shift = true,
                "alt" => alt = true,
                "super" | "win" | "meta" => logo = true,
                other => key = key_code(other),
            }
        }
        let Some(code) = key else { return };
        let Some(window) = self.focused_window() else { return };
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        if let Some(top) = window.toplevel() {
            keyboard.set_focus(self, Some(top.wl_surface().clone()), SERIAL_COUNTER.next_serial());
        }
        let mut press = |this: &mut PearWm, code: u32, down: bool| {
            let time = smithay::backend::input::InputTime::now();
            let state = if down { KeyState::Pressed } else { KeyState::Released };
            keyboard.input::<(), _>(this, Keycode::new(code + 8), state, SERIAL_COUNTER.next_serial(), time, |_, _, _| FilterResult::Forward);
        };
        let mods: Vec<u32> = [(ctrl, 29), (shift, 42), (alt, 56), (logo, 125)].into_iter().filter(|(on, _)| *on).map(|(_, c)| c).collect();
        for m in &mods {
            press(self, *m, true);
        }
        press(self, code, true);
        press(self, code, false);
        for m in mods.iter().rev() {
            press(self, *m, false);
        }
        self.needs_redraw = true;
    }
}

impl PearWm {
    /// Settings edits `~/.config/pear/shortcuts`; the keys in force follow it within a second.
    fn reload_shortcuts_if_changed(&mut self) {
        if self.shortcuts_checked.elapsed() < Duration::from_millis(1000) {
            return;
        }
        self.shortcuts_checked = Instant::now();
        let Some(home) = std::env::var_os("HOME") else { return };
        let modified = std::fs::metadata(std::path::Path::new(&home).join(".config/pear/shortcuts")).and_then(|m| m.modified()).ok();
        if modified != self.shortcuts_seen {
            self.shortcuts_seen = modified;
            self.bindings = crate::keys::load();
        }
    }
}
