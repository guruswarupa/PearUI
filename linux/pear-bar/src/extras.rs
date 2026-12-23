//! Three small items for the right of the bar, each switched on and off in Settings, Menu Bar:
//! a removable disk (click to eject it), the keyboard layout, and a dot while the microphone or a camera is in use.

use gtk4::{self as gtk, gio, glib, prelude::*};

use crate::{actions, bar_button};

/// The folders under `/run/media/<user>` (what a USB stick or a card shows up as).
fn removable_disks() -> Vec<std::path::PathBuf> {
    let user = std::env::var("USER").unwrap_or_default();
    let Ok(entries) = std::fs::read_dir(std::path::Path::new("/run/media").join(user)) else { return Vec::new() };
    entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

pub fn disks(app: &gtk::Application) -> gtk::Button {
    let image = gtk::Image::from_icon_name("drive-removable-media-symbolic");
    image.set_pixel_size(17);
    let button = bar_button(&image, "Removable disks");
    button.set_visible(false);
    {
        let app = app.clone();
        button.connect_clicked(move |b| {
            let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
            content.add_css_class("menu");
            content.set_width_request(250);
            let slot: std::rc::Rc<std::cell::RefCell<Option<gtk::ApplicationWindow>>> = Default::default();
            for path in removable_disks() {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let (open, eject) = (path.clone(), path.clone());
                let s1 = slot.clone();
                content.append(&pear_ui::menu_item(&format!("Open {name}"), move || {
                    if let Some(w) = s1.borrow_mut().take() {
                        w.close();
                    }
                    pear_core::spawn_sibling_with("pear-finder", &[&open.to_string_lossy()]);
                }));
                let s2 = slot.clone();
                content.append(&pear_ui::menu_item(&format!("Eject {name}"), move || {
                    if let Some(w) = s2.borrow_mut().take() {
                        w.close();
                    }
                    let _ = std::process::Command::new("gio").args(["mount", "-e"]).arg(&eject).spawn();
                }));
            }
            *slot.borrow_mut() = Some(actions::panel_under_pub(&app, b, "pear-disks", &content));
        });
    }
    let shown = button.clone();
    glib::timeout_add_seconds_local(3, move || {
        shown.set_visible(!removable_disks().is_empty() && shown.has_css_class("wanted"));
        glib::ControlFlow::Continue
    });
    button.add_css_class("wanted");
    button
}

/// The keyboard layout, as two or three capital letters (US, DE ...).
pub fn input_source() -> gtk::Button {
    let layout = std::env::var("XKB_DEFAULT_LAYOUT")
        .ok()
        .filter(|l| !l.is_empty())
        .or_else(|| {
            let out = std::process::Command::new("localectl").arg("status").output().ok()?;
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            text.lines().find_map(|l| l.trim().strip_prefix("X11 Layout:").map(|v| v.trim().to_string()))
        })
        .unwrap_or_else(|| "us".into());
    let label = gtk::Label::new(Some(&layout.split(',').next().unwrap_or("us").to_uppercase()));
    label.add_css_class("battery-percent");
    bar_button(&label, "Keyboard layout")
}

/// Who is using the microphone or a camera: a green dot for a camera, an orange one for the microphone.
pub fn privacy() -> gtk::Button {
    let dot = gtk::Label::new(Some("\u{25CF}"));
    dot.add_css_class("privacy-dot");
    let button = bar_button(&dot, "");
    button.set_visible(false);
    let (dot2, button2) = (dot.clone(), button.clone());
    glib::timeout_add_seconds_local(3, move || {
        let (dot, button) = (dot2.clone(), button2.clone());
        glib::spawn_future_local(async move {
            let (camera, mic) = gio::spawn_blocking(|| (camera_in_use(), microphone_in_use())).await.unwrap_or((false, false));
            let (text, class) = match (camera, mic) {
                (true, true) => ("A camera and the microphone are in use", "camera"),
                (true, false) => ("A camera is in use", "camera"),
                (false, true) => ("The microphone is in use", "mic"),
                _ => ("", ""),
            };
            dot.remove_css_class("camera");
            dot.remove_css_class("mic");
            if !class.is_empty() {
                dot.add_css_class(class);
            }
            button.set_tooltip_text(Some(text));
            button.set_visible(!class.is_empty() && button.has_css_class("wanted"));
        });
        glib::ControlFlow::Continue
    });
    button.add_css_class("wanted");
    button
}

/// Any of your programs holding a video device open.
fn camera_in_use() -> bool {
    let Ok(procs) = std::fs::read_dir("/proc") else { return false };
    for p in procs.flatten() {
        let Ok(fds) = std::fs::read_dir(p.path().join("fd")) else { continue };
        for fd in fds.flatten() {
            if std::fs::read_link(fd.path()).is_ok_and(|l| l.to_string_lossy().starts_with("/dev/video")) {
                return true;
            }
        }
    }
    false
}

/// A program recording sound (PipeWire / PulseAudio source outputs).
fn microphone_in_use() -> bool {
    std::process::Command::new("pactl").args(["list", "short", "source-outputs"]).output().is_ok_and(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
}
