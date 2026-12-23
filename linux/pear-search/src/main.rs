//! pear-search: Spotlight-style search. A centred field; as you type, results appear under it:
//! a calculator answer, apps, PearUI settings pages, files in your home folder, `> command`, and
//! a web search. Up/Down choose, Enter opens, Esc (or the shortcut again) closes.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use pear_ui::g;

const MAX_HITS: usize = 8;

const CSS: &str = "
.search-card { padding: 6px; }
.pear-popup.search-card { border-radius: 14px; }
.search-field { background: none; border: none; box-shadow: none; outline: none; color: @pear_text; font-size: 19px; min-height: 38px; padding: 0 6px; }
.search-field text { color: @pear_text; }
.search-results { background: transparent; }
.search-row { border-radius: 8px; padding: 7px 10px; }
.search-row:selected { background: @pear_accent; color: white; }
.search-row:selected .search-sub, .search-row:selected .search-cat { color: rgba(255, 255, 255, 0.82); }
.search-title { font-size: 14px; }
.search-sub { font-size: 12px; color: @pear_secondary; }
.search-cat { font-size: 11.5px; color: @pear_secondary; }
.search-badge { background: alpha(@pear_text, 0.14); border-radius: 7px; min-width: 28px; min-height: 28px; }
";

/// Where a hit's icon comes from.
enum Icon {
    App(gio::Icon),
    File(gio::Icon),
    Glyph(char),
}

struct Hit {
    category: &'static str,
    title: String,
    subtitle: String,
    icon: Icon,
    score: f64,
    action: Rc<dyn Fn()>,
}

// ---- providers -------------------------------------------------------------------------------

/// How well `text` matches `query` (both lower-case): prefix > word start > substring > 0.
fn match_score(text: &str, query: &str) -> f64 {
    if text == query {
        return 120.0;
    }
    if text.starts_with(query) {
        return 100.0 - (text.len() as f64).min(30.0) * 0.3;
    }
    if text.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(query)) {
        return 80.0;
    }
    if text.contains(query) {
        return 50.0;
    }
    0.0
}

fn calculator_hits(query: &str) -> Vec<Hit> {
    let Some(value) = pear_core::calc::evaluate(query) else { return Vec::new() };
    let shown = pear_core::calc::display(value);
    let copy = pear_core::calc::plain(value);
    vec![Hit {
        category: "Calculator",
        title: format!("= {shown}"),
        subtitle: format!("{query}   (Enter to copy)"),
        icon: Icon::Glyph('='),
        score: 200.0,
        action: Rc::new(move || {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(&copy);
            }
        }),
    }]
}

fn app_hits(query: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for info in pear_ui::user_apps().into_iter() {
        let name = info.name().to_lowercase();
        let mut score = match_score(&name, query);
        if score == 0.0 {
            // Fall back to the description / generic name, at a lower rank.
            if let Some(desc) = info.description() {
                score = match_score(&desc.to_lowercase(), query) * 0.4;
            }
        }
        if score == 0.0 {
            continue;
        }
        let Some(icon) = pear_ui::app_icon(&info) else { continue };
        let subtitle = info.description().map(|d| d.to_string()).unwrap_or_default();
        let launcher = info.clone();
        hits.push(Hit {
            category: "Application",
            title: info.name().to_string(),
            subtitle,
            icon: Icon::App(icon),
            score,
            action: Rc::new(move || {
                if let Err(e) = launcher.launch(&[], None::<&gio::AppLaunchContext>) {
                    eprintln!("pear-search: could not launch {}: {e}", launcher.name());
                }
            }),
        });
    }
    hits
}

/// (title, page, keywords): the pages and the main settings they hold.
const SETTINGS: &[(&str, &str, &str)] = &[
    ("General", "General", "theme appearance accent language updates"),
    ("Theme", "General", "dark light mode appearance"),
    ("Menu Bar", "Menu Bar", "bar clock battery status"),
    ("Clock", "Menu Bar", "seconds date 24-hour time"),
    ("Dock", "Dock", "icons pinned apps magnification"),
    ("Dock icon size", "Dock", "magnification zoom"),
    ("Desktop & Stage", "Desktop & Stage", "stage manager hot corners shelf widgets"),
    ("Wallpaper", "Wallpaper", "background picture image"),
    ("Launcher", "Launcher", "search all apps"),
    ("Shortcuts", "Shortcuts", "keyboard keys hotkeys"),
    ("Performance", "Performance", "power efficiency animations"),
    ("Support", "Support", "help report problem"),
    ("About", "About", "version system info"),
];

fn settings_hits(query: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (title, page, keywords) in SETTINGS {
        let mut score = match_score(&title.to_lowercase(), query);
        if score == 0.0 && keywords.split_whitespace().any(|k| k.starts_with(query)) {
            score = 30.0;
        }
        if score == 0.0 {
            continue;
        }
        let page = page.to_string();
        hits.push(Hit {
            category: "Settings",
            title: title.to_string(),
            subtitle: format!("PearUI Settings \u{203A} {page}"),
            icon: Icon::Glyph(g::SETTINGS),
            score: score * 0.9,
            action: Rc::new(move || {
                if let Ok(exe) = std::env::current_exe() {
                    let sibling = exe.with_file_name("pear-settings");
                    let program = if sibling.exists() { sibling } else { PathBuf::from("pear-settings") };
                    let _ = std::process::Command::new(program).args(["--page", &page]).spawn();
                }
            }),
        });
    }
    hits
}

fn command_hit(raw: &str) -> Option<Hit> {
    let command = raw.trim().strip_prefix('>')?.trim().to_string();
    if command.is_empty() {
        return None;
    }
    Some(Hit {
        category: "Command",
        title: format!("Run: {command}"),
        subtitle: "Enter to run in a shell".into(),
        icon: Icon::Glyph(g::TERMINAL),
        score: 300.0,
        action: Rc::new(move || {
            let _ = std::process::Command::new("sh").args(["-c", &command]).spawn();
        }),
    })
}

fn web_hit(query: &str) -> Hit {
    let q = query.to_string();
    Hit {
        category: "Web",
        title: format!("Search the web for \u{201C}{q}\u{201D}"),
        subtitle: "DuckDuckGo".into(),
        icon: Icon::Glyph(g::SEARCH),
        score: 1.0,
        action: Rc::new(move || {
            let encoded: String = q
                .bytes()
                .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
                .collect();
            let uri = format!("https://duckduckgo.com/?q={encoded}");
            let _ = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
        }),
    }
}

// ---- UI --------------------------------------------------------------------------------------

fn row_for(hit: &Hit) -> gtk::ListBoxRow {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let icon: gtk::Widget = match &hit.icon {
        Icon::App(icon) | Icon::File(icon) => {
            let image = gtk::Image::from_gicon(icon);
            image.set_pixel_size(28);
            image.upcast()
        }
        Icon::Glyph(ch) => {
            let badge = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            badge.add_css_class("search-badge");
            let label = if *ch == '=' { gtk::Label::new(Some("=")) } else { pear_ui::glyph(*ch, 16) };
            label.set_hexpand(true);
            badge.append(&label);
            // A fixed square, never stretched to the row.
            badge.set_size_request(28, 28);
            badge.set_hexpand(false);
            badge.set_halign(gtk::Align::Start);
            badge.set_valign(gtk::Align::Center);
            badge.upcast()
        }
    };
    line.append(&icon);

    let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let title = gtk::Label::new(Some(&hit.title));
    title.add_css_class("search-title");
    title.set_halign(gtk::Align::Start);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_xalign(0.0);
    text.append(&title);
    if !hit.subtitle.is_empty() {
        let sub = gtk::Label::new(Some(&hit.subtitle));
        sub.add_css_class("search-sub");
        sub.set_halign(gtk::Align::Start);
        sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
        sub.set_xalign(0.0);
        sub.set_max_width_chars(60);
        text.append(&sub);
    }
    line.append(&text);

    let category = gtk::Label::new(Some(hit.category));
    category.add_css_class("search-cat");
    category.set_valign(gtk::Align::Center);
    line.append(&category);

    let row = gtk::ListBoxRow::new();
    row.add_css_class("search-row");
    row.set_child(Some(&line));
    row
}

fn build(app: &gtk::Application) {
    let entry = gtk::Entry::new();
    entry.add_css_class("search-field");
    entry.set_placeholder_text(Some("Search apps, files, settings\u{2026}"));
    entry.set_hexpand(true);

    let lens = pear_ui::glyph(g::SEARCH, 20);
    lens.set_margin_start(10);
    lens.set_opacity(0.6);
    let field_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    field_row.append(&lens);
    field_row.append(&entry);

    let list = gtk::ListBox::new();
    list.add_css_class("search-results");
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.set_activate_on_single_click(true);
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(&list));
    scroller.set_propagate_natural_height(true);
    scroller.set_max_content_height(430);
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroller.set_margin_top(4);

    let results = gtk::Box::new(gtk::Orientation::Vertical, 0);
    results.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    results.append(&scroller);
    results.set_visible(false);

    let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card.add_css_class("search-card");
    card.set_width_request(620);
    card.append(&field_row);
    card.append(&results);

    let window = pear_ui::show_popup(app, "pear-search", &card, gtk::Align::Center, gtk::Align::Start, (110, 0, 0, 0));
    let hits: Rc<RefCell<Vec<Hit>>> = Rc::new(RefCell::new(Vec::new()));
    let generation = Rc::new(std::cell::Cell::new(0u64));

    // (Re)draws the list from `hits`, keeping the selection on the first row.
    let render = {
        let (hits, list, results) = (hits.clone(), list.clone(), results.clone());
        Rc::new(move || {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let hits = hits.borrow();
            for hit in hits.iter() {
                list.append(&row_for(hit));
            }
            results.set_visible(!hits.is_empty());
            if let Some(first) = list.row_at_index(0) {
                list.select_row(Some(&first));
            }
        })
    };

    {
        let (hits, generation, render) = (hits.clone(), generation.clone(), render.clone());
        entry.connect_changed(move |entry| {
            let raw = entry.text().to_string();
            let query = raw.trim().to_lowercase();
            generation.set(generation.get() + 1);
            let this = generation.get();

            let mut now: Vec<Hit> = Vec::new();
            if !query.is_empty() {
                if let Some(cmd) = command_hit(&raw) {
                    now.push(cmd);
                } else {
                    now.extend(calculator_hits(raw.trim()));
                    now.extend(app_hits(&query));
                    now.extend(settings_hits(&query));
                    now.push(web_hit(raw.trim()));
                }
                now.sort_by(|a, b| b.score.total_cmp(&a.score));
                now.truncate(MAX_HITS);
            }
            *hits.borrow_mut() = now;
            render();

            // Files can be slow to find, so they arrive a moment later and are merged in.
            if query.len() >= 3 && !raw.trim_start().starts_with('>') {
                let (hits, generation, render) = (hits.clone(), generation.clone(), render.clone());
                glib::spawn_future_local(async move {
                    glib::timeout_future(Duration::from_millis(180)).await;
                    if generation.get() != this {
                        return;
                    }
                    let q = query.clone();
                    if !pear_core::Config::load().search_files {
                        return;
                    }
                    let files = gio::spawn_blocking(move || find_files_plain(&q)).await.unwrap_or_default();
                    if generation.get() != this || files.is_empty() {
                        return;
                    }
                    let mut all = hits.borrow_mut();
                    all.extend(files.into_iter().map(Hit::from));
                    all.sort_by(|a, b| b.score.total_cmp(&a.score));
                    all.truncate(MAX_HITS);
                    drop(all);
                    render();
                });
            }
        });
    }

    // Run the chosen hit and close.
    let run_selected = {
        let (hits, list, window) = (hits.clone(), list.clone(), window.clone());
        Rc::new(move |index: Option<usize>| {
            let index = index.or_else(|| list.selected_row().map(|r| r.index() as usize));
            let action = index.and_then(|i| hits.borrow().get(i).map(|h| h.action.clone()));
            if let Some(action) = action {
                window.close();
                action();
            }
        })
    };
    {
        let run = run_selected.clone();
        entry.connect_activate(move |_| run(None));
    }
    {
        let run = run_selected.clone();
        list.connect_row_activated(move |_, row| run(Some(row.index() as usize)));
    }

    // Up and Down move the selection while the cursor stays in the field.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let list = list.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            let step = match key {
                gdk::Key::Down => 1,
                gdk::Key::Up => -1,
                _ => return glib::Propagation::Proceed,
            };
            let count = {
                let mut n = 0;
                while list.row_at_index(n).is_some() {
                    n += 1;
                }
                n
            };
            if count > 0 {
                let current = list.selected_row().map(|r| r.index()).unwrap_or(0);
                let next = (current + step).clamp(0, count - 1);
                if let Some(row) = list.row_at_index(next) {
                    list.select_row(Some(&row));
                }
            }
            glib::Propagation::Stop
        });
    }
    entry.add_controller(keys);
    entry.grab_focus();
}

/// A file hit built off the main thread (actions are made on it).
struct FileHit {
    path: PathBuf,
    score: f64,
}

fn find_files_plain(query: &str) -> Vec<FileHit> {
    let Some(home) = std::env::var_os("HOME") else { return Vec::new() };
    let output = std::process::Command::new("find")
        .arg(&home)
        .args(["-maxdepth", "5", "(", "-name", ".*", "-o", "-name", "node_modules", "-o", "-name", "target", ")", "-prune", "-o", "-iname"])
        .arg(format!("*{query}*"))
        .arg("-print")
        .output();
    let Ok(output) = output else { return Vec::new() };
    let q = query.to_lowercase();
    let mut hits: Vec<FileHit> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .take(300)
        .map(PathBuf::from)
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().to_lowercase();
            let score = match_score(&name, &q) * 0.6;
            (score > 0.0).then_some(FileHit { path, score })
        })
        .collect();
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(MAX_HITS);
    hits
}

impl From<FileHit> for Hit {
    fn from(f: FileHit) -> Hit {
        let home = std::env::var("HOME").unwrap_or_default();
        let name = f.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let folder = f.path.parent().map(|p| p.display().to_string().replacen(&home, "~", 1)).unwrap_or_default();
        let (mime, _) = gio::content_type_guess(Some(&f.path), None);
        let target = f.path.clone();
        Hit {
            category: "File",
            title: name,
            subtitle: folder,
            icon: Icon::File(gio::content_type_get_icon(&mime)),
            score: f.score,
            action: Rc::new(move || {
                let uri = gio::File::for_path(&target).uri();
                let _ = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
            }),
        }
    }
}

fn main() -> glib::ExitCode {
    // Running the shortcut again while search is open closes it.
    let Some(_toggle) = pear_core::toggle_instance("search") else { return glib::ExitCode::SUCCESS };
    let app = gtk::Application::builder().application_id("org.pearui.search").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        pear_ui::install_css(CSS);
        pear_ui::watch_config(|_| {});
    });
    app.connect_activate(build);
    app.run_with_args::<&str>(&[])
}
