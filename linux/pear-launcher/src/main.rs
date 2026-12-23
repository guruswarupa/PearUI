//! pear-launcher: All Apps, laid out like macOS Launchpad. A small "Search" pill at the top, large
//! icons with names in an evenly spaced grid, several pages with dots underneath, over the dimmed
//! wallpaper. Arrow keys, the scroll wheel or the dots change page; typing filters every app; Enter
//! opens the first match; Esc or a click on empty space closes it. Running it again toggles it off.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use pear_core::folders::{self, Drop, Folder, Layout, folder_key};
use pear_ui::g;


const CSS: &str = "
window.pear-overlay.dim.launchpad { background: transparent; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; }
.lp-search { background: alpha(@pear_text, 0.12); border: 1px solid alpha(@pear_text, 0.16); border-radius: 9px; padding: 0 10px; min-height: 30px; }
.lp-search entry { background: none; border: none; box-shadow: none; outline: none; color: @pear_text; font-size: 14px; min-height: 0; padding: 0 4px; }
.lp-search entry text { color: @pear_text; }
.lp-cell { background: none; border: none; box-shadow: none; padding: 0; min-height: 0; min-width: 0; border-radius: 16px; }
.lp-cell:hover { background: alpha(@pear_text, 0.07); }
.lp-cell:active { background: alpha(@pear_text, 0.14); }
.lp-name { color: @pear_text; font-size: 12.5px; text-shadow: 0 1px 3px rgba(0, 0, 0, 0.45); }
button.lp-dot { background: alpha(@pear_text, 0.28); border: none; box-shadow: none; padding: 0; min-width: 8px; min-height: 8px; border-radius: 4px; margin: 0 5px; }
button.lp-dot.active { background: alpha(@pear_text, 0.92); }
.lp-empty { color: @pear_secondary; font-size: 16px; }
.lp-folder-square { background: alpha(@pear_text, 0.18); border: 1px solid alpha(@pear_text, 0.16); border-radius: 18px; padding: 7px; }
.lp-cell.lp-into { background: alpha(@pear_text, 0.24); }
.lp-cell.lp-before { box-shadow: inset 4px 0 0 @pear_accent; }
.lp-cell.lp-after { box-shadow: inset -4px 0 0 @pear_accent; }
.lp-cell.lp-dragging { opacity: 0.35; }
.lp-folder-layer { background: rgba(0, 0, 0, 0.38); }
.lp-folder-layer.dark .lp-folder-panel { background: rgb(44, 44, 50); }
.lp-folder-layer.light .lp-folder-panel { background: rgb(247, 247, 249); }
.lp-folder-panel { border: 1px solid alpha(@pear_text, 0.18); border-radius: 26px; padding: 20px 28px 24px 28px; box-shadow: 0 16px 48px rgba(0, 0, 0, 0.45); }
entry.lp-folder-title { background: none; border: none; box-shadow: none; outline: none; color: @pear_text; font-size: 22px; font-weight: 600; min-height: 0; padding: 0 0 12px 0; }
entry.lp-folder-title text { color: @pear_text; }
";

struct App {
    id: String,
    info: gio::AppInfo,
    haystack: String, // lower-case name + description, for matching
}

fn installed_apps() -> Vec<App> {
    let mut apps: Vec<App> = pear_ui::user_apps()
        .into_iter()
        .filter_map(|info| {
            let id = info.id()?.to_string();
            let mut haystack = info.name().to_lowercase();
            if let Some(desc) = info.description() {
                haystack.push(' ');
                haystack.push_str(&desc.to_lowercase());
            }
            Some(App { id, info, haystack })
        })
        .collect();
    apps.sort_by_key(|a| a.info.name().to_lowercase());
    apps
}

/// Columns and rows that fit the first monitor, as many as Launchpad shows on that screen.
/// Sizes follow the Windows All Apps: the icon is 9.2 % of the screen height (48..96 px), a cell is 1.8 icons
/// wide and an icon plus 46 px tall.
struct Metrics {
    icon: i32,
    cell_w: i32,
    cell_h: i32,
    cols: usize,
    rows: usize,
}

fn metrics() -> Metrics {
    let (w, h) = gdk::Display::default()
        .and_then(|d| d.monitors().item(0))
        .and_then(|m| m.downcast::<gdk::Monitor>().ok())
        .map(|m| (m.geometry().width(), m.geometry().height()))
        .unwrap_or((1366, 768));
    let icon = ((h as f64 * 0.092).round() as i32).clamp(48, 96);
    let cell_w = (icon as f64 * 1.8).round() as i32;
    let cell_h = icon + 46;
    let mut cols = ((w as f64 * 0.86 / cell_w as f64) as i32).clamp(4, 9) as usize;
    let mut rows = ((h - 100 - 60 - 20) / cell_h).clamp(2, 6) as usize;
    // `PEAR_GRID=3x2` forces a grid size (for testing paging on a machine with few apps).
    if let Some((c, r)) = std::env::var("PEAR_GRID").ok().and_then(|v| v.split_once('x').map(|(c, r)| (c.to_string(), r.to_string()))) {
        if let (Ok(c), Ok(r)) = (c.parse::<usize>(), r.parse::<usize>()) {
            cols = c.max(1);
            rows = r.max(1);
        }
    }
    Metrics { icon, cell_w, cell_h, cols, rows }
}

fn launch(app: &gtk::Application, info: &gio::AppInfo) {
    if let Err(e) = info.launch(&[], None::<&gio::AppLaunchContext>) {
        eprintln!("pear-launcher: could not launch {}: {e}", info.name());
    }
    app.quit();
}

struct Pager {
    stack: gtk::Stack,
    dots: gtk::Box,
    page: Cell<usize>,
    pages: Cell<usize>,
}

impl Pager {
    fn go_to(&self, page: usize) {
        let last = self.pages.get().saturating_sub(1);
        let page = page.min(last);
        self.page.set(page);
        self.stack.set_visible_child_name(&format!("p{page}"));
        let mut i = 0;
        let mut dot = self.dots.first_child();
        while let Some(d) = dot {
            if i == page {
                d.add_css_class("active");
            } else {
                d.remove_css_class("active");
            }
            i += 1;
            dot = d.next_sibling();
        }
    }

    fn step(&self, delta: i32) {
        let next = (self.page.get() as i32 + delta).clamp(0, self.pages.get() as i32 - 1);
        self.go_to(next as usize);
    }
}

/// Everything the grid needs to rebuild itself when an app is dropped somewhere.
struct Ctx {
    app: gtk::Application,
    apps: Vec<App>,
    layout: RefCell<Layout>,
    pager: Rc<Pager>,
    query: RefCell<String>,
    /// The folder shown open, by id.
    open: RefCell<Option<String>>,
    layer: gtk::Box,
}

impl Ctx {
    fn pairs(&self) -> Vec<(String, String)> {
        self.apps.iter().map(|a| (a.id.clone(), a.info.name().to_string())).collect()
    }

    fn app_named(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }

    fn save(&self) {
        self.layout.borrow().save();
    }

    /// Puts the dragged app onto the tile `key` (an app id or `folder:<id>`), the way the zone decides.
    fn drop_on(self: &Rc<Self>, dragged: &str, key: &str, zone: Drop) {
        {
            let mut layout = self.layout.borrow_mut();
            let current = layout.items(&self.pairs());
            match zone {
                Drop::Into => match key.strip_prefix("folder:") {
                    Some(id) => layout.drop_on_folder(dragged, id),
                    None => {
                        let name = match (self.app_named(dragged), self.app_named(key)) {
                            (Some(a), Some(b)) => folders::suggest_name(&a.info.name(), &b.info.name()),
                            _ => "Folder".into(),
                        };
                        layout.drop_on_app(dragged, key, &name);
                    }
                },
                Drop::Before => layout.reorder(dragged, key, false, &current),
                Drop::After => layout.reorder(dragged, key, true, &current),
            }
        }
        self.save();
        self.fill();
    }

    /// The tiles of an app: icon and name, launches on click, can be dragged, and (outside a folder) takes drops.
    fn app_tile(self: &Rc<Self>, entry: &App, m: &Metrics, in_folder: bool, draggable: bool) -> gtk::Button {
        let icon = pear_ui::plain_icon(pear_ui::app_icon(&entry.info), "application-x-executable", m.icon);
        icon.set_halign(gtk::Align::Center);
        let name = gtk::Label::new(Some(&entry.info.name()));
        name.add_css_class("lp-name");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_max_width_chars(18);
        name.set_margin_top(4);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.set_halign(gtk::Align::Center);
        column.set_valign(gtk::Align::Center);
        column.append(&icon);
        column.append(&name);

        let button = gtk::Button::new();
        button.add_css_class("lp-cell");
        button.set_focusable(false);
        button.set_size_request(m.cell_w, m.cell_h);
        button.set_child(Some(&column));
        let (info, app) = (entry.info.clone(), self.app.clone());
        button.connect_clicked(move |_| launch(&app, &info));
        // Right-click: choose this app's icon.
        let secondary = gtk::GestureClick::new();
        secondary.set_button(3);
        {
            let (app, id, name) = (self.app.clone(), entry.id.clone(), entry.info.name().to_string());
            secondary.connect_pressed(move |_, _, _, _| pear_ui::app_icon_menu(&app, &id, &name, Vec::new()));
        }
        button.add_controller(secondary);
        if draggable {
            self.make_draggable(&button, &entry.id, pear_ui::app_icon(&entry.info));
            if !in_folder {
                self.make_drop_target(&button, entry.id.clone());
            }
        }
        button
    }

    fn folder_tile(self: &Rc<Self>, folder: &Folder, m: &Metrics) -> gtk::Button {
        // Up to nine of its apps as a 3 x 3 preview.
        let grid = gtk::Grid::new();
        grid.set_row_homogeneous(true);
        grid.set_column_homogeneous(true);
        grid.set_row_spacing(3);
        grid.set_column_spacing(3);
        let mini = ((m.icon as f64 - 14.0) / 3.0 - 3.0).max(12.0) as i32;
        for (i, id) in folder.apps.iter().take(9).enumerate() {
            if let Some(a) = self.app_named(id) {
                let image = pear_ui::plain_icon(pear_ui::app_icon(&a.info), "application-x-executable", mini);
                grid.attach(&image, (i % 3) as i32, (i / 3) as i32, 1, 1);
            }
        }
        let square = gtk::Box::new(gtk::Orientation::Vertical, 0);
        square.add_css_class("lp-folder-square");
        square.set_size_request(m.icon, m.icon);
        square.set_halign(gtk::Align::Center);
        square.append(&grid);
        let name = gtk::Label::new(Some(&folder.name));
        name.add_css_class("lp-name");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_max_width_chars(18);
        name.set_margin_top(4);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.set_halign(gtk::Align::Center);
        column.set_valign(gtk::Align::Center);
        column.append(&square);
        column.append(&name);

        let button = gtk::Button::new();
        button.add_css_class("lp-cell");
        button.set_focusable(false);
        button.set_size_request(m.cell_w, m.cell_h);
        button.set_child(Some(&column));
        let (ctx, id) = (self.clone(), folder.id.clone());
        button.connect_clicked(move |_| ctx.open_folder(&id));
        self.make_drop_target(&button, folder_key(&folder.id));
        button
    }

    fn make_draggable(self: &Rc<Self>, button: &gtk::Button, id: &str, icon: Option<gio::Icon>) {
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::MOVE);
        let payload = id.to_string();
        source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&payload.to_value())));
        {
            let button = button.clone();
            source.connect_drag_begin(move |_, drag| {
                button.add_css_class("lp-dragging");
                // The dragged app's icon follows the pointer.
                if let Some(display) = gdk::Display::default() {
                    let theme = gtk::IconTheme::for_display(&display);
                    let flags = gtk::IconLookupFlags::empty();
                    let paintable = match &icon {
                        Some(icon) => theme.lookup_by_gicon(icon, 64, 1, gtk::TextDirection::None, flags),
                        None => theme.lookup_icon("application-x-executable", &[], 64, 1, gtk::TextDirection::None, flags),
                    };
                    gtk::DragIcon::set_from_paintable(drag, &paintable, 32, 32);
                }
            });
        }
        {
            let button = button.clone();
            source.connect_drag_end(move |_, _, _| button.remove_css_class("lp-dragging"));
        }
        button.add_controller(source);
    }

    /// A tile that takes dropped apps: the middle puts the app in, the edges place it before or after.
    fn make_drop_target(self: &Rc<Self>, button: &gtk::Button, key: String) {
        let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
        let clear = |b: &gtk::Button| {
            for class in ["lp-into", "lp-before", "lp-after"] {
                b.remove_css_class(class);
            }
        };
        {
            let (button, key) = (button.clone(), key.clone());
            target.connect_motion(move |_, x, _| {
                clear(&button);
                button.add_css_class(match folders::drop_zone(x, button.width() as f64) {
                    Drop::Before => "lp-before",
                    Drop::Into => "lp-into",
                    Drop::After => "lp-after",
                });
                let _ = &key;
                gdk::DragAction::MOVE
            });
        }
        {
            let button = button.clone();
            target.connect_leave(move |_| clear(&button));
        }
        {
            let (ctx, button) = (self.clone(), button.clone());
            target.connect_drop(move |_, value, x, _| {
                clear(&button);
                let Ok(dragged) = value.get::<String>() else { return false };
                if dragged == key {
                    return false;
                }
                let zone = folders::drop_zone(x, button.width() as f64);
                ctx.drop_on(&dragged, &key, zone);
                true
            });
        }
        button.add_controller(target);
    }

    fn open_folder(self: &Rc<Self>, id: &str) {
        let Some(folder) = self.layout.borrow().folder(id).cloned() else { return };
        *self.open.borrow_mut() = Some(id.to_string());
        let m = metrics();
        while let Some(child) = self.layer.first_child() {
            self.layer.remove(&child);
        }

        let title = gtk::Entry::new();
        title.add_css_class("lp-folder-title");
        title.set_text(&folder.name);
        gtk::prelude::EditableExt::set_alignment(&title, 0.5);
        title.set_has_frame(false);
        {
            let (ctx, id) = (self.clone(), id.to_string());
            let commit = move |e: &gtk::Entry| {
                ctx.layout.borrow_mut().rename(&id, &e.text());
                ctx.save();
            };
            let commit = Rc::new(commit);
            let c = commit.clone();
            title.connect_activate(move |e| c(e));
            let focus = gtk::EventControllerFocus::new();
            let (c, title_weak) = (commit.clone(), title.downgrade());
            focus.connect_leave(move |_| {
                if let Some(e) = title_weak.upgrade() {
                    c(&e);
                }
            });
            title.add_controller(focus);
        }

        let cols = ((folder.apps.len() as f64).sqrt().ceil() as usize).max(3).min(m.cols);
        let grid = gtk::Grid::new();
        grid.set_halign(gtk::Align::Center);
        for (i, id) in folder.apps.iter().enumerate() {
            if let Some(entry) = self.app_named(id) {
                grid.attach(&self.app_tile(entry, &m, true, true), (i % cols) as i32, (i / cols) as i32, 1, 1);
            }
        }
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_child(Some(&grid));
        scroll.set_propagate_natural_height(true);
        scroll.set_max_content_height(m.cell_h * 3);
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
        panel.add_css_class("lp-folder-panel");
        panel.set_halign(gtk::Align::Center);
        panel.set_valign(gtk::Align::Center);
        panel.set_vexpand(true);
        self.layer.remove_css_class(if pear_ui::is_dark() { "light" } else { "dark" });
        self.layer.add_css_class(if pear_ui::is_dark() { "dark" } else { "light" });
        panel.append(&title);
        panel.append(&scroll);
        self.layer.append(&panel);
        self.layer.set_visible(true);
    }

    /// Closes the folder panel without rebuilding the grid (the caller does that).
    fn close_folder_quiet(self: &Rc<Self>) {
        *self.open.borrow_mut() = None;
        while let Some(child) = self.layer.first_child() {
            self.layer.remove(&child);
        }
        self.layer.set_visible(false);
    }

    fn close_folder(self: &Rc<Self>) {
        if self.open.borrow_mut().take().is_none() {
            return;
        }
        while let Some(child) = self.layer.first_child() {
            self.layer.remove(&child);
        }
        self.layer.set_visible(false);
        self.fill();
    }

    /// Fills the pager: the grid with folders, or (while searching) just the apps that match, `cols * rows` to a page.
    fn fill(self: &Rc<Self>) {
        let pager = &self.pager;
        while let Some(child) = pager.stack.first_child() {
            pager.stack.remove(&child);
        }
        while let Some(child) = pager.dots.first_child() {
            pager.dots.remove(&child);
        }
        let query = self.query.borrow().clone();
        let searching = !query.is_empty();

        // What the grid shows, as keys: app ids and `folder:<id>`.
        let keys: Vec<String> = if searching {
            self.apps.iter().filter(|a| a.haystack.contains(&query)).map(|a| a.id.clone()).collect()
        } else {
            let mut items = self.layout.borrow().items(&self.pairs());
            if pear_core::Config::load().folders_first {
                items.sort_by_key(|k| !k.starts_with("folder:")); // stable: the order inside each group stays
            }
            items
        };
        if keys.is_empty() {
            let none = gtk::Label::new(Some("No Results"));
            none.add_css_class("lp-empty");
            pager.stack.add_named(&none, Some("p0"));
            pager.pages.set(1);
            pager.go_to(0);
            return;
        }

        let m = metrics();
        let per_page = m.cols * m.rows;
        let pages = keys.len().div_ceil(per_page);
        pager.pages.set(pages);
        for (index, chunk) in keys.chunks(per_page).enumerate() {
            let grid = gtk::Grid::new();
            // The icons start at the top left and fill across, as in Windows, not in the middle of the screen.
            grid.set_halign(gtk::Align::Start);
            grid.set_margin_start(72);
            grid.set_valign(gtk::Align::Start);
            grid.set_margin_top(28);
            for (i, key) in chunk.iter().enumerate() {
                let tile = match key.strip_prefix("folder:") {
                    Some(id) => {
                        let Some(folder) = self.layout.borrow().folder(id).cloned() else { continue };
                        self.folder_tile(&folder, &m)
                    }
                    None => {
                        let Some(entry) = self.app_named(key) else { continue };
                        self.app_tile(entry, &m, false, !searching)
                    }
                };
                grid.attach(&tile, (i % m.cols) as i32, (i / m.cols) as i32, 1, 1);
            }
            pager.stack.add_named(&grid, Some(&format!("p{index}")));

            let dot = gtk::Button::new();
            dot.add_css_class("lp-dot");
            dot.set_focusable(false);
            let pager_for_dot = pager.clone();
            dot.connect_clicked(move |_| pager_for_dot.go_to(index));
            pager.dots.append(&dot);
        }
        pager.dots.set_visible(pages > 1);
        pager.go_to(0);
    }
}

/// Whether (x, y) of the folder layer is over the folder panel.
fn inside_panel(layer: &gtk::Box, x: f64, y: f64) -> bool {
    let mut w = layer.pick(x, y, gtk::PickFlags::DEFAULT);
    while let Some(widget) = w {
        if widget.has_css_class("lp-folder-panel") {
            return true;
        }
        w = widget.parent();
    }
    false
}

fn build(app: &gtk::Application) {
    let window = pear_ui::fullscreen_overlay(app, "pear-launcher", true);
    window.add_css_class("launchpad");

    let apps = installed_apps();
    // Folders and order from last time; apps that are gone leave their folders.
    let mut layout = Layout::load();
    if layout.tidy(&apps.iter().map(|a| a.id.clone()).collect::<Vec<_>>()) {
        layout.save();
    }

    // The small centred "Search" pill.
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some("Search"));
    entry.set_width_chars(16);
    entry.set_has_frame(false);
    let lens = pear_ui::glyph(g::SEARCH, 15);
    lens.set_opacity(0.6);
    let pill = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    pill.add_css_class("lp-search");
    pill.set_halign(gtk::Align::Center);
    pill.set_margin_top(36);
    pill.append(&lens);
    pill.append(&entry);

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
    stack.set_transition_duration(220);
    stack.set_vexpand(true);
    stack.set_halign(gtk::Align::Fill);
    stack.set_valign(gtk::Align::Fill);

    let dots = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dots.set_halign(gtk::Align::Center);
    dots.set_margin_bottom(98);
    dots.set_margin_top(6);

    let pager = Rc::new(Pager { stack: stack.clone(), dots: dots.clone(), page: Cell::new(0), pages: Cell::new(1) });

    // The open folder shows over everything, on its own dimmed layer.
    let layer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    layer.add_css_class("lp-folder-layer");
    layer.set_visible(false);
    layer.set_hexpand(true);
    layer.set_vexpand(true);

    let ctx = Rc::new(Ctx {
        app: app.clone(),
        apps,
        layout: RefCell::new(layout),
        pager: pager.clone(),
        query: RefCell::new(String::new()),
        open: RefCell::new(None),
        layer: layer.clone(),
    });
    ctx.fill();

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&pill);
    root.append(&stack);
    root.append(&dots);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&root));
    overlay.add_overlay(&layer);

    // A click on the dimmed layer outside the panel closes the folder.
    {
        let click = gtk::GestureClick::new();
        let (ctx, layer_for_click) = (ctx.clone(), layer.clone());
        click.connect_pressed(move |_, _, x, y| {
            if !inside_panel(&layer_for_click, x, y) {
                ctx.close_folder();
            }
        });
        layer.add_controller(click);
    }
    // An app dropped on the dimmed layer, outside the panel, is taken out of the folder.
    {
        let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
        target.connect_motion(|_, _, _| gdk::DragAction::MOVE);
        let (ctx, layer_w) = (ctx.clone(), layer.clone());
        target.connect_drop(move |_, value, x, y| {
            if inside_panel(&layer_w, x, y) {
                return false;
            }
            let Ok(dragged) = value.get::<String>() else { return false };
            let open = ctx.open.borrow().clone();
            ctx.layout.borrow_mut().remove_from_folder(&dragged);
            ctx.save();
            // The folder stays open if it still has its apps; otherwise it dissolved.
            ctx.close_folder_quiet();
            if let Some(id) = open.filter(|id| ctx.layout.borrow().folder(id).is_some()) {
                ctx.fill();
                ctx.open_folder(&id);
            } else {
                ctx.fill();
            }
            true
        });
        layer.add_controller(target);
    }

    // Typing filters; Enter opens the first match.
    {
        let ctx = ctx.clone();
        entry.connect_changed(move |e| {
            *ctx.query.borrow_mut() = e.text().to_lowercase();
            ctx.fill();
        });
    }
    {
        let ctx = ctx.clone();
        entry.connect_activate(move |_| {
            let q = ctx.query.borrow();
            if let Some(first) = ctx.apps.iter().find(|a| q.is_empty() || a.haystack.contains(q.as_str())) {
                launch(&ctx.app, &first.info);
            }
        });
    }

    // Left and Right change page, as on Launchpad.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let (pager, ctx) = (pager.clone(), ctx.clone());
        keys.connect_key_pressed(move |_, key, _, _| match key {
            gdk::Key::Escape if ctx.open.borrow().is_some() => {
                ctx.close_folder();
                glib::Propagation::Stop
            }
            gdk::Key::Right | gdk::Key::Page_Down => {
                pager.step(1);
                glib::Propagation::Stop
            }
            gdk::Key::Left | gdk::Key::Page_Up => {
                pager.step(-1);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
    }
    window.add_controller(keys);

    // The scroll wheel or a two-finger swipe changes page, one page per gesture.
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    {
        let (pager, last) = (pager.clone(), Cell::new(Instant::now() - Duration::from_secs(1)));
        scroll.connect_scroll(move |_, dx, dy| {
            if last.get().elapsed() < Duration::from_millis(320) {
                return glib::Propagation::Stop;
            }
            let delta = if dx.abs() > dy.abs() { dx } else { dy };
            if delta.abs() > 0.05 {
                last.set(Instant::now());
                pager.step(if delta > 0.0 { 1 } else { -1 });
            }
            glib::Propagation::Stop
        });
    }
    root.add_controller(scroll);

    // A click on empty space (anything that is not an app, a dot or the search field) closes it.
    let click = gtk::GestureClick::new();
    {
        let (app, root_widget) = (app.clone(), root.clone().upcast::<gtk::Widget>());
        click.connect_pressed(move |_, _, x, y| {
            let mut w = root_widget.pick(x, y, gtk::PickFlags::DEFAULT);
            while let Some(widget) = w {
                if widget.is::<gtk::Button>() || widget.is::<gtk::Entry>() || widget.has_css_class("lp-search") {
                    return;
                }
                w = widget.parent();
            }
            app.quit();
        });
    }
    root.add_controller(click);

    // Blurred wallpaper under everything, so the menu bar and windows behind don't show through.
    let glass = gtk::Overlay::new();
    glass.set_child(Some(&pear_ui::frost_launchpad()));
    glass.add_overlay(&overlay);
    glass.set_measure_overlay(&overlay, true);
    window.set_child(Some(&glass));
    window.present();
    entry.grab_focus();
}

fn main() -> glib::ExitCode {
    // Running it again while it is open closes it, so one click or shortcut toggles All Apps.
    let Some(_toggle) = pear_core::toggle_instance("launcher") else { return glib::ExitCode::SUCCESS };
    let app = gtk::Application::builder().application_id("org.pearui.launcher").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        pear_ui::install_css(CSS);
        pear_ui::watch_config(|_| {});
    });
    app.connect_activate(build);
    app.run_with_args::<&str>(&[])
}
