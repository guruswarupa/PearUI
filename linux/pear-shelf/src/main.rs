//! pear-shelf: the Shelf, after the Windows build's: a place to gather files while you work. Drag files onto the panel (or onto
//! the thin tab at the right edge of the screen), go to another app, then drag them all out together. It holds links only:
//! it never copies, moves or deletes a file; "Remove" forgets the link. The list survives restarts in `~/.config/pear/shelf.json`
//! (a JSON array of paths, as on Windows).
//!
//!   pear-shelf            run in the background (the session starts it); it acts when `shelf_enabled` is on in Settings
//!   pear-shelf --toggle   show or hide the panel (Super+Shift+Y)

use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}, rc::Rc, time::{Duration, Instant}};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const CSS: &str = "
window.shelf { background: transparent; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; font-size: 13px; color: @pear_text; }
window.shelf-tab { background: transparent; }
.shelf-tabbar { background: alpha(@pear_text, 0.45); border-radius: 3px; min-width: 4px; margin: 0 0 0 2px; }
.shelf-tabbar.hot { background: @pear_accent; }
.shelf-panel { background: alpha(@pear_popup_bg, 0.96); border: 1px solid @pear_popup_border; border-radius: 14px; box-shadow: 0 10px 34px rgba(0,0,0,0.38); }
.shelf-title { font-size: 14px; font-weight: 600; }
.shelf-sub { font-size: 11.5px; opacity: 0.6; }
button.shelf-link { background: none; border: none; box-shadow: none; padding: 2px 8px; min-height: 0; border-radius: 6px; font-size: 12px; color: @pear_accent; }
button.shelf-link:hover { background: alpha(@pear_text, 0.1); }
button.shelf-link:disabled { opacity: 0.35; }
row.shelf-row { border-radius: 8px; padding: 0; margin: 1px 6px; }
row.shelf-row:hover { background: alpha(@pear_text, 0.08); }
row.shelf-row.missing { opacity: 0.45; }
button.shelf-x { background: none; border: none; box-shadow: none; padding: 0; min-width: 22px; min-height: 22px; border-radius: 11px; opacity: 0; color: @pear_text; }
row.shelf-row:hover button.shelf-x { opacity: 0.6; }
button.shelf-x:hover { opacity: 1; background: alpha(@pear_text, 0.15); }
list.shelf-list { background: none; }
.shelf-drop { border: 2px dashed @pear_accent; border-radius: 10px; background: alpha(@pear_accent, 0.12); }
.shelf-empty { opacity: 0.55; font-size: 13px; }
.shelf-dragall { background: alpha(@pear_accent, 0.18); border-radius: 8px; padding: 6px 10px; font-size: 12px; font-weight: 600; }
";

const PANEL_W: i32 = 280;
const PANEL_H: i32 = 420;

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).map(|d| d.join("pear"))
}

fn shelf_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("shelf.json"))
}

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pear"))
}

fn load() -> Vec<String> {
    let text = shelf_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    serde_json::from_str::<Vec<String>>(&text).unwrap_or_default()
}

fn save(items: &[String]) {
    if let Some(file) = shelf_file() {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_string(items).unwrap_or_else(|_| "[]".into())).is_ok() {
            let _ = std::fs::rename(&tmp, file);
        }
    }
}

struct Shelf {
    items: RefCell<Vec<String>>,
    enabled: Cell<bool>,
    edge_tab: Cell<bool>,
    panel: gtk::ApplicationWindow,
    tab: gtk::ApplicationWindow,
    list: gtk::ListBox,
    count: gtk::Label,
    empty: gtk::Label,
    clear: gtk::Button,
    drag_all: gtk::Box,
    /// Opened by a drag or by hovering the tab: it goes away again once the pointer has left.
    transient: Cell<bool>,
    left_at: Cell<Option<Instant>>,
    inside: Cell<bool>,
}

fn name_of(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string())
}

fn files_provider(paths: &[String]) -> gdk::ContentProvider {
    let files: Vec<gio::File> = paths.iter().map(gio::File::for_path).collect();
    gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value())
}

impl Shelf {
    fn add(self: &Rc<Self>, paths: Vec<String>) {
        let mut changed = false;
        {
            let mut items = self.items.borrow_mut();
            for p in paths {
                if !p.trim().is_empty() && !items.contains(&p) {
                    items.push(p);
                    changed = true;
                }
            }
            if changed {
                save(&items);
            }
        }
        self.rebuild();
    }

    fn remove(self: &Rc<Self>, path: &str) {
        self.items.borrow_mut().retain(|p| p != path);
        save(&self.items.borrow());
        self.rebuild();
    }

    fn clear_all(self: &Rc<Self>) {
        self.items.borrow_mut().clear();
        save(&[]);
        self.rebuild();
    }

    /// After a drag out: files that were moved somewhere else are no longer where the Shelf points, so they leave it.
    fn prune(self: &Rc<Self>) {
        let before = self.items.borrow().len();
        self.items.borrow_mut().retain(|p| Path::new(p).exists());
        if self.items.borrow().len() != before {
            save(&self.items.borrow());
        }
        self.rebuild();
    }

    fn rebuild(self: &Rc<Self>) {
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let items = self.items.borrow().clone();
        for path in &items {
            let exists = Path::new(path).exists();
            let ctype = gio::File::for_path(path).query_info("standard::content-type", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE).ok().and_then(|i| i.content_type()).map(|c| c.to_string()).unwrap_or_default();
            let thumb = pear_ui::file_thumb(path, &ctype, None, 36);
            thumb.set_size_request(36, 36);
            let name = gtk::Label::new(Some(&name_of(path)));
            name.set_xalign(0.0);
            name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            let dir = gtk::Label::new(Some(&Path::new(path).parent().map(|p| p.display().to_string()).unwrap_or_default().replace(&std::env::var("HOME").unwrap_or_default(), "~")));
            dir.add_css_class("shelf-sub");
            dir.set_xalign(0.0);
            dir.set_ellipsize(gtk::pango::EllipsizeMode::Start);
            let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
            text.set_hexpand(true);
            text.append(&name);
            text.append(&dir);
            let x = gtk::Button::from_icon_name("window-close-symbolic");
            x.add_css_class("shelf-x");
            x.set_focusable(false);
            x.set_tooltip_text(Some("Remove from Shelf"));
            x.set_valign(gtk::Align::Center);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            line.set_margin_start(8);
            line.set_margin_end(6);
            line.set_margin_top(5);
            line.set_margin_bottom(5);
            line.append(&thumb);
            line.append(&text);
            line.append(&x);
            let row = gtk::ListBoxRow::new();
            row.add_css_class("shelf-row");
            if !exists {
                row.add_css_class("missing");
            }
            row.set_child(Some(&line));
            row.set_tooltip_text(Some(path));
            {
                let (me, p) = (Rc::clone(self), path.clone());
                x.connect_clicked(move |_| me.remove(&p));
            }
            // drag this file out (or all the selected rows when this one is among them)
            let source = gtk::DragSource::new();
            source.set_actions(gdk::DragAction::COPY | gdk::DragAction::LINK);
            {
                let (me, p, row) = (Rc::clone(self), path.clone(), row.clone());
                source.connect_prepare(move |_, _, _| {
                    let selected: Vec<String> = me.list.selected_rows().iter().filter_map(|r| r.tooltip_text().map(|t| t.to_string())).collect();
                    if row.is_selected() && selected.len() > 1 { Some(files_provider(&selected)) } else { Some(files_provider(&[p.clone()])) }
                });
                let me = Rc::clone(self);
                source.connect_drag_end(move |_, _, _| {
                    let me = Rc::clone(&me);
                    glib::timeout_add_local_once(Duration::from_millis(400), move || me.prune());
                });
            }
            row.add_controller(source);
            // double click opens it
            let click = gtk::GestureClick::new();
            {
                let p = path.clone();
                click.connect_pressed(move |_, n, _, _| {
                    if n == 2 {
                        let _ = gio::AppInfo::launch_default_for_uri(&gio::File::for_path(&p).uri(), gio::AppLaunchContext::NONE);
                    }
                });
            }
            row.add_controller(click);
            self.list.append(&row);
        }
        let n = items.len();
        self.count.set_text(&match n { 0 => "Empty".into(), 1 => "1 item".into(), n => format!("{n} items") });
        self.empty.set_visible(n == 0);
        self.list.set_visible(n > 0);
        self.clear.set_sensitive(n > 0);
        self.drag_all.set_visible(n > 1);
    }

    fn show(self: &Rc<Self>, transient: bool) {
        if !self.enabled.get() {
            return;
        }
        self.transient.set(transient);
        self.left_at.set(None);
        self.prune();
        self.panel.set_visible(true);
        self.panel.present();
    }

    fn hide(&self) {
        self.panel.set_visible(false);
    }

    fn toggle(self: &Rc<Self>) {
        if self.panel.is_visible() { self.hide() } else { self.show(false) }
    }

    /// Settings changed: the Shelf and its tab on or off.
    fn apply(self: &Rc<Self>, config: &pear_core::Config) {
        self.enabled.set(config.shelf_enabled);
        self.edge_tab.set(config.shelf_edge_tab);
        if !config.shelf_enabled {
            self.hide();
        }
        self.tab.set_visible(config.shelf_enabled && config.shelf_edge_tab);
    }
}

fn build(app: &gtk::Application) {
    // ---- the panel
    let panel = gtk::ApplicationWindow::new(app);
    panel.add_css_class("shelf");
    panel.init_layer_shell();
    panel.set_namespace(Some("pear-shelf"));
    panel.set_layer(Layer::Overlay);
    panel.set_anchor(Edge::Right, true);
    panel.set_margin(Edge::Right, 8);
    panel.set_keyboard_mode(KeyboardMode::OnDemand);
    panel.set_exclusive_zone(-1);
    panel.set_default_size(PANEL_W, PANEL_H);

    let title = gtk::Label::new(Some("Shelf"));
    title.add_css_class("shelf-title");
    title.set_xalign(0.0);
    let count = gtk::Label::new(None);
    count.add_css_class("shelf-sub");
    count.set_xalign(0.0);
    let head_text = gtk::Box::new(gtk::Orientation::Vertical, 0);
    head_text.set_hexpand(true);
    head_text.append(&title);
    head_text.append(&count);
    let clear = gtk::Button::with_label("Clear");
    clear.add_css_class("shelf-link");
    clear.set_focusable(false);
    clear.set_valign(gtk::Align::Center);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    head.set_margin_start(16);
    head.set_margin_end(10);
    head.set_margin_top(12);
    head.set_margin_bottom(8);
    head.append(&head_text);
    head.append(&clear);

    let list = gtk::ListBox::new();
    list.add_css_class("shelf-list");
    list.set_selection_mode(gtk::SelectionMode::Multiple);
    list.set_activate_on_single_click(false);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_child(Some(&list));
    let empty = gtk::Label::new(Some("Drag files here"));
    empty.add_css_class("shelf-empty");
    empty.set_vexpand(true);
    empty.set_valign(gtk::Align::Center);

    let drag_all = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    drag_all.add_css_class("shelf-dragall");
    drag_all.set_margin_start(14);
    drag_all.set_margin_end(14);
    drag_all.set_margin_bottom(12);
    drag_all.set_margin_top(6);
    let drag_label = gtk::Label::new(Some("Drag all out"));
    drag_label.set_hexpand(true);
    drag_all.append(&drag_label);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.add_css_class("shelf-panel");
    body.set_size_request(PANEL_W, PANEL_H);
    body.append(&head);
    body.append(&scroll);
    body.append(&empty);
    body.append(&drag_all);
    panel.set_child(Some(&body));

    // ---- the edge tab
    let tab = gtk::ApplicationWindow::new(app);
    tab.add_css_class("shelf-tab");
    tab.init_layer_shell();
    tab.set_namespace(Some("pear-shelf-tab"));
    tab.set_layer(Layer::Overlay);
    tab.set_anchor(Edge::Right, true);
    tab.set_keyboard_mode(KeyboardMode::None);
    tab.set_exclusive_zone(-1);
    let bar = gtk::Box::new(gtk::Orientation::Vertical, 0);
    bar.add_css_class("shelf-tabbar");
    bar.set_size_request(6, 72);
    tab.set_child(Some(&bar));

    let shelf = Rc::new(Shelf {
        items: RefCell::new(load()),
        enabled: Cell::new(false),
        edge_tab: Cell::new(true),
        panel: panel.clone(),
        tab: tab.clone(),
        list,
        count,
        empty,
        clear: clear.clone(),
        drag_all: drag_all.clone(),
        transient: Cell::new(false),
        left_at: Cell::new(None),
        inside: Cell::new(false),
    });
    shelf.rebuild();

    {
        let me = Rc::clone(&shelf);
        clear.connect_clicked(move |_| me.clear_all());
    }
    // "Drag all out"
    {
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::COPY | gdk::DragAction::LINK);
        let me = Rc::clone(&shelf);
        source.connect_prepare(move |_, _, _| Some(files_provider(&me.items.borrow())));
        let me = Rc::clone(&shelf);
        source.connect_drag_end(move |_, _, _| {
            let me = Rc::clone(&me);
            glib::timeout_add_local_once(Duration::from_millis(400), move || me.prune());
        });
        drag_all.add_controller(source);
    }

    // dropping files on the panel or the tab
    for (widget, on_tab) in [(body.clone().upcast::<gtk::Widget>(), false), (bar.clone().upcast::<gtk::Widget>(), true)] {
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::LINK);
        {
            let (me, w) = (Rc::clone(&shelf), widget.clone());
            drop.connect_enter(move |_, _, _| {
                if on_tab {
                    me.show(true);
                }
                w.add_css_class("shelf-drop");
                gdk::DragAction::LINK
            });
            let w = widget.clone();
            drop.connect_leave(move |_| w.remove_css_class("shelf-drop"));
            let (me, w) = (Rc::clone(&shelf), widget.clone());
            drop.connect_drop(move |_, value, _, _| {
                w.remove_css_class("shelf-drop");
                let Ok(list) = value.get::<gdk::FileList>() else { return false };
                let paths: Vec<String> = list.files().iter().filter_map(|f| f.path()).map(|p| p.to_string_lossy().to_string()).collect();
                me.add(paths);
                true
            });
        }
        widget.add_controller(drop);
    }

    // hovering the tab for a moment opens the panel
    {
        let motion = gtk::EventControllerMotion::new();
        let over = Rc::new(Cell::new(false));
        let (me, o) = (Rc::clone(&shelf), Rc::clone(&over));
        motion.connect_enter(move |_, _, _| {
            o.set(true);
            let (me, o) = (Rc::clone(&me), Rc::clone(&o));
            glib::timeout_add_local_once(Duration::from_millis(350), move || {
                if me.tab.is_visible() && o.get() {
                    me.show(true);
                }
            });
        });
        let o = Rc::clone(&over);
        motion.connect_leave(move |_| o.set(false));
        bar.add_controller(motion);
    }
    // a panel that came out by itself goes back as soon as the pointer has been away for a moment
    {
        let motion = gtk::EventControllerMotion::new();
        let (a, b) = (Rc::clone(&shelf), Rc::clone(&shelf));
        motion.connect_enter(move |_, _, _| {
            a.inside.set(true);
            a.left_at.set(None);
        });
        motion.connect_leave(move |_| {
            b.inside.set(false);
            b.left_at.set(Some(Instant::now()));
        });
        body.add_controller(motion);
        let me = Rc::clone(&shelf);
        glib::timeout_add_local(Duration::from_millis(100), move || {
            if me.panel.is_visible() && me.transient.get() && !me.inside.get() {
                if let Some(t) = me.left_at.get() {
                    if t.elapsed() > Duration::from_millis(450) {
                        me.hide();
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }
    // Esc hides it
    {
        let keys = gtk::EventControllerKey::new();
        let me = Rc::clone(&shelf);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                me.hide();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        panel.add_controller(keys);
    }

    // settings, and requests from `pear-shelf --toggle`
    {
        let me = Rc::clone(&shelf);
        pear_ui::watch_config(move |config| me.apply(&config));
        let me = Rc::clone(&shelf);
        glib::timeout_add_local(Duration::from_millis(250), move || {
            if let Some(file) = run_dir().map(|d| d.join("shelf-open")) {
                if let Ok(request) = std::fs::read_to_string(&file) {
                    let _ = std::fs::remove_file(&file);
                    match request.trim() {
                        "toggle" => me.toggle(),
                        "show" => me.show(false),
                        "hide" => me.hide(),
                        _ => {}
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }
    // Both windows start hidden: `apply` shows the tab when the Shelf is on.
    panel.set_visible(false);
    tab.set_visible(false);
    let config = pear_core::Config::load();
    shelf.apply(&config);
    std::mem::forget(shelf);
}

fn main() -> glib::ExitCode {
    let toggle = std::env::args().any(|a| a == "--toggle");
    let Some(_lock) = pear_core::single_instance("shelf") else {
        // The running Shelf is told.
        if let Some(dir) = run_dir() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("shelf-open"), if toggle { "toggle" } else { "show" });
        }
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.pearui.shelf").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| pear_ui::install_css(CSS));
    app.connect_activate(|app| {
        if app.windows().is_empty() {
            build(app);
            // `pear-shelf --toggle` when nothing was running: it starts, and shows the panel.
            if std::env::args().any(|a| a == "--toggle") {
                if let Some(dir) = run_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(dir.join("shelf-open"), "show");
                }
            }
        }
    });
    let _hold = app.hold();
    app.run_with_args::<&str>(&[])
}
