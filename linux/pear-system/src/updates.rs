//! "Check for Updates…": asks GitHub whether a Linux release newer than this one exists.

use gtk4::{self as gtk, gio, glib, prelude::*};

const API: &str = "https://api.github.com/repos/guruswarupa/PearUI/releases?per_page=30";
pub const RELEASES: &str = "https://github.com/guruswarupa/PearUI/releases";

/// The newest release that has Linux packages, from the releases JSON: a `linux-v…` tag, or any other tag whose release
/// carries a `.deb`, `.rpm` or `.pkg.tar.zst` (releases are made for Windows and Linux together).
pub fn newest_linux_tag(json: &str) -> Option<String> {
    let mut best: Option<(Vec<u32>, String)> = None;
    for part in json.split("\"tag_name\"").skip(1) {
        let tag = part.trim_start().trim_start_matches(':').trim_start().trim_start_matches('"').split('"').next().unwrap_or("");
        let has_packages = part.contains(".deb\"") || part.contains(".rpm\"") || part.contains(".pkg.tar.zst\"");
        if !(tag.to_lowercase().starts_with("linux") || has_packages) {
            continue;
        }
        let numbers: Vec<u32> = tag.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
        if best.as_ref().is_none_or(|(b, _)| numbers > *b) {
            best = Some((numbers, tag.to_string()));
        }
    }
    best.map(|(_, t)| t)
}

/// Whether `tag` (such as `linux-v0.2.0`) is newer than `current` (such as `0.1.0`).
pub fn is_newer(tag: &str, current: &str) -> bool {
    let nums = |s: &str| -> Vec<u32> { s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect() };
    nums(tag) > nums(current)
}

pub fn show(app: &gtk::Application) {
    let window = crate::window(app, "Software Update", 420, 190);
    let title = gtk::Label::new(Some("Checking for updates\u{2026}"));
    title.add_css_class("sys-title");
    title.set_wrap(true);
    let detail = gtk::Label::new(Some(&format!("PearUI {}", env!("CARGO_PKG_VERSION"))));
    detail.add_css_class("sys-sub");
    detail.set_wrap(true);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    buttons.set_halign(gtk::Align::Center);
    buttons.set_margin_top(14);
    let close = gtk::Button::with_label("OK");
    close.add_css_class("sys-pill");
    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }
    buttons.append(&close);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    body.set_margin_top(26);
    body.set_margin_bottom(22);
    body.set_margin_start(28);
    body.set_margin_end(28);
    body.append(&title);
    body.append(&detail);
    body.append(&buttons);
    window.set_child(Some(&body));
    window.present();

    glib::spawn_future_local(async move {
        let json = gio::spawn_blocking(|| {
            std::process::Command::new("curl").args(["-fsSL", "--max-time", "12", "-H", "Accept: application/vnd.github+json", API]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        })
        .await
        .ok()
        .flatten();
        let current = env!("CARGO_PKG_VERSION");
        match json {
            None => {
                title.set_text("Could not check for updates");
                detail.set_text("Check your internet connection and try again.");
            }
            Some(json) => match newest_linux_tag(&json) {
                Some(tag) if is_newer(&tag, current) => {
                    title.set_text("An update is available");
                    detail.set_text(&format!("PearUI {tag} is out; you have {current}."));
                    let get = gtk::Button::with_label("View Release");
                    get.add_css_class("sys-pill");
                    get.connect_clicked(|_| {
                        let _ = gio::AppInfo::launch_default_for_uri(RELEASES, None::<&gio::AppLaunchContext>);
                    });
                    buttons.prepend(&get);
                }
                Some(_) => {
                    title.set_text("PearUI is up to date");
                    detail.set_text(&format!("You have the latest version ({current})."));
                }
                None => {
                    title.set_text("PearUI is up to date");
                    detail.set_text(&format!("You have PearUI {current}, the Linux preview. There is no newer Linux release yet."));
                }
            },
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_linux_release_is_found_among_others() {
        let json = r#"[{"tag_name": "v1.7.0"}, {"tag_name":"linux-v0.2.0"}, {"tag_name": "linux-v0.10.1"}, {"tag_name": "v1.6.9"}]"#;
        assert_eq!(newest_linux_tag(json).as_deref(), Some("linux-v0.10.1"));
        assert_eq!(newest_linux_tag(r#"[{"tag_name": "v1.7.0"}]"#), None);
        assert_eq!(newest_linux_tag(""), None);
    }

    #[test]
    fn a_common_release_counts_when_it_carries_linux_packages() {
        // v1.7.1 is Windows only; v1.8.0 has the packages next to the installer.
        let json = r#"[{"tag_name": "v1.8.0", "assets": [{"name": "PearUI-Setup-1.8.0.exe"}, {"name": "pearui_1.8.0-1_amd64.deb"}]},
                       {"tag_name": "v1.7.1", "assets": [{"name": "PearUI-Setup-1.7.1.exe"}]},
                       {"tag_name": "linux-v0.1.0", "assets": [{"name": "pearui_0.1.0-1_amd64.deb"}]}]"#;
        assert_eq!(newest_linux_tag(json).as_deref(), Some("v1.8.0"));
        assert!(is_newer("v1.8.0", "0.1.0"));
        assert!(!is_newer("v1.8.0", "1.8.0"));
    }

    #[test]
    fn versions_compare_by_number_not_text() {
        assert!(is_newer("linux-v0.10.0", "0.9.5"));
        assert!(is_newer("linux-v0.1.1", "0.1.0"));
        assert!(!is_newer("linux-v0.1.0", "0.1.0"));
        assert!(!is_newer("linux-v0.0.9", "0.1.0"));
    }
}
