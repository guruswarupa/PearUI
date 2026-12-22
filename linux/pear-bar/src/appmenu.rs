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

fn menu(app: &gtk::Application, button: &gtk::Button, title: &str, items: Vec<(String, &'static str)>) {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("menu");
    content.set_width_request(210);
    let _ = title;
    let slot: std::rc::Rc<std::cell::RefCell<Option<gtk::ApplicationWindow>>> = Default::default();
    let close: std::rc::Rc<dyn Fn()> = {
        let slot = slot.clone();
        std::rc::Rc::new(move || {
            if let Some(w) = slot.borrow_mut().take() {
                w.close();
            }
        })
    };
    for (label, cmd) in items {
        if label.is_empty() {
            content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        } else if cmd == "settings-shortcuts" {
            content.append(&pear_ui::menu_item(&label, {
                let close = close.clone();
                move || {
                    pear_core::spawn_sibling_with("pear-settings", &["--page", "Shortcuts"]);
                    close();
                }
            }));
        } else {
            content.append(&pear_ui::menu_item(&label, {
                let close = close.clone();
                move || {
                    close();
                    send(cmd);
                }
            }));
        }
    }
    *slot.borrow_mut() = Some(actions::panel_under_pub(app, button, "pear-appmenu", &content));
}

/// The name and menu buttons. They update whenever the compositor reports a different focused app.
pub fn build(app: &gtk::Application) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let name_label = gtk::Label::new(Some("Desktop"));
    name_label.add_css_class("app-name");
    let name_button = bar_button(&name_label, "");
    row.append(&name_button);

    let menus = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let current = std::rc::Rc::new(std::cell::RefCell::new(String::from("Desktop")));
    {
        let app = app.clone();
        let current = current.clone();
        name_button.connect_clicked(move |b| {
            let name = current.borrow().clone();
            if name == "Desktop" { return; }
            menu(&app, b, &name, vec![(format!("Quit {name}"), "close")]);
        });
    }
    let defs: [(&str, Vec<(&str, &'static str)>); 4] = [
        ("File", vec![("Close Window", "close"), ("", ""), ("Quit", "close")]),
        ("View", vec![("Enter/Exit Full Screen", "zoom")]),
        ("Window", vec![("Minimize", "minimize"), ("Zoom", "zoom"), ("", ""), ("Close Window", "close")]),
        ("Help", vec![("Keyboard Shortcuts\u{2026}", "settings-shortcuts")]),
    ];
    for (title, items) in defs {
        let label = gtk::Label::new(Some(title));
        label.add_css_class("app-menu");
        let b = bar_button(&label, "");
        let app = app.clone();
        let items: Vec<(String, &'static str)> = items.into_iter().map(|(l, c)| (l.to_string(), c)).collect();
        b.connect_clicked(move |b| menu(&app, b, title, items.clone()));
        menus.append(&b);
    }
    menus.set_visible(false);
    row.append(&menus);

    let refresh = {
        let name_label = name_label.clone();
        let menus = menus.clone();
        let current = current.clone();
        move || {
            let line = runtime_file("focus").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
            let name = display_name(&line);
            menus.set_visible(name.is_some());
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
    row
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
