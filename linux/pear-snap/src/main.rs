//! pear-snap: the snap layouts flyout. Hover the green button of a window for a moment (or press Super+Z) and a small
//! picture of layouts appears; click one of its areas and the window fills that part of the screen.
//!
//! The compositor asks in `$XDG_RUNTIME_DIR/pear/snap` (`seq  window id  x  y`, the point the flyout hangs from) and is
//! told the choice with `snap <id> <x> <y> <w> <h>` (fractions of the free area) in `pear/cmd`.

use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc, time::{Duration, Instant}};

use gtk4::{self as gtk, gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// The layouts, as the Windows 11 flyout has them: each a list of areas (x, y, width, height) as fractions.
const LAYOUTS: [&[(f64, f64, f64, f64)]; 6] = [
    &[(0.0, 0.0, 0.5, 1.0), (0.5, 0.0, 0.5, 1.0)],
    &[(0.0, 0.0, 0.66, 1.0), (0.66, 0.0, 0.34, 1.0)],
    &[(0.0, 0.0, 0.34, 1.0), (0.34, 0.0, 0.66, 1.0)],
    &[(0.0, 0.0, 0.34, 1.0), (0.34, 0.0, 0.32, 1.0), (0.66, 0.0, 0.34, 1.0)],
    &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 0.5, 0.5), (0.0, 0.5, 0.5, 0.5), (0.5, 0.5, 0.5, 0.5)],
    &[(0.0, 0.0, 0.5, 1.0), (0.5, 0.0, 0.5, 0.5), (0.5, 0.5, 0.5, 0.5)],
];

const CSS: &str = "
window.pear-snap { background: transparent; }
.snap-box { background: alpha(@pear_popup_bg, 0.97); border: 1px solid @pear_popup_border; border-radius: 12px; padding: 10px; box-shadow: 0 8px 28px rgba(0,0,0,0.35); }
.snap-layout { background: alpha(@pear_text, 0.07); border-radius: 6px; }
button.snap-zone { background: alpha(@pear_text, 0.20); border: none; box-shadow: none; border-radius: 3px; min-width: 0; min-height: 0; padding: 0; }
button.snap-zone:hover { background: @pear_accent; }
";

const CELL_W: i32 = 92;
const CELL_H: i32 = 58;

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pear"))
}

fn main() -> glib::ExitCode {
    let Some(_lock) = pear_core::single_instance("snap") else {
        eprintln!("pear-snap is already running");
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.pearui.snap").flags(gtk::gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| pear_ui::install_css(CSS));
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("pear-snap");
        window.init_layer_shell();
        window.set_namespace(Some("pear-snap"));
        window.set_layer(Layer::Overlay);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Left, true);
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::None);

        let target: Rc<Cell<u32>> = Rc::new(Cell::new(0));
        let grid = gtk::Grid::new();
        grid.add_css_class("snap-box");
        grid.set_row_spacing(8);
        grid.set_column_spacing(8);
        let hide: Rc<dyn Fn()> = {
            let window = window.clone();
            Rc::new(move || window.set_visible(false))
        };
        for (i, zones) in LAYOUTS.iter().enumerate() {
            let fixed = gtk::Fixed::new();
            fixed.add_css_class("snap-layout");
            fixed.set_size_request(CELL_W, CELL_H);
            for &(x, y, w, h) in zones.iter() {
                let b = gtk::Button::new();
                b.add_css_class("snap-zone");
                b.set_focusable(false);
                let (px, py) = ((x * CELL_W as f64).round() as i32 + 2, (y * CELL_H as f64).round() as i32 + 2);
                let (pw, ph) = (((w * CELL_W as f64).round() as i32 - 4).max(4), ((h * CELL_H as f64).round() as i32 - 4).max(4));
                b.set_size_request(pw, ph);
                fixed.put(&b, px as f64, py as f64);
                let (target, hide) = (target.clone(), hide.clone());
                b.connect_clicked(move |_| {
                    if let Some(dir) = run_dir() {
                        let _ = std::fs::write(dir.join("cmd"), format!("snap {} {x} {y} {w} {h}", target.get()));
                    }
                    hide();
                });
            }
            grid.attach(&fixed, (i % 3) as i32, (i / 3) as i32, 1, 1);
        }
        window.set_child(Some(&grid));

        // It goes away when the pointer has been over it and leaves, or if it is never visited.
        let entered = Rc::new(Cell::new(false));
        let shown_at = Rc::new(RefCell::new(None::<Instant>));
        let motion = gtk::EventControllerMotion::new();
        {
            let entered = entered.clone();
            motion.connect_enter(move |_, _, _| entered.set(true));
        }
        {
            let (entered, hide) = (entered.clone(), hide.clone());
            motion.connect_leave(move |_| {
                if entered.get() {
                    hide();
                }
            });
        }
        window.add_controller(motion);

        let last_seq = Rc::new(Cell::new(0u32));
        {
            let (window, target, entered, shown_at, last_seq) = (window.clone(), target.clone(), entered.clone(), shown_at.clone(), last_seq.clone());
            glib::timeout_add_local(Duration::from_millis(40), move || {
                if let Some(dir) = run_dir() {
                    if let Ok(text) = std::fs::read_to_string(dir.join("snap")) {
                        let f: Vec<&str> = text.trim().split('\t').collect();
                        if f.len() >= 4 {
                            let seq: u32 = f[0].parse().unwrap_or(0);
                            if seq != 0 && seq != last_seq.get() {
                                last_seq.set(seq);
                                target.set(f[1].parse().unwrap_or(0));
                                let (x, y): (f64, f64) = (f[2].parse().unwrap_or(0.0), f[3].parse().unwrap_or(0.0));
                                let screen_w = gdk::Display::default().and_then(|d| d.monitors().item(0)).and_then(|m| m.downcast::<gdk::Monitor>().ok()).map(|m| m.geometry().width()).unwrap_or(1366);
                                let width = 3 * CELL_W + 2 * 8 + 22;
                                window.set_margin(Edge::Left, ((x as i32) - width / 2).clamp(4, (screen_w - width - 4).max(4)));
                                window.set_margin(Edge::Top, y as i32 + 4);
                                entered.set(false);
                                *shown_at.borrow_mut() = Some(Instant::now());
                                window.set_visible(true);
                                window.present();
                            }
                        }
                    }
                }
                // Never visited: it goes after a few seconds.
                if window.is_visible() && !entered.get() && shown_at.borrow().is_some_and(|t| t.elapsed() > Duration::from_millis(3500)) {
                    window.set_visible(false);
                }
                glib::ControlFlow::Continue
            });
        }
        window.set_visible(false);
        std::mem::forget(window);
    });
    app.run_with_args::<&str>(&[])
}
