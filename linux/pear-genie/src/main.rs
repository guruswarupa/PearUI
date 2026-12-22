//! pear-genie: plays the genie effect. The compositor leaves a picture of the window in `pear/genie.ppm` and a line
//! in `pear/genie` (`minimize|restore  seq  x  y  w  h  app_id`); this draws the window being drawn into the Dock icon
//! (or out of it) over the whole screen, a few pixel rows at a time: the bottom edge reaches the icon first, the top
//! follows, and every row narrows towards the icon's width.
//! The Dock leaves the icon positions in `pear/dockpos` (`keys  centre_x  height_above_the_bottom`).

use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc, time::Duration};

use gtk4::{self as gtk, cairo, gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const ROWS: usize = 72;
const MINIMIZE_MS: f64 = 380.0;
const RESTORE_MS: f64 = 340.0;

struct Anim {
    restore: bool,
    image: cairo::ImageSurface,
    /// Window rectangle.
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// The icon the window goes into: centre x, centre y, width.
    ix: f64,
    iy: f64,
    iw: f64,
    start: i64,
}

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pear"))
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the Dock icon for this app is: (centre x, height above the bottom of the screen). None: unknown.
fn icon_for(app: &str) -> Option<(f64, f64)> {
    let text = std::fs::read_to_string(run_dir()?.join("dockpos")).ok()?;
    let app = app.to_lowercase();
    text.lines().find_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() >= 3 && f[0].split(',').any(|k| k == app) {
            Some((f[1].parse().ok()?, f[2].parse().ok()?))
        } else {
            None
        }
    })
}

/// One row of the funnel: where it goes (x, width, y) for progress `p` (0 the window as it is, 1 inside the icon).
fn row_geometry(a: &Anim, v: f64, p: f64) -> (f64, f64, f64) {
    // The bottom rows lead and the top follows: each row has its own progress.
    let lag = 0.55;
    let q = (p * (1.0 + lag) - (1.0 - v) * lag).clamp(0.0, 1.0);
    let squeeze = smooth(q);
    let fall = q * q * (3.0 - 2.0 * q);
    // Narrowing: the cosine shape gives the neck; the centre drifts towards the icon.
    let width = a.w + (a.iw - a.w) * squeeze;
    let cx = (a.x + a.w / 2.0) + (a.ix - (a.x + a.w / 2.0)) * smooth(q * 1.1);
    let y_home = a.y + v * a.h;
    let y = y_home + (a.iy - y_home) * fall;
    (cx - width / 2.0, width, y)
}

fn draw(cr: &cairo::Context, a: &Anim, p: f64) {
    let rows = ROWS;
    let (iw, ih) = (a.image.width() as f64, a.image.height() as f64);
    let sh = ih / rows as f64;
    let alpha = 1.0 - smooth((p - 0.82) / 0.18);
    // The fade at the end is applied to the whole funnel at once.
    let fading = alpha < 0.999;
    if fading {
        cr.push_group();
    }
    let pattern = cairo::SurfacePattern::create(&a.image);
    pattern.set_extend(cairo::Extend::Pad);
    pattern.set_filter(cairo::Filter::Bilinear);
    // Each row of the funnel is a strip of the window's picture stretched into its place: one pattern, moved for
    // every row, filling a rectangle (no clipping and no copies).
    let mut edge = row_geometry(a, 0.0, p);
    for r in 0..rows {
        let (x0, w0, y0) = edge;
        edge = row_geometry(a, (r + 1) as f64 / rows as f64, p);
        let y1 = edge.2;
        let (top, dh) = (y0.min(y1), (y1 - y0).abs() + 1.0);
        let (kx, ky) = (iw / w0.max(0.5), sh / dh.max(0.5));
        pattern.set_matrix(cairo::Matrix::new(kx, 0.0, 0.0, ky, -x0 * kx, r as f64 * sh - top * ky));
        let _ = cr.set_source(&pattern);
        cr.rectangle(x0, top, w0, dh);
        let _ = cr.fill();
    }
    if fading {
        if cr.pop_group_to_source().is_ok() {
            let _ = cr.paint_with_alpha(alpha);
        }
    }
}

/// The picture as something cairo can draw (made once per animation).
fn to_surface(p: &gtk::gdk_pixbuf::Pixbuf) -> Option<cairo::ImageSurface> {
    let (w, h, n, stride) = (p.width(), p.height(), p.n_channels() as usize, p.rowstride() as usize);
    let mut surface = cairo::ImageSurface::create(cairo::Format::Rgb24, w, h).ok()?;
    let out_stride = surface.stride() as usize;
    let bytes = p.read_pixel_bytes();
    {
        let mut data = surface.data().ok()?;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = y * stride + x * n;
                let o = y * out_stride + x * 4;
                // cairo's RGB24 is B, G, R, unused on a little-endian machine.
                data[o] = bytes[i + 2];
                data[o + 1] = bytes[i + 1];
                data[o + 2] = bytes[i];
                data[o + 3] = 255;
            }
        }
    }
    Some(surface)
}

fn main() -> glib::ExitCode {
    let Some(_lock) = pear_core::single_instance("genie") else {
        eprintln!("pear-genie is already running");
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.pearui.genie").flags(gtk::gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        if let Some(display) = gdk::Display::default() {
            let css = gtk::CssProvider::new();
            css.load_from_string("window.pear-genie { background: transparent; }");
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    });
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("pear-genie");
        window.init_layer_shell();
        window.set_namespace(Some("pear-genie"));
        window.set_layer(Layer::Overlay);
        for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(e, true);
        }
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::None);

        let current: Rc<RefCell<Option<Anim>>> = Rc::new(RefCell::new(None));
        let progress = Rc::new(Cell::new(0.0f64));
        let area = gtk::DrawingArea::new();
        {
            let (current, progress) = (current.clone(), progress.clone());
            area.set_draw_func(move |_, cr, _, _| {
                if let Some(a) = current.borrow().as_ref() {
                    draw(cr, a, progress.get());
                }
            });
        }
        window.set_child(Some(&area));
        window.present();
        // The overlay never takes the pointer: its input region is empty.
        {
            let w2 = window.clone();
            glib::idle_add_local_once(move || {
                if let Some(surface) = w2.surface() {
                    surface.set_input_region(&cairo::Region::create());
                }
            });
        }

        // Watch for requests.
        let last_seq = Rc::new(Cell::new(0u32));
        {
            let (current, progress, area, last_seq) = (current.clone(), progress.clone(), area.clone(), last_seq.clone());
            glib::timeout_add_local(Duration::from_millis(12), move || {
                let Some(dir) = run_dir() else { return glib::ControlFlow::Continue };
                let Ok(line) = std::fs::read_to_string(dir.join("genie")) else { return glib::ControlFlow::Continue };
                let f: Vec<&str> = line.trim().split('\t').collect();
                if f.len() < 7 {
                    return glib::ControlFlow::Continue;
                }
                let seq: u32 = f[1].parse().unwrap_or(0);
                if seq == 0 || seq == last_seq.get() {
                    return glib::ControlFlow::Continue;
                }
                last_seq.set(seq);
                let Some(image) = gtk::gdk_pixbuf::Pixbuf::from_file(dir.join("genie.ppm")).ok().and_then(|p| to_surface(&p)) else { return glib::ControlFlow::Continue };
                let n = |i: usize| f[i].parse::<f64>().unwrap_or(0.0);
                let (sw, sh) = (area.width() as f64, area.height() as f64);
                let (ix, from_bottom) = icon_for(f[6]).unwrap_or((sw / 2.0, 60.0));
                let anim = Anim {
                    restore: f[0] == "restore",
                    image,
                    x: n(2),
                    y: n(3),
                    w: n(4),
                    h: n(5),
                    ix,
                    iy: sh - from_bottom,
                    iw: 34.0,
                    start: glib::monotonic_time(),
                };
                let restore = anim.restore;
                *current.borrow_mut() = Some(anim);
                progress.set(if restore { 1.0 } else { 0.0 });
                area.queue_draw();
                // Frames until it has played.
                let (current, progress) = (current.clone(), progress.clone());
                area.add_tick_callback(move |area, _| {
                    let (start, restore) = match current.borrow().as_ref() {
                        Some(a) => (a.start, a.restore),
                        None => return glib::ControlFlow::Break,
                    };
                    let ms = (glib::monotonic_time() - start) as f64 / 1000.0;
                    // PEAR_GENIE_SLOW=10 plays it ten times slower (for looking at the effect).
                    let slow: f64 = std::env::var("PEAR_GENIE_SLOW").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
                    let t = (ms / (slow * if restore { RESTORE_MS } else { MINIMIZE_MS })).clamp(0.0, 1.0);
                    // Minimizing eases in (it picks up speed into the icon); restoring opens fast and settles.
                    let p = if restore { (1.0 - t).powi(3) } else { t * t * (3.0 - 2.0 * t) * 0.35 + t * t * 0.65 };
                    progress.set(p);
                    area.queue_draw();
                    if t >= 1.0 {
                        // Done: clear the picture.
                        let (current, area) = (current.clone(), area.clone());
                        glib::idle_add_local_once(move || {
                            *current.borrow_mut() = None;
                            area.queue_draw();
                        });
                        return glib::ControlFlow::Break;
                    }
                    glib::ControlFlow::Continue
                });
                glib::ControlFlow::Continue
            });
        }
        std::mem::forget(window);
    });
    app.run_with_args::<&str>(&[])
}
