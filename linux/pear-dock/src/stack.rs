//! The Downloads stack (a frosted grid of the newest downloads that pops out of the Dock icon), and the file
//! work behind dropping things on the Dock: throwing files away, moving them into Downloads, emptying the Trash.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, SystemTime},
};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};

thread_local! {
    /// A file is being dragged out of the stack: it must stay open until the drop.
    pub static DRAGGING: Cell<bool> = const { Cell::new(false) };
}

pub fn downloads_dir() -> Option<PathBuf> {
    glib::user_special_dir(glib::UserDirectory::Downloads).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Downloads")))
}

fn trash_base() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("Trash")
}

/// Throws away everything in the Trash for good.
pub fn empty_trash() {
    let base = trash_base();
    for sub in ["files", "info", "directorysizes"] {
        let dir = base.join(sub);
        if sub == "directorysizes" {
            let _ = std::fs::remove_file(&dir);
            continue;
        }
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for item in rd.flatten() {
                let p = item.path();
                let _ = if p.is_dir() && !p.is_symlink() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            }
        }
    }
}

/// The newest files (and folders) in a folder: hidden ones and unfinished downloads left out.
pub fn recent(dir: &Path, count: usize) -> Vec<(String, PathBuf)> {
    let mut list: Vec<(SystemTime, String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            if name.starts_with('.') || lower.ends_with(".part") || lower.ends_with(".crdownload") || lower.ends_with(".download") {
                return None;
            }
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((modified, name, e.path()))
        })
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list.into_iter().take(count).map(|(_, n, p)| (n, p)).collect()
}

/// Files dropped on Downloads (or any folder): moved in, with a new name if that one is taken.
pub fn move_into(files: &[gio::File], dest: &Path) {
    let _ = std::fs::create_dir_all(dest);
    for f in files {
        let Some(src) = f.path() else { continue };
        if src.parent() == Some(dest) || dest.starts_with(&src) {
            continue;
        }
        let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut target = dest.join(&name);
        if target.exists() {
            let (stem, ext) = match name.rfind('.') {
                Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
                _ => (name.clone(), String::new()),
            };
            target = (2..).map(|n| dest.join(format!("{stem} {n}{ext}"))).find(|p| !p.exists()).unwrap_or(target);
        }
        if std::fs::rename(&src, &target).is_err() && copy_all(&src, &target).is_ok() {
            let _ = if src.is_dir() { std::fs::remove_dir_all(&src) } else { std::fs::remove_file(&src) };
        }
    }
}

fn copy_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for item in std::fs::read_dir(src)? {
            let item = item?;
            copy_all(&item.path(), &dst.join(item.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, dst).map(|_| ())
    }
}

fn open_path(path: &Path) {
    let uri = gio::File::for_path(path).uri();
    if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>) {
        eprintln!("pear-dock: could not open {}: {e}", path.display());
    }
}

/// The stack: returns the widget (put it in the Dock window) and a function that fills it again from the folder.
pub fn build(close: Rc<dyn Fn()>) -> (gtk::Widget, Rc<dyn Fn()>) {
    let dir = downloads_dir().unwrap_or_else(|| PathBuf::from("/"));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("dock-stack");

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.set_margin_start(14);
    header.set_margin_end(10);
    header.set_margin_top(10);
    header.set_margin_bottom(6);
    let title = gtk::Label::new(Some("Downloads"));
    title.add_css_class("dock-stack-title");
    title.set_hexpand(true);
    title.set_xalign(0.0);
    let open = gtk::Button::with_label("Open in Finder");
    open.add_css_class("dock-stack-open");
    open.set_focusable(false);
    {
        let (dir, close) = (dir.clone(), close.clone());
        open.connect_clicked(move |_| {
            close();
            pear_core::spawn_sibling_with("pear-finder", &[&dir.to_string_lossy()]);
        });
    }
    header.append(&title);
    header.append(&open);

    let grid = gtk::FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_min_children_per_line(4);
    grid.set_max_children_per_line(4);
    grid.set_homogeneous(true);
    grid.set_margin_start(6);
    grid.set_margin_end(6);
    grid.set_margin_bottom(8);
    let empty = gtk::Label::new(Some("No recent downloads"));
    empty.set_opacity(0.6);
    empty.set_margin_top(18);
    empty.set_margin_bottom(26);
    content.append(&header);
    content.append(&grid);
    content.append(&empty);

    let refill: Rc<dyn Fn()> = {
        let (grid, empty, dir, close) = (grid.clone(), empty.clone(), dir.clone(), close.clone());
        let slot: Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
        let slot2 = slot.clone();
        let f: Rc<dyn Fn()> = Rc::new(move || {
            while let Some(c) = grid.first_child() {
                grid.remove(&c);
            }
            let files = recent(&dir, 12);
            empty.set_visible(files.is_empty());
            grid.set_visible(!files.is_empty());
            for (name, path) in files {
                grid.append(&item(&name, &path, close.clone(), slot2.clone()));
            }
        });
        *slot.borrow_mut() = Some(f.clone());
        f
    };
    (content.upcast(), refill)
}

fn item(name: &str, path: &Path, close: Rc<dyn Fn()>, refill: Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>>) -> gtk::Widget {
    let (ctype, _) = gio::content_type_guess(Some(Path::new(name)), None);
    let ctype = if path.is_dir() { "inode/directory".to_string() } else { ctype.to_string() };
    let cell = gtk::Box::new(gtk::Orientation::Vertical, 4);
    cell.add_css_class("dock-stack-item");
    cell.set_size_request(92, -1);
    let picture: gtk::Widget = if path.is_dir() {
        let img = pear_ui::plain_icon(Some(gio::content_type_get_icon("inode/directory")), "folder", 56);
        img.upcast()
    } else {
        pear_ui::file_thumb(&path.to_string_lossy(), &ctype, None, 56)
    };
    picture.set_halign(gtk::Align::Center);
    let label = gtk::Label::new(Some(name));
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_justify(gtk::Justification::Center);
    label.set_lines(2);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(11);
    label.add_css_class("dock-stack-name");
    cell.append(&picture);
    cell.append(&label);
    cell.set_tooltip_text(Some(&path.to_string_lossy()));

    // Click opens it.
    let click = gtk::GestureClick::new();
    click.set_button(1);
    {
        let (path, close) = (path.to_path_buf(), close.clone());
        click.connect_released(move |g, _, _, _| {
            // A drag that started here must not also open the file.
            let _ = g;
            if !DRAGGING.with(|d| d.get()) {
                close();
                open_path(&path);
            }
        });
    }
    cell.add_controller(click);

    // Right-click: a few things to do with it.
    let secondary = gtk::GestureClick::new();
    secondary.set_button(3);
    {
        let (path, close, cell2, refill) = (path.to_path_buf(), close.clone(), cell.clone(), refill.clone());
        secondary.connect_pressed(move |_, _, x, y| {
            let pop = gtk::Popover::new();
            pop.add_css_class("dock-stack-menu");
            pop.set_has_arrow(false);
            pop.set_parent(&cell2);
            pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let mut row = |text: &str, run: Rc<dyn Fn()>| {
                let b = gtk::Button::with_label(text);
                b.add_css_class("flat");
                b.set_focusable(false);
                if let Some(l) = b.child().and_downcast::<gtk::Label>() {
                    l.set_xalign(0.0);
                }
                let pop2 = pop.clone();
                b.connect_clicked(move |_| {
                    pop2.popdown();
                    run();
                });
                column.append(&b);
            };
            let (p1, c1) = (path.clone(), close.clone());
            row("Open", Rc::new(move || {
                c1();
                open_path(&p1);
            }));
            let (p2, c2) = (path.clone(), close.clone());
            row("Show in Finder", Rc::new(move || {
                c2();
                let parent = p2.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                pear_core::spawn_sibling_with("pear-finder", &[&parent]);
            }));
            let (p3, r3) = (path.clone(), refill.clone());
            row("Move to Trash", Rc::new(move || {
                let _ = gio::File::for_path(&p3).trash(gio::Cancellable::NONE);
                if let Some(f) = r3.borrow().as_ref() {
                    f();
                }
            }));
            pop.set_child(Some(&column));
            pop.connect_closed(|p| {
                let p = p.clone();
                glib::idle_add_local_once(move || p.unparent());
            });
            pop.popup();
        });
    }
    cell.add_controller(secondary);

    // Drag it out: onto the Trash in the Dock, into a Finder window, onto an app.
    let source = gtk::DragSource::new();
    source.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE);
    {
        let path = path.to_path_buf();
        source.connect_prepare(move |_, _, _| {
            let files = [gio::File::for_path(&path)];
            Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value()))
        });
    }
    source.connect_drag_begin(|_, _| DRAGGING.with(|d| d.set(true)));
    {
        let refill = refill.clone();
        source.connect_drag_end(move |_, _, _| {
            // The drop may have moved or thrown away the file: read the folder again a moment later.
            let refill = refill.clone();
            glib::timeout_add_local_once(Duration::from_millis(700), move || {
                DRAGGING.with(|d| d.set(false));
                if let Some(f) = refill.borrow().as_ref() {
                    f();
                }
            });
        });
    }
    cell.add_controller(source);
    cell.upcast()
}
