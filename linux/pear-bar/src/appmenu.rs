//! The left side of the bar: the focused app's name and its menus, like macOS.
//!
//! The compositor writes the focused window to `$XDG_RUNTIME_DIR/pear/focus` ("app_id<TAB>title").
//! Wayland apps do not export their menus, so the menus here are the ones PearUI can really act
//! on (close, minimize, zoom, quit) through `$XDG_RUNTIME_DIR/pear/cmd`.

use gtk4::{self as gtk, gio, prelude::*};

use crate::{actions, bar_button};

fn runtime_file(name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("pear").join(name))
}

/// "code-oss" -> "Code Oss": last resort when no desktop entry matches.
fn prettify(id: &str) -> String {
    let id = id.rsplit('.').next().unwrap_or(id);
    id.split(['-', '_']).filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

/// The app's display name: from its desktop entry, else a tidied app id, else the window title.
pub fn display_name(line: &str) -> Option<String> {
    let (app_id, title) = line.split_once('\t').unwrap_or((line, ""));
    let app_id = app_id.trim();
    if app_id.is_empty() {
        let t = title.trim();
        return if t.is_empty() { None } else { Some(t.to_string()) };
    }
    let candidates = [format!("{app_id}.desktop"), format!("{}.desktop", app_id.to_lowercase())];
    for c in &candidates {
        if let Some(info) = gio::DesktopAppInfo::new(c) {
            return Some(info.name().to_string());
        }
    }
    Some(prettify(app_id))
}

fn send(cmd: &str) {
    if let Some(p) = runtime_file("cmd") {
        let _ = std::fs::write(p, cmd);
    }
}

/// What a menu row does.
#[derive(Clone, Copy)]
enum Act {
    /// A command for the compositor (`close`, `minimize`, `zoom`).
    Cmd(&'static str),
    /// Type this shortcut into the window in front.
    Key(&'static str),
    /// Start a PearUI program.
    Run(&'static str),
    Shortcuts,
}

/// One row: a label, the shortcut shown on the right, and what it does. An empty label is a separator.
type Item = (&'static str, &'static str, Act);

const SEP: Item = ("", "", Act::Cmd(""));

fn edit_menu() -> Vec<Item> {
    vec![
        ("Undo", "Ctrl+Z", Act::Key("Ctrl+Z")),
        ("Redo", "Ctrl+Shift+Z", Act::Key("Ctrl+Shift+Z")),
        SEP,
        ("Cut", "Ctrl+X", Act::Key("Ctrl+X")),
        ("Copy", "Ctrl+C", Act::Key("Ctrl+C")),
        ("Paste", "Ctrl+V", Act::Key("Ctrl+V")),
        ("Select All", "Ctrl+A", Act::Key("Ctrl+A")),
    ]
}

fn window_menu() -> Vec<Item> {
    vec![
        ("Minimize", "", Act::Cmd("minimize")),
        ("Zoom", "", Act::Cmd("zoom")),
        SEP,
        ("Mission Control", "Super+Tab", Act::Run("pear-mission")),
        SEP,
        ("Close Window", "Alt+Q", Act::Cmd("close")),
    ]
}

fn help_menu() -> Vec<Item> {
    vec![("Keyboard Shortcuts\u{2026}", "", Act::Shortcuts)]
}

/// The menus of an app: its own, as far as PearUI knows them (the programs it ships), else the ones every app has.
fn menus_for(app_id: &str) -> Vec<(&'static str, Vec<Item>)> {
    match app_id {
        "org.pearui.finder" => vec![
            ("File", vec![
                ("New Folder", "Ctrl+Shift+N", Act::Key("Ctrl+Shift+N")),
                ("Rename", "F2", Act::Key("F2")),
                ("Duplicate", "Ctrl+D", Act::Key("Ctrl+D")),
                ("Move to Trash", "Delete", Act::Key("Delete")),
                SEP,
                ("Close Window", "Ctrl+W", Act::Key("Ctrl+W")),
            ]),
            ("Edit", vec![
                ("Cut", "Ctrl+X", Act::Key("Ctrl+X")),
                ("Copy", "Ctrl+C", Act::Key("Ctrl+C")),
                ("Paste", "Ctrl+V", Act::Key("Ctrl+V")),
                ("Select All", "Ctrl+A", Act::Key("Ctrl+A")),
            ]),
            ("View", vec![
                ("as Icons", "Ctrl+1", Act::Key("Ctrl+1")),
                ("as List", "Ctrl+2", Act::Key("Ctrl+2")),
                SEP,
                ("Show Hidden Files", "Ctrl+Shift+.", Act::Key("Ctrl+Shift+.")),
                ("Show Preview", "Ctrl+Shift+P", Act::Key("Ctrl+Shift+P")),
                ("Quick Look", "Space", Act::Key("Space")),
                SEP,
                ("Reload", "F5", Act::Key("F5")),
            ]),
            ("Go", vec![
                ("Back", "Alt+Left", Act::Key("Alt+Left")),
                ("Forward", "Alt+Right", Act::Key("Alt+Right")),
                ("Enclosing Folder", "Alt+Up", Act::Key("Alt+Up")),
            ]),
            ("Window", window_menu()),
            ("Help", help_menu()),
        ],
        "org.pearui.terminal" => vec![
            ("Shell", vec![
                ("New Tab", "Ctrl+Shift+T", Act::Key("Ctrl+Shift+T")),
                ("Close Tab", "Ctrl+Shift+W", Act::Key("Ctrl+Shift+W")),
                SEP,
                ("Next Tab", "Ctrl+Tab", Act::Key("Ctrl+Tab")),
                ("Previous Tab", "Ctrl+Shift+Tab", Act::Key("Ctrl+Shift+Tab")),
            ]),
            ("Edit", vec![
                ("Copy", "Ctrl+Shift+C", Act::Key("Ctrl+Shift+C")),
                ("Paste", "Ctrl+Shift+V", Act::Key("Ctrl+Shift+V")),
                SEP,
                ("Clear Screen", "Ctrl+K", Act::Key("Ctrl+K")),
            ]),
            ("View", vec![
                ("Make Text Bigger", "Ctrl+=", Act::Key("Ctrl+Equal")),
                ("Make Text Smaller", "Ctrl+-", Act::Key("Ctrl+Minus")),
                ("Actual Size", "Ctrl+0", Act::Key("Ctrl+0")),
                SEP,
                ("Show History", "Ctrl+Shift+H", Act::Key("Ctrl+Shift+H")),
                SEP,
                ("Enter/Exit Full Screen", "", Act::Cmd("zoom")),
            ]),
            ("Window", window_menu()),
            ("Help", help_menu()),
        ],
        "org.pearui.activitymonitor" => vec![
            ("File", vec![("Close Window", "Esc", Act::Key("Escape"))]),
            ("Edit", vec![("Find", "Ctrl+F", Act::Key("Ctrl+F"))]),
            ("View", vec![("Enter/Exit Full Screen", "", Act::Cmd("zoom"))]),
            ("Window", window_menu()),
            ("Help", help_menu()),
        ],
        _ => vec![
            ("File", vec![("Close Window", "Alt+Q", Act::Cmd("close"))]),
            ("Edit", edit_menu()),
            ("View", vec![("Enter/Exit Full Screen", "", Act::Cmd("zoom"))]),
            ("Window", window_menu()),
            ("Help", help_menu()),
        ],
    }
}

/// A row with its shortcut on the right.
fn row(label: &str, hint: &str, on_click: impl Fn() + 'static) -> gtk::Button {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    let name = gtk::Label::new(Some(label));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    line.append(&name);
    if !hint.is_empty() {
        let keys = gtk::Label::new(Some(hint));
        keys.add_css_class("menu-shortcut");
        line.append(&keys);
    }
    let button = gtk::Button::new();
    button.add_css_class("menu-item");
    button.set_focusable(false);
    button.set_child(Some(&line));
    button.connect_clicked(move |_| on_click());
    button
}

fn run(act: Act) {
    match act {
        Act::Cmd(c) if !c.is_empty() => send(c),
        Act::Key(k) => send(&format!("key {k}")),
        Act::Run(p) => pear_core::spawn_sibling(p),
        Act::Shortcuts => pear_core::spawn_sibling_with("pear-settings", &["--page", "Shortcuts"]),
        Act::Cmd(_) => {}
    }
}

fn menu(app: &gtk::Application, button: &gtk::Button, items: Vec<Item>) {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("menu");
    content.set_width_request(250);
    let slot: std::rc::Rc<std::cell::RefCell<Option<gtk::ApplicationWindow>>> = Default::default();
    let close: std::rc::Rc<dyn Fn()> = {
        let slot = slot.clone();
        std::rc::Rc::new(move || {
            if let Some(w) = slot.borrow_mut().take() {
                w.close();
            }
        })
    };
    for (label, hint, act) in items {
        if label.is_empty() {
            content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        } else {
            let close = close.clone();
            content.append(&row(label, hint, move || {
                close();
                run(act);
            }));
        }
    }
    *slot.borrow_mut() = Some(actions::panel_under_pub(app, button, "pear-appmenu", &content));
}

/// The name and menu buttons. They update whenever the compositor reports a different focused app.
pub fn build(app: &gtk::Application) -> gtk::Box {
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let name_label = gtk::Label::new(Some("Desktop"));
    name_label.add_css_class("app-name");
    let name_button = bar_button(&name_label, "");
    row_box.append(&name_button);

    let menus = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let current = std::rc::Rc::new(std::cell::RefCell::new(String::from("Desktop")));
    {
        let app = app.clone();
        let current = current.clone();
        name_button.connect_clicked(move |b| {
            let name = current.borrow().clone();
            if name == "Desktop" {
                return;
            }
            // The app's own menu: hide it, quit it.
            let items: Vec<Item> = vec![
                ("Hide", "", Act::Cmd("minimize")),
                ("Quit", "Alt+Q", Act::Cmd("close")),
            ];
            let _ = name;
            menu(&app, b, items);
        });
    }
    row_box.append(&menus);

    let refresh = {
        let name_label = name_label.clone();
        let menus = menus.clone();
        let current = current.clone();
        let app = app.clone();
        let shown_for = std::rc::Rc::new(std::cell::RefCell::new(String::from("\u{0}")));
        move || {
            let line = runtime_file("focus").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
            let name = display_name(&line);
            menus.set_visible(name.is_some());
            let app_id = line.split_once('\t').map(|(a, _)| a.trim()).unwrap_or(line.trim()).to_string();
            // New menus only when the app changed.
            if *shown_for.borrow() != app_id {
                *shown_for.borrow_mut() = app_id.clone();
                while let Some(c) = menus.first_child() {
                    menus.remove(&c);
                }
                if name.is_some() {
                    for (title, items) in menus_for(&app_id) {
                        let label = gtk::Label::new(Some(title));
                        label.add_css_class("app-menu");
                        let b = bar_button(&label, "");
                        let app = app.clone();
                        b.connect_clicked(move |b| menu(&app, b, items.clone()));
                        menus.append(&b);
                    }
                }
            }
            let name = name.unwrap_or_else(|| "Desktop".into());
            name_label.set_text(&name);
            *current.borrow_mut() = name;
        }
    };
    refresh();
    if let Some(path) = runtime_file("focus") {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
            let monitor = gio::File::for_path(dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE);
            if let Ok(monitor) = monitor {
                let refresh = refresh.clone();
                monitor.connect_changed(move |_, file, _, _| {
                    if file.basename().is_some_and(|n| n.as_os_str() == "focus") {
                        refresh();
                    }
                });
                std::mem::forget(monitor);
            }
        }
    }
    row_box
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fall_back_sensibly() {
        assert_eq!(display_name(""), None);
        assert_eq!(display_name("\tMy Doc").as_deref(), Some("My Doc"));
        assert_eq!(display_name("zzz-unknown-app\tx").as_deref(), Some("Zzz Unknown App"));
        assert_eq!(prettify("org.gnome.Nautilus"), "Nautilus");
    }
}
