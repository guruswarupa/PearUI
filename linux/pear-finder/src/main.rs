//! pear-finder: Finder, PearUI's own file browser, after the Windows build's Finder.
//! A sidebar with Favorites and your drives, back and forward, icon and list views, a path bar at the
//! bottom, search, Quick Look on Space, and the usual file actions: open, rename, copy, paste, new folder,
//! move to the Trash, compress, extract, drag and drop.
//!
//!   pear-finder            open Finder, or show/hide the open one (what the Dock icon and Super+E do)
//!   pear-finder <folder>   open that folder (a running Finder is told)

mod fsops;

use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}, rc::Rc, time::Duration};

use fsops::{Entry, SortKey};
use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use pear_ui::g;

const COMPUTER: &str = "::computer";
const TRASH: &str = "::trash";
const RECENTS: &str = "::recents";
const APPS: &str = "::apps";

const CSS: &str = "
window.finder { background: transparent; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; font-size: 13px; color: @pear_text; }
.fin-main { background: alpha(@pear_window, 0.5); }
.fin-section-head { margin: 14px 14px 2px 18px; }
.fin-section-head.first { margin-top: 4px; }
.fin-section { font-size: 11.5px; font-weight: 600; opacity: 0.5; }
.fin-chev { opacity: 0; font-size: 10px; }
.fin-section-box:hover .fin-chev { opacity: 0.6; }
button.fin-sec { background: none; border: none; box-shadow: none; padding: 0; min-height: 0; min-width: 0; color: @pear_text; }
.fin-seg { background: alpha(@pear_text, 0.09); border-radius: 7px; padding: 1px; }
.fin-seg button.fin-tool { border-radius: 6px; min-width: 30px; padding: 0 6px; }
.fin-seg button.fin-tool.on { background: alpha(@pear_text, 0.20); }
row.fin-item.odd { background: alpha(@pear_text, 0.035); }
flowboxchild:selected .fin-name { background: @pear_accent; color: white; border-radius: 4px; padding: 0 6px 1px 6px; }
flowboxchild:selected { background: alpha(@pear_text, 0.14); }
button.fin-row { background: none; border: none; box-shadow: none; outline: none; border-radius: 6px; padding: 4px 8px; margin: 0 8px; min-height: 0; color: @pear_text; }
button.fin-row:hover { background: alpha(@pear_text, 0.07); }
button.fin-row.on { background: alpha(@pear_text, 0.13); }
button.fin-row image { color: @pear_accent; }
button.fin-row.drop { background: alpha(@pear_accent, 0.35); }
button.fin-tool { background: none; border: none; box-shadow: none; outline: none; border-radius: 6px; padding: 0 8px; min-width: 14px; min-height: 28px; color: @pear_text; }
button.fin-tool:hover { background: alpha(@pear_text, 0.12); }
button.fin-tool:disabled { opacity: 0.35; }
button.fin-tool.on { background: alpha(@pear_text, 0.14); }
entry.fin-search { background: alpha(@pear_text, 0.09); border: none; box-shadow: none; outline: none; border-radius: 6px; min-height: 26px; padding: 0 8px; font-size: 12px; color: @pear_text; }
.fin-title { font-size: 14px; font-weight: 600; }
.fin-head { font-size: 11.5px; font-weight: 600; opacity: 0.65; }
button.fin-headcell { background: none; border: none; box-shadow: none; outline: none; padding: 0; min-height: 0; color: @pear_text; }
.fin-count { font-size: 11.5px; opacity: 0.6; }
button.fin-crumb { background: none; border: none; box-shadow: none; outline: none; padding: 1px 4px; min-height: 0; border-radius: 4px; font-size: 12px; color: @pear_text; opacity: 0.8; }
button.fin-crumb:hover { background: alpha(@pear_text, 0.1); }
.fin-sep { opacity: 0.4; font-size: 12px; }
flowboxchild { border-radius: 9px; padding: 0; }
row.fin-item:selected { background: alpha(@pear_accent, 0.55); }
row.fin-item { border-radius: 6px; padding: 0; }
row.fin-item:hover { background: alpha(@pear_text, 0.05); }
list.fin-list { background: none; }
.fin-name { font-size: 12px; }
.fin-drive { background: alpha(@pear_text, 0.08); border-radius: 9px; padding: 10px 14px 12px 14px; }
.fin-drive progressbar trough { min-height: 6px; border-radius: 3px; background: alpha(@pear_text, 0.15); }
.fin-drive progressbar progress { min-height: 6px; border-radius: 3px; background: @pear_accent; }
.fin-drive.full progressbar progress { background: #E5484D; }
.fin-sub { font-size: 11.5px; opacity: 0.6; }
.fin-empty { font-size: 14px; opacity: 0.5; }
box.fin-preview { background: alpha(@pear_text, 0.04); border-left: 1px solid alpha(@pear_text, 0.10); padding: 18px 16px; }
.fin-preview-name { font-size: 14px; font-weight: 600; }
.fin-preview-key { font-size: 11.5px; opacity: 0.55; }
popover.fin-menu > contents { background: @pear_popup_bg; border: 1px solid @pear_popup_border; border-radius: 8px; padding: 4px; }
popover.fin-menu button { background: none; border: none; box-shadow: none; outline: none; border-radius: 4px; padding: 3px 12px 4px 12px; min-height: 0; color: @pear_text; }
popover.fin-menu button:hover { background: alpha(@pear_accent, 0.9); color: white; }
popover.fin-menu button:disabled { opacity: 0.4; }
popover.fin-menu separator { margin: 5px 7px; }
";

// ---------------------------------------------------------------- state

struct State {
    path: String,
    history: Vec<String>,
    at: usize,
    icons: bool,
    hidden: bool,
    sort: SortKey,
    ascending: bool,
    all: Vec<Entry>,
    shown: Vec<Entry>,
    select_after: Option<String>,
    load_id: u32,
    pending_reload: bool,
}

struct Finder {
    window: gtk::ApplicationWindow,
    state: RefCell<State>,
    sidebar: gtk::Box,
    side_rows: RefCell<Vec<(gtk::Button, String)>>,
    title: gtk::Label,
    search: gtk::Entry,
    back: gtk::Button,
    forward: gtk::Button,
    icons_btn: gtk::Button,
    list_btn: gtk::Button,
    empty_btn: gtk::Button,
    header: gtk::Box,
    head_labels: RefCell<Vec<(SortKey, gtk::Label)>>,
    stack: gtk::Stack,
    flow: gtk::FlowBox,
    list: gtk::ListBox,
    pathbar: gtk::Box,
    count: gtk::Label,
    monitor: RefCell<Option<gio::FileMonitor>>,
    note: gtk::Label,
    /// The picture-and-details panel on the right (Ctrl+Shift+P).
    preview: gtk::Box,
    preview_btn: gtk::Button,
    /// Items waiting to be moved by Paste (after Cut).
    cut: RefCell<Vec<String>>,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn pear_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pear"))
}

// ---------------------------------------------------------------- reading

fn describe_type(ctype: &str) -> String {
    gio::content_type_get_description(ctype).to_string()
}

/// Fills in the kind, content type and thumbnail of a plain file or folder entry.
fn annotate(e: &mut Entry) {
    if e.is_dir {
        e.kind = "Folder".into();
        return;
    }
    let (ctype, _) = gio::content_type_guess(Some(Path::new(&e.name)), None);
    e.ctype = ctype.to_string();
    e.kind = describe_type(&e.ctype);
    // Only the files that can have pictures ask for one: it is a cheap look in the thumbnail cache.
    if e.ctype.starts_with("image/") || e.ctype.starts_with("video/") || e.ctype == "application/pdf" {
        let file = gio::File::for_path(&e.path);
        if let Ok(info) = file.query_info("thumbnail::path,thumbnail::is-valid", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) {
            if let Some(p) = info.attribute_byte_string("thumbnail::path") {
                e.thumb = Some(p.to_string());
            }
        }
    }
}

fn read_trash() -> Vec<Entry> {
    let mut list = fsops::read_trash(&fsops::trash_base());
    for e in &mut list {
        // Kinds and thumbnails, as for any folder; the Trash keeps the names the files had.
        let (modified, original) = (e.modified, e.original.clone());
        annotate(e);
        e.modified = modified;
        e.original = original;
    }
    list
}

/// The installed apps, for the Applications place.
fn read_applications() -> Vec<Entry> {
    let mut out = Vec::new();
    for info in pear_ui::user_apps() {
        let Some(id) = info.id() else { continue };
        let mut e = Entry::new(info.name().as_str(), id.as_str(), false);
        e.kind = "Application".into();
        out.push(e);
    }
    out
}

fn read_computer() -> Vec<Entry> {
    let mut out = Vec::new();
    let mut add = |name: String, path: PathBuf| {
        let mut e = Entry::new(&name, &path.to_string_lossy(), true);
        e.kind = "Drive".into();
        if let Ok(info) = gio::File::for_path(&path).query_filesystem_info("filesystem::size,filesystem::free", gio::Cancellable::NONE) {
            let (size, free) = (info.attribute_uint64("filesystem::size"), info.attribute_uint64("filesystem::free"));
            if size > 0 {
                e.used = Some(1.0 - free as f64 / size as f64);
                e.usage = format!("{} free of {}", fsops::human_size(free), fsops::human_size(size));
            }
        }
        out.push(e);
    };
    add("File System".into(), PathBuf::from("/"));
    for mount in gio::VolumeMonitor::get().mounts() {
        if let Some(path) = mount.root().path() {
            if path != Path::new("/") {
                add(mount.name().to_string(), path);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- small widgets

/// The blue folder, drawn at any size (the back with its tab, a lighter front).
fn folder_art(width: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    let height = (width as f64 * 0.82).round() as i32;
    area.set_content_width(width);
    area.set_content_height(height);
    area.set_halign(gtk::Align::Center);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(|_, cr, w, h| {
        let k = (w as f64 / 64.0).min(h as f64 / 52.0);
        cr.translate((w as f64 - 64.0 * k) / 2.0, (h as f64 - 52.0 * k) / 2.0);
        cr.scale(k, k);
        let rr = |cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64| {
            use std::f64::consts::{FRAC_PI_2, PI};
            cr.new_sub_path();
            cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
            cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
            cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
            cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
            cr.close_path();
        };
        // The back, with the tab on the left.
        cr.move_to(4.0, 2.0);
        cr.line_to(22.0, 2.0);
        cr.line_to(29.0, 9.0);
        cr.line_to(60.0, 9.0);
        cr.curve_to(62.2, 9.0, 64.0, 10.8, 64.0, 13.0);
        cr.line_to(64.0, 46.0);
        cr.curve_to(64.0, 48.2, 62.2, 50.0, 60.0, 50.0);
        cr.line_to(4.0, 50.0);
        cr.curve_to(1.8, 50.0, 0.0, 48.2, 0.0, 46.0);
        cr.line_to(0.0, 6.0);
        cr.curve_to(0.0, 3.8, 1.8, 2.0, 4.0, 2.0);
        cr.close_path();
        cr.set_source_rgb(0x3B as f64 / 255.0, 0x93 as f64 / 255.0, 0xDC as f64 / 255.0);
        let _ = cr.fill();
        // The lighter front.
        rr(cr, 0.0, 13.0, 64.0, 37.0, 4.0);
        let g = gtk::cairo::LinearGradient::new(0.0, 13.0, 0.0, 50.0);
        g.add_color_stop_rgb(0.0, 0x7C as f64 / 255.0, 0xCB as f64 / 255.0, 1.0);
        g.add_color_stop_rgb(1.0, 0x43 as f64 / 255.0, 0xA6 as f64 / 255.0, 0xF5 as f64 / 255.0);
        let _ = cr.set_source(&g);
        let _ = cr.fill();
    });
    area
}

/// The picture for one item: a folder, a drive, the file's thumbnail, or its type's icon.
fn item_icon(e: &Entry, size: i32) -> gtk::Widget {
    if e.kind == "Application" {
        let icon = gio::DesktopAppInfo::new(&e.path).and_then(|i| pear_ui::app_icon(i.upcast_ref()));
        return pear_ui::plain_icon(icon, "application-x-executable", size).upcast();
    }
    if e.used.is_some() || e.kind == "Drive" {
        let img = gtk::Image::from_icon_name("drive-harddisk-symbolic");
        img.set_pixel_size(size * 3 / 4);
        img.add_css_class("fin-accent");
        return img.upcast();
    }
    if e.is_dir {
        return folder_art(size).upcast();
    }
    pear_ui::file_thumb(&e.path, &e.ctype, e.thumb.as_deref(), size)
}

fn date_text(secs: i64) -> String {
    glib::DateTime::from_unix_local(secs).ok().and_then(|d| d.format("%b %-d, %Y at %-I:%M %p").ok()).map(|s| s.to_string()).unwrap_or_default()
}

fn label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l
}

// ---------------------------------------------------------------- menus and dialogs

enum Menu {
    Item(String, String, bool, Rc<dyn Fn()>),
    Sep,
}

fn item(text: &str, shortcut: &str, enabled: bool, run: impl Fn() + 'static) -> Menu {
    Menu::Item(text.into(), shortcut.into(), enabled, Rc::new(run))
}

/// A menu in a popover at (x, y) of `parent`.
fn popup(parent: &impl IsA<gtk::Widget>, x: f64, y: f64, entries: Vec<Menu>) {
    let pop = gtk::Popover::new();
    pop.add_css_class("fin-menu");
    pop.set_has_arrow(false);
    pop.set_autohide(true);
    pop.set_parent(parent);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.set_position(gtk::PositionType::Bottom);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for entry in entries {
        match entry {
            Menu::Sep => column.append(&gtk::Separator::new(gtk::Orientation::Horizontal)),
            Menu::Item(text, shortcut, enabled, run) => {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 24);
                let name = label(&text);
                name.set_hexpand(true);
                row.append(&name);
                if !shortcut.is_empty() {
                    let s = label(&shortcut);
                    s.set_opacity(0.55);
                    row.append(&s);
                }
                let b = gtk::Button::new();
                b.set_child(Some(&row));
                b.set_sensitive(enabled);
                b.set_focusable(false);
                let pop2 = pop.clone();
                b.connect_clicked(move |_| {
                    pop2.popdown();
                    run();
                });
                column.append(&b);
            }
        }
    }
    pop.set_child(Some(&column));
    let weak = pop.downgrade();
    pop.connect_closed(move |_| {
        // Remove it once it has closed, so popovers do not pile up on the parent.
        if let Some(p) = weak.upgrade() {
            glib::idle_add_local_once(move || p.unparent());
        }
    });
    pop.popup();
}

/// A small window with a text field (rename, new name).
fn ask(parent: &gtk::ApplicationWindow, title: &str, initial: &str, select_len: usize, done: impl Fn(String) + 'static) {
    let win = gtk::Window::new();
    win.set_transient_for(Some(parent));
    win.set_modal(true);
    win.set_title(Some(title));
    win.set_default_size(380, 120);
    win.set_decorated(false);
    win.add_css_class("finder");
    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for f in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        f(body.upcast_ref(), 18);
    }
    let t = label(title);
    t.add_css_class("fin-title");
    let entry = gtk::Entry::new();
    entry.set_text(initial);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    body.append(&t);
    body.append(&entry);
    body.append(&buttons);
    win.set_child(Some(&body));
    {
        let win = win.clone();
        cancel.connect_clicked(move |_| win.close());
    }
    let finish = {
        let (win, entry) = (win.clone(), entry.clone());
        let done = Rc::new(done);
        move || {
            let text = entry.text().to_string();
            win.close();
            if !text.trim().is_empty() {
                done(text.trim().to_string());
            }
        }
    };
    {
        let finish = finish.clone();
        ok.connect_clicked(move |_| finish());
    }
    entry.connect_activate(move |_| finish());
    let keys = gtk::EventControllerKey::new();
    {
        let win = win.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                win.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    win.add_controller(keys);
    win.present();
    entry.grab_focus();
    entry.select_region(0, select_len as i32);
}

fn message(parent: &gtk::ApplicationWindow, title: &str, rows: Vec<(String, String)>) {
    let win = gtk::Window::new();
    win.set_transient_for(Some(parent));
    win.set_title(Some(title));
    win.set_default_size(420, 100);
    win.set_decorated(false);
    win.add_css_class("finder");
    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for f in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        f(body.upcast_ref(), 18);
    }
    let t = label(title);
    t.add_css_class("fin-title");
    t.set_margin_bottom(6);
    body.append(&t);
    for (k, v) in rows {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let key = label(&k);
        key.set_width_request(110);
        key.set_opacity(0.6);
        key.set_yalign(0.0);
        let value = label(&v);
        value.set_wrap(true);
        value.set_selectable(true);
        value.set_hexpand(true);
        line.append(&key);
        line.append(&value);
        body.append(&line);
    }
    let close = gtk::Button::with_label("Done");
    close.set_halign(gtk::Align::End);
    close.set_margin_top(8);
    {
        let win = win.clone();
        close.connect_clicked(move |_| win.close());
    }
    body.append(&close);
    win.set_child(Some(&body));
    let keys = gtk::EventControllerKey::new();
    {
        let win = win.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape || key == gdk::Key::space {
                win.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    win.add_controller(keys);
    win.present();
}

// ---------------------------------------------------------------- the window

impl Finder {
    fn new(app: &gtk::Application, start: Option<String>) -> Rc<Finder> {
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("finder");
        window.set_title(Some("Finder"));
        window.set_default_size(980, 620);
        window.set_decorated(false);

        let tool = |icon: &str, tip: &str| {
            let b = gtk::Button::from_icon_name(icon);
            b.add_css_class("fin-tool");
            b.set_focusable(false);
            b.set_tooltip_text(Some(tip));
            b
        };
        let back = gtk::Button::new();
        back.set_child(Some(&pear_ui::glyph(g::CHEVRON_LEFT, 14)));
        back.add_css_class("fin-tool");
        back.set_focusable(false);
        back.set_tooltip_text(Some("Back (Alt+Left)"));
        let forward = gtk::Button::new();
        forward.set_child(Some(&pear_ui::glyph(g::CHEVRON_RIGHT, 14)));
        forward.add_css_class("fin-tool");
        forward.set_focusable(false);
        forward.set_tooltip_text(Some("Forward (Alt+Right)"));
        let icons_btn = tool("view-grid-symbolic", "as Icons (Ctrl+1)");
        let list_btn = tool("view-list-symbolic", "as List (Ctrl+2)");
        let empty_btn = gtk::Button::with_label("Empty");
        empty_btn.add_css_class("fin-tool");
        empty_btn.set_focusable(false);
        empty_btn.set_tooltip_text(Some("Empty Trash"));
        empty_btn.set_visible(false);

        let search = gtk::Entry::new();
        search.add_css_class("fin-search");
        search.set_placeholder_text(Some("Search"));
        search.set_width_request(170);
        search.set_valign(gtk::Align::Center);

        let title = gtk::Label::new(None);
        title.add_css_class("fin-title");
        title.set_hexpand(true);
        title.set_xalign(0.5);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);

        let flow = gtk::FlowBox::new();
        flow.set_selection_mode(gtk::SelectionMode::Multiple);
        flow.set_activate_on_single_click(false);
        flow.set_valign(gtk::Align::Start);
        flow.set_homogeneous(false);
        flow.set_max_children_per_line(60);
        flow.set_column_spacing(4);
        flow.set_row_spacing(4);
        flow.set_margin_start(10);
        flow.set_margin_end(10);
        flow.set_margin_top(8);
        flow.set_margin_bottom(8);
        let list = gtk::ListBox::new();
        list.add_css_class("fin-list");
        list.set_selection_mode(gtk::SelectionMode::Multiple);
        list.set_activate_on_single_click(false);
        list.set_margin_start(8);
        list.set_margin_end(8);

        let note = gtk::Label::new(None);
        note.add_css_class("fin-empty");
        note.set_valign(gtk::Align::Center);
        note.set_halign(gtk::Align::Center);
        note.set_vexpand(true);
        note.set_visible(false);

        let stack = gtk::Stack::new();
        let icon_scroll = gtk::ScrolledWindow::new();
        icon_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        icon_scroll.set_child(Some(&flow));
        let list_scroll = gtk::ScrolledWindow::new();
        list_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        list_scroll.set_child(Some(&list));
        stack.add_named(&icon_scroll, Some("icons"));
        stack.add_named(&list_scroll, Some("list"));
        stack.set_vexpand(true);

        let header = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        header.set_margin_start(12);
        header.set_margin_end(8);
        header.set_visible(false);

        let pathbar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let count = gtk::Label::new(None);
        count.add_css_class("fin-count");

        let finder = Rc::new(Finder {
            window,
            state: RefCell::new(State {
                path: String::new(),
                history: Vec::new(),
                at: 0,
                icons: true,
                hidden: false,
                sort: SortKey::Name,
                ascending: true,
                all: Vec::new(),
                shown: Vec::new(),
                select_after: None,
                load_id: 0,
                pending_reload: false,
            }),
            sidebar: gtk::Box::new(gtk::Orientation::Vertical, 0),
            side_rows: RefCell::new(Vec::new()),
            title,
            search,
            back,
            forward,
            icons_btn,
            list_btn,
            empty_btn,
            header,
            head_labels: RefCell::new(Vec::new()),
            stack,
            flow,
            list,
            pathbar,
            count,
            monitor: RefCell::new(None),
            note,
            preview: gtk::Box::new(gtk::Orientation::Vertical, 8),
            preview_btn: gtk::Button::from_icon_name("view-dual-symbolic"),
            cut: RefCell::new(Vec::new()),
        });
        finder.build(start);
        finder
    }

    fn build(self: &Rc<Self>, start: Option<String>) {
        // ---- the toolbar
        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        toolbar.set_height_request(46);
        let nav = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        nav.set_margin_start(12);
        nav.set_margin_end(6);
        nav.set_valign(gtk::Align::Center);
        nav.append(&self.back);
        nav.append(&self.forward);
        let views = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        views.set_margin_end(8);
        views.set_valign(gtk::Align::Center);
        let sort_btn = gtk::Button::from_icon_name("view-sort-ascending-symbolic");
        sort_btn.add_css_class("fin-tool");
        sort_btn.set_focusable(false);
        sort_btn.set_tooltip_text(Some("Sort By"));
        self.preview_btn.add_css_class("fin-tool");
        self.preview_btn.set_focusable(false);
        self.preview_btn.set_tooltip_text(Some("Preview (Ctrl+Shift+P)"));
        views.append(&self.empty_btn);
        // Icons and List as one rounded control, like Finder's view switcher.
        let seg = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        seg.add_css_class("fin-seg");
        seg.append(&self.icons_btn);
        seg.append(&self.list_btn);
        views.append(&seg);
        views.append(&sort_btn);
        views.append(&self.preview_btn);
        self.search.set_margin_end(10);
        self.search.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("system-search-symbolic"));
        toolbar.append(&nav);
        toolbar.append(&self.title);
        toolbar.append(&views);
        toolbar.append(&self.search);

        // ---- the column titles of the list view
        let widths = [(SortKey::Name, "Name", -1), (SortKey::Modified, "Date Modified", 168), (SortKey::Size, "Size", 84), (SortKey::Kind, "Kind", 150)];
        for (key, text, width) in widths {
            let l = label(text);
            l.add_css_class("fin-head");
            if key == SortKey::Size {
                l.set_xalign(1.0);
                l.set_margin_end(14);
            }
            let b = gtk::Button::new();
            b.add_css_class("fin-headcell");
            b.set_focusable(false);
            b.set_child(Some(&l));
            if width < 0 {
                b.set_hexpand(true);
                l.set_margin_start(30);
            } else {
                b.set_width_request(width);
            }
            let me = self.clone();
            b.connect_clicked(move |_| me.sort_by(key));
            self.header.append(&b);
            self.head_labels.borrow_mut().push((key, l));
        }

        // ---- the bottom bar
        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        bottom.set_height_request(30);
        bottom.set_margin_start(12);
        bottom.set_margin_end(12);
        let path_scroll = gtk::ScrolledWindow::new();
        path_scroll.set_hexpand(true);
        path_scroll.set_vscrollbar_policy(gtk::PolicyType::Never);
        path_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
        path_scroll.set_child(Some(&self.pathbar));
        bottom.append(&path_scroll);
        bottom.append(&self.count);

        let main = gtk::Box::new(gtk::Orientation::Vertical, 0);
        main.add_css_class("fin-main");
        main.set_hexpand(true);
        main.append(&toolbar);
        main.append(&self.header);
        let content = gtk::Overlay::new();
        content.set_child(Some(&self.stack));
        content.add_overlay(&self.note);
        content.set_hexpand(true);
        content.set_vexpand(true);
        self.preview.add_css_class("fin-preview");
        self.preview.set_width_request(250);
        self.preview.set_visible(false);
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        body.set_vexpand(true);
        body.append(&content);
        body.append(&self.preview);
        main.append(&body);
        main.append(&bottom);

        // ---- the sidebar and the frosted glass under everything
        let side_scroll = gtk::ScrolledWindow::new();
        side_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        side_scroll.set_width_request(184);
        side_scroll.set_hexpand(false);
        side_scroll.set_propagate_natural_width(false);
        side_scroll.set_margin_top(46);
        side_scroll.set_child(Some(&self.sidebar));
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.append(&side_scroll);
        root.append(&main);
        let glass = gtk::Overlay::new();
        glass.set_child(Some(&pear_ui::frost_area(0.0)));
        glass.add_overlay(&root);
        glass.set_measure_overlay(&root, true);
        self.window.set_child(Some(&glass));

        self.build_sidebar();
        self.wire(&sort_btn);

        let first = start.filter(|p| p == TRASH || p == COMPUTER || p == RECENTS || p == APPS || Path::new(p).exists()).unwrap_or_else(|| home().to_string_lossy().to_string());
        self.navigate(&first, true);
    }

    // ------------------------------------------------------------ the sidebar

    fn build_sidebar(self: &Rc<Self>) {
        while let Some(c) = self.sidebar.first_child() {
            self.sidebar.remove(&c);
        }
        self.side_rows.borrow_mut().clear();
        let user = std::env::var("USER").unwrap_or_else(|_| "Home".into());
        let special = |dir: glib::UserDirectory, name: &str| glib::user_special_dir(dir).or_else(|| Some(home().join(name))).filter(|p| p.is_dir() && *p != home());

        // Each section can be folded away (hover its title for the arrow), as in Finder.
        let mut first = true;
        let mut section = |me: &Rc<Self>, name: &str| -> gtk::Box {
            let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            head.add_css_class("fin-section-head");
            head.add_css_class("fin-section-box");
            if first {
                head.add_css_class("first");
                first = false;
            }
            let title = label(name);
            title.add_css_class("fin-section");
            title.set_hexpand(true);
            let chev = gtk::Label::new(Some("\u{2304}"));
            chev.add_css_class("fin-chev");
            head.append(&title);
            head.append(&chev);
            let toggle = gtk::Button::new();
            toggle.add_css_class("fin-sec");
            toggle.set_focusable(false);
            toggle.set_child(Some(&head));
            {
                let (content, chev) = (content.clone(), chev.clone());
                toggle.connect_clicked(move |_| {
                    let show = !content.is_visible();
                    content.set_visible(show);
                    chev.set_text(if show { "\u{2304}" } else { "\u{203A}" });
                });
            }
            me.sidebar.append(&toggle);
            me.sidebar.append(&content);
            content
        };

        let favorites = section(self, "Favorites");
        self.side_row_in(&favorites, "Recents", RECENTS, "document-open-recent-symbolic");
        self.side_row_in(&favorites, "Applications", APPS, "view-app-grid-symbolic");
        for (name, dir, icon) in [
            ("Desktop", glib::UserDirectory::Desktop, "user-desktop-symbolic"),
            ("Documents", glib::UserDirectory::Documents, "folder-documents-symbolic"),
            ("Downloads", glib::UserDirectory::Downloads, "folder-download-symbolic"),
        ] {
            if let Some(p) = special(dir, name) {
                self.side_row_in(&favorites, name, &p.to_string_lossy(), icon);
            }
        }
        self.side_row_in(&favorites, &user, &home().to_string_lossy(), "user-home-symbolic");
        for (name, dir, icon) in [
            ("Pictures", glib::UserDirectory::Pictures, "folder-pictures-symbolic"),
            ("Music", glib::UserDirectory::Music, "folder-music-symbolic"),
            ("Movies", glib::UserDirectory::Videos, "folder-videos-symbolic"),
        ] {
            let fallback = if name == "Movies" { "Videos" } else { name };
            if let Some(p) = special(dir, fallback) {
                self.side_row_in(&favorites, name, &p.to_string_lossy(), icon);
            }
        }
        let locations = section(self, "Locations");
        let host = std::fs::read_to_string("/etc/hostname").map(|h| h.trim().to_string()).unwrap_or_else(|_| "Computer".into());
        self.side_row_in(&locations, &host, COMPUTER, "computer-symbolic");
        for mount in gio::VolumeMonitor::get().mounts() {
            if let Some(p) = mount.root().path() {
                if p != Path::new("/") {
                    self.side_row_in(&locations, &mount.name(), &p.to_string_lossy(), "drive-harddisk-symbolic");
                }
            }
        }
        self.side_row_in(&locations, "Trash", TRASH, "user-trash-symbolic");
        self.update_sidebar_selection();
    }

    fn side_row_in(self: &Rc<Self>, container: &gtk::Box, name: &str, path: &str, icon: &str) {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let img = gtk::Image::from_icon_name(icon);
        img.set_pixel_size(16);
        let l = label(name);
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.append(&img);
        line.append(&l);
        let b = gtk::Button::new();
        b.add_css_class("fin-row");
        b.set_focusable(false);
        b.set_child(Some(&line));
        {
            let (me, path) = (self.clone(), path.to_string());
            b.connect_clicked(move |_| me.navigate(&path, true));
        }
        // Drop files on a folder here to move them in (on Trash: to throw them away).
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
        {
            let b2 = b.clone();
            target.connect_enter(move |_, _, _| {
                b2.add_css_class("drop");
                gdk::DragAction::MOVE
            });
            let b3 = b.clone();
            target.connect_leave(move |_| b3.remove_css_class("drop"));
        }
        {
            let (me, dest, b4) = (self.clone(), path.to_string(), b.clone());
            target.connect_drop(move |_, value, _, _| {
                b4.remove_css_class("drop");
                let Ok(files) = value.get::<gdk::FileList>() else { return false };
                me.drop_files(files.files(), &dest);
                true
            });
        }
        b.add_controller(target);
        container.append(&b);
        self.side_rows.borrow_mut().push((b, path.to_string()));
    }

    fn update_sidebar_selection(&self) {
        let current = self.state.borrow().path.clone();
        for (b, path) in self.side_rows.borrow().iter() {
            if path.trim_end_matches('/') == current.trim_end_matches('/') {
                b.add_css_class("on");
            } else {
                b.remove_css_class("on");
            }
        }
    }

    // ------------------------------------------------------------ wiring

    fn wire(self: &Rc<Self>, sort_btn: &gtk::Button) {
        {
            let me = self.clone();
            self.back.connect_clicked(move |_| me.go_back());
            let me = self.clone();
            self.forward.connect_clicked(move |_| me.go_forward());
            let me = self.clone();
            self.icons_btn.connect_clicked(move |_| me.set_view(true));
            let me = self.clone();
            self.list_btn.connect_clicked(move |_| me.set_view(false));
            let me = self.clone();
            self.empty_btn.connect_clicked(move |_| me.empty_trash());
            let me = self.clone();
            self.preview_btn.connect_clicked(move |_| me.toggle_preview());
            let me = self.clone();
            sort_btn.connect_clicked(move |b| {
                let me2 = me.clone();
                popup(b, 0.0, b.height() as f64, me.sort_menu(me2));
            });
            let me = self.clone();
            self.search.connect_changed(move |_| me.refilter());
            let me = self.clone();
            self.flow.connect_child_activated(move |_, child| me.open_index(child.index() as usize));
            let me = self.clone();
            self.list.connect_row_activated(move |_, row| me.open_index(row.index() as usize));
            let me = self.clone();
            self.flow.connect_selected_children_changed(move |_| {
                me.update_count();
                me.update_preview();
            });
            let me = self.clone();
            self.list.connect_selected_rows_changed(move |_| {
                me.update_count();
                me.update_preview();
            });
        }

        // Right-click.
        for (is_flow, widget) in [(true, self.flow.clone().upcast::<gtk::Widget>()), (false, self.list.clone().upcast::<gtk::Widget>())] {
            let click = gtk::GestureClick::new();
            click.set_button(3);
            let me = self.clone();
            let w2 = widget.clone();
            click.connect_pressed(move |_, _, x, y| me.context_menu(&w2, is_flow, x, y));
            widget.add_controller(click);
        }

        // Drop files on the empty part of the window: they go into this folder.
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
        {
            let me = self.clone();
            target.connect_drop(move |_, value, _, _| {
                let Ok(files) = value.get::<gdk::FileList>() else { return false };
                let dest = me.state.borrow().path.clone();
                me.drop_files(files.files(), &dest);
                true
            });
        }
        self.stack.add_controller(target);

        // The keyboard.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        {
            let me = self.clone();
            keys.connect_key_pressed(move |_, key, _, mods| if me.on_key(key, mods) { glib::Propagation::Stop } else { glib::Propagation::Proceed });
        }
        self.window.add_controller(keys);

        // A second launch (the Dock icon, Super+E, a folder) talks to this one through a file.
        {
            let me = self.clone();
            glib::timeout_add_local(Duration::from_millis(150), move || {
                if let Some(dir) = pear_dir() {
                    let file = dir.join("finder-open");
                    if let Ok(text) = std::fs::read_to_string(&file) {
                        let _ = std::fs::remove_file(&file);
                        me.handle_request(text.trim());
                    }
                }
                glib::ControlFlow::Continue
            });
        }
        // Drives come and go.
        {
            let me = self.clone();
            let monitor = gio::VolumeMonitor::get();
            for signal in ["mount-added", "mount-removed"] {
                let me = me.clone();
                monitor.connect_local(signal, false, move |_| {
                    me.build_sidebar();
                    None
                });
            }
        }
    }

    fn handle_request(self: &Rc<Self>, request: &str) {
        if request == "::toggle" || request.is_empty() {
            if self.window.is_visible() && self.window.is_active() {
                self.window.set_visible(false);
            } else {
                self.window.present();
            }
        } else {
            self.navigate(request, true);
            self.window.present();
        }
    }

    fn on_key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        let alt = mods.contains(gdk::ModifierType::ALT_MASK);
        if ctrl && (key == gdk::Key::f || key == gdk::Key::F) {
            self.search.grab_focus();
            self.search.select_region(0, -1);
            return true;
        }
        if self.search.has_focus() || self.search.focus_child().is_some() {
            if key == gdk::Key::Escape {
                self.search.set_text("");
                self.focus_list();
                return true;
            }
            if key == gdk::Key::Down || key == gdk::Key::Return {
                self.focus_list();
                return true;
            }
            return false;
        }
        match key {
            gdk::Key::Left if alt => self.go_back(),
            gdk::Key::Right if alt => self.go_forward(),
            gdk::Key::Up if alt || ctrl => self.go_up(),
            gdk::Key::BackSpace => self.go_up(),
            gdk::Key::_1 if ctrl => self.set_view(true),
            gdk::Key::_2 if ctrl => self.set_view(false),
            gdk::Key::period | gdk::Key::greater if ctrl && shift => self.toggle_hidden(),
            gdk::Key::N | gdk::Key::n if ctrl && shift => self.new_folder(),
            gdk::Key::w | gdk::Key::W if ctrl => self.window.set_visible(false),
            gdk::Key::a | gdk::Key::A if ctrl => self.select_all(),
            gdk::Key::p | gdk::Key::P if ctrl && shift => self.toggle_preview(),
            gdk::Key::x | gdk::Key::X if ctrl => self.cut_selected(),
            gdk::Key::d | gdk::Key::D if ctrl => self.duplicate_selected(),
            gdk::Key::c | gdk::Key::C if ctrl => self.copy_selected(),
            gdk::Key::v | gdk::Key::V if ctrl => self.paste(),
            gdk::Key::Return | gdk::Key::KP_Enter => self.open_selected(),
            gdk::Key::space if !ctrl => self.quick_look(),
            gdk::Key::F2 => self.rename_selected(),
            gdk::Key::F5 => self.reload(),
            gdk::Key::Delete => self.trash_selected(),
            gdk::Key::Escape => {
                if self.selected_indices().is_empty() {
                    self.window.set_visible(false);
                } else {
                    self.flow.unselect_all();
                    self.list.unselect_all();
                }
            }
            _ => return false,
        }
        true
    }

    fn focus_list(&self) {
        if self.state.borrow().icons {
            self.flow.grab_focus();
        } else {
            self.list.grab_focus();
        }
    }

    // ------------------------------------------------------------ navigation

    fn navigate(self: &Rc<Self>, path: &str, remember: bool) {
        {
            let mut s = self.state.borrow_mut();
            if remember {
                let at = s.at;
                if s.history.get(at).map(String::as_str) != Some(path) {
                    let keep = if s.history.is_empty() { 0 } else { at + 1 };
                    s.history.truncate(keep);
                    s.history.push(path.to_string());
                    s.at = s.history.len() - 1;
                }
            }
            s.path = path.to_string();
        }
        self.search.set_text("");
        self.update_nav_buttons();
        self.update_sidebar_selection();
        self.build_pathbar();
        self.watch(path);
        self.reload();
    }

    fn go_back(self: &Rc<Self>) {
        let target = {
            let mut s = self.state.borrow_mut();
            if s.at == 0 {
                return;
            }
            s.at -= 1;
            s.history[s.at].clone()
        };
        self.navigate(&target, false);
    }

    fn go_forward(self: &Rc<Self>) {
        let target = {
            let mut s = self.state.borrow_mut();
            if s.at + 1 >= s.history.len() {
                return;
            }
            s.at += 1;
            s.history[s.at].clone()
        };
        self.navigate(&target, false);
    }

    fn go_up(self: &Rc<Self>) {
        let path = self.state.borrow().path.clone();
        if path == COMPUTER || path == RECENTS || path == APPS {
            return;
        }
        if path == TRASH {
            self.navigate(COMPUTER, true);
            return;
        }
        match Path::new(&path).parent() {
            Some(parent) => self.navigate(&parent.to_string_lossy(), true),
            None => self.navigate(COMPUTER, true),
        }
    }

    fn update_nav_buttons(&self) {
        let s = self.state.borrow();
        self.back.set_sensitive(s.at > 0);
        self.forward.set_sensitive(s.at + 1 < s.history.len());
    }

    fn in_trash(&self) -> bool {
        self.state.borrow().path == TRASH
    }

    fn is_virtual(&self) -> bool {
        let p = self.state.borrow();
        p.path == COMPUTER || p.path == TRASH || p.path == RECENTS || p.path == APPS
    }

    fn watch(self: &Rc<Self>, path: &str) {
        *self.monitor.borrow_mut() = None;
        if path == COMPUTER || path == RECENTS || path == APPS {
            return;
        }
        let file = if path == TRASH { gio::File::for_path(fsops::trash_base().join("files")) } else { gio::File::for_path(path) };
        if let Ok(m) = file.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
            let me = self.clone();
            m.connect_changed(move |_, _, _, _| {
                // Many changes at once (a big copy) are read again once, a moment after the last.
                if me.state.borrow().pending_reload {
                    return;
                }
                me.state.borrow_mut().pending_reload = true;
                let me2 = me.clone();
                glib::timeout_add_local_once(Duration::from_millis(350), move || {
                    me2.state.borrow_mut().pending_reload = false;
                    me2.reload();
                });
            });
            *self.monitor.borrow_mut() = Some(m);
        }
    }

    fn reload(self: &Rc<Self>) {
        let (path, hidden, id) = {
            let mut s = self.state.borrow_mut();
            s.load_id += 1;
            (s.path.clone(), s.hidden, s.load_id)
        };
        let me = self.clone();
        glib::spawn_future_local(async move {
            let entries = gio::spawn_blocking(move || {
                let mut list = if path == TRASH {
                    read_trash()
                } else if path == COMPUTER {
                    read_computer()
                } else if path == RECENTS {
                    let week = glib::real_time() / 1_000_000 - 14 * 86400;
                    let mut l = fsops::recent_files(&home(), 4, 80, week);
                    for e in &mut l {
                        annotate(e);
                    }
                    l
                } else if path == APPS {
                    read_applications()
                } else {
                    let mut l = fsops::read_dir(Path::new(&path), hidden);
                    for e in &mut l {
                        annotate(e);
                    }
                    l
                };
                // The Trash's own entries already have their kinds; the rest are done above.
                list.shrink_to_fit();
                list
            })
            .await
            .unwrap_or_default();
            if me.state.borrow().load_id != id {
                return;
            }
            me.state.borrow_mut().all = entries;
            me.refilter();
        });
    }

    // ------------------------------------------------------------ showing the items

    fn refilter(self: &Rc<Self>) {
        let text = self.search.text().to_lowercase();
        {
            let mut s = self.state.borrow_mut();
            let mut shown: Vec<Entry> = s.all.iter().filter(|e| text.is_empty() || e.name.to_lowercase().contains(&text)).cloned().collect();
            let virtual_view = s.path == COMPUTER || s.path == RECENTS;
            if !virtual_view {
                fsops::sort(&mut shown, s.sort, s.ascending);
            }
            s.shown = shown;
        }
        self.rebuild();
    }

    fn rebuild(self: &Rc<Self>) {
        let (shown, icons, path, select_after) = {
            let mut s = self.state.borrow_mut();
            (s.shown.clone(), s.icons, s.path.clone(), s.select_after.take())
        };
        let computer = path == COMPUTER;
        self.title.set_text(&match path.as_str() {
            COMPUTER => std::fs::read_to_string("/etc/hostname").map(|h| h.trim().to_string()).unwrap_or_else(|_| "Computer".into()),
            TRASH => "Trash".to_string(),
            RECENTS => "Recents".to_string(),
            APPS => "Applications".to_string(),
            p => Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Computer".into()),
        });
        self.window.set_title(Some(&self.title.text()));
        self.empty_btn.set_visible(path == TRASH);
        self.empty_btn.set_sensitive(!shown.is_empty());
        // Drives are always shown as cards.
        let show_icons = icons || computer;
        self.stack.set_visible_child_name(if show_icons { "icons" } else { "list" });
        self.header.set_visible(!show_icons);
        self.icons_btn.remove_css_class("on");
        self.list_btn.remove_css_class("on");
        if icons {
            self.icons_btn.add_css_class("on");
        } else {
            self.list_btn.add_css_class("on");
        }
        self.update_header();

        while let Some(c) = self.flow.first_child() {
            self.flow.remove(&c);
        }
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        self.note.set_visible(shown.is_empty());
        self.note.set_text(if !self.search.text().is_empty() {
            "No matches"
        } else if path == RECENTS {
            "Nothing recent"
        } else if path == TRASH {
            "Trash is empty"
        } else {
            "This folder is empty"
        });

        for (i, e) in shown.iter().enumerate() {
            if show_icons {
                self.flow.append(&self.icon_cell(e, i));
            } else {
                self.list.append(&self.list_row(e, i));
            }
        }
        if let Some(name) = select_after {
            if let Some(i) = shown.iter().position(|e| e.name == name) {
                if show_icons {
                    if let Some(child) = self.flow.child_at_index(i as i32) {
                        self.flow.select_child(&child);
                        child.grab_focus();
                    }
                } else if let Some(row) = self.list.row_at_index(i as i32) {
                    self.list.select_row(Some(&row));
                    row.grab_focus();
                }
            }
        }
        self.update_count();
    }

    fn icon_cell(self: &Rc<Self>, e: &Entry, index: usize) -> gtk::Widget {
        if e.used.is_some() {
            // A drive: a wide card with how full it is.
            let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
            card.add_css_class("fin-drive");
            if e.used.unwrap_or(0.0) >= 0.9 {
                card.add_css_class("full");
            }
            card.set_width_request(236);
            let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            top.append(&item_icon(e, 32));
            let n = label(&e.name);
            n.set_ellipsize(gtk::pango::EllipsizeMode::End);
            n.set_hexpand(true);
            top.append(&n);
            let bar = gtk::ProgressBar::new();
            bar.set_fraction(e.used.unwrap_or(0.0).clamp(0.0, 1.0));
            let usage = label(&e.usage);
            usage.add_css_class("fin-sub");
            card.append(&top);
            card.append(&bar);
            card.append(&usage);
            self.decorate(&card, index);
            return card.upcast();
        }
        let cell = gtk::Box::new(gtk::Orientation::Vertical, 2);
        cell.set_width_request(98);
        cell.set_margin_top(4);
        cell.set_margin_bottom(2);
        let slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
        slot.set_size_request(64, 64);
        slot.set_halign(gtk::Align::Center);
        slot.set_valign(gtk::Align::Center);
        let icon = item_icon(e, 56);
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        icon.set_vexpand(true);
        slot.append(&icon);
        let name = gtk::Label::new(Some(&e.name));
        name.add_css_class("fin-name");
        name.set_wrap(true);
        name.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        name.set_justify(gtk::Justification::Center);
        name.set_lines(2);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_max_width_chars(12);
        name.set_margin_start(2);
        name.set_margin_end(2);
        cell.append(&slot);
        cell.append(&name);
        cell.set_tooltip_text(Some(&e.name));
        self.decorate(&cell, index);
        cell.upcast()
    }

    fn list_row(self: &Rc<Self>, e: &Entry, index: usize) -> gtk::ListBoxRow {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        line.set_margin_top(3);
        line.set_margin_bottom(3);
        line.set_margin_start(4);
        let name = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        name.set_hexpand(true);
        let icon = item_icon(e, 22);
        icon.set_size_request(22, 22);
        let text = label(&e.name);
        text.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.append(&icon);
        name.append(&text);
        let date = label(&if e.modified > 0 { date_text(e.modified) } else { String::new() });
        date.set_width_request(168);
        date.set_opacity(0.75);
        let size = label(&if e.is_dir { "--".to_string() } else { fsops::human_size(e.size) });
        size.set_width_request(84);
        size.set_xalign(1.0);
        size.set_margin_end(14);
        size.set_opacity(0.75);
        let kind = label(&e.kind);
        kind.set_width_request(150);
        kind.set_opacity(0.75);
        kind.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.append(&name);
        line.append(&date);
        line.append(&size);
        line.append(&kind);
        let row = gtk::ListBoxRow::new();
        row.add_css_class("fin-item");
        if index % 2 == 1 {
            row.add_css_class("odd");
        }
        row.set_child(Some(&line));
        self.decorate(&line, index);
        row
    }

    /// Drag out, and (for folders) drop onto.
    fn decorate(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>, index: usize) {
        let entry = self.state.borrow().shown.get(index).cloned();
        let Some(entry) = entry else { return };
        if self.in_trash() || self.state.borrow().path == COMPUTER || self.state.borrow().path == APPS {
            return;
        }
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE);
        {
            let me = self.clone();
            source.connect_prepare(move |_, _, _| {
                let mut chosen = me.selected_indices();
                if !chosen.contains(&index) {
                    chosen = vec![index];
                }
                let files: Vec<gio::File> = {
                    let s = me.state.borrow();
                    chosen.iter().filter_map(|i| s.shown.get(*i)).map(|e| gio::File::for_path(&e.path)).collect()
                };
                if files.is_empty() {
                    return None;
                }
                Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value()))
            });
        }
        widget.add_controller(source);
        if entry.is_dir {
            let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
            let (me, dest) = (self.clone(), entry.path.clone());
            target.connect_drop(move |_, value, _, _| {
                let Ok(files) = value.get::<gdk::FileList>() else { return false };
                me.drop_files(files.files(), &dest);
                true
            });
            widget.add_controller(target);
        }
    }

    fn update_header(&self) {
        let (sort, asc, trash) = {
            let s = self.state.borrow();
            (s.sort, s.ascending, s.path == TRASH)
        };
        for (key, l) in self.head_labels.borrow().iter() {
            let base = match key {
                SortKey::Name => "Name",
                SortKey::Modified => {
                    if trash {
                        "Date Deleted"
                    } else {
                        "Date Modified"
                    }
                }
                SortKey::Size => "Size",
                SortKey::Kind => "Kind",
            };
            let arrow = if *key == sort { if asc { "  \u{25B2}" } else { "  \u{25BC}" } } else { "" };
            l.set_text(&format!("{base}{arrow}"));
        }
    }

    fn update_count(&self) {
        let total = self.state.borrow().shown.len();
        let selected = self.selected_indices().len();
        let path = self.state.borrow().path.clone();
        let free = if path.starts_with("::") {
            String::new()
        } else {
            gio::File::for_path(&path)
                .query_filesystem_info("filesystem::free", gio::Cancellable::NONE)
                .map(|i| format!(", {} available", fsops::human_size(i.attribute_uint64("filesystem::free"))))
                .unwrap_or_default()
        };
        self.count.set_text(&if selected > 0 {
            format!("{selected} of {total} selected")
        } else if total == 1 {
            format!("1 item{free}")
        } else {
            format!("{total} items{free}")
        });
    }

    fn build_pathbar(self: &Rc<Self>) {
        while let Some(c) = self.pathbar.first_child() {
            self.pathbar.remove(&c);
        }
        let path = self.state.borrow().path.clone();
        let mut crumbs: Vec<(String, String)> = Vec::new();
        if path == RECENTS || path == APPS {
            crumbs.push((if path == RECENTS { "Recents" } else { "Applications" }.into(), path.clone()));
        } else if path == COMPUTER {
            crumbs.push(("Computer".into(), COMPUTER.into()));
        } else if path == TRASH {
            crumbs.push(("Computer".into(), COMPUTER.into()));
            crumbs.push(("Trash".into(), TRASH.into()));
        } else {
            crumbs.push(("Computer".into(), COMPUTER.into()));
            for (name, p) in fsops::breadcrumbs(Path::new(&path)) {
                if p == Path::new("/") {
                    continue;
                }
                crumbs.push((name, p.to_string_lossy().to_string()));
            }
        }
        let last = crumbs.len().saturating_sub(1);
        for (i, (name, target)) in crumbs.into_iter().enumerate() {
            let b = gtk::Button::new();
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            let glyph = gtk::Image::from_icon_name(if target == COMPUTER { "computer-symbolic" } else if target == TRASH { "user-trash-symbolic" } else if target == RECENTS { "document-open-recent-symbolic" } else if target == APPS { "view-app-grid-symbolic" } else { "folder-symbolic" });
            glyph.set_pixel_size(12);
            line.append(&glyph);
            line.append(&gtk::Label::new(Some(&name)));
            b.set_child(Some(&line));
            b.add_css_class("fin-crumb");
            b.set_focusable(false);
            if i == last {
                b.set_opacity(1.0);
            }
            let me = self.clone();
            b.connect_clicked(move |_| me.navigate(&target, true));
            self.pathbar.append(&b);
            if i != last {
                let sep = gtk::Label::new(Some("\u{203A}"));
                sep.add_css_class("fin-sep");
                self.pathbar.append(&sep);
            }
        }
    }

    // ------------------------------------------------------------ views and sorting

    fn set_view(self: &Rc<Self>, icons: bool) {
        self.state.borrow_mut().icons = icons;
        self.rebuild();
    }

    fn sort_by(self: &Rc<Self>, key: SortKey) {
        {
            let mut s = self.state.borrow_mut();
            if s.sort == key {
                s.ascending = !s.ascending;
            } else {
                s.sort = key;
                s.ascending = true;
            }
        }
        self.refilter();
    }

    fn sort_menu(self: &Rc<Self>, me: Rc<Self>) -> Vec<Menu> {
        let (sort, asc) = {
            let s = self.state.borrow();
            (s.sort, s.ascending)
        };
        let mark = |on: bool| if on { "\u{2713} " } else { "    " };
        let mut v = Vec::new();
        for (key, name) in [(SortKey::Name, "Name"), (SortKey::Modified, "Date Modified"), (SortKey::Size, "Size"), (SortKey::Kind, "Kind")] {
            let me = me.clone();
            v.push(item(&format!("{}{name}", mark(sort == key)), "", true, move || me.sort_by(key)));
        }
        v.push(Menu::Sep);
        let m1 = me.clone();
        v.push(item(&format!("{}Ascending", mark(asc)), "", true, move || {
            m1.state.borrow_mut().ascending = true;
            m1.refilter();
        }));
        let m2 = me;
        v.push(item(&format!("{}Descending", mark(!asc)), "", true, move || {
            m2.state.borrow_mut().ascending = false;
            m2.refilter();
        }));
        v
    }

    fn toggle_hidden(self: &Rc<Self>) {
        {
            let mut s = self.state.borrow_mut();
            s.hidden = !s.hidden;
        }
        self.reload();
    }

    // ------------------------------------------------------------ selection

    fn selected_indices(&self) -> Vec<usize> {
        if self.state.borrow().icons || self.state.borrow().path == COMPUTER {
            self.flow.selected_children().iter().map(|c| c.index() as usize).collect()
        } else {
            self.list.selected_rows().iter().map(|r| r.index() as usize).collect()
        }
    }

    fn selected(&self) -> Vec<Entry> {
        let s = self.state.borrow();
        let mut idx = self.selected_indices();
        idx.sort_unstable();
        idx.iter().filter_map(|i| s.shown.get(*i).cloned()).collect()
    }

    fn select_all(&self) {
        if self.state.borrow().icons {
            self.flow.select_all();
        } else {
            self.list.select_all();
        }
    }

    // ------------------------------------------------------------ actions

    fn open_index(self: &Rc<Self>, index: usize) {
        let entry = self.state.borrow().shown.get(index).cloned();
        if let Some(e) = entry {
            self.open_entry(&e);
        }
    }

    fn open_entry(self: &Rc<Self>, e: &Entry) {
        if e.kind == "Application" {
            if let Some(info) = gio::DesktopAppInfo::new(&e.path) {
                let _ = info.launch(&[], None::<&gio::AppLaunchContext>);
            }
            return;
        }
        if self.in_trash() {
            self.quick_look();
            return;
        }
        if e.is_dir {
            self.navigate(&e.path, true);
        } else {
            let uri = gio::File::for_path(&e.path).uri();
            if let Err(err) = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>) {
                message(&self.window, "Cannot open", vec![("File".into(), e.name.clone()), ("Why".into(), err.to_string())]);
            }
        }
    }

    fn open_selected(self: &Rc<Self>) {
        for e in self.selected() {
            self.open_entry(&e);
        }
    }

    fn trash_selected(self: &Rc<Self>) {
        let sel = self.selected();
        if sel.is_empty() || self.state.borrow().path == COMPUTER || self.state.borrow().path == APPS {
            return;
        }
        if self.in_trash() {
            return self.delete_now();
        }
        let mut failed = Vec::new();
        for e in &sel {
            if gio::File::for_path(&e.path).trash(gio::Cancellable::NONE).is_err() {
                failed.push(e.name.clone());
            }
        }
        if !failed.is_empty() {
            message(&self.window, "Could not move to Trash", vec![("Items".into(), failed.join(", "))]);
        }
        self.reload();
    }

    fn delete_now(self: &Rc<Self>) {
        let base = fsops::trash_base();
        for e in self.selected() {
            let _ = fsops::forget(&base, Path::new(&e.path));
        }
        self.reload();
    }

    fn empty_trash(self: &Rc<Self>) {
        let base = fsops::trash_base();
        let all = self.state.borrow().all.clone();
        for e in all {
            let _ = fsops::forget(&base, Path::new(&e.path));
        }
        self.reload();
    }

    fn put_back(self: &Rc<Self>) {
        let base = fsops::trash_base();
        for e in self.selected() {
            if let Some(orig) = &e.original {
                let _ = fsops::restore(&base, Path::new(&e.path), orig);
            }
        }
        self.reload();
    }

    fn copy_selected(&self) {
        let sel = self.selected();
        if sel.is_empty() || self.is_virtual() {
            return;
        }
        let files: Vec<gio::File> = sel.iter().map(|e| gio::File::for_path(&e.path)).collect();
        self.window.clipboard().set_content(Some(&gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value())));
    }

    fn copy_as_path(&self) {
        let text = self.selected().iter().map(|e| e.path.clone()).collect::<Vec<_>>().join("\n");
        if !text.is_empty() {
            self.window.clipboard().set_text(&text);
        }
    }

    fn paste(self: &Rc<Self>) {
        if self.is_virtual() {
            return;
        }
        let dest = self.state.borrow().path.clone();
        let (clip, me) = (self.window.clipboard(), self.clone());
        glib::spawn_future_local(async move {
            let Ok(value) = clip.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await else { return };
            let Ok(list) = value.get::<gdk::FileList>() else { return };
            let paths: Vec<PathBuf> = list.files().iter().filter_map(|f| f.path()).collect();
            // After Cut the same files come back: move them instead of copying.
            let cut: Vec<String> = std::mem::take(&mut *me.cut.borrow_mut());
            let is_cut = !cut.is_empty() && paths.iter().all(|p| cut.contains(&p.to_string_lossy().to_string()));
            let _ = gio::spawn_blocking(move || {
                for src in paths {
                    if is_cut {
                        let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let mut target = Path::new(&dest).join(&name);
                        if target == src {
                            continue;
                        }
                        if target.exists() {
                            let (stem, ext) = fsops::split_extension(&name);
                            target = fsops::unique_path(Path::new(&dest), stem, ext);
                        }
                        if std::fs::rename(&src, &target).is_err() && fsops::copy_recursive(&src, &target).is_ok() {
                            let _ = if src.is_dir() { std::fs::remove_dir_all(&src) } else { std::fs::remove_file(&src) };
                        }
                        continue;
                    }
                    let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let (stem, ext) = fsops::split_extension(&name);
                    let target = if Path::new(&dest).join(&name).exists() { fsops::unique_path(Path::new(&dest), &format!("{stem} copy"), ext) } else { Path::new(&dest).join(&name) };
                    let _ = fsops::copy_recursive(&src, &target);
                }
            })
            .await;
            me.reload();
        });
    }

    /// Files dropped on a folder, a sidebar place or the Trash: move them there (or throw them away).
    fn drop_files(self: &Rc<Self>, files: Vec<gio::File>, dest: &str) {
        for f in files {
            let Some(src) = f.path() else { continue };
            if dest == TRASH {
                let _ = f.trash(gio::Cancellable::NONE);
                continue;
            }
            if dest == COMPUTER || !Path::new(dest).is_dir() {
                continue;
            }
            let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if src.parent() == Some(Path::new(dest)) || Path::new(dest).starts_with(&src) {
                continue;
            }
            let target = Path::new(dest).join(&name);
            let target = if target.exists() {
                let (stem, ext) = fsops::split_extension(&name);
                fsops::unique_path(Path::new(dest), stem, ext)
            } else {
                target
            };
            // Same drive: a rename. Another drive: copy, then remove.
            if std::fs::rename(&src, &target).is_err() && fsops::copy_recursive(&src, &target).is_ok() {
                let _ = if src.is_dir() { std::fs::remove_dir_all(&src) } else { std::fs::remove_file(&src) };
            }
        }
        self.reload();
    }

    fn new_folder(self: &Rc<Self>) {
        if self.is_virtual() {
            return;
        }
        let dir = self.state.borrow().path.clone();
        let target = fsops::unique_path(Path::new(&dir), "untitled folder", "");
        if std::fs::create_dir(&target).is_ok() {
            let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            self.state.borrow_mut().select_after = Some(name.clone());
            self.reload();
            self.rename_path(&target.to_string_lossy(), &name);
        }
    }

    fn rename_selected(self: &Rc<Self>) {
        let sel = self.selected();
        if sel.len() == 1 && !self.is_virtual() {
            self.rename_path(&sel[0].path, &sel[0].name);
        }
    }

    fn rename_path(self: &Rc<Self>, path: &str, name: &str) {
        let (stem, _) = if Path::new(path).is_dir() { (name, "") } else { fsops::split_extension(name) };
        let me = self.clone();
        let old = PathBuf::from(path);
        ask(&self.window, "Rename", name, stem.chars().count(), move |new_name| {
            let Some(parent) = old.parent() else { return };
            let target = parent.join(&new_name);
            if target == old {
                return;
            }
            if target.exists() {
                message(&me.window, "Name taken", vec![("Why".into(), format!("An item named \u{201C}{new_name}\u{201D} already exists here."))]);
                return;
            }
            if std::fs::rename(&old, &target).is_ok() {
                me.state.borrow_mut().select_after = Some(new_name);
                me.reload();
            }
        });
    }

    fn compress_selected(self: &Rc<Self>) {
        let sel = self.selected();
        if sel.is_empty() || self.is_virtual() {
            return;
        }
        let dir = self.state.borrow().path.clone();
        let base = if sel.len() == 1 { sel[0].name.clone() } else { "Archive".to_string() };
        let archive = fsops::unique_path(Path::new(&dir), &base, ".zip");
        let names: Vec<String> = sel.iter().map(|e| e.name.clone()).collect();
        let me = self.clone();
        let archive_name = archive.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        glib::spawn_future_local(async move {
            let (d, a) = (dir.clone(), archive.clone());
            let ok = gio::spawn_blocking(move || {
                let zip = std::process::Command::new("zip").arg("-rq").arg(&a).args(&names).current_dir(&d).status().is_ok_and(|s| s.success());
                zip || std::process::Command::new("bsdtar").arg("-a").arg("-cf").arg(&a).args(&names).current_dir(&d).status().is_ok_and(|s| s.success())
            })
            .await
            .unwrap_or(false);
            if ok {
                me.state.borrow_mut().select_after = Some(archive_name);
            } else {
                message(&me.window, "Could not compress", vec![("Why".into(), "Install zip or libarchive (bsdtar) to make archives.".into())]);
            }
            me.reload();
        });
    }

    fn extract(self: &Rc<Self>, archive: &Entry) {
        let dir = self.state.borrow().path.clone();
        let (stem, _) = fsops::split_extension(&archive.name);
        let stem = stem.trim_end_matches(".tar").to_string();
        let target = fsops::unique_path(Path::new(&dir), &stem, "");
        let (src, name) = (archive.path.clone(), target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        let me = self.clone();
        glib::spawn_future_local(async move {
            let t = target.clone();
            let ok = gio::spawn_blocking(move || {
                std::fs::create_dir_all(&t).is_ok()
                    && (std::process::Command::new("bsdtar").arg("-xf").arg(&src).arg("-C").arg(&t).status().is_ok_and(|s| s.success())
                        || std::process::Command::new("tar").arg("-xf").arg(&src).arg("-C").arg(&t).status().is_ok_and(|s| s.success())
                        || std::process::Command::new("unzip").arg("-q").arg(&src).arg("-d").arg(&t).status().is_ok_and(|s| s.success()))
            })
            .await
            .unwrap_or(false);
            if ok {
                me.state.borrow_mut().select_after = Some(name);
            } else {
                let _ = std::fs::remove_dir(&target);
                message(&me.window, "Could not extract", vec![("Why".into(), "Install libarchive (bsdtar), tar or unzip.".into())]);
            }
            me.reload();
        });
    }

    fn get_info(self: &Rc<Self>) {
        let sel = self.selected();
        let (title, rows) = match sel.as_slice() {
            [e] => {
                let mut rows = vec![("Name".to_string(), e.name.clone()), ("Kind".into(), e.kind.clone())];
                if e.is_dir {
                    let n = std::fs::read_dir(&e.path).map(|r| r.count()).unwrap_or(0);
                    rows.push(("Contains".into(), format!("{n} items")));
                } else {
                    rows.push(("Size".into(), format!("{} ({} bytes)", fsops::human_size(e.size), e.size)));
                }
                let place = Path::new(&e.path).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                rows.push(("Where".into(), if e.original.is_some() { e.original.clone().unwrap_or_default() } else { place }));
                if e.modified > 0 {
                    rows.push((if self.in_trash() { "Deleted" } else { "Modified" }.into(), date_text(e.modified)));
                }
                (format!("{} Info", e.name), rows)
            }
            [] => {
                let path = self.state.borrow().path.clone();
                let n = self.state.borrow().all.len();
                (format!("{} Info", self.title.text()), vec![("Where".to_string(), path), ("Contains".into(), format!("{n} items"))])
            }
            many => {
                let total: u64 = many.iter().map(|e| e.size).sum();
                (format!("{} items", many.len()), vec![("Size".to_string(), fsops::human_size(total))])
            }
        };
        message(&self.window, &title, rows);
    }

    fn quick_look(self: &Rc<Self>) {
        let sel = self.selected();
        let [e] = sel.as_slice() else { return };
        let win = gtk::Window::new();
        win.set_transient_for(Some(&self.window));
        win.set_title(Some(&e.name));
        win.set_default_size(640, 480);
        win.set_decorated(false);
        win.add_css_class("finder");
        let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
        body.set_margin_top(14);
        body.set_margin_bottom(14);
        body.set_margin_start(14);
        body.set_margin_end(14);
        let name = label(&e.name);
        name.add_css_class("fin-title");
        body.append(&name);
        let preview: gtk::Widget = if e.ctype.starts_with("image/") && !self.in_trash() {
            // Made in the background at a size that fits the window, so even a huge photo opens at once.
            let pic = pear_ui::file_thumb(&e.path, &e.ctype, None, 560);
            pic.set_vexpand(true);
            pic
        } else if (e.ctype.starts_with("text/") || e.ctype == "application/json" || e.ctype == "application/x-shellscript") && !e.is_dir && !self.in_trash() {
            let mut buf = vec![0u8; 20000];
            let n = std::fs::File::open(&e.path).and_then(|mut f| std::io::Read::read(&mut f, &mut buf)).unwrap_or(0);
            buf.truncate(n);
            let view = gtk::TextView::new();
            view.set_editable(false);
            view.set_monospace(true);
            view.buffer().set_text(&String::from_utf8_lossy(&buf));
            let sc = gtk::ScrolledWindow::new();
            sc.set_child(Some(&view));
            sc.set_vexpand(true);
            sc.upcast()
        } else {
            let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
            box_.set_vexpand(true);
            box_.set_valign(gtk::Align::Center);
            let icon = item_icon(e, 96);
            icon.set_halign(gtk::Align::Center);
            box_.append(&icon);
            let sub = gtk::Label::new(Some(&format!("{}{}", e.kind, if e.is_dir { String::new() } else { format!(" \u{2014} {}", fsops::human_size(e.size)) })));
            sub.add_css_class("fin-sub");
            box_.append(&sub);
            box_.upcast()
        };
        body.append(&preview);
        win.set_child(Some(&body));
        let keys = gtk::EventControllerKey::new();
        {
            let win = win.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Escape || key == gdk::Key::space {
                    win.close();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        win.add_controller(keys);
        win.present();
    }

    fn open_in_terminal(&self, dir: &str) {
        if let Some(p) = pear_dir() {
            let _ = std::fs::create_dir_all(&p);
            let quoted = dir.replace('\'', "'\\''");
            let _ = std::fs::write(p.join("terminal-run"), format!("cd '{quoted}'\n"));
        }
        pear_core::spawn_sibling("pear-terminal");
    }


    // ------------------------------------------------------------ preview pane

    fn toggle_preview(self: &Rc<Self>) {
        let on = !self.preview.is_visible();
        self.preview.set_visible(on);
        if on {
            self.preview_btn.add_css_class("on");
            self.update_preview();
        } else {
            self.preview_btn.remove_css_class("on");
        }
    }

    fn update_preview(self: &Rc<Self>) {
        if !self.preview.is_visible() {
            return;
        }
        while let Some(c) = self.preview.first_child() {
            self.preview.remove(&c);
        }
        let sel = self.selected();
        let info = |k: &str, v: &str| {
            let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let key = label(k);
            key.add_css_class("fin-preview-key");
            let value = label(v);
            value.set_wrap(true);
            value.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            row.append(&key);
            row.append(&value);
            row
        };
        match sel.as_slice() {
            [] => {
                let all = self.state.borrow().shown.len();
                let t = label(&self.title.text());
                t.add_css_class("fin-preview-name");
                self.preview.append(&t);
                self.preview.append(&info("Contains", &format!("{all} items")));
                let hint = label("Select a file to see it here.");
                hint.add_css_class("fin-sub");
                self.preview.append(&hint);
            }
            [e] => {
                let big = if e.is_dir || e.used.is_some() { item_icon(e, 140) } else { pear_ui::file_thumb(&e.path, &e.ctype, e.thumb.as_deref(), 220) };
                big.set_halign(gtk::Align::Center);
                big.set_margin_bottom(8);
                self.preview.append(&big);
                let name = label(&e.name);
                name.add_css_class("fin-preview-name");
                name.set_wrap(true);
                name.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                self.preview.append(&name);
                self.preview.append(&info("Kind", &e.kind));
                if e.is_dir {
                    let n = std::fs::read_dir(&e.path).map(|r| r.count()).unwrap_or(0);
                    self.preview.append(&info("Contains", &format!("{n} items")));
                } else {
                    self.preview.append(&info("Size", &fsops::human_size(e.size)));
                    if e.ctype.starts_with("image/") {
                        if let Some((_, w, h)) = gtk::gdk_pixbuf::Pixbuf::file_info(&e.path) {
                            self.preview.append(&info("Dimensions", &format!("{w} \u{D7} {h}")));
                        }
                    }
                }
                if e.modified > 0 {
                    self.preview.append(&info(if self.in_trash() { "Deleted" } else { "Modified" }, &date_text(e.modified)));
                }
                if let Some(orig) = &e.original {
                    self.preview.append(&info("Was in", orig));
                }
            }
            many => {
                let t = label(&format!("{} items", many.len()));
                t.add_css_class("fin-preview-name");
                self.preview.append(&t);
                let total: u64 = many.iter().map(|e| e.size).sum();
                self.preview.append(&info("Total size", &fsops::human_size(total)));
            }
        }
    }

    // ------------------------------------------------------------ more file work

    fn cut_selected(&self) {
        let sel = self.selected();
        if sel.is_empty() || self.is_virtual() {
            return;
        }
        self.copy_selected();
        *self.cut.borrow_mut() = sel.iter().map(|e| e.path.clone()).collect();
    }

    fn duplicate_selected(self: &Rc<Self>) {
        let sel = self.selected();
        if sel.is_empty() || self.is_virtual() {
            return;
        }
        let dir = self.state.borrow().path.clone();
        let mut last = None;
        for e in &sel {
            let (stem, ext) = if e.is_dir { (e.name.as_str(), "") } else { fsops::split_extension(&e.name) };
            let target = fsops::unique_path(Path::new(&dir), &format!("{stem} copy"), ext);
            if fsops::copy_recursive(Path::new(&e.path), &target).is_ok() {
                last = target.file_name().map(|n| n.to_string_lossy().to_string());
            }
        }
        self.state.borrow_mut().select_after = last;
        self.reload();
    }

    fn make_alias(self: &Rc<Self>) {
        let sel = self.selected();
        if sel.len() != 1 || self.is_virtual() {
            return;
        }
        let e = &sel[0];
        let dir = self.state.borrow().path.clone();
        let target = fsops::unique_path(Path::new(&dir), &format!("{} alias", e.name), "");
        if std::os::unix::fs::symlink(&e.path, &target).is_ok() {
            self.state.borrow_mut().select_after = target.file_name().map(|n| n.to_string_lossy().to_string());
            self.reload();
        }
    }

    fn new_file(self: &Rc<Self>) {
        if self.is_virtual() {
            return;
        }
        let dir = self.state.borrow().path.clone();
        let target = fsops::unique_path(Path::new(&dir), "untitled file", "");
        if std::fs::File::create(&target).is_ok() {
            let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            self.state.borrow_mut().select_after = Some(name.clone());
            self.reload();
            self.rename_path(&target.to_string_lossy(), &name);
        }
    }

    /// The apps that can open the (single) selected file, other than the default.
    fn open_with_entries(self: &Rc<Self>, e: &Entry) -> Vec<Menu> {
        if e.is_dir || e.ctype.is_empty() {
            return Vec::new();
        }
        let default = gio::AppInfo::default_for_type(&e.ctype, false).and_then(|a| a.id());
        let mut out = Vec::new();
        for app in gio::AppInfo::all_for_type(&e.ctype).into_iter().filter(|a| a.should_show() && a.id() != default).take(6) {
            let path = e.path.clone();
            out.push(item(&format!("Open with {}", app.name()), "", true, move || {
                let _ = app.launch(&[gio::File::for_path(&path)], None::<&gio::AppLaunchContext>);
            }));
        }
        out
    }

    // ------------------------------------------------------------ the right-click menu

    fn context_menu(self: &Rc<Self>, parent: &gtk::Widget, is_flow: bool, x: f64, y: f64) {
        // Select what was clicked (unless it already is part of the selection).
        let hit: Option<usize> = if is_flow {
            self.flow.child_at_pos(x as i32, y as i32).map(|c| {
                if !c.is_selected() {
                    self.flow.unselect_all();
                    self.flow.select_child(&c);
                }
                c.index() as usize
            })
        } else {
            self.list.row_at_y(y as i32).map(|r| {
                if !r.is_selected() {
                    self.list.unselect_all();
                    self.list.select_row(Some(&r));
                }
                r.index() as usize
            })
        };
        if hit.is_none() {
            self.flow.unselect_all();
            self.list.unselect_all();
        }
        let sel = self.selected();
        let me = self.clone();
        let mut menu: Vec<Menu> = Vec::new();
        let m = |f: fn(&Rc<Finder>)| {
            let me = me.clone();
            move || f(&me)
        };

        if self.in_trash() {
            if sel.is_empty() {
                menu.push(item("Empty Trash", "", !self.state.borrow().all.is_empty(), m(Finder::empty_trash)));
                menu.push(Menu::Sep);
                menu.push(item("Refresh", "F5", true, m(Finder::reload)));
            } else {
                menu.push(item("Put Back", "", true, m(Finder::put_back)));
                menu.push(item("Delete Immediately", "Delete", true, m(Finder::delete_now)));
                if sel.len() == 1 {
                    menu.push(Menu::Sep);
                    menu.push(item("Quick Look", "Space", true, m(Finder::quick_look)));
                }
            }
        } else if !sel.is_empty() {
            let virtual_view = self.state.borrow().path == COMPUTER;
            menu.push(item("Open", "Enter", true, m(Finder::open_selected)));
            if sel.len() == 1 {
                menu.extend(self.open_with_entries(&sel[0]));
            }
            if sel.len() == 1 && !virtual_view {
                menu.push(item("Quick Look", "Space", true, m(Finder::quick_look)));
            }
            if sel.len() == 1 && sel[0].is_dir {
                let (me2, path) = (self.clone(), sel[0].path.clone());
                menu.push(item("Open in Terminal", "", true, move || me2.open_in_terminal(&path)));
            }
            if sel.len() == 1 && fsops::is_archive(&sel[0].name) {
                let (me2, e) = (self.clone(), sel[0].clone());
                menu.push(item("Extract", "", true, move || me2.extract(&e)));
            }
            if !virtual_view {
                let text = if sel.len() == 1 { format!("Compress \u{201C}{}\u{201D}", sel[0].name) } else { format!("Compress {} Items", sel.len()) };
                menu.push(item(&text, "", true, m(Finder::compress_selected)));
                menu.push(Menu::Sep);
                let me2 = self.clone();
                menu.push(item("Cut", "Ctrl+X", true, move || me2.cut_selected()));
                let me2 = self.clone();
                menu.push(item("Copy", "Ctrl+C", true, move || me2.copy_selected()));
                let me2 = self.clone();
                menu.push(item("Copy as Path", "", true, move || me2.copy_as_path()));
                menu.push(item("Duplicate", "Ctrl+D", true, m(Finder::duplicate_selected)));
                if sel.len() == 1 {
                    menu.push(item("Make Alias", "", true, m(Finder::make_alias)));
                    menu.push(item("Rename", "F2", true, m(Finder::rename_selected)));
                }
                menu.push(item("Move to Trash", "Delete", true, m(Finder::trash_selected)));
                menu.push(Menu::Sep);
            }
            menu.push(item("Get Info", "", true, m(Finder::get_info)));
        } else {
            let real = !self.is_virtual();
            menu.push(item("New Folder", "Ctrl+Shift+N", real, m(Finder::new_folder)));
            menu.push(item("New File", "", real, m(Finder::new_file)));
            let can_paste = real && self.window.clipboard().formats().contains_type(gdk::FileList::static_type());
            menu.push(item("Paste", "Ctrl+V", can_paste, m(Finder::paste)));
            menu.push(Menu::Sep);
            let (icons, hidden) = {
                let s = self.state.borrow();
                (s.icons, s.hidden)
            };
            let mark = |on: bool| if on { "\u{2713} " } else { "    " };
            let me2 = self.clone();
            menu.push(item(&format!("{}as Icons", mark(icons)), "Ctrl+1", true, move || me2.set_view(true)));
            let me2 = self.clone();
            menu.push(item(&format!("{}as List", mark(!icons)), "Ctrl+2", true, move || me2.set_view(false)));
            let me2 = self.clone();
            menu.push(item(&format!("{}Show Hidden Files", mark(hidden)), "Ctrl+Shift+.", true, move || me2.toggle_hidden()));
            menu.push(Menu::Sep);
            if real {
                let (me2, path) = (self.clone(), self.state.borrow().path.clone());
                menu.push(item("Open in Terminal", "", true, move || me2.open_in_terminal(&path)));
            }
            let me2 = self.clone();
            menu.push(item("Show Preview", "Ctrl+Shift+P", true, move || me2.toggle_preview()));
            menu.push(item("Refresh", "F5", true, m(Finder::reload)));
            if real {
                menu.push(item("Get Info", "", true, m(Finder::get_info)));
            }
        }
        popup(parent, x, y, menu);
    }
}

// ---------------------------------------------------------------- the desktop entry and start-up

/// The entry that makes Finder show up under its own name in the Dock, search and All Apps.
fn install_desktop_entry() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(apps) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))).map(|d| d.join("applications")) else { return };
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Finder\nComment=PearUI Finder\nExec={} %U\nIcon=system-file-manager\nTerminal=false\nCategories=System;FileManager;\nMimeType=inode/directory;\nStartupWMClass=org.pearui.finder\nKeywords=files;folders;explorer;browse;\n",
        exe.display()
    );
    let file = apps.join("org.pearui.finder.desktop");
    if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return;
    }
    let _ = std::fs::create_dir_all(&apps);
    let _ = std::fs::write(file, text);
}

/// Tells the Finder that is already open what to do (show it, hide it, go to a folder).
fn tell_running(request: &str) {
    if let Some(dir) = pear_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("finder-open"), request);
    }
}

fn main() -> glib::ExitCode {
    let arg = std::env::args().nth(1).map(|a| {
        if a.starts_with("trash:") {
            return TRASH.to_string();
        }
        // "file:///home/me" and plain paths both work; a folder is shown, a file's folder is shown.
        let path = gio::File::for_commandline_arg(&a).path().map(|p| p.to_string_lossy().to_string()).unwrap_or(a);
        if Path::new(&path).is_dir() { path } else { Path::new(&path).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or(path) }
    });
    let Some(_lock) = pear_core::single_instance("finder") else {
        tell_running(arg.as_deref().unwrap_or("::toggle"));
        return glib::ExitCode::SUCCESS;
    };
    install_desktop_entry();
    let app = gtk::Application::builder().application_id("org.pearui.finder").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        pear_ui::install_css(CSS);
        pear_ui::watch_config(|_| {});
    });
    let finder: Rc<RefCell<Option<Rc<Finder>>>> = Rc::new(RefCell::new(None));
    let started = Rc::new(Cell::new(false));
    app.connect_activate(move |app| {
        if started.replace(true) {
            return;
        }
        let f = Finder::new(app, arg.clone());
        f.window.present();
        *finder.borrow_mut() = Some(f);
    });
    app.run_with_args::<&str>(&[])
}
