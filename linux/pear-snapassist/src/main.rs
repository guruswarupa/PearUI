//! pear-snapassist: Snap Assist. After a window is snapped to one half of the screen, the other half shows the other open
//! windows as pictures; click one and it fills that half. Esc or a click on the empty glass dismisses it.
//!
//! The compositor writes the request in `$XDG_RUNTIME_DIR/pear/snap-assist` (`seq id x y w h fx fy fw fh`: the window that was
//! snapped, the free area in pixels, and as fractions for the `snap` command) and starts this program.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const CSS: &str = "
window.snapassist { background: transparent; }
.sa-title { font-size: 13px; font-weight: 600; color: white; text-shadow: 0 1px 4px rgba(0,0,0,0.6); }
button.sa-card { background: rgba(255,255,255,0.12); border: 2px solid transparent; border-radius: 12px; padding: 7px; box-shadow: none; min-height: 0; min-width: 0; color: white; }
button.sa-card:hover { background: rgba(255,255,255,0.24); border-color: alpha(@pear_accent, 0.95); }
.sa-shot { border-radius: 7px; background: rgba(0,0,0,0.35); }
.sa-name { font-size: 12px; font-weight: 600; color: white; text-shadow: 0 1px 4px rgba(0,0,0,0.6); }
";

/// How much of the free area's height the Dock takes at the bottom.
const DOCK_ROOM: i32 = 104;

#[derive(Clone, Debug)]
struct Request {
    seq: u32,
    id: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    frac: (f64, f64, f64, f64),
}

#[derive(Clone)]
struct Win {
    id: u32,
    app: String,
    title: String,
}

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pear"))
}

fn read_request() -> Option<Request> {
    let text = std::fs::read_to_string(run_dir()?.join("snap-assist")).ok()?;
    let f: Vec<&str> = text.trim().split('\t').collect();
    if f.len() < 10 {
        return None;
    }
    Some(Request {
        seq: f[0].parse().ok()?,
        id: f[1].parse().ok()?,
        x: f[2].parse().ok()?,
        y: f[3].parse().ok()?,
        w: f[4].parse().ok()?,
        h: f[5].parse().ok()?,
        frac: (f[6].parse().ok()?, f[7].parse().ok()?, f[8].parse().ok()?, f[9].parse().ok()?),
    })
}

/// The windows that could fill the free half: all but the one just snapped and the ones Stage Manager has tucked away.
fn others(except: u32) -> Vec<Win> {
    let text = run_dir().and_then(|d| std::fs::read_to_string(d.join("windows")).ok()).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 5 || f[2] == "2" {
                return None;
            }
            let id: u32 = f[0].parse().ok()?;
            (id != except).then(|| Win { id, app: f[1].to_string(), title: f[4].to_string() })
        })
        .collect()
}

fn send(command: String) {
    if let Some(dir) = run_dir() {
        let _ = std::fs::write(dir.join("cmd"), command);
    }
}

fn thumb(id: u32) -> Option<gdk::Texture> {
    let file = run_dir()?.join("thumbs").join(format!("{id}.ppm"));
    gtk::gdk_pixbuf::Pixbuf::from_file(file).ok().map(|p| gdk::Texture::for_pixbuf(&p))
}

fn app_image(app: &str) -> gtk::Image {
    let info = [format!("{app}.desktop"), format!("{}.desktop", app.to_lowercase())].iter().find_map(|d| gio::DesktopAppInfo::new(d));
    let image = gtk::Image::new();
    match info.and_then(|i| i.icon()) {
        Some(icon) => image.set_from_gicon(&icon),
        None => image.set_icon_name(Some("application-x-executable")),
    }
    image.set_pixel_size(18);
    image
}

struct Assist {
    window: gtk::ApplicationWindow,
    flow: gtk::FlowBox,
    request: RefCell<Request>,
    pictures: RefCell<Vec<(u32, gtk::Picture)>>,
}

fn fill(a: &Rc<Assist>) {
    let req = a.request.borrow().clone();
    while let Some(c) = a.flow.first_child() {
        a.flow.remove(&c);
    }
    let wins = others(req.id);
    let cols = wins.len().clamp(1, if req.w > 700 { 3 } else { 2 }) as u32;
    a.flow.set_max_children_per_line(cols);
    let shot_w = ((req.w - 80) / cols as i32 - 40).clamp(150, 300);
    let shot_h = shot_w * 5 / 8;
    let mut pictures = Vec::new();
    for w in &wins {
        let picture = gtk::Picture::new();
        picture.add_css_class("sa-shot");
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_size_request(shot_w, shot_h);
        if let Some(t) = thumb(w.id) {
            picture.set_paintable(Some(&t));
        }
        let name = gtk::Label::new(Some(if w.title.is_empty() { &w.app } else { &w.title }));
        name.add_css_class("sa-name");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_max_width_chars(((shot_w / 8).max(12)) as i32);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.set_halign(gtk::Align::Center);
        line.append(&app_image(&w.app));
        line.append(&name);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
        column.append(&picture);
        column.append(&line);
        let card = gtk::Button::new();
        card.add_css_class("sa-card");
        card.set_focusable(false);
        card.set_child(Some(&column));
        let (id, win, frac) = (w.id, a.window.clone(), req.frac);
        card.connect_clicked(move |_| {
            // Bring it back if it is hidden, then put it in the free half.
            send(format!("focus {id}"));
            let win = win.clone();
            glib::timeout_add_local_once(Duration::from_millis(450), move || {
                send(format!("snap {id} {} {} {} {}", frac.0, frac.1, frac.2, frac.3));
                let win = win.clone();
                glib::timeout_add_local_once(Duration::from_millis(200), move || win.close());
            });
        });
        a.flow.append(&card);
        pictures.push((w.id, picture));
    }
    if !wins.is_empty() {
        send(format!("thumb {}", wins.iter().map(|w| w.id.to_string()).collect::<Vec<_>>().join(" ")));
    }
    *a.pictures.borrow_mut() = pictures;
}

fn build(app: &gtk::Application) {
    let Some(req) = read_request() else {
        app.quit();
        return;
    };
    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class("snapassist");
    window.init_layer_shell();
    window.set_namespace(Some("pear-snapassist"));
    window.set_layer(Layer::Overlay);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_margin(Edge::Top, req.y);
    window.set_margin(Edge::Left, req.x);
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    // not over the Dock at the bottom of the screen
    let height = (req.h - DOCK_ROOM).max(240);
    window.set_default_size(req.w, height);

    let title = gtk::Label::new(Some("Choose a window to snap"));
    title.add_css_class("sa-title");
    title.set_margin_top(18);
    title.set_margin_bottom(14);
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_halign(gtk::Align::Center);
    flow.set_valign(gtk::Align::Start);
    flow.set_column_spacing(16);
    flow.set_row_spacing(16);
    flow.set_homogeneous(true);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_child(Some(&flow));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.set_size_request(req.w, height);
    column.append(&title);
    column.append(&scroll);
    let glass = gtk::Overlay::new();
    glass.set_child(Some(&pear_ui::frost_area(0.0)));
    glass.add_overlay(&column);
    glass.set_measure_overlay(&column, true);
    window.set_child(Some(&glass));

    let a = Rc::new(Assist { window: window.clone(), flow, request: RefCell::new(req), pictures: RefCell::new(Vec::new()) });
    fill(&a);

    // a click on the empty glass, or Esc, dismisses it
    let click = gtk::GestureClick::new();
    {
        let (w, flow) = (window.clone(), a.flow.clone());
        click.connect_released(move |_, _, x, y| {
            let over_card = column_has_card(&flow, x, y);
            if !over_card {
                w.close();
            }
        });
    }
    scroll.add_controller(click);
    let keys = gtk::EventControllerKey::new();
    {
        let w = window.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                w.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(keys);

    // fresher pictures as they arrive, and a new request (another window snapped) replaces this one
    {
        let a2 = Rc::clone(&a);
        glib::timeout_add_local(Duration::from_millis(300), move || {
            if let Some(new) = read_request() {
                if new.seq != a2.request.borrow().seq {
                    a2.window.set_margin(Edge::Top, new.y);
                    a2.window.set_margin(Edge::Left, new.x);
                    a2.window.set_default_size(new.w, (new.h - DOCK_ROOM).max(240));
                    *a2.request.borrow_mut() = new;
                    fill(&a2);
                }
            }
            for (id, picture) in a2.pictures.borrow().iter() {
                if let Some(t) = thumb(*id) {
                    picture.set_paintable(Some(&t));
                }
            }
            glib::ControlFlow::Continue
        });
    }
    // it does not stay around for ever
    {
        let w = window.clone();
        glib::timeout_add_local_once(Duration::from_secs(20), move || w.close());
    }
    window.present();
}

fn column_has_card(flow: &gtk::FlowBox, x: f64, y: f64) -> bool {
    // (x, y) are in the scrolled window; the cards live in `flow`.
    flow.pick(x, y, gtk::PickFlags::DEFAULT).is_some_and(|w| w.is::<gtk::Button>() || w.ancestor(gtk::Button::static_type()).is_some())
}

fn main() -> glib::ExitCode {
    let Some(_lock) = pear_core::single_instance("snapassist") else {
        // One is already open: it notices the new request by itself.
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.pearui.snapassist").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        pear_ui::install_css(CSS);
        pear_ui::watch_config(|_| {});
    });
    app.connect_activate(|app| {
        if app.windows().is_empty() {
            build(app);
        }
    });
    app.run_with_args::<&str>(&[])
}
