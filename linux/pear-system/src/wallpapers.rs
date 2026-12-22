//! The wallpaper gallery, as in the Windows build (WallpaperCatalog + WallpaperPicker): the default wallpapers of macOS,
//! Windows (XP to 11) and Linux distributions (Ubuntu, Fedora, Pop!_OS, elementary OS, KDE Plasma), listed from public
//! GitHub collections, with small previews. Click one to download it and set it as your wallpaper; "Restore" goes back
//! to the one you had. Pictures already on this computer are listed too, so it works offline. Nothing is sent except
//! the requests for the lists and the pictures themselves.

use std::{cell::RefCell, path::PathBuf, process::Command, rc::Rc};

use gtk4::{self as gtk, gio, glib, prelude::*};

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub file: String,
    pub title: String,
    pub group: String,
    pub order: i32,
    pub category: String,
    pub repo: String,
    pub branch: String,
    pub path: String,
}

// ---- parsing the GitHub listings (tested) ----------------------------------------------------------

/// The string value of `"key": "value"` in a piece of JSON.
fn field(seg: &str, key: &str) -> Option<String> {
    let at = seg.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = seg[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('?'));
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// Paths of the files (not folders) in a `git/trees/<branch>?recursive=1` answer.
pub fn tree_files(json: &str) -> Vec<String> {
    json.split('{').filter_map(|seg| (field(seg, "type").as_deref() == Some("blob")).then(|| field(seg, "path")).flatten()).collect()
}

/// Names of the files in a `contents/<dir>` answer.
pub fn contents_files(json: &str) -> Vec<String> {
    json.split('{').filter_map(|seg| (field(seg, "type").as_deref() == Some("file")).then(|| field(seg, "name")).flatten()).collect()
}

fn is_image(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".jpg") || n.ends_with(".jpeg") || n.ends_with(".png")
}

fn stem(name: &str) -> String {
    let file = name.rsplit('/').next().unwrap_or(name);
    file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file).to_string()
}

fn spaced(s: &str) -> String {
    s.replace(['-', '_'], " ").trim().to_string()
}

fn title_case(s: &str) -> String {
    s.split_whitespace().map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" ")
}

/// Percent-encodes a URL component or path (keeping `/` when `keep_slash`).
pub fn encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b'/' if keep_slash => out.push('/'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn raw_url(i: &Item) -> String {
    format!("https://raw.githubusercontent.com/{}/{}/{}", i.repo, i.branch, encode(&i.path, true))
}

pub fn thumb_url(i: &Item) -> String {
    format!("https://wsrv.nl/?url={}&w=420&h=270&fit=cover&q=72&output=jpg", encode(&raw_url(i), false))
}

const MAC_REPO: (&str, &str) = ("LAYTAT/macOS-Wallpapers", "main");

fn mac_items(files: &[String]) -> Vec<Item> {
    let releases: [(u32, &str); 6] = [(26, "Tahoe"), (15, "Sequoia"), (14, "Sonoma"), (13, "Ventura"), (12, "Monterey"), (11, "Big Sur")];
    let images: Vec<&String> = files.iter().filter(|f| !f.contains('/') && is_image(f) && !f.to_lowercase().contains("server")).collect();
    let six_k = |s: &str| s.to_lowercase().ends_with("6k");
    let plain: Vec<String> = images.iter().map(|f| stem(f)).filter(|s| !six_k(s)).map(|s| s.to_lowercase()).collect();
    let no_size = |s: &str| s.trim_end_matches(|c: char| c == 'K' || c == 'k').trim_end_matches('6').trim_end_matches(['-', '_', ' ']).to_lowercase();
    let mut out = Vec::new();
    for f in images {
        let s = stem(f);
        // A smaller version exists: skip the huge 6K one.
        if six_k(&s) && plain.contains(&no_size(&s)) {
            continue;
        }
        let base = if six_k(&s) { s.trim_end_matches(['K', 'k']).trim_end_matches('6').trim_end_matches(['-', '_', ' ']).to_string() } else { s.clone() };
        let (title, group, order) = match base.split_once(['-', '_']).and_then(|(v, rest)| v.parse::<u32>().ok().map(|v| (v, rest.to_string()))) {
            Some((10, rest)) => {
                let title = if f.starts_with("10-0_10.1") { "Mac OS X 10.0 and 10.1".to_string() } else { format!("OS X 10.{}", spaced(&rest)) };
                (title, "Classic Mac OS X".to_string(), 3000)
            }
            Some((v, rest)) if releases.iter().any(|(n, _)| *n == v) => {
                let name = releases.iter().find(|(n, _)| *n == v).map(|(_, n)| *n).unwrap_or("");
                let rest = spaced(&rest);
                let rest = rest.strip_prefix("0 ").unwrap_or(&rest).to_string();
                let title = if rest.to_lowercase().contains(&name.to_lowercase()) { rest } else { format!("{name} {rest}").trim().to_string() };
                (title, format!("macOS {name}"), 1000 - v as i32 * 10)
            }
            _ => (spaced(&base), "Landscapes, flowers and more".to_string(), 2000),
        };
        out.push(Item { file: f.clone(), title, group, order, category: "macOS".into(), repo: MAC_REPO.0.into(), branch: MAC_REPO.1.into(), path: f.clone() });
    }
    out.sort_by(|a, b| a.order.cmp(&b.order).then(a.title.to_lowercase().cmp(&b.title.to_lowercase())));
    out
}

const UBUNTU: [(&str, &str, &str); 8] = [
    ("resolute", "26.04", "Resolute Raccoon"), ("questing", "25.10", "Questing Quokka"), ("plucky", "25.04", "Plucky Puffin"), ("oracular", "24.10", "Oracular Oriole"),
    ("noble", "24.04", "Noble Numbat"), ("jammy", "22.04", "Jammy Jellyfish"), ("focal", "20.04", "Focal Fossa"), ("bionic", "18.04", "Bionic Beaver"),
];

fn ubuntu_items(tree: &[String]) -> Vec<Item> {
    let mut out = Vec::new();
    for (rank, (code, version, name)) in UBUNTU.iter().enumerate() {
        for path in tree.iter().filter(|p| p.starts_with(&format!("curated/{code}/")) && is_image(p)) {
            let t = stem(path);
            let t = t.split("_by_").next().unwrap_or(&t).to_string();
            out.push(Item { file: format!("ubuntu-{code}-{}", path.rsplit('/').next().unwrap_or("")), title: spaced(&t), group: format!("Ubuntu {version} {name}"), order: 5000 + rank as i32, category: "Linux".into(), repo: "azzamsa/ubuntu-wallpapers".into(), branch: "master".into(), path: path.clone() });
        }
    }
    out
}

fn fedora_items(tree: &[String]) -> Vec<Item> {
    let mut out = Vec::new();
    for path in tree {
        let Some(rest) = path.strip_prefix("wallpapers/fedora/f") else { continue };
        if !rest.to_lowercase().ends_with(".png") || rest.contains('/') {
            continue;
        }
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let Ok(v) = digits.parse::<i32>() else { continue };
        let tail = stem(rest);
        let word = tail.rsplit('-').next().filter(|w| w.chars().all(|c| c.is_ascii_alphabetic())).map(|w| format!(" {}", title_case(w))).unwrap_or_default();
        out.push(Item { file: format!("fedora-{}", path.rsplit('/').next().unwrap_or("")), title: format!("Fedora {v}{word}"), group: "Fedora".into(), order: 6000 - v, category: "Linux".into(), repo: "r1w1s1/fedora-wallpapers".into(), branch: "master".into(), path: path.clone() });
    }
    out
}

fn simple_items(tree: &[String], prefix: &str, repo: &str, branch: &str, group: &str, order: i32, tag: &str) -> Vec<Item> {
    tree.iter()
        .filter(|p| p.starts_with(prefix) && is_image(p))
        .map(|p| {
            let t = title_case(&spaced(&stem(p)));
            Item { file: format!("{tag}-{}", p.rsplit('/').next().unwrap_or("")), title: t, group: group.into(), order, category: "Linux".into(), repo: repo.into(), branch: branch.into(), path: p.clone() }
        })
        .collect()
}

/// KDE keeps each wallpaper as a folder of sizes: take the biggest landscape one up to 4K.
fn kde_items(tree: &[String]) -> Vec<Item> {
    let mut best: std::collections::BTreeMap<String, (u64, String)> = Default::default();
    for p in tree {
        let Some((folder, rest)) = p.split_once('/') else { continue };
        let Some(size) = rest.strip_prefix("contents/images/") else { continue };
        let Some((dims, ext)) = size.rsplit_once('.') else { continue };
        if !matches!(ext.to_lowercase().as_str(), "jpg" | "jpeg" | "png") {
            continue;
        }
        let Some((w, h)) = dims.split_once('x').and_then(|(w, h)| Some((w.parse::<u64>().ok()?, h.parse::<u64>().ok()?))) else { continue };
        if w > 3840 || w < h {
            continue;
        }
        if best.get(folder).is_none_or(|(area, _)| w * h > *area) {
            best.insert(folder.to_string(), (w * h, p.clone()));
        }
    }
    best.into_iter()
        .map(|(folder, (_, path))| {
            let ext = path.rsplit('.').next().unwrap_or("jpg");
            Item { file: format!("kde-{folder}.{ext}"), title: title_case(&spaced(&folder)), group: "KDE Plasma".into(), order: 6300, category: "Linux".into(), repo: "KDE/plasma-workspace-wallpapers".into(), branch: "master".into(), path }
        })
        .collect()
}

fn windows_items(version_rank: usize, dir: &str, names: &[String]) -> Vec<Item> {
    let mut out: Vec<Item> = names
        .iter()
        .filter(|n| is_image(n))
        .filter(|n| {
            let s = stem(n).to_lowercase();
            !["server", "starter", "picture password"].iter().any(|w| s.contains(w)) && !s.rsplit('_').next().is_some_and(|t| t.split_once('x').is_some_and(|(a, b)| a.parse::<u32>().is_ok() && b.parse::<u32>().is_ok()))
        })
        .map(|n| {
            let s = stem(n);
            let title = match s.to_lowercase().strip_prefix("img").map(|r| r.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).filter(|d| !d.is_empty()) {
                Some(d) => format!("Wallpaper {d}"),
                None => spaced(s.split(" (").next().unwrap_or(&s)),
            };
            Item { file: format!("win-{dir}-{n}"), title, group: dir.to_string(), order: 4000 + version_rank as i32, category: "Windows".into(), repo: "bronzemelon/All-Windows-Wallpapers".into(), branch: "main".into(), path: format!("{dir}/{n}") }
        })
        .collect();
    out.sort_by_key(|i| i.title.to_lowercase());
    out
}

// ---- fetching -------------------------------------------------------------------------------------

fn cache_dir() -> PathBuf {
    std::path::PathBuf::from(std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"))).join("pear").join("wallpapers")
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))).join("pear").join("wallpapers")
}

fn get(url: &str, secs: u32) -> Option<String> {
    let out = Command::new("curl").args(["-fsSL", "--max-time", &secs.to_string(), "-H", "User-Agent: PearUI", "-H", "Accept: application/vnd.github+json", url]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn tree(repo: &str, branch: &str) -> Option<Vec<String>> {
    get(&format!("https://api.github.com/repos/{repo}/git/trees/{branch}?recursive=1"), 40).map(|j| tree_files(&j))
}

/// Every wallpaper from every source (remembered for a day: GitHub allows 60 anonymous requests an hour).
fn list_online() -> Vec<Item> {
    let index = cache_dir().join("items.tsv");
    if let (Ok(meta), Ok(text)) = (std::fs::metadata(&index), std::fs::read_to_string(&index)) {
        if meta.modified().ok().and_then(|m| m.elapsed().ok()).is_some_and(|age| age < std::time::Duration::from_secs(86_400)) {
            let items = parse_index(&text);
            if !items.is_empty() {
                return items;
            }
        }
    }
    let mut all: Vec<Item> = Vec::new();
    let mut failed = false;
    let mut take = |items: Option<Vec<Item>>| match items {
        Some(i) => all.extend(i),
        None => failed = true,
    };
    take(tree(MAC_REPO.0, MAC_REPO.1).map(|t| mac_items(&t)));
    take(Some({
        let mut v = Vec::new();
        for (rank, dir) in ["Windows 11", "Windows 10", "Windows 8.1", "Windows 8", "Windows 7", "Windows Vista", "Windows XP"].iter().enumerate() {
            if let Some(j) = get(&format!("https://api.github.com/repos/bronzemelon/All-Windows-Wallpapers/contents/{}?ref=main", encode(dir, false)), 30) {
                v.extend(windows_items(rank, dir, &contents_files(&j)));
            }
        }
        v
    }));
    take(tree("azzamsa/ubuntu-wallpapers", "master").map(|t| ubuntu_items(&t)));
    take(tree("r1w1s1/fedora-wallpapers", "master").map(|t| fedora_items(&t)));
    take(tree("pop-os/wallpapers", "master").map(|t| simple_items(&t, "original/", "pop-os/wallpapers", "master", "Pop!_OS", 6100, "pop")));
    take(tree("elementary/wallpapers", "main").map(|t| simple_items(&t, "backgrounds/", "elementary/wallpapers", "main", "elementary OS", 6200, "elementary")));
    take(tree("KDE/plasma-workspace-wallpapers", "master").map(|t| kde_items(&t)));
    if !all.is_empty() && !failed {
        let _ = std::fs::create_dir_all(cache_dir());
        let _ = std::fs::write(&index, to_index(&all));
    } else if all.is_empty() {
        // Offline or rate limited: the last complete list, however old.
        if let Some(old) = std::fs::read_to_string(&index).ok().map(|t| parse_index(&t)) {
            return old;
        }
    }
    all
}

fn to_index(items: &[Item]) -> String {
    items.iter().map(|i| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", i.file, i.title, i.group, i.order, i.category, i.repo, i.branch, i.path)).collect()
}

pub fn parse_index(text: &str) -> Vec<Item> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 8).then(|| Item { file: f[0].into(), title: f[1].into(), group: f[2].into(), order: f[3].parse().unwrap_or(0), category: f[4].into(), repo: f[5].into(), branch: f[6].into(), path: f[7].into() })
        })
        .collect()
}

/// Pictures already on the computer: your Pictures folder and the system wallpaper folders.
fn local_items() -> Vec<Item> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mut out = Vec::new();
    for (dir, group) in [(home.join("Pictures"), "Pictures"), (home.join("Pictures/Wallpapers"), "Wallpapers"), (PathBuf::from("/usr/share/backgrounds"), "System backgrounds"), (PathBuf::from("/usr/share/wallpapers"), "System wallpapers")] {
        let mut stack = vec![(dir, 0)];
        while let Some((d, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else { continue };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() && depth < 2 {
                    stack.push((p, depth + 1));
                } else if p.is_file() && is_image(&p.to_string_lossy()) {
                    out.push(Item { file: p.to_string_lossy().into(), title: title_case(&spaced(&stem(&p.to_string_lossy()))), group: group.into(), order: 100, category: "On this computer".into(), repo: String::new(), branch: String::new(), path: p.to_string_lossy().into() });
                }
            }
        }
    }
    out.truncate(300);
    out
}

// ---- the page -------------------------------------------------------------------------------------

pub const CSS: &str = "
.wall-chip { background: alpha(@pear_text, 0.08); border: none; border-radius: 14px; padding: 3px 14px; min-height: 0; box-shadow: none; color: @pear_text; }
.wall-chip.on { background: @pear_accent; color: white; }
.wall-tile { border-radius: 10px; padding: 6px; background: none; border: none; box-shadow: none; min-height: 0; }
.wall-tile:hover { background: alpha(@pear_text, 0.10); }
.wall-tile.chosen { background: alpha(@pear_accent, 0.35); }
.wall-thumb { border-radius: 7px; background: alpha(@pear_text, 0.12); }
.wall-group { font-weight: 600; font-size: 13px; margin: 14px 4px 6px 4px; }
";

struct State {
    online: Vec<Item>,
    category: String,
    status: gtk::Label,
    holder: gtk::Box,
    chosen: Option<String>,
    original: Option<Option<PathBuf>>,
}

fn current_file() -> Option<String> {
    pear_core::Config::load().wallpaper.and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
}

fn apply(item: &Item, state: &Rc<RefCell<State>>) {
    let st = state.clone();
    if st.borrow().original.is_none() {
        st.borrow_mut().original = Some(pear_core::Config::load().wallpaper);
    }
    st.borrow().status.set_text(&format!("Setting \u{201c}{}\u{201d}\u{2026}", item.title));
    let item = item.clone();
    glib::spawn_future_local(async move {
        let item_for_task = item.clone();
        let path = gio::spawn_blocking(move || -> Option<PathBuf> {
            if item_for_task.repo.is_empty() {
                return Some(PathBuf::from(&item_for_task.path));
            }
            let dir = data_dir();
            let _ = std::fs::create_dir_all(&dir);
            let target = dir.join(&item_for_task.file);
            if !target.is_file() {
                let tmp = target.with_extension("part");
                let ok = Command::new("curl").args(["-fsSL", "--max-time", "180", "-o"]).arg(&tmp).arg(raw_url(&item_for_task)).status().is_ok_and(|s| s.success());
                if !ok {
                    let _ = std::fs::remove_file(&tmp);
                    return None;
                }
                std::fs::rename(&tmp, &target).ok()?;
            }
            Some(target)
        })
        .await
        .ok()
        .flatten();
        let status = st.borrow().status.clone();
        match path {
            Some(path) => {
                let mut c = pear_core::Config::load();
                c.wallpaper = Some(path);
                let _ = c.save();
                st.borrow_mut().chosen = Some(item.file.clone());
                status.set_text(&format!("Wallpaper set to \u{201c}{}\u{201d}", item.title));
            }
            None => status.set_text("Could not download that picture. Check your connection and try again."),
        }
    });
}

fn build_tiles(state: &Rc<RefCell<State>>) {
    let (holder, category, items) = {
        let s = state.borrow();
        let items: Vec<Item> = if s.category == "On this computer" { local_items() } else { s.online.iter().filter(|i| i.category == s.category).cloned().collect() };
        (s.holder.clone(), s.category.clone(), items)
    };
    while let Some(c) = holder.first_child() {
        holder.remove(&c);
    }
    if items.is_empty() {
        let l = gtk::Label::new(Some(if category == "On this computer" { "No pictures were found in your Pictures folder or the system backgrounds." } else { "Nothing to show. Check your connection." }));
        l.add_css_class("set-desc");
        l.set_xalign(0.0);
        holder.append(&l);
        return;
    }
    let mut groups: Vec<(String, i32, Vec<Item>)> = Vec::new();
    for it in items {
        match groups.iter_mut().find(|g| g.0 == it.group) {
            Some(g) => g.2.push(it),
            None => groups.push((it.group.clone(), it.order, vec![it])),
        }
    }
    groups.sort_by_key(|g| g.1);
    for (name, _, items) in groups {
        let head = gtk::Label::new(Some(&name));
        head.add_css_class("wall-group");
        head.set_xalign(0.0);
        holder.append(&head);
        let flow = gtk::FlowBox::new();
        flow.set_selection_mode(gtk::SelectionMode::None);
        flow.set_max_children_per_line(10);
        flow.set_min_children_per_line(1);
        flow.set_column_spacing(6);
        flow.set_row_spacing(6);
        flow.set_homogeneous(false);
        flow.set_halign(gtk::Align::Fill);
        flow.set_hexpand(true);
        let current = current_file();
        for item in items {
            // A fixed-size drawing: a picture widget would ask for the image's own (much bigger) size.
            let thumb = gtk::DrawingArea::new();
            thumb.add_css_class("wall-thumb");
            thumb.set_content_width(168);
            thumb.set_content_height(106);
            thumb.set_overflow(gtk::Overflow::Hidden);
            let pixbuf: Rc<RefCell<Option<gtk::gdk_pixbuf::Pixbuf>>> = Rc::default();
            {
                let pixbuf = pixbuf.clone();
                thumb.set_draw_func(move |_, cr, w, h| {
                    if let Some(pb) = &*pixbuf.borrow() {
                        let (w, h, pw, ph) = (w as f64, h as f64, pb.width() as f64, pb.height() as f64);
                        let scale = (w / pw).max(h / ph);
                        cr.translate((w - pw * scale) / 2.0, (h - ph * scale) / 2.0);
                        cr.scale(scale, scale);
                        cr.set_source_pixbuf(pb, 0.0, 0.0);
                        cr.source().set_filter(gtk::cairo::Filter::Bilinear);
                        let _ = cr.paint();
                    }
                });
            }
            let label = gtk::Label::new(Some(&item.title));
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_max_width_chars(20);
            label.add_css_class("set-desc");
            let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
            col.append(&thumb);
            col.append(&label);
            col.set_halign(gtk::Align::Start);
            thumb.set_halign(gtk::Align::Start);
            thumb.set_hexpand(false);
            let tile = gtk::Button::new();
            tile.set_halign(gtk::Align::Start);
            tile.set_hexpand(false);
            tile.add_css_class("wall-tile");
            tile.set_focusable(false);
            tile.set_child(Some(&col));
            if current.as_deref() == Some(item.file.as_str()) || current.as_deref() == item.path.rsplit('/').next() {
                tile.add_css_class("chosen");
            }
            {
                let (state, item, tile) = (state.clone(), item.clone(), tile.clone());
                tile.clone().connect_clicked(move |_| {
                    apply(&item, &state);
                    // Only one tile shows as chosen.
                    if let Some(parent) = tile.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                        let mut group = parent.first_child();
                        while let Some(g) = group {
                            if let Ok(f) = g.clone().downcast::<gtk::FlowBox>() {
                                let mut child = f.first_child();
                                while let Some(c) = child {
                                    if let Some(b) = c.first_child() {
                                        b.remove_css_class("chosen");
                                    }
                                    child = c.next_sibling();
                                }
                            }
                            group = g.next_sibling();
                        }
                    }
                    tile.add_css_class("chosen");
                });
            }
            // The preview loads when the tile first appears, a few at a time.
            let loaded = Rc::new(std::cell::Cell::new(false));
            {
                let (thumb, item, loaded, pixbuf) = (thumb.clone(), item.clone(), loaded.clone(), pixbuf.clone());
                tile.connect_map(move |_| {
                    if loaded.replace(true) {
                        return;
                    }
                    let (thumb, item, pixbuf) = (thumb.clone(), item.clone(), pixbuf.clone());
                    glib::spawn_future_local(async move {
                        let file = gio::spawn_blocking(move || -> Option<PathBuf> {
                            if item.repo.is_empty() {
                                return Some(PathBuf::from(&item.path));
                            }
                            let dir = cache_dir().join("thumbs");
                            let _ = std::fs::create_dir_all(&dir);
                            let target = dir.join(format!("{}.jpg", item.file.replace('/', "_")));
                            if !target.is_file() {
                                let tmp = target.with_extension("part");
                                let ok = Command::new("curl").args(["-fsSL", "--max-time", "30", "-o"]).arg(&tmp).arg(thumb_url(&item)).status().is_ok_and(|s| s.success());
                                if !ok {
                                    let _ = std::fs::remove_file(&tmp);
                                    return None;
                                }
                                std::fs::rename(&tmp, &target).ok()?;
                            }
                            Some(target)
                        })
                        .await
                        .ok()
                        .flatten();
                        if let Some(file) = file {
                            // Local pictures can be big: scale them down for the tile.
                            if let Ok(pb) = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&file, 420, 270, true) {
                                *pixbuf.borrow_mut() = Some(pb);
                                thumb.queue_draw();
                            }
                        }
                    });
                });
            }
            flow.append(&tile);
        }
        holder.append(&flow);
    }
}

pub fn page(window: &gtk::ApplicationWindow) -> gtk::Widget {
    build(window, true)
}

/// The gallery without its own title or scrolling, to sit inside Personalization.
pub fn embedded(window: &gtk::ApplicationWindow) -> gtk::Widget {
    build(window, false)
}

fn build(window: &gtk::ApplicationWindow, standalone: bool) -> gtk::Widget {
    let status = gtk::Label::new(Some("Loading wallpapers\u{2026}"));
    status.add_css_class("set-desc");
    status.set_xalign(0.0);
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let state = Rc::new(RefCell::new(State { online: Vec::new(), category: "macOS".into(), status: status.clone(), holder: holder.clone(), chosen: None, original: None }));

    // Category chips, a picker for your own picture, and Restore.
    let chips = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let buttons: Rc<RefCell<Vec<(String, gtk::Button)>>> = Rc::default();
    for name in ["macOS", "Windows", "Linux", "On this computer"] {
        let b = gtk::Button::with_label(name);
        b.add_css_class("wall-chip");
        b.set_focusable(false);
        if name == "macOS" {
            b.add_css_class("on");
        }
        let (state_for_chip, buttons_for_chip) = (state.clone(), buttons.clone());
        let n = name.to_string();
        b.connect_clicked(move |_| {
            state_for_chip.borrow_mut().category = n.clone();
            for (bn, bb) in buttons_for_chip.borrow().iter() {
                if *bn == n { bb.add_css_class("on") } else { bb.remove_css_class("on") }
            }
            build_tiles(&state_for_chip);
        });
        chips.append(&b);
        buttons.borrow_mut().push((name.to_string(), b));
    }
    let browse = gtk::Button::with_label("Browse\u{2026}");
    browse.add_css_class("sys-pill");
    {
        let window = window.clone();
        browse.connect_clicked(move |_| {
            let filter = gtk::FileFilter::new();
            filter.add_mime_type("image/*");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let dialog = gtk::FileDialog::builder().title("Choose a wallpaper").filters(&filters).build();
            dialog.open(Some(&window), None::<&gio::Cancellable>, |result| {
                if let Some(path) = result.ok().and_then(|f| f.path()) {
                    let mut c = pear_core::Config::load();
                    c.wallpaper = Some(path);
                    let _ = c.save();
                }
            });
        });
    }
    let restore = gtk::Button::with_label("Restore");
    restore.add_css_class("sys-pill");
    {
        let state = state.clone();
        restore.connect_clicked(move |_| {
            let original = state.borrow().original.clone();
            if let Some(original) = original {
                let mut c = pear_core::Config::load();
                c.wallpaper = original;
                let _ = c.save();
                state.borrow().status.set_text("Your original wallpaper is back");
            } else {
                state.borrow().status.set_text("Nothing to restore: you have not changed it here");
            }
        });
    }
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    chips.set_hexpand(true);
    top.append(&chips);
    top.append(&browse);
    top.append(&restore);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    if standalone {
        body.set_margin_top(24);
        body.set_margin_bottom(28);
        body.set_margin_start(36);
        body.set_margin_end(36);
        let title = gtk::Label::new(Some("Wallpaper"));
        title.add_css_class("set-title");
        title.set_xalign(0.0);
        body.append(&title);
    }
    body.append(&top);
    body.append(&status);
    body.append(&holder);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_child(Some(&body));
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);
    let result: gtk::Widget = if standalone { scroll.upcast() } else { body.clone().upcast() };

    // The lists come from the internet, so they are fetched off the main thread.
    let state_for_load = state.clone();
    glib::spawn_future_local(async move {
        let online = gio::spawn_blocking(list_online).await.unwrap_or_default();
        let status = state_for_load.borrow().status.clone();
        if online.is_empty() {
            status.set_text("The online collections could not be reached. Pictures on this computer are still listed.");
        } else {
            status.set_text("Click a wallpaper to set it");
        }
        state_for_load.borrow_mut().online = online;
        build_tiles(&state_for_load);
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_github_tree_gives_its_files_only() {
        let json = r#"{"sha":"x","tree":[{"path":"a.png","mode":"100644","type":"blob","size":1},{"path":"dir","type":"tree"},{"path": "dir/b.jpg", "type": "blob"}]}"#;
        assert_eq!(tree_files(json), vec!["a.png", "dir/b.jpg"]);
        let contents = r#"[{"name":"img0.jpg","type":"file"},{"name":"sub","type":"dir"},{"name":"Cafe\u0020One.png","type":"file"}]"#;
        assert_eq!(contents_files(contents), vec!["img0.jpg", "Cafe One.png"]);
    }

    #[test]
    fn urls_are_encoded() {
        assert_eq!(encode("Windows 11/img 0.jpg", true), "Windows%2011/img%200.jpg");
        assert_eq!(encode("a/b", false), "a%2Fb");
        let item = Item { file: "f".into(), title: "t".into(), group: "g".into(), order: 0, category: "macOS".into(), repo: "o/r".into(), branch: "main".into(), path: "My File.png".into() };
        assert_eq!(raw_url(&item), "https://raw.githubusercontent.com/o/r/main/My%20File.png");
        assert!(thumb_url(&item).starts_with("https://wsrv.nl/?url=https%3A%2F%2Fraw.githubusercontent.com"));
    }

    #[test]
    fn macos_wallpapers_are_grouped_by_release_and_big_duplicates_dropped() {
        let files: Vec<String> = ["14-Sonoma-Light.jpg", "14-Sonoma-Light-6K.png", "15-Sequoia-Dark-6K.png", "10-14-Mojave-Day.jpg", "Waves.jpg", "Server-Hills.jpg", "dir/x.png"].iter().map(|s| s.to_string()).collect();
        let items = mac_items(&files);
        let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        assert!(titles.contains(&"Sonoma Light"));
        assert_eq!(items.iter().filter(|i| i.title.contains("Sonoma")).count(), 1, "the 6K copy is skipped when a smaller one exists");
        assert!(items.iter().any(|i| i.group == "macOS Sequoia"), "a 6K picture with no smaller copy is kept");
        assert!(items.iter().any(|i| i.group == "Classic Mac OS X"));
        assert!(items.iter().any(|i| i.group == "Landscapes, flowers and more" && i.title == "Waves"));
        assert!(!items.iter().any(|i| i.file.contains("Server") || i.file.contains('/')));
        assert_eq!(items[0].group, "macOS Sequoia", "newest release first");
    }

    #[test]
    fn kde_takes_the_biggest_landscape_up_to_4k() {
        let tree: Vec<String> = ["Autumn/contents/images/1920x1080.jpg", "Autumn/contents/images/3840x2160.jpg", "Autumn/contents/images/5120x2880.jpg", "Autumn/contents/images/1080x1920.jpg", "Cluster/contents/images/1280x720.png"].iter().map(|s| s.to_string()).collect();
        let items = kde_items(&tree);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].path, "Autumn/contents/images/3840x2160.jpg");
        assert_eq!(items[0].title, "Autumn");
    }

    #[test]
    fn windows_pictures_get_plain_titles_and_junk_is_dropped() {
        let names: Vec<String> = ["img0.jpg", "img12.jpg", "Bliss (1).jpg", "Server 2012.jpg", "wall_1920x1080.jpg", "readme.txt"].iter().map(|s| s.to_string()).collect();
        let items = windows_items(1, "Windows 10", &names);
        let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, vec!["Bliss", "Wallpaper 0", "Wallpaper 12"]);
        assert!(items.iter().all(|i| i.group == "Windows 10" && i.order == 4001));
    }

    #[test]
    fn the_index_round_trips() {
        let items = vec![Item { file: "f.jpg".into(), title: "A title".into(), group: "G".into(), order: 5, category: "Linux".into(), repo: "o/r".into(), branch: "m".into(), path: "p/f.jpg".into() }];
        assert_eq!(parse_index(&to_index(&items)), items);
        assert!(parse_index("junk").is_empty());
    }
}
