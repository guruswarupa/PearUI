//! About This PC, styled after macOS's About This Mac and the Windows build's version of it: your wallpaper in a
//! circle, the system's name in large type with the essentials beside it, and tabs for the full detail of every
//! part of the computer (Overview, Processor, Memory, Graphics, Storage, Battery, Network).

use std::{fs, process::Command};

use gtk4::{self as gtk, gdk, glib, prelude::*};

use crate::hwicons;

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

fn run(program: &str, args: &[&str]) -> String {
    Command::new(program).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Physical cores and threads from /proc/cpuinfo.
pub fn cores_and_threads(cpuinfo: &str) -> (usize, usize) {
    let threads = cpuinfo.lines().filter(|l| l.starts_with("processor")).count();
    let mut seen = std::collections::HashSet::new();
    let (mut physical, mut core) = (String::new(), String::new());
    for line in cpuinfo.lines() {
        if let Some(v) = line.strip_prefix("physical id") {
            physical = v.trim_start_matches([' ', '\t', ':']).to_string();
        } else if let Some(v) = line.strip_prefix("core id") {
            core = v.trim_start_matches([' ', '\t', ':']).to_string();
            seen.insert((physical.clone(), core.clone()));
        }
    }
    (if seen.is_empty() { threads } else { seen.len() }, threads)
}

/// "476.9 GB" style size from bytes.
pub fn size_text(bytes: f64) -> String {
    let gb = bytes / 1_000_000_000.0;
    if gb >= 1000.0 { format!("{:.1} TB", gb / 1000.0) } else { format!("{gb:.0} GB") }
}

struct Battery {
    percent: u32,
    status: String,
    health: Option<u32>,
    cycles: Option<u32>,
    technology: String,
}

fn battery() -> Option<Battery> {
    for entry in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let p = entry.path();
        let read_in = |n: &str| fs::read_to_string(p.join(n)).ok().map(|s| s.trim().to_string());
        if read_in("type").as_deref() != Some("Battery") {
            continue;
        }
        let num = |a: &str, b: &str| read_in(a).or_else(|| read_in(b)).and_then(|s| s.parse::<f64>().ok());
        let (full, design) = (num("energy_full", "charge_full"), num("energy_full_design", "charge_full_design"));
        return Some(Battery {
            percent: read_in("capacity")?.parse().ok()?,
            status: read_in("status").unwrap_or_default(),
            health: full.zip(design).filter(|(_, d)| *d > 0.0).map(|(f, d)| (f / d * 100.0).round() as u32),
            cycles: read_in("cycle_count").and_then(|s| s.parse().ok()).filter(|c| *c > 0),
            technology: read_in("technology").unwrap_or_default(),
        });
    }
    None
}

struct Info {
    report: pear_core::sysinfo::Report,
    cores: usize,
    threads: usize,
    cpu_name: String,
    mem_total_kb: u64,
    mem_available_kb: u64,
    swap_kb: u64,
    disks: Vec<[String; 4]>, // name, size, model, type
    interfaces: Vec<[String; 4]>, // name, state, mac, address
    wifi: String,
    bluetooth: String,
    serial: String,
    battery: Option<Battery>,
}

fn gather() -> Info {
    let report = pear_core::sysinfo::gather(None, pear_ui::is_dark(), 100);
    let cpuinfo = read("/proc/cpuinfo");
    let (cores, threads) = cores_and_threads(&cpuinfo);
    let (cpu_name, _) = pear_core::sysinfo::cpu(&cpuinfo);
    let meminfo = read("/proc/meminfo");
    let kb = |key: &str| meminfo.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0);

    let disks = run("lsblk", &["-dnb", "-o", "NAME,SIZE,MODEL,TYPE"])
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let (name, size, kind) = (f.first()?, f.get(1)?, f.last()?);
            if *kind != "disk" {
                return None;
            }
            let model = if f.len() > 3 { f[2..f.len() - 1].join(" ") } else { String::new() };
            let spinning = fs::read_to_string(format!("/sys/block/{name}/queue/rotational")).is_ok_and(|r| r.trim() == "1");
            let kind = if name.starts_with("nvme") { "NVMe SSD" } else if spinning { "Hard disk" } else { "SSD" };
            Some([name.to_string(), size_text(size.parse().unwrap_or(0.0)), model, kind.to_string()])
        })
        .collect();

    let mut interfaces = Vec::new();
    if let Ok(dir) = fs::read_dir("/sys/class/net") {
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "lo" {
                continue;
            }
            let base = e.path();
            let state = fs::read_to_string(base.join("operstate")).unwrap_or_default().trim().to_string();
            let mac = fs::read_to_string(base.join("address")).unwrap_or_default().trim().to_string();
            let ip = run("ip", &["-4", "-o", "addr", "show", &name]).split_whitespace().skip_while(|w| *w != "inet").nth(1).unwrap_or("").to_string();
            interfaces.push([name, state, mac, ip]);
        }
    }
    let wifi = {
        let ssid = run("nmcli", &["-t", "-f", "active,ssid", "dev", "wifi"]).lines().find_map(|l| l.strip_prefix("yes:").map(str::to_string)).unwrap_or_default();
        if ssid.is_empty() { String::new() } else { format!("Connected to {ssid}") }
    };
    let bluetooth = {
        let out = run("bluetoothctl", &["show"]);
        if out.is_empty() { String::new() } else if out.contains("Powered: yes") { "On".into() } else { "Off".into() }
    };
    Info {
        report,
        cores,
        threads,
        cpu_name,
        mem_total_kb: kb("MemTotal:"),
        mem_available_kb: kb("MemAvailable:"),
        swap_kb: kb("SwapTotal:"),
        disks,
        interfaces,
        wifi,
        bluetooth,
        serial: read("/sys/devices/virtual/dmi/id/product_serial"),
        battery: battery(),
    }
}

/// The picture of a drive from its kind.
fn drive_icon(kind: &str, size: i32) -> gtk::DrawingArea {
    match kind {
        "Hard disk" => hwicons::hard_disk(size),
        "NVMe SSD" => hwicons::ssd(size, true),
        _ => hwicons::ssd(size, false),
    }
}

/// A big picture with a title and a line beneath it, at the top of a tab's card.
fn header(icon: gtk::DrawingArea, title: &str, subtitle: &str) -> gtk::Widget {
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_valign(gtk::Align::Center);
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    t.set_wrap(true);
    t.set_markup(&format!("<span size='large' weight='bold'>{}</span>", gtk::glib::markup_escape_text(title)));
    text.append(&t);
    if !subtitle.is_empty() {
        let s = gtk::Label::new(Some(subtitle));
        s.add_css_class("sys-sub");
        s.set_xalign(0.0);
        text.append(&s);
    }
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    line.set_margin_bottom(12);
    line.append(&icon);
    line.append(&text);
    line.upcast()
}

fn gib(kb: u64) -> String {
    format!("{:.1} GB", kb as f64 / 1024.0 / 1024.0)
}

fn meter(fraction: f64, left: &str, right: &str) -> gtk::Box {
    let bar = gtk::LevelBar::new();
    bar.add_css_class("sys-meter");
    bar.set_value(fraction.clamp(0.0, 1.0));
    bar.set_margin_top(6);
    let captions = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let l = gtk::Label::new(Some(left));
    l.add_css_class("sys-sub");
    l.set_hexpand(true);
    l.set_xalign(0.0);
    let r = gtk::Label::new(Some(right));
    r.add_css_class("sys-sub");
    captions.append(&l);
    captions.append(&r);
    let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
    b.set_margin_bottom(8);
    b.append(&bar);
    b.append(&captions);
    b
}

fn page(widgets: Vec<gtk::Widget>) -> gtk::ScrolledWindow {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.set_margin_top(10);
    body.set_margin_bottom(18);
    body.set_margin_start(28);
    body.set_margin_end(28);
    for w in widgets {
        body.append(&w);
    }
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&body));
    scroll
}

fn rows(items: &[(&str, String)]) -> Vec<gtk::Widget> {
    items.iter().filter_map(|(k, v)| crate::row(k, v)).map(|r| r.upcast()).collect()
}

fn overview(info: &Info, window: &gtk::ApplicationWindow) -> gtk::Widget {
    let r = &info.report;
    let config = pear_core::Config::load();

    // Your wallpaper in a circle.
    let circle = gtk::Box::new(gtk::Orientation::Vertical, 0);
    circle.set_size_request(180, 180);
    circle.set_overflow(gtk::Overflow::Hidden);
    circle.set_valign(gtk::Align::Center);
    circle.set_halign(gtk::Align::Start);
    let provider = gtk::CssProvider::new();
    provider.load_from_string(
        ".sys-circle-art { border-radius: 90px; background-image: linear-gradient(165deg, #1b2a4e 0%, #2f4f86 32%, #8a5a8c 62%, #e0875f 85%, #f4c27a 100%); }",
    );
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    circle.add_css_class("sys-circle-art");
    if let Some(path) = config.wallpaper.filter(|p| p.is_file()) {
        let picture = gtk::Picture::for_filename(path);
        picture.set_content_fit(gtk::ContentFit::Cover);
        picture.set_size_request(180, 180);
        circle.append(&picture);
    }

    let os = r.os.rsplit_once(' ').map(|(name, _arch)| name).unwrap_or(&r.os).to_string();
    let name = gtk::Label::new(Some(&os));
    name.add_css_class("sys-big");
    name.set_xalign(0.0);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let version = gtk::Label::new(Some(&format!("{}  \u{b7}  {}", r.kernel, r.desktop)));
    version.add_css_class("sys-sub");
    version.set_xalign(0.0);
    version.set_margin_bottom(14);

    let facts = gtk::Grid::new();
    facts.set_row_spacing(6);
    facts.set_column_spacing(12);
    facts.set_column_homogeneous(false);
    let mut n = 0;
    let mut fact = |label: &str, value: String, icon: Option<gtk::DrawingArea>| {
        if value.trim().is_empty() {
            return;
        }
        if let Some(icon) = icon {
            icon.set_valign(gtk::Align::Center);
            facts.attach(&icon, 0, n, 1, 1);
        }
        let k = gtk::Label::new(Some(label));
        k.add_css_class("sys-fact-key");
        k.set_xalign(0.0);
        let v = gtk::Label::new(Some(&value));
        v.add_css_class("sys-fact-val");
        v.set_xalign(0.0);
        v.set_ellipsize(gtk::pango::EllipsizeMode::End);
        v.set_max_width_chars(48);
        facts.attach(&k, 1, n, 1, 1);
        facts.attach(&v, 2, n, 1, 1);
        n += 1;
    };
    fact("Model", r.model.clone().unwrap_or_default(), None);
    fact("Processor", format!("{}  \u{b7}  {} cores, {} threads", pear_core::sysinfo::clean_cpu(&info.cpu_name), info.cores, info.threads), Some(hwicons::cpu(22)));
    fact("Memory", gib(info.mem_total_kb), Some(hwicons::ram(22)));
    fact("Startup Disk", r.disk.as_ref().map(|d| format!("/  \u{b7}  {:.0} GB, {:.0} GB used", d.total, d.used)).unwrap_or_default(), Some(drive_icon(info.disks.first().map(|d| d[3].as_str()).unwrap_or("SSD"), 22)));
    fact("Graphics", r.gpu.clone().unwrap_or_default(), Some(hwicons::gpu(22)));
    fact("Wi-Fi", info.wifi.clone(), Some(hwicons::wifi(22, !info.wifi.is_empty())));
    fact("Bluetooth", info.bluetooth.clone(), Some(hwicons::bluetooth(22, info.bluetooth == "On")));
    if let Some(b) = &info.battery {
        fact("Battery", format!("{}%{}", b.percent, if b.status == "Charging" { "  \u{b7}  charging" } else { "" }), Some(hwicons::battery(22, b.percent, b.status == "Charging")));
    }
    fact("Serial Number", info.serial.clone(), None);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    buttons.set_margin_top(18);
    let pill = |label: &str, on_click: Box<dyn Fn()>| {
        let b = gtk::Button::with_label(label);
        b.add_css_class("sys-pill");
        b.connect_clicked(move |_| on_click());
        b
    };
    buttons.append(&pill("System Report\u{2026}", Box::new(|| pear_core::spawn_sibling("pear-terminal"))));
    buttons.append(&pill("Software Update\u{2026}", Box::new(|| pear_core::spawn_sibling_with("pear-system", &["updates"]))));
    {
        let window = window.clone();
        let text = details_text(info);
        buttons.append(&pill("Copy Details", Box::new(move || window.clipboard().set_text(&text))));
    }

    let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
    right.set_valign(gtk::Align::Center);
    right.append(&name);
    right.append(&version);
    right.append(&facts);
    right.append(&buttons);

    let main = gtk::Box::new(gtk::Orientation::Horizontal, 34);
    main.set_halign(gtk::Align::Center);
    main.set_valign(gtk::Align::Center);
    main.set_vexpand(true);
    main.append(&circle);
    main.append(&right);

    main.upcast()
}

fn details_text(info: &Info) -> String {
    let r = &info.report;
    let mut t = format!("{}\n{}\n", r.os, r.kernel);
    for (k, v) in [
        ("Model", r.model.clone().unwrap_or_default()),
        ("Processor", format!("{} ({} cores, {} threads)", pear_core::sysinfo::clean_cpu(&info.cpu_name), info.cores, info.threads)),
        ("Memory", gib(info.mem_total_kb)),
        ("Graphics", r.gpu.clone().unwrap_or_default()),
    ] {
        if !v.is_empty() {
            t.push_str(&format!("{k}: {v}\n"));
        }
    }
    t
}

fn processor(info: &Info) -> gtk::Widget {
    let r = &info.report;
    let mut list = vec![header(hwicons::cpu(56), &pear_core::sysinfo::clean_cpu(&info.cpu_name), &format!("{} cores \u{b7} {} threads", info.cores, info.threads))];
    list.extend(rows(&[("Cores", info.cores.to_string()), ("Threads", info.threads.to_string()), ("Architecture", r.os.rsplit(' ').next().unwrap_or("").to_string())]));
    page(vec![crate::heading("Processor").upcast(), crate::card(&list).upcast()]).upcast()
}

fn memory(info: &Info) -> gtk::Widget {
    let used = info.mem_total_kb.saturating_sub(info.mem_available_kb);
    let frac = if info.mem_total_kb == 0 { 0.0 } else { used as f64 / info.mem_total_kb as f64 };
    let mut list: Vec<gtk::Widget> = vec![
        header(hwicons::ram(56), &gib(info.mem_total_kb), &format!("{} in use", gib(used))),
        meter(frac, &format!("{} used", gib(used)), &format!("{} total", gib(info.mem_total_kb))).upcast(),
    ];
    list.extend(rows(&[("Installed", gib(info.mem_total_kb)), ("Available", gib(info.mem_available_kb)), ("Swap", if info.swap_kb > 0 { gib(info.swap_kb) } else { "None".into() })]));
    page(vec![crate::heading("Memory").upcast(), crate::card(&list).upcast()]).upcast()
}

fn graphics(info: &Info) -> gtk::Widget {
    let names = info.report.gpu.clone().unwrap_or_default();
    let mut cards: Vec<gtk::Widget> = vec![crate::heading("Graphics").upcast()];
    if names.is_empty() {
        cards.push(crate::card(&[crate::row("Graphics", "Not detected").map(|r| r.upcast()).unwrap_or_else(|| gtk::Label::new(None).upcast())]).upcast());
    }
    for name in names.split(", ").filter(|n| !n.is_empty()) {
        let mut list = vec![header(hwicons::gpu(56), name, "")];
        list.extend(rows(&[("Adapter", name.to_string())]));
        cards.push(crate::card(&list).upcast());
    }
    if let Some(display) = info.report.display.clone() {
        let mut list = vec![header(hwicons::monitor(54), "Main display", &display)];
        list.extend(rows(&[("Resolution", display)]));
        cards.push(crate::card(&list).upcast());
    }
    page(cards).upcast()
}

fn storage(info: &Info) -> gtk::Widget {
    let mut cards: Vec<gtk::Widget> = vec![crate::heading("Storage").upcast()];
    if let Some(d) = &info.report.disk {
        let kind = info.disks.first().map(|x| x[3].as_str()).unwrap_or("SSD");
        let list: Vec<gtk::Widget> = vec![
            header(drive_icon(kind, 56), "Startup Disk", &format!("{:.0} GB, {:.0} GB used", d.total, d.used)),
            meter(d.used / d.total.max(0.001), &format!("{:.0} GB used", d.used), &format!("{:.0} GB total", d.total)).upcast(),
            crate::row("Mounted at", "/").map(|r| r.upcast()).unwrap_or_else(|| gtk::Label::new(None).upcast()),
        ];
        cards.push(crate::card(&list).upcast());
    }
    for [name, size, model, kind] in &info.disks {
        let mut list = vec![header(drive_icon(kind, 56), if model.is_empty() { name } else { model }, &format!("{size} \u{b7} {kind}"))];
        list.extend(rows(&[("Drive", name.clone()), ("Size", size.clone()), ("Model", model.clone()), ("Type", kind.clone())]));
        cards.push(crate::card(&list).upcast());
    }
    page(cards).upcast()
}

fn battery_page(info: &Info) -> gtk::Widget {
    let b = info.battery.as_ref();
    let mut list: Vec<gtk::Widget> = Vec::new();
    if let Some(b) = b {
        list.push(header(hwicons::battery(56, b.percent, b.status == "Charging"), &format!("{}%", b.percent), &b.status));
        list.push(meter(b.percent as f64 / 100.0, &format!("{}%", b.percent), &b.status).upcast());
        list.extend(rows(&[
            ("Health", b.health.map(|h| format!("{h}%")).unwrap_or_default()),
            ("Cycle count", b.cycles.map(|c| c.to_string()).unwrap_or_default()),
            ("Technology", b.technology.clone()),
        ]));
    }
    page(vec![crate::heading("Battery").upcast(), crate::card(&list).upcast()]).upcast()
}

fn network(info: &Info) -> gtk::Widget {
    let mut cards: Vec<gtk::Widget> = vec![crate::heading("Network").upcast()];
    for [name, state, mac, ip] in &info.interfaces {
        let wireless = name.starts_with("wl");
        let mut list = vec![header(hwicons::wifi(56, state == "up"), name, &if ip.is_empty() { state.clone() } else { format!("{state} \u{b7} {ip}") })];
        let _ = wireless;
        list.extend(rows(&[("Interface", name.clone()), ("State", state.clone()), ("Address", ip.clone()), ("MAC address", mac.clone())]));
        cards.push(crate::card(&list).upcast());
    }
    page(cards).upcast()
}

pub fn show(app: &gtk::Application) {
    let window = crate::window(app, "About This PC", 900, 580);
    window.add_css_class("glass");
    let stack = gtk::Stack::new();
    stack.set_vexpand(true);
    let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    tabs.add_css_class("sys-tabs");
    tabs.set_halign(gtk::Align::Center);
    tabs.set_margin_top(10);
    tabs.set_margin_bottom(6);

    let loading = gtk::Label::new(Some("Reading system information\u{2026}"));
    loading.set_opacity(0.55);
    loading.set_vexpand(true);
    stack.add_named(&loading, Some("loading"));

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&tabs);
    root.append(&stack);
    // Frosted glass behind everything, as in the Windows build.
    let glass = gtk::Overlay::new();
    glass.set_child(Some(&pear_ui::frost_window(0.0)));
    glass.add_overlay(&root);
    glass.set_measure_overlay(&root, true);
    window.set_child(Some(&glass));

    // Escape closes; Left and Right move between the tabs.
    let names: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    let keys = gtk::EventControllerKey::new();
    {
        let (window, stack, names) = (window.clone(), stack.clone(), names.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            let step = |delta: i32| {
                let names = names.borrow();
                let at = names.iter().position(|n| Some(n.as_str()) == stack.visible_child_name().as_deref()).unwrap_or(0) as i32;
                if let Some(next) = names.get((at + delta).clamp(0, names.len() as i32 - 1) as usize) {
                    stack.set_visible_child_name(next);
                }
            };
            match key {
                gdk::Key::Escape => window.close(),
                gdk::Key::Left => step(-1),
                gdk::Key::Right => step(1),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }
    window.add_controller(keys);
    window.present();

    // The reading takes a moment (disks, network), so it happens off the main thread.
    let window_for_task = window.clone();
    glib::spawn_future_local(async move {
        let info = std::rc::Rc::new(gtk::gio::spawn_blocking(gather).await.ok());
        let Some(info) = info.as_ref() else { return };
        stack.remove(&loading);
        let mut pages: Vec<(&str, gtk::Widget)> = vec![
            ("Overview", overview(info, &window_for_task)),
            ("Processor", processor(info)),
            ("Memory", memory(info)),
            ("Graphics", graphics(info)),
            ("Storage", storage(info)),
        ];
        if info.battery.is_some() {
            pages.push(("Battery", battery_page(info)));
        }
        pages.push(("Network", network(info)));
        let buttons: std::rc::Rc<std::cell::RefCell<Vec<(String, gtk::Button)>>> = Default::default();
        for (name, widget) in pages {
            stack.add_named(&widget, Some(name));
            names.borrow_mut().push(name.to_string());
            let b = gtk::Button::with_label(name);
            b.add_css_class("sys-tab");
            b.set_focusable(false);
            let (stack_for_click, buttons_for_click) = (stack.clone(), buttons.clone());
            let n = name.to_string();
            b.connect_clicked(move |_| {
                stack_for_click.set_visible_child_name(&n);
                for (bn, bb) in buttons_for_click.borrow().iter() {
                    if *bn == n { bb.add_css_class("on") } else { bb.remove_css_class("on") }
                }
            });
            tabs.append(&b);
            buttons.borrow_mut().push((name.to_string(), b));
        }
        if let Some((_, first)) = buttons.borrow().first() {
            first.add_css_class("on");
        }
        // Keep the tab highlight in step with arrow-key changes.
        let buttons_for_stack = buttons.clone();
        stack.connect_visible_child_name_notify(move |s| {
            let current = s.visible_child_name().map(|n| n.to_string()).unwrap_or_default();
            for (bn, bb) in buttons_for_stack.borrow().iter() {
                if *bn == current { bb.add_css_class("on") } else { bb.remove_css_class("on") }
            }
        });
        stack.set_visible_child_name("Overview");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cores_and_threads_are_told_apart() {
        let two_core_four_thread = "processor\t: 0\nphysical id\t: 0\ncore id\t\t: 0\nprocessor\t: 1\nphysical id\t: 0\ncore id\t\t: 0\nprocessor\t: 2\nphysical id\t: 0\ncore id\t\t: 1\nprocessor\t: 3\nphysical id\t: 0\ncore id\t\t: 1\n";
        assert_eq!(cores_and_threads(two_core_four_thread), (2, 4));
        // No topology lines (a virtual machine): every thread counts as a core.
        assert_eq!(cores_and_threads("processor\t: 0\nprocessor\t: 1\n"), (2, 2));
    }

    #[test]
    fn sizes_read_in_gigabytes_and_terabytes() {
        assert_eq!(size_text(512_110_190_592.0), "512 GB");
        assert_eq!(size_text(2_000_398_934_016.0), "2.0 TB");
    }
}
