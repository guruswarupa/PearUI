//! pear-stage: the Stage Manager strip, as in the Windows build. The app in front stays on stage and the compositor tucks
//! the others away; this draws them down the left edge as small tilted cards (the thumbnail turned away from you a little,
//! with the app's icon at its corner). The strip stays out of the way: push the pointer against the left edge of the screen
//! and it slides in, the cards sliding in one after the other; move away and it slides out again. Hovering a card
//! turns it towards you; clicking it brings that app on stage.
//!
//! Files in `$XDG_RUNTIME_DIR/pear/`: `windows` (state 2 = tucked by Stage Manager), `stage-reveal` (the compositor writes
//! 1 while the pointer is pushed against the left edge), `thumbs/<id>.ppm` (made when asked with `thumb <ids>`), and `cmd`.

use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc, time::{Duration, Instant}};

use gtk4::{self as gtk, cairo, gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const CARD_W: f64 = 132.0;
const CARD_H: f64 = 98.0;
const PAD: f64 = 44.0; // room left and right of a card for the slide and the hover growth
const STRIP_W: f64 = 200.0;
const TILT: f64 = 24.0;
const SHOW_MS: f64 = 260.0;
const HIDE_MS: f64 = 180.0;
const CARD_MS: f64 = 340.0;
const STAGGER_MS: f64 = 70.0;

#[derive(Clone, PartialEq)]
struct Tucked {
    id: u32,
    app: String,
    title: String,
}

struct Card {
    id: u32,
    area: gtk::DrawingArea,
    thumb: Rc<RefCell<Option<cairo::ImageSurface>>>,
    hover: Rc<Cell<f64>>,
    hover_target: Rc<Cell<f64>>,
    appear: Rc<Cell<f64>>,
}

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pear"))
}

/// The tucked windows, one per app (the newest of each).
fn read_tucked() -> Vec<Tucked> {
    let Some(dir) = run_dir() else { return Vec::new() };
    let text = std::fs::read_to_string(dir.join("windows")).unwrap_or_default();
    let mut out: Vec<Tucked> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.splitn(5, '\t').collect();
        if f.len() < 5 || f[2] != "2" {
            continue;
        }
        let t = Tucked { id: f[0].parse().unwrap_or(0), app: f[1].to_string(), title: f[4].to_string() };
        out.retain(|o| o.app != t.app);
        out.push(t);
    }
    out
}

fn send(cmd: String) {
    if let Some(dir) = run_dir() {
        let _ = std::fs::write(dir.join("cmd"), cmd);
    }
}

fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ease_in(t: f64) -> f64 {
    t.clamp(0.0, 1.0).powi(3)
}

/// The picture as something cairo can draw.
fn to_surface(p: &gtk::gdk_pixbuf::Pixbuf) -> Option<cairo::ImageSurface> {
    let (w, h, n, stride) = (p.width(), p.height(), p.n_channels() as usize, p.rowstride() as usize);
    let mut surface = cairo::ImageSurface::create(cairo::Format::Rgb24, w, h).ok()?;
    let out_stride = surface.stride() as usize;
    let bytes = p.read_pixel_bytes();
    {
        let mut data = surface.data().ok()?;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let (i, o) = (y * stride + x * n, y * out_stride + x * 4);
                data[o] = bytes[i + 2];
                data[o + 1] = bytes[i + 1];
                data[o + 2] = bytes[i];
                data[o + 3] = 255;
            }
        }
    }
    Some(surface)
}

fn load_thumb(id: u32) -> Option<cairo::ImageSurface> {
    let file = run_dir()?.join("thumbs").join(format!("{id}.ppm"));
    gtk::gdk_pixbuf::Pixbuf::from_file(file).ok().and_then(|p| to_surface(&p))
}

/// The app's icon as a small picture for the corner of its card.
fn app_icon(app: &str) -> Option<gtk::gdk_pixbuf::Pixbuf> {
    let info = [format!("{app}.desktop"), format!("{}.desktop", app.to_lowercase())].iter().find_map(|d| gio::DesktopAppInfo::new(d))?;
    let icon = info.icon()?;
    let display = gdk::Display::default()?;
    let theme = gtk::IconTheme::for_display(&display);
    let paintable = theme.lookup_by_gicon(&icon, 30, 1, gtk::TextDirection::None, gtk::IconLookupFlags::empty());
    let file = paintable.file()?;
    gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(file.path()?, 30, 30, true).ok()
}

fn draw_card(cr: &cairo::Context, w: f64, h: f64, thumb: &Option<cairo::ImageSurface>, icon: &Option<gtk::gdk_pixbuf::Pixbuf>, hover: f64, appear: f64) {
    // Coming in: slides in from the left edge and fades up.
    let slide = -(1.0 - ease_out(appear)) * (CARD_W + 40.0);
    let _ = cr.save();
    // Hovering turns the card towards you (less tilt) and grows it a little.
    let tilt = TILT * (1.0 - 0.65 * hover) / TILT;
    let grow = 1.0 + 0.06 * hover;
    cr.translate(w / 2.0 + slide, h / 2.0);
    cr.scale(grow, grow);
    cr.translate(-CARD_W / 2.0, -CARD_H / 2.0);

    // The tilted picture: columns, each a little shorter than the one before it (it recedes to the right).
    let right = 1.0 - 0.30 * tilt;
    let width = CARD_W * (1.0 - 0.09 * tilt);
    let slices = 44;
    let alpha = ease_out(appear);
    cr.push_group();
    // The card's body: a dark base so a missing picture still shows a card.
    if let Some(surface) = thumb {
        let (iw, ih) = (surface.width() as f64, surface.height() as f64);
        let pattern = cairo::SurfacePattern::create(surface);
        pattern.set_extend(cairo::Extend::Pad);
        pattern.set_filter(cairo::Filter::Bilinear);
        for i in 0..slices {
            let u0 = i as f64 / slices as f64;
            let u1 = (i + 1) as f64 / slices as f64;
            let s0 = 1.0 + (right - 1.0) * u0;
            let x0 = u0 * width;
            let dw = (u1 - u0) * width + 0.8;
            let dh = CARD_H * s0;
            let y0 = (CARD_H - dh) / 2.0;
            let (kx, ky) = (iw / width, ih / dh);
            // Across the card the picture runs straight (one source column per card column); only the height shrinks.
            pattern.set_matrix(cairo::Matrix::new(kx, 0.0, 0.0, ky, 0.0, -y0 * ky));
            let _ = cr.set_source(&pattern);
            cr.rectangle(x0, y0, dw, dh);
            let _ = cr.fill();
        }
    } else {
        let _ = cr.set_source_rgba(0.5, 0.5, 0.5, 0.25);
        cr.move_to(0.0, 0.0);
        cr.line_to(width, (CARD_H - CARD_H * right) / 2.0);
        cr.line_to(width, (CARD_H + CARD_H * right) / 2.0);
        cr.line_to(0.0, CARD_H);
        cr.close_path();
        let _ = cr.fill();
    }
    // Its thin edge.
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.18);
    cr.set_line_width(1.0);
    cr.move_to(0.5, 0.5);
    cr.line_to(width, (CARD_H - CARD_H * right) / 2.0);
    cr.line_to(width, (CARD_H + CARD_H * right) / 2.0);
    cr.line_to(0.5, CARD_H - 0.5);
    cr.close_path();
    let _ = cr.stroke();
    // The app's icon at the corner.
    if let Some(p) = icon {
        let _ = cr.save();
        cr.translate(-6.0, CARD_H - 26.0);
        cr.set_source_pixbuf(p, 0.0, 0.0);
        let _ = cr.paint();
        let _ = cr.restore();
    }
    if cr.pop_group_to_source().is_ok() {
        let _ = cr.paint_with_alpha(alpha);
    }
    let _ = cr.restore();
}

fn main() -> glib::ExitCode {
    let Some(_lock) = pear_core::single_instance("stage") else {
        eprintln!("pear-stage is already running");
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.pearui.stage").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        if let Some(display) = gdk::Display::default() {
            let css = gtk::CssProvider::new();
            css.load_from_string("window.pear-stage { background: transparent; }");
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    });
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("pear-stage");
        window.init_layer_shell();
        window.set_namespace(Some("pear-stage"));
        window.set_layer(Layer::Top);
        window.set_anchor(Edge::Left, true);
        window.set_exclusive_zone(0);
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_margin(Edge::Left, -(STRIP_W as i32));
        let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
        column.set_size_request(STRIP_W as i32, -1);
        window.set_child(Some(&column));

        let enabled = Rc::new(Cell::new(false));
        {
            let enabled = enabled.clone();
            pear_ui::watch_config(move |c| enabled.set(c.stage_manager));
        }
        let cards: Rc<RefCell<Vec<Card>>> = Rc::new(RefCell::new(Vec::new()));
        let shown: Rc<RefCell<Vec<Tucked>>> = Rc::new(RefCell::new(Vec::new()));
        let last_request = Rc::new(Cell::new(None::<Instant>));
        // 0 = hidden, 1 = fully in; moves towards the target by time.
        let slide = Rc::new(Cell::new(0.0f64));
        let revealed_at = Rc::new(Cell::new(None::<Instant>));
        let last_frame = Rc::new(Cell::new(None::<Instant>));

        let rebuild = {
            let (column, cards, shown) = (column.clone(), cards.clone(), shown.clone());
            move |wanted: &[Tucked]| {
                while let Some(c) = column.first_child() {
                    column.remove(&c);
                }
                cards.borrow_mut().clear();
                for t in wanted {
                    let area = gtk::DrawingArea::new();
                    area.set_content_width((CARD_W + PAD * 2.0) as i32);
                    area.set_content_height((CARD_H + 14.0) as i32);
                    area.set_tooltip_text(Some(if t.title.is_empty() { &t.app } else { &t.title }));
                    let thumb = Rc::new(RefCell::new(load_thumb(t.id)));
                    let (hover, hover_target, appear) = (Rc::new(Cell::new(0.0)), Rc::new(Cell::new(0.0)), Rc::new(Cell::new(0.0)));
                    let icon = app_icon(&t.app);
                    {
                        let (thumb, hover, appear) = (thumb.clone(), hover.clone(), appear.clone());
                        area.set_draw_func(move |_, cr, w, h| draw_card(cr, w as f64, h as f64, &thumb.borrow(), &icon, hover.get(), appear.get()));
                    }
                    let motion = gtk::EventControllerMotion::new();
                    {
                        let ht = hover_target.clone();
                        motion.connect_enter(move |_, _, _| ht.set(1.0));
                    }
                    {
                        let ht = hover_target.clone();
                        motion.connect_leave(move |_| ht.set(0.0));
                    }
                    area.add_controller(motion);
                    let click = gtk::GestureClick::new();
                    let id = t.id;
                    click.connect_released(move |_, _, _, _| send(format!("focus {id}")));
                    area.add_controller(click);
                    column.append(&area);
                    cards.borrow_mut().push(Card { id: t.id, area, thumb, hover, hover_target, appear });
                }
                *shown.borrow_mut() = wanted.to_vec();
            }
        };
        let rebuild = Rc::new(rebuild);

        // One loop does everything: reads what the compositor says, and moves the strip and its cards.
        {
            let (window, cards, shown, slide, revealed_at, last_frame, last_request, rebuild) =
                (window.clone(), cards.clone(), shown.clone(), slide.clone(), revealed_at.clone(), last_frame.clone(), last_request.clone(), rebuild.clone());
            glib::timeout_add_local(Duration::from_millis(16), move || {
                let now = Instant::now();
                let dt = last_frame.get().map(|t| now.duration_since(t).as_secs_f64() * 1000.0).unwrap_or(16.0).min(80.0);
                last_frame.set(Some(now));

                let wanted = if enabled.get() { read_tucked() } else { Vec::new() };
                let reveal = run_dir().and_then(|d| std::fs::read_to_string(d.join("stage-reveal")).ok()).is_some_and(|t| t.trim() == "1");
                let want_show = reveal && !wanted.is_empty();
                let changed = *shown.borrow() != wanted;
                if changed {
                    rebuild(&wanted);
                    // New cards that arrive while the strip is out slide in too.
                    last_request.set(None);
                    if slide.get() > 0.01 {
                        revealed_at.set(Some(now));
                    }
                }
                // The strip slides in (fast, easing out) and out (a little quicker, easing in).
                let before = slide.get();
                let mut p = before;
                if want_show {
                    if revealed_at.get().is_none() || before <= 0.0 {
                        revealed_at.set(Some(now));
                        for c in cards.borrow().iter() {
                            c.appear.set(0.0);
                        }
                    }
                    p = (before + dt / SHOW_MS).min(1.0);
                } else {
                    p = (before - dt / HIDE_MS).max(0.0);
                    if p <= 0.0 {
                        revealed_at.set(None);
                    }
                }
                slide.set(p);
                let eased = if want_show { ease_out(p) } else { 1.0 - ease_in(1.0 - p) };
                window.set_margin(Edge::Left, (-(1.0 - eased) * STRIP_W) as i32 + 6);
                window.set_opacity(eased);
                let visible = p > 0.0;
                if window.is_visible() != visible {
                    window.set_visible(visible);
                    if visible {
                        window.present();
                    }
                }
                if visible {
                    // The cards come in one after another, and turn towards the pointer.
                    let since = revealed_at.get().map(|t| now.duration_since(t).as_secs_f64() * 1000.0).unwrap_or(0.0);
                    for (i, c) in cards.borrow().iter().enumerate() {
                        let a = ((since - i as f64 * STAGGER_MS) / CARD_MS).clamp(0.0, 1.0);
                        let h = c.hover.get() + (c.hover_target.get() - c.hover.get()) * (1.0 - (-dt / 60.0).exp());
                        if (a - c.appear.get()).abs() > 0.001 || (h - c.hover.get()).abs() > 0.002 {
                            c.appear.set(a);
                            c.hover.set(h);
                            c.area.queue_draw();
                        }
                    }
                    // Fresh pictures every couple of seconds while it is out.
                    if want_show && last_request.get().is_none_or(|t: Instant| t.elapsed() > Duration::from_millis(2500)) {
                        let ids: Vec<String> = cards.borrow().iter().map(|c| c.id.to_string()).collect();
                        send(format!("thumb {}", ids.join(" ")));
                        last_request.set(Some(Instant::now()));
                    } else if want_show {
                        for c in cards.borrow().iter() {
                            if let Some(s) = load_thumb(c.id) {
                                *c.thumb.borrow_mut() = Some(s);
                            }
                        }
                    }
                }
                glib::ControlFlow::Continue
            });
        }
        window.set_visible(false);
        std::mem::forget(window);
    });
    app.run_with_args::<&str>(&[])
}
