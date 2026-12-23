//! pear-mission: Mission Control. Every window of the desktop you are on, as a picture you can click, with the virtual
//! desktops in a strip along the top: click one to go there, drag a window onto one to send it there, "+" for a new one.
//! Open it with Super+Tab, Ctrl+Up, F3 or a hot corner; the same again, or Esc, closes it.
//!
//! The compositor publishes `$XDG_RUNTIME_DIR/pear/desktops` (`current TAB n`, then `id TAB desktop TAB minimized TAB app_id
//! TAB title` per window), makes `thumbs/<id>.ppm` when asked with `thumb <ids>`, and obeys `focus <id>`, `desk <n>` and
//! `movewin <id> <n>` in `pear/cmd`.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};

const CSS: &str = "
.mc-root { padding: 22px 40px 40px 40px; }
.mc-strip { margin-bottom: 26px; }
.mc-desk { background: none; border: 2px solid transparent; border-radius: 10px; padding: 0; min-height: 0; min-width: 0; box-shadow: none; }
.mc-desk.current { border-color: rgba(255,255,255,0.85); }
.mc-desk:hover { border-color: alpha(@pear_accent, 0.9); }
.mc-desk.drop { border-color: @pear_accent; background: alpha(@pear_accent, 0.35); }
.mc-desk-name { font-size: 12px; font-weight: 600; color: white; text-shadow: 0 1px 4px rgba(0,0,0,0.6); }
.mc-desk-count { font-size: 11px; color: rgba(255,255,255,0.75); text-shadow: 0 1px 4px rgba(0,0,0,0.6); }
button.mc-add { background: rgba(255,255,255,0.14); border: 2px dashed rgba(255,255,255,0.45); border-radius: 10px; color: white; min-width: 70px; min-height: 96px; box-shadow: none; padding: 0; }
button.mc-add:hover { background: rgba(255,255,255,0.28); }
button.mc-card { background: rgba(255,255,255,0.10); border: 2px solid transparent; border-radius: 14px; padding: 8px; box-shadow: none; min-height: 0; min-width: 0; color: white; }
button.mc-card:hover { background: rgba(255,255,255,0.20); border-color: alpha(@pear_accent, 0.95); }
.mc-shot { border-radius: 8px; background: rgba(0,0,0,0.35); }
.mc-title { font-size: 12.5px; font-weight: 600; color: white; text-shadow: 0 1px 4px rgba(0,0,0,0.6); }
.mc-empty { font-size: 16px; color: rgba(255,255,255,0.7); }
";

const SHOT_W: i32 = 300;
const SHOT_H: i32 = 190;

#[derive(Clone, PartialEq, Debug)]
struct Win {
    id: u32,
    desktop: usize,
    minimized: bool,
    app: String,
    title: String,
}

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pear"))
}

fn read_state() -> (usize, Vec<Win>) {
    let text = run_dir().and_then(|d| std::fs::read_to_string(d.join("desktops")).ok()).unwrap_or_default();
    let mut current = 1;
    let mut wins = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f.as_slice() {
            ["current", n] => current = n.parse().unwrap_or(1),
            [id, desk, min, app, title] => {
                if let (Ok(id), Ok(desktop)) = (id.parse(), desk.parse()) {
                    wins.push(Win { id, desktop, minimized: *min == "1", app: app.to_string(), title: title.to_string() });
                }
            }
            _ => {}
        }
    }
    (current, wins)
}

fn send(command: String) {
    if let Some(dir) = run_dir() {
        let _ = std::fs::create_dir_all(&dir);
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
    image.set_pixel_size(20);
    image
}

struct Mission {
    window: gtk::ApplicationWindow,
    strip: gtk::Box,
    grid: gtk::FlowBox,
    empty: gtk::Label,
    current: usize,
    shown: usize,
    wins: Vec<Win>,
    last: Option<(usize, Vec<Win>, usize)>,
    pictures: Vec<(u32, gtk::Picture)>,
}

type Shared = Rc<RefCell<Mission>>;

fn desk_tile(m: &Shared, n: usize, count: usize, is_current: bool, shown: bool) -> gtk::Button {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let area = gtk::DrawingArea::new();
    area.set_content_width(170);
    area.set_content_height(96);
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        // rounded corners, the wallpaper in miniature
        let r = 8.0;
        cr.new_sub_path();
        cr.arc(w - r, r, r, -std::f64::consts::FRAC_PI_2, 0.0);
        cr.arc(w - r, h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
        cr.arc(r, h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
        cr.arc(r, r, r, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
        cr.close_path();
        cr.clip();
        cr.scale(w / 1366.0, h / 768.0);
        pear_ui::paint_blurred_wallpaper(cr, 1366.0, 768.0);
        cr.identity_matrix();
        cr.set_source_rgba(0.0, 0.0, 0.0, if shown { 0.0 } else { 0.18 });
        let _ = cr.paint();
    });
    let name = gtk::Label::new(Some(&format!("Desktop {n}")));
    name.add_css_class("mc-desk-name");
    let sub = gtk::Label::new(Some(&match count { 0 => "Empty".to_string(), 1 => "1 window".to_string(), c => format!("{c} windows") }));
    sub.add_css_class("mc-desk-count");
    column.append(&area);
    column.append(&name);
    column.append(&sub);
    let b = gtk::Button::new();
    b.set_child(Some(&column));
    b.add_css_class("mc-desk");
    b.set_focusable(false);
    if is_current {
        b.add_css_class("current");
    }
    // click: go there; a window dropped on it moves there
    {
        let window = m.borrow().window.clone();
        b.connect_clicked(move |_| {
            send(format!("desk {n}"));
            window.close();
        });
    }
    let drop = gtk::DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
    {
        let (b1, b2) = (b.clone(), b.clone());
        drop.connect_enter(move |_, _, _| {
            b1.add_css_class("drop");
            gdk::DragAction::MOVE
        });
        drop.connect_leave(move |_| b2.remove_css_class("drop"));
        drop.connect_drop(move |_, value, _, _| {
            if let Some(id) = value.get::<String>().ok().and_then(|s| s.parse::<u32>().ok()) {
                send(format!("movewin {id} {n}"));
                return true;
            }
            false
        });
    }
    b.add_controller(drop);
    b
}

fn rebuild(m: &Shared) {
    let (current, wins) = read_state();
    {
        let mut me = m.borrow_mut();
        // follow the desktop the compositor is on, until you look at another one
        if me.last.as_ref().map(|(c, _, _)| *c) != Some(current) {
            me.shown = current;
        }
        let key = (current, wins.clone(), me.shown);
        if me.last.as_ref() == Some(&key) {
            return;
        }
        me.last = Some(key);
        me.current = current;
        me.wins = wins;
    }
    let (strip, grid, empty, window) = {
        let me = m.borrow();
        (me.strip.clone(), me.grid.clone(), me.empty.clone(), me.window.clone())
    };
    let (current, shown, wins) = {
        let me = m.borrow();
        (me.current, me.shown, me.wins.clone())
    };
    let count = wins.iter().map(|w| w.desktop).chain(std::iter::once(current)).max().unwrap_or(1);

    while let Some(c) = strip.first_child() {
        strip.remove(&c);
    }
    for n in 1..=count.min(10) {
        let on = wins.iter().filter(|w| w.desktop == n).count();
        let tile = desk_tile(m, n, on, n == current, n == shown);
        // hovering a desktop shows its windows below
        let motion = gtk::EventControllerMotion::new();
        {
            let m2 = Rc::clone(m);
            motion.connect_enter(move |_, _, _| {
                if m2.borrow().shown != n {
                    m2.borrow_mut().shown = n;
                    m2.borrow_mut().last = None;
                    rebuild(&m2);
                }
            });
        }
        tile.add_controller(motion);
        strip.append(&tile);
    }
    if count < 10 {
        let add = gtk::Button::from_icon_name("list-add-symbolic");
        add.add_css_class("mc-add");
        add.set_focusable(false);
        add.set_valign(gtk::Align::Start);
        add.set_tooltip_text(Some("New Desktop"));
        let w2 = window.clone();
        add.connect_clicked(move |_| {
            send(format!("desk {}", count + 1));
            w2.close();
        });
        strip.append(&add);
    }

    // the windows of the desktop being looked at
    while let Some(c) = grid.first_child() {
        grid.remove(&c);
    }
    let mut pictures = Vec::new();
    let here: Vec<&Win> = wins.iter().filter(|w| w.desktop == shown).collect();
    empty.set_visible(here.is_empty());
    // as many columns as windows (up to four), so a few windows sit in the middle instead of the left
    grid.set_max_children_per_line(here.len().clamp(1, 4) as u32);
    for w in &here {
        let picture = gtk::Picture::new();
        picture.add_css_class("mc-shot");
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_size_request(SHOT_W, SHOT_H);
        if let Some(t) = thumb(w.id) {
            picture.set_paintable(Some(&t));
        }
        let title = gtk::Label::new(Some(if w.title.is_empty() { &w.app } else { &w.title }));
        title.add_css_class("mc-title");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_max_width_chars(26);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.set_halign(gtk::Align::Center);
        line.append(&app_image(&w.app));
        line.append(&title);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        column.append(&picture);
        column.append(&line);
        let card = gtk::Button::new();
        card.add_css_class("mc-card");
        card.set_child(Some(&column));
        card.set_focusable(false);
        let (id, win) = (w.id, window.clone());
        card.connect_clicked(move |_| {
            send(format!("focus {id}"));
            win.close();
        });
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::MOVE);
        source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&id.to_string().to_value())));
        card.add_controller(source);
        grid.append(&card);
        pictures.push((w.id, picture));
    }
    m.borrow_mut().pictures = pictures;
    // fresh pictures of these windows
    if !here.is_empty() {
        send(format!("thumb {}", here.iter().map(|w| w.id.to_string()).collect::<Vec<_>>().join(" ")));
    }
}

fn refresh_pictures(m: &Shared) {
    for (id, picture) in &m.borrow().pictures {
        if let Some(t) = thumb(*id) {
            picture.set_paintable(Some(&t));
        }
    }
}

fn build(app: &gtk::Application) {
    let window = pear_ui::fullscreen_overlay(app, "pear-mission", true);
    window.add_css_class("mission");

    let strip = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    strip.add_css_class("mc-strip");
    strip.set_halign(gtk::Align::Center);
    let grid = gtk::FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_halign(gtk::Align::Center);
    grid.set_valign(gtk::Align::Start);
    grid.set_max_children_per_line(4);
    grid.set_min_children_per_line(1);
    grid.set_column_spacing(22);
    grid.set_row_spacing(22);
    grid.set_homogeneous(true);
    let empty = gtk::Label::new(Some("No windows on this desktop"));
    empty.add_css_class("mc-empty");
    empty.set_vexpand(true);
    empty.set_valign(gtk::Align::Center);
    empty.set_visible(false);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("mc-root");
    root.append(&strip);
    root.append(&grid);
    root.append(&empty);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&root));
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);

    let glass = gtk::Overlay::new();
    glass.set_child(Some(&pear_ui::frost_launchpad()));
    glass.add_overlay(&scroll);
    window.set_child(Some(&glass));

    // a click on the empty glass closes it
    let click = gtk::GestureClick::new();
    {
        let (w, root, grid) = (window.clone(), root.clone(), grid.clone());
        click.connect_released(move |g, _, x, y| {
            let hit = root.pick(x, y, gtk::PickFlags::DEFAULT);
            let on_content = hit.is_some_and(|h| h.is::<gtk::Button>() || h.ancestor(gtk::Button::static_type()).is_some() || h.ancestor(gtk::DrawingArea::static_type()).is_some());
            let _ = (&grid, g);
            if !on_content {
                w.close();
            }
        });
    }
    scroll.add_controller(click);

    let m: Shared = Rc::new(RefCell::new(Mission {
        window: window.clone(),
        strip,
        grid,
        empty,
        current: 1,
        shown: 1,
        wins: Vec::new(),
        last: None,
        pictures: Vec::new(),
    }));
    rebuild(&m);
    {
        let m2 = Rc::clone(&m);
        glib::timeout_add_local(Duration::from_millis(350), move || {
            rebuild(&m2);
            refresh_pictures(&m2);
            glib::ControlFlow::Continue
        });
    }
    window.present();
}

fn main() -> glib::ExitCode {
    // Running it again while it is open closes it, so the shortcut toggles Mission Control.
    let Some(_toggle) = pear_core::toggle_instance("mission") else { return glib::ExitCode::SUCCESS };
    let app = gtk::Application::builder().application_id("org.pearui.mission").flags(gio::ApplicationFlags::NON_UNIQUE).build();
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
