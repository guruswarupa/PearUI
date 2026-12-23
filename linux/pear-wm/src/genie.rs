//! The genie: a window minimized to the Dock funnels into its icon, and comes back out of it. The compositor
//! writes a picture of the window and where it is; the `pear-genie` program plays the animation over the
//! screen. While it plays the compositor holds the real window back (minimize) or keeps it hidden until the
//! end (restore), so the picture and the window never show at once.

use std::time::{Duration, Instant};

use smithay::utils::{IsAlive, Logical, Point, SERIAL_COUNTER};

use crate::{deco::TITLE_H, element::WindowElement, state::PearWm};

pub const MINIMIZE_MS: u64 = 380;
pub const RESTORE_MS: u64 = 340;
/// How long the overlay gets to draw its first frame before the real window goes away.
const LEAD_MS: u64 = 70;

pub enum Pending {
    /// Finish a minimize: take the window off the screen.
    Hide(WindowElement),
    /// Finish a restore: put the window back and give it the keyboard.
    Show(WindowElement, Point<i32, Logical>),
}

fn run_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("pear"))
}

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
    /// Writes the picture of the window (title bar included) and the request for the animation.
    fn genie_request(&mut self, window: &WindowElement, at: Point<i32, Logical>, mode: &str) -> bool {
        let Some(dir) = run_dir() else { return false };
        if std::env::var_os("PEAR_NO_GENIE").is_some() || !self.window_animations {
            return false;
        }
        let Some((cw, ch, rgb)) = window.thumbnail(8000, 8000) else { return false };
        let (w, h) = (cw, ch + TITLE_H as usize);
        let dark = crate::state::dark_theme();
        let bar = if dark { [0x2A, 0x2A, 0x2E] } else { [0xE9, 0xE9, 0xEB] };
        let mut out = vec![0u8; w * h * 3];
        for y in 0..TITLE_H as usize {
            for x in 0..w {
                out[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&bar);
            }
        }
        // The three traffic lights.
        for (cx, color) in [(14.0, [0xFF, 0x5F, 0x57]), (34.0, [0xFE, 0xBC, 0x2E]), (54.0, [0x28, 0xC8, 0x40])] {
            let cy = TITLE_H as f64 / 2.0;
            for y in 0..TITLE_H as usize {
                for x in (cx as usize - 7)..(cx as usize + 7).min(w) {
                    let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                    if dx * dx + dy * dy <= 36.0 {
                        out[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&color);
                    }
                }
            }
        }
        out[w * TITLE_H as usize * 3..].copy_from_slice(&rgb);
        let mut file = format!("P6\n{w} {h}\n255\n").into_bytes();
        file.extend_from_slice(&out);
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join("genie.tmp");
        if std::fs::write(&tmp, &file).is_err() || std::fs::rename(&tmp, dir.join("genie.ppm")).is_err() {
            return false;
        }
        self.genie_seq += 1;
        let line = format!("{mode}\t{}\t{}\t{}\t{w}\t{h}\t{}", self.genie_seq, at.x, at.y, app_id_of(window));
        std::fs::write(dir.join("genie"), line).is_ok()
    }

    /// Minimize with the genie: the animation starts, and the window goes away a moment later.
    pub fn genie_minimize(&mut self, window: &WindowElement) -> bool {
        if self.pending.iter().any(|(_, p)| matches!(p, Pending::Hide(w) if w == window)) {
            return true;
        }
        let at = self.space.element_location(window).unwrap_or_default();
        if !self.genie_request(window, at, "minimize") {
            return false;
        }
        self.pending.push((Instant::now() + Duration::from_millis(LEAD_MS), Pending::Hide(window.clone())));
        true
    }

    /// Restore with the genie: the window stays hidden while the funnel opens, and appears at the end.
    pub fn genie_restore(&mut self, window: &WindowElement, at: Point<i32, Logical>) -> bool {
        if !self.genie_request(window, at, "restore") {
            return false;
        }
        self.pending.push((Instant::now() + Duration::from_millis(RESTORE_MS), Pending::Show(window.clone(), at)));
        true
    }

    /// Runs what the animations were waiting for.
    pub fn genie_tick(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut due = Vec::new();
        let mut i = 0;
        while i < self.pending.len() {
            if self.pending[i].0 <= now {
                due.push(self.pending.remove(i).1);
            } else {
                i += 1;
            }
        }
        for p in due {
            match p {
                Pending::Hide(w) => {
                    if w.alive() {
                        self.minimize_now(&w);
                    }
                }
                Pending::Show(w, at) => {
                    if !w.alive() {
                        continue;
                    }
                    self.space.map_element(w.clone(), at, true);
                    if let (Some(top), Some(keyboard)) = (w.toplevel(), self.seat.get_keyboard()) {
                        keyboard.set_focus(self, Some(top.wl_surface().clone()), SERIAL_COUNTER.next_serial());
                    }
                    self.needs_redraw = true;
                    self.refresh_pointer_focus();
                }
            }
        }
    }
}
