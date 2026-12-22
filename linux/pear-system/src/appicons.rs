//! Icons for single apps, like the Windows build's "Choose Icon" and "macOS Icon…":
//!   pear-system pickicon <desktop-id>   pick a picture from disk (png, svg, jpg, webp, icns)
//!   pear-system macicon <desktop-id>    search macOSicons.com with the person's own free API key
//! The pick is saved in the config (`appicon.<id> = file`), so the Dock, All Apps and search all follow.

use std::{path::{Path, PathBuf}, process::Command};

use gtk4::{self as gtk, gio, glib, prelude::*};

fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))).unwrap_or_else(|| PathBuf::from("."));
    base.join("pear").join("appicons")
}

fn cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache"))).unwrap_or_else(|| PathBuf::from("."));
    base.join("pear").join("macicons")
}

fn app_name(id: &str) -> String {
    gio::DesktopAppInfo::new(id).map(|i| i.name().to_string()).unwrap_or_else(|| id.trim_end_matches(".desktop").to_string())
}

/// The largest PNG inside an Apple .icns file (macOSicons.com's usual download).
pub fn png_from_icns(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 16 || &data[..4] != b"icns" {
        return None;
    }
    let mut best: Option<&[u8]> = None;
    let mut pos = 8;
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
        if len < 8 || pos + len > data.len() {
            break;
        }
        let payload = &data[pos + 8..pos + len];
        if payload.len() > 16 && payload[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] && best.is_none_or(|b| payload.len() > b.len()) {
            best = Some(payload);
        }
        pos += len;
    }
    best.map(|b| b.to_vec())
}

/// Copies a picture into PearUI's icon store and makes it the app's icon.
pub fn apply_file(id: &str, picked: &Path) -> bool {
    let Ok(mut bytes) = std::fs::read(picked) else { return false };
    if bytes.len() < 64 || bytes.len() > 32_000_000 {
        return false;
    }
    let mut ext = picked.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase();
    if ext == "icns" || bytes.starts_with(b"icns") {
        let Some(png) = png_from_icns(&bytes) else { return false };
        bytes = png;
        ext = "png".into();
    }
    let dir = data_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let file = dir.join(format!("{}-{stamp}.{ext}", id.trim_end_matches(".desktop")));
    if std::fs::write(&file, &bytes).is_err() {
        return false;
    }
    pear_ui::set_app_icon(id, Some(&file));
    true
}

/// "Choose Icon…": a file picker, then done.
pub fn pick(app: &gtk::Application, id: &str) {
    let window = crate::window(app, "Choose Icon", 10, 10);
    window.set_visible(false);
    let dialog = gtk::FileDialog::new();
    dialog.set_title(&format!("Choose an icon for {}", app_name(id)));
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Pictures"));
    for pattern in ["*.png", "*.svg", "*.jpg", "*.jpeg", "*.webp", "*.icns"] {
        filter.add_pattern(pattern);
    }
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    dialog.set_filters(Some(&filters));
    let (app, id) = (app.clone(), id.to_string());
    window.present();
    dialog.open(Some(&window), None::<&gio::Cancellable>, move |result| {
        if let Ok(file) = result {
            if let Some(path) = file.path() {
                apply_file(&id, &path);
            }
        }
        app.quit();
    });
}

struct Hit {
    name: String,
    png: String,
    credit: String,
}

fn search(key: &str, query: &str) -> Result<Vec<Hit>, String> {
    let body = serde_json::json!({ "query": query }).to_string();
    let out = Command::new("curl")
        .args(["-sS", "--max-time", "20", "-X", "POST", "https://api.macosicons.com/api/v1/search", "-H", "Content-Type: application/json", "-H"])
        .arg(format!("x-api-key: {}", key.trim()))
        .args(["-w", "\n%{http_code}", "-d"])
        .arg(body)
        .output()
        .map_err(|e| format!("Could not run curl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let (json, code) = text.rsplit_once('\n').unwrap_or((&text, "0"));
    match code.trim() {
        "401" | "403" => return Err("macOSicons did not accept the API key.".into()),
        "429" => return Err("macOSicons says this key has used up its searches for the month (the free plan allows 50).".into()),
        "200" => {}
        other => return Err(format!("macOSicons could not be reached (code {other}).")),
    }
    let value: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut hits = Vec::new();
    for h in value.get("hits").and_then(|h| h.as_array()).into_iter().flatten() {
        let text = |k: &str| h.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let png = text("lowResPngUrl");
        if !png.starts_with("https://") {
            continue;
        }
        let credit = if !text("designedBy").is_empty() { text("designedBy") } else { text("usersName") };
        hits.push(Hit { name: text("appName"), png, credit });
        if hits.len() >= 24 {
            break;
        }
    }
    Ok(hits)
}

/// Downloads one icon (cached on disk) and returns where it is.
fn download(url: &str) -> Option<PathBuf> {
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let mut hash: u64 = 1469598103934665603;
    for b in url.bytes() {
        hash = (hash ^ b as u64).wrapping_mul(1099511628211);
    }
    let file = dir.join(format!("{hash:016x}.png"));
    if file.is_file() {
        return Some(file);
    }
    let tmp = file.with_extension("tmp");
    let ok = Command::new("curl").args(["-fsSL", "--max-time", "30", "-o"]).arg(&tmp).arg(url).status().is_ok_and(|s| s.success());
    (ok && std::fs::rename(&tmp, &file).is_ok()).then_some(file)
}

/// "macOS Icon…": search, click an icon to use it.
pub fn macos(app: &gtk::Application, id: &str) {
    let name = app_name(id);
    let window = crate::window(app, "macOS Icon", 640, 560);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_start(18);
    root.set_margin_end(18);
    root.set_margin_top(18);
    root.set_margin_bottom(18);
    let title = gtk::Label::new(Some(&format!("Icon for {name}")));
    title.add_css_class("sys-title");
    title.set_xalign(0.0);
    root.append(&title);

    // The key: the person's own, free from macosicons.com.
    let key_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let key = gtk::Entry::new();
    key.set_placeholder_text(Some("macOSicons API key (free at macosicons.com)"));
    key.set_visibility(false);
    key.set_hexpand(true);
    key.set_text(&pear_core::Config::load().macicons_key);
    let get_key = gtk::Button::with_label("Get a key");
    get_key.connect_clicked(|_| {
        let _ = gio::AppInfo::launch_default_for_uri("https://macosicons.com", None::<&gio::AppLaunchContext>);
    });
    key_row.append(&key);
    key_row.append(&get_key);
    root.append(&key_row);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let query = gtk::SearchEntry::new();
    query.set_text(&name);
    query.set_hexpand(true);
    let go = gtk::Button::with_label("Search");
    row.append(&query);
    row.append(&go);
    root.append(&row);

    let status = gtk::Label::new(Some("Search for the app, then click an icon to use it."));
    status.add_css_class("sys-sub");
    status.set_xalign(0.0);
    status.set_wrap(true);
    root.append(&status);

    let grid = gtk::FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_max_children_per_line(6);
    grid.set_min_children_per_line(3);
    grid.set_row_spacing(10);
    grid.set_column_spacing(10);
    grid.set_valign(gtk::Align::Start);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&grid));
    root.append(&scroll);
    window.set_child(Some(&root));
    window.present();

    let run = {
        let (key, query, status, grid, window, id) = (key.clone(), query.clone(), status.clone(), grid.clone(), window.clone(), id.to_string());
        move || {
            let (k, q) = (key.text().to_string(), query.text().to_string());
            if k.trim().is_empty() {
                status.set_text("Add your macOSicons API key first (it is free; PearUI never bundles or shares one).");
                return;
            }
            if q.trim().is_empty() {
                return;
            }
            // Remember the key for next time.
            let mut config = pear_core::Config::load();
            if config.macicons_key != k.trim() {
                config.macicons_key = k.trim().to_string();
                let _ = config.save();
            }
            status.set_text("Searching\u{2026}");
            while let Some(child) = grid.first_child() {
                grid.remove(&child);
            }
            let (status, grid, window, id) = (status.clone(), grid.clone(), window.clone(), id.clone());
            glib::spawn_future_local(async move {
                let found = gio::spawn_blocking(move || search(&k, &q)).await;
                let hits = match found {
                    Ok(Ok(h)) => h,
                    Ok(Err(message)) => return status.set_text(&message),
                    Err(_) => return status.set_text("The search failed."),
                };
                status.set_text(&if hits.is_empty() { "No icons found. Try a shorter name.".to_string() } else { format!("{} icons. Click one to use it.", hits.len()) });
                for hit in hits {
                    let picture = gtk::Picture::new();
                    picture.set_size_request(72, 72);
                    picture.set_can_shrink(true);
                    let label = gtk::Label::new(Some(&hit.name));
                    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    label.set_max_width_chars(12);
                    label.add_css_class("sys-sub");
                    let tile = gtk::Box::new(gtk::Orientation::Vertical, 4);
                    tile.append(&picture);
                    tile.append(&label);
                    tile.set_tooltip_text(Some(&if hit.credit.is_empty() { hit.name.clone() } else { format!("{} \u{2014} by {}", hit.name, hit.credit) }));
                    let button = gtk::Button::new();
                    button.add_css_class("flat");
                    button.set_child(Some(&tile));
                    grid.insert(&button, -1);
                    let url = hit.png.clone();
                    {
                        let (picture, url) = (picture.clone(), url.clone());
                        glib::spawn_future_local(async move {
                            if let Ok(Some(file)) = gio::spawn_blocking(move || download(&url)).await {
                                picture.set_file(Some(&gio::File::for_path(file)));
                            }
                        });
                    }
                    let (window, id, status) = (window.clone(), id.clone(), status.clone());
                    button.connect_clicked(move |_| {
                        let (url, id, window, status) = (url.clone(), id.clone(), window.clone(), status.clone());
                        glib::spawn_future_local(async move {
                            match gio::spawn_blocking(move || download(&url)).await {
                                Ok(Some(file)) if apply_file(&id, &file) => window.close(),
                                _ => status.set_text("Could not download that icon."),
                            }
                        });
                    });
                }
            });
        }
    };
    {
        let run = run.clone();
        go.connect_clicked(move |_| run());
    }
    query.connect_activate(move |_| run());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icns_png_is_found() {
        let png: Vec<u8> = [&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &[0u8; 20][..]].concat();
        let mut data = b"icns".to_vec();
        let total = 8 + 8 + png.len();
        data.extend_from_slice(&(total as u32).to_be_bytes());
        data.extend_from_slice(b"ic07");
        data.extend_from_slice(&((8 + png.len()) as u32).to_be_bytes());
        data.extend_from_slice(&png);
        assert_eq!(png_from_icns(&data), Some(png));
        assert_eq!(png_from_icns(b"not an icon file at all"), None);
    }
}
