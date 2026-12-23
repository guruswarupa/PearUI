//! pear-widgets: widgets on the desktop, after the Windows build's: frosted cards (a clock, a calendar, the date, the battery,
//! system stats, disk space, uptime) that sit above the wallpaper and below every window. Drag one to move it (it snaps to an 8 px
//! grid); right-click it to make it small or medium, or to remove it. Settings, Desktop & Stage turns them on and adds them.
//!
//! The list is `~/.config/pear/widgets` (see `pear_core::widgets`); it is watched, so Settings changes show at once.

use std::{cell::{Cell, RefCell}, rc::Rc, time::{Duration, Instant}};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use pear_core::widgets::{self, Placement};

const CSS: &str = "
window.widget { background: transparent; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; color: @pear_text; }
.wd-pad { padding: 14px 16px; }
.wd-label { font-size: 12px; font-weight: 600; opacity: 0.65; }
.wd-big { font-size: 38px; font-weight: 700; }
.wd-mid { font-size: 20px; font-weight: 600; }
.wd-sub { font-size: 12px; opacity: 0.65; }
.wd-accent { color: @pear_accent; font-weight: 700; font-size: 13px; }
.wd-day { font-size: 11px; opacity: 0.85; min-width: 22px; }
.wd-day.dim { opacity: 0.4; }
.wd-pad-tight { padding: 12px 8px; }
.wd-day.tight { min-width: 20px; font-size: 10.5px; }
.wd-day.today { background: @pear_accent; color: white; border-radius: 11px; font-weight: 700; opacity: 1; }
popover.wd-menu > contents { background: @pear_popup_bg; border: 1px solid @pear_popup_border; border-radius: 8px; padding: 4px; }
popover.wd-menu button.menu-item { background: none; border: none; box-shadow: none; border-radius: 4px; padding: 3px 12px; min-height: 0; color: @pear_text; }
popover.wd-menu button.menu-item:hover { background: @pear_accent; color: white; }
";

const GRID: f64 = 8.0;
const MARGIN: f64 = 16.0;

thread_local! {
    static ACCENT: RefCell<(f64, f64, f64)> = const { RefCell::new((0.04, 0.52, 1.0)) };
}

fn accent() -> (f64, f64, f64) {
    ACCENT.with(|a| *a.borrow())
}

fn now() -> glib::DateTime {
    glib::DateTime::now_local().expect("local time")
}

fn fmt(dt: &glib::DateTime, f: &str) -> String {
    dt.format(f).map(|s| s.to_string()).unwrap_or_default()
}

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l
}

/// A widget's picture and how to refresh it (`seconds` says how often).
struct Content {
    root: gtk::Widget,
    update: Rc<dyn Fn()>,
    seconds: u32,
}

// ---------------------------------------------------------------- the kinds

fn clock(medium: bool) -> Content {
    let face = gtk::DrawingArea::new();
    face.set_content_width(140);
    face.set_content_height(140);
    face.set_draw_func(|_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let r = w.min(h) / 2.0 - 2.0;
        let (tr, tg, tb) = pear_ui::text_rgb();
        cr.translate(w / 2.0, h / 2.0);
        let dt = now();
        // numerals
        cr.select_font_face("Sans", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
        cr.set_source_rgba(tr, tg, tb, 0.95);
        cr.set_font_size(r * 0.2);
        for i in 1..=12 {
            let a = i as f64 * std::f64::consts::PI / 6.0;
            let text = i.to_string();
            if let Ok(e) = cr.text_extents(&text) {
                cr.move_to(a.sin() * r * 0.72 - e.width() / 2.0 - e.x_bearing(), -a.cos() * r * 0.72 - e.height() / 2.0 - e.y_bearing());
                let _ = cr.show_text(&text);
            }
        }
        // minute ticks
        cr.set_source_rgba(tr, tg, tb, 0.35);
        for i in 0..60 {
            let a = i as f64 * std::f64::consts::PI / 30.0;
            let len = if i % 5 == 0 { 0.0 } else { r * 0.05 };
            if len > 0.0 {
                cr.move_to(a.sin() * r * 0.97, -a.cos() * r * 0.97);
                cr.line_to(a.sin() * (r * 0.97 - len), -a.cos() * (r * 0.97 - len));
                cr.set_line_width(1.0);
                let _ = cr.stroke();
            }
        }
        let (hour, minute) = ((dt.hour() % 12) as f64 + dt.minute() as f64 / 60.0, dt.minute() as f64 + dt.second() as f64 / 60.0);
        cr.set_source_rgb(tr, tg, tb);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        for (angle, len, width) in [(hour * std::f64::consts::PI / 6.0, 0.5, r * 0.07), (minute * std::f64::consts::PI / 30.0, 0.78, r * 0.05)] {
            cr.set_line_width(width);
            cr.move_to(0.0, 0.0);
            cr.line_to(angle.sin() * r * len, -angle.cos() * r * len);
            let _ = cr.stroke();
        }
        cr.arc(0.0, 0.0, r * 0.07, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
        let (ar, ag, ab) = accent();
        cr.set_source_rgb(ar, ag, ab);
        cr.arc(0.0, 0.0, r * 0.03, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    });
    pear_ui::register_drawing(&face);
    face.set_halign(gtk::Align::Center);
    face.set_valign(gtk::Align::Center);
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    root.add_css_class("wd-pad");
    root.set_halign(gtk::Align::Center);
    root.set_valign(gtk::Align::Center);
    root.append(&face);
    let (weekday, date) = (label("", "wd-mid"), label("", "wd-sub"));
    if medium {
        let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        text.set_valign(gtk::Align::Center);
        text.append(&weekday);
        text.append(&date);
        root.append(&text);
    }
    let f = face.clone();
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let dt = now();
        weekday.set_text(&fmt(&dt, "%A"));
        date.set_text(&fmt(&dt, "%-d %B %Y"));
        f.queue_draw();
    });
    update();
    Content { root: root.upcast(), update, seconds: 10 }
}

fn days_in_month(year: i32, month: i32) -> i32 {
    match month {
        2 => if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn calendar(medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    root.add_css_class(if medium { "wd-pad" } else { "wd-pad-tight" });
    let month = label("", "wd-accent");
    let grid = gtk::Grid::new();
    grid.set_column_spacing(2);
    grid.set_row_spacing(1);
    let left = gtk::Box::new(gtk::Orientation::Vertical, 6);
    left.append(&month);
    left.append(&grid);
    root.append(&left);
    let (weekday, big, rest) = (label("", "wd-accent"), label("", "wd-big"), label("", "wd-sub"));
    if medium {
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        right.set_valign(gtk::Align::Center);
        right.set_hexpand(true);
        right.set_halign(gtk::Align::Center);
        right.append(&weekday);
        right.append(&big);
        right.append(&rest);
        root.append(&right);
    }
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let dt = now();
        month.set_text(&fmt(&dt, "%B %Y").to_uppercase());
        weekday.set_text(&fmt(&dt, "%A").to_uppercase());
        big.set_text(&fmt(&dt, "%-d"));
        rest.set_text(&fmt(&dt, "%B %Y"));
        while let Some(c) = grid.first_child() {
            grid.remove(&c);
        }
        for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
            let l = gtk::Label::new(Some(d));
            l.add_css_class("wd-day");
            l.add_css_class("dim");
            if !medium {
                l.add_css_class("tight");
            }
            grid.attach(&l, i as i32, 0, 1, 1);
        }
        let first = glib::DateTime::from_local(dt.year(), dt.month(), 1, 0, 0, 0.0).map(|f| f.day_of_week() % 7).unwrap_or(0);
        for day in 1..=days_in_month(dt.year(), dt.month()) {
            let slot = first + day - 1;
            let l = gtk::Label::new(Some(&day.to_string()));
            l.add_css_class("wd-day");
            if !medium {
                l.add_css_class("tight");
            }
            if day == dt.day_of_month() {
                l.add_css_class("today");
            }
            grid.attach(&l, slot % 7, 1 + slot / 7, 1, 1);
        }
    });
    update();
    Content { root: root.upcast(), update, seconds: 60 }
}

fn date(_medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("wd-pad");
    root.set_valign(gtk::Align::Center);
    let (weekday, day, month) = (label("", "wd-accent"), label("", "wd-big"), label("", "wd-sub"));
    root.append(&weekday);
    root.append(&day);
    root.append(&month);
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let dt = now();
        weekday.set_text(&fmt(&dt, "%A").to_uppercase());
        day.set_text(&fmt(&dt, "%-d"));
        month.set_text(&fmt(&dt, "%B %Y"));
    });
    update();
    Content { root: root.upcast(), update, seconds: 60 }
}

/// A thin bar showing `fraction`, coloured with the accent.
fn bar(fraction: Rc<Cell<f64>>) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_height(6);
    area.set_hexpand(true);
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let (tr, tg, tb) = pear_ui::text_rgb();
        cr.set_source_rgba(tr, tg, tb, 0.15);
        cr.arc(h / 2.0, h / 2.0, h / 2.0, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
        cr.arc(w - h / 2.0, h / 2.0, h / 2.0, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        cr.close_path();
        let _ = cr.fill();
        let fw = (w * fraction.get().clamp(0.0, 1.0)).max(h);
        let (ar, ag, ab) = accent();
        cr.set_source_rgb(ar, ag, ab);
        cr.arc(h / 2.0, h / 2.0, h / 2.0, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
        cr.arc(fw - h / 2.0, h / 2.0, h / 2.0, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        cr.close_path();
        let _ = cr.fill();
    });
    pear_ui::register_drawing(&area);
    area
}

fn battery(_medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
    root.add_css_class("wd-pad");
    root.set_valign(gtk::Align::Center);
    let (title, big, status) = (label("BATTERY", "wd-label"), label("", "wd-big"), label("", "wd-sub"));
    let level = Rc::new(Cell::new(0.0));
    let b = bar(level.clone());
    for w in [title.upcast_ref::<gtk::Widget>(), big.upcast_ref(), b.upcast_ref(), status.upcast_ref()] {
        root.append(w);
    }
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let mut found = None;
        if let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") {
            for e in dir.flatten() {
                let read = |f: &str| std::fs::read_to_string(e.path().join(f)).unwrap_or_default().trim().to_string();
                if read("type") == "Battery" {
                    found = Some((read("capacity").parse::<f64>().unwrap_or(0.0), read("status")));
                }
            }
        }
        match found {
            Some((pct, st)) => {
                big.set_text(&format!("{pct:.0}%"));
                level.set(pct / 100.0);
                status.set_text(&st);
            }
            None => {
                big.set_text("\u{2014}");
                level.set(0.0);
                status.set_text("No battery");
            }
        }
        b.queue_draw();
    });
    update();
    Content { root: root.upcast(), update, seconds: 30 }
}

fn cpu_times() -> (u64, u64) {
    let text = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    let f: Vec<u64> = text.lines().next().unwrap_or("").split_whitespace().skip(1).filter_map(|n| n.parse().ok()).collect();
    let idle = f.get(3).copied().unwrap_or(0) + f.get(4).copied().unwrap_or(0);
    (f.iter().sum(), idle)
}

fn memory_used() -> f64 {
    let (mut total, mut avail) = (0.0, 0.0);
    for line in std::fs::read_to_string("/proc/meminfo").unwrap_or_default().lines() {
        let mut it = line.split_whitespace();
        match (it.next(), it.next().and_then(|n| n.parse::<f64>().ok())) {
            (Some("MemTotal:"), Some(v)) => total = v,
            (Some("MemAvailable:"), Some(v)) => avail = v,
            _ => {}
        }
    }
    if total > 0.0 { (total - avail) / total } else { 0.0 }
}

fn disk() -> (f64, f64, f64) {
    // (used fraction, free bytes, total bytes) of the root file system
    gio::File::for_path("/")
        .query_filesystem_info("filesystem::size,filesystem::free", gio::Cancellable::NONE)
        .map(|i| {
            let (size, free) = (i.attribute_uint64("filesystem::size") as f64, i.attribute_uint64("filesystem::free") as f64);
            (if size > 0.0 { (size - free) / size } else { 0.0 }, free, size)
        })
        .unwrap_or((0.0, 0.0, 0.0))
}

fn gb(bytes: f64) -> String {
    format!("{:.0} GB", bytes / 1e9)
}

fn stats(medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.add_css_class("wd-pad");
    root.set_valign(gtk::Align::Center);
    root.append(&label("SYSTEM", "wd-label"));
    let rows: Vec<(&str, Rc<Cell<f64>>, gtk::Label, gtk::DrawingArea)> = ["CPU", "Memory", "Disk"]
        .into_iter()
        .take(if medium { 3 } else { 2 })
        .map(|name| {
            let level = Rc::new(Cell::new(0.0));
            let value = label("", "wd-sub");
            let b = bar(level.clone());
            let line = gtk::Box::new(gtk::Orientation::Vertical, 3);
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            let n = label(name, "wd-mid");
            n.set_hexpand(true);
            n.add_css_class("wd-sub");
            head.append(&n);
            head.append(&value);
            line.append(&head);
            line.append(&b);
            root.append(&line);
            (name, level, value, b)
        })
        .collect();
    let last = Cell::new(cpu_times());
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let now_t = cpu_times();
        let before = last.replace(now_t);
        let (dt, di) = (now_t.0.saturating_sub(before.0) as f64, now_t.1.saturating_sub(before.1) as f64);
        let cpu = if dt > 0.0 { 1.0 - di / dt } else { 0.0 };
        let mem = memory_used();
        let (used, free, _) = disk();
        for (name, level, value, area) in &rows {
            let (frac, text) = match *name {
                "CPU" => (cpu, format!("{:.0}%", cpu * 100.0)),
                "Memory" => (mem, format!("{:.0}%", mem * 100.0)),
                _ => (used, format!("{} free", gb(free))),
            };
            level.set(frac);
            value.set_text(&text);
            area.queue_draw();
        }
    });
    update();
    Content { root: root.upcast(), update, seconds: 2 }
}

fn storage(_medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
    root.add_css_class("wd-pad");
    root.set_valign(gtk::Align::Center);
    let (title, big, sub) = (label("STORAGE", "wd-label"), label("", "wd-big"), label("", "wd-sub"));
    let level = Rc::new(Cell::new(0.0));
    let b = bar(level.clone());
    for w in [title.upcast_ref::<gtk::Widget>(), big.upcast_ref(), b.upcast_ref(), sub.upcast_ref()] {
        root.append(w);
    }
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let (used, free, total) = disk();
        big.set_text(&gb(free));
        sub.set_text(&format!("free of {}", gb(total)));
        level.set(used);
        b.queue_draw();
    });
    update();
    Content { root: root.upcast(), update, seconds: 60 }
}

fn uptime(_medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
    root.add_css_class("wd-pad");
    root.set_valign(gtk::Align::Center);
    let (title, big, sub) = (label("UPTIME", "wd-label"), label("", "wd-big"), label("", "wd-sub"));
    for w in [title.upcast_ref::<gtk::Widget>(), big.upcast_ref(), sub.upcast_ref()] {
        root.append(w);
    }
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let secs = std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split_whitespace().next().and_then(|n| n.parse::<f64>().ok())).unwrap_or(0.0) as u64;
        let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
        if d > 0 {
            big.set_text(&format!("{d}d {h}h"));
        } else if h > 0 {
            big.set_text(&format!("{h}h {m}m"));
        } else {
            big.set_text(&format!("{m} min"));
        }
        sub.set_text("since the last start");
    });
    update();
    Content { root: root.upcast(), update, seconds: 30 }
}

fn year(_medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
    root.add_css_class("wd-pad");
    root.set_valign(gtk::Align::Center);
    let (title, big, sub) = (label("YEAR", "wd-label"), label("", "wd-big"), label("", "wd-sub"));
    sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    sub.set_max_width_chars(22);
    let level = Rc::new(Cell::new(0.0));
    let b = bar(level.clone());
    for w in [title.upcast_ref::<gtk::Widget>(), big.upcast_ref(), b.upcast_ref(), sub.upcast_ref()] {
        root.append(w);
    }
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let dt = now();
        let total = if days_in_month(dt.year(), 2) == 29 { 366.0 } else { 365.0 };
        let day = dt.day_of_year() as f64;
        big.set_text(&format!("{:.0}%", day / total * 100.0));
        level.set(day / total);
        sub.set_text(&format!("{:.0} days left in {}", total - day, dt.year()));
        b.queue_draw();
    });
    update();
    Content { root: root.upcast(), update, seconds: 300 }
}

fn net_bytes() -> (f64, f64) {
    let (mut rx, mut tx) = (0.0, 0.0);
    for line in std::fs::read_to_string("/proc/net/dev").unwrap_or_default().lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else { continue };
        if iface.trim() == "lo" {
            continue;
        }
        let f: Vec<f64> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        if f.len() >= 9 {
            rx += f[0];
            tx += f[8];
        }
    }
    (rx, tx)
}

fn rate(bytes_per_second: f64) -> String {
    if bytes_per_second >= 1e6 { format!("{:.1} MB/s", bytes_per_second / 1e6) } else { format!("{:.0} KB/s", bytes_per_second / 1e3) }
}

fn network(_medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
    root.add_css_class("wd-pad");
    root.set_valign(gtk::Align::Center);
    let (title, down, up) = (label("NETWORK", "wd-label"), label("", "wd-mid"), label("", "wd-mid"));
    let (dsub, usub) = (label("Download", "wd-sub"), label("Upload", "wd-sub"));
    for w in [title.upcast_ref::<gtk::Widget>(), down.upcast_ref(), dsub.upcast_ref(), up.upcast_ref(), usub.upcast_ref()] {
        root.append(w);
    }
    let last = Cell::new((net_bytes(), Instant::now()));
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let ((rx0, tx0), at) = last.get();
        let (rx, tx) = net_bytes();
        let dt = at.elapsed().as_secs_f64().max(0.2);
        down.set_text(&rate((rx - rx0).max(0.0) / dt));
        up.set_text(&rate((tx - tx0).max(0.0) / dt));
        last.set(((rx, tx), Instant::now()));
    });
    update();
    Content { root: root.upcast(), update, seconds: 2 }
}

thread_local! {
    /// The last result, shared by every Speed Test widget: (download Mbps, upload Mbps, delay ms, when).
    static SPEED: RefCell<Option<(f64, f64, f64, glib::DateTime)>> = const { RefCell::new(None) };
    static SPEED_RUNNING: Cell<bool> = const { Cell::new(false) };
}

fn mbps(v: f64) -> String {
    if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}

fn curl_number(args: &[&str], stdin_zeros: Option<usize>) -> Option<f64> {
    let script = match stdin_zeros {
        Some(n) => format!("head -c {n} /dev/zero | curl {}", args.join(" ")),
        None => format!("curl {}", args.join(" ")),
    };
    let out = std::process::Command::new("sh").args(["-c", &script]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// An internet speed test you start by clicking the widget: delay, download and upload speed against Cloudflare's public
/// speed test server (speed.cloudflare.com). It only talks to the internet when you click it; the last result stays until
/// PearUI closes.
fn speed_test(medium: bool) -> Content {
    let size = if medium { 34 } else { 26 };
    let root = gtk::Overlay::new();
    let title = label("SPEED TEST", "wd-label");
    title.set_halign(gtk::Align::Start);
    title.set_valign(gtk::Align::Start);
    let ping = label("", "wd-label");
    ping.set_halign(gtk::Align::End);
    ping.set_valign(gtk::Align::Start);
    let metric = |arrow: &str| {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.set_valign(gtk::Align::Baseline);
        let a = label(arrow, "wd-accent");
        let value = gtk::Label::new(Some("--"));
        value.set_xalign(0.0);
        let unit = label("Mbps", "wd-sub");
        value.add_css_class(if medium { "wd-big" } else { "wd-mid" });
        let _ = size;
        line.append(&a);
        line.append(&value);
        line.append(&unit);
        (line, value, unit)
    };
    let (down_line, down, down_unit) = metric("\u{2193}");
    let (up_line, up, up_unit) = metric("\u{2191}");
    let hint = label("Click to start a speed test", "wd-sub");
    hint.set_wrap(true);
    let stack = gtk::Box::new(gtk::Orientation::Vertical, 4);
    stack.set_valign(gtk::Align::End);
    stack.set_halign(gtk::Align::Fill);
    stack.append(&down_line);
    stack.append(&up_line);
    stack.append(&hint);
    let base = gtk::Box::new(gtk::Orientation::Vertical, 0);
    base.add_css_class("wd-pad");
    base.set_vexpand(true);
    base.append(&stack);
    stack.set_vexpand(true);
    root.set_child(Some(&base));
    root.add_overlay(&title);
    root.add_overlay(&ping);
    title.set_margin_start(16);
    title.set_margin_top(14);
    ping.set_margin_end(16);
    ping.set_margin_top(14);

    let show = {
        let (down, up, down_unit, up_unit, ping, hint) = (down.clone(), up.clone(), down_unit.clone(), up_unit.clone(), ping.clone(), hint.clone());
        Rc::new(move |status: &str| {
            SPEED.with(|r| match &*r.borrow() {
                Some((d, u, p, at)) => {
                    down.set_text(&mbps(*d));
                    up.set_text(&mbps(*u));
                    down_unit.set_visible(true);
                    up_unit.set_visible(true);
                    ping.set_text(&format!("{p:.0} ms"));
                    hint.set_text(if !status.is_empty() { status.to_string() } else if medium { format!("Tested {}. Click to test again", fmt(at, "%H:%M")) } else { "Click to test again".into() }.as_str());
                }
                None => {
                    down.set_text("--");
                    up.set_text("--");
                    down_unit.set_visible(false);
                    up_unit.set_visible(false);
                    ping.set_text("");
                    hint.set_text(if status.is_empty() { "Click to start a speed test" } else { status });
                }
            });
        })
    };
    show("");

    let click = gtk::GestureClick::new();
    {
        let (show, down, up, hint) = (show.clone(), down.clone(), up.clone(), hint.clone());
        click.connect_released(move |_, _, _, _| {
            if SPEED_RUNNING.with(|r| r.replace(true)) {
                return;
            }
            let (show, down, up, hint) = (show.clone(), down.clone(), up.clone(), hint.clone());
            glib::spawn_future_local(async move {
                hint.set_text("Measuring delay\u{2026}");
                let ping = gio::spawn_blocking(|| {
                    let mut times = Vec::new();
                    for i in 0..4 {
                        if let Some(t) = curl_number(&["-s", "-o", "/dev/null", "--max-time", "8", "-w", "%{time_connect}", "'https://speed.cloudflare.com/__down?bytes=0'"], None) {
                            if i > 0 {
                                times.push(t * 1000.0);
                            }
                        }
                    }
                    times.into_iter().fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.min(t))))
                })
                .await
                .ok()
                .flatten();
                let Some(ping) = ping else {
                    SPEED_RUNNING.with(|r| r.set(false));
                    show("Test failed. Click to retry");
                    return;
                };
                hint.set_text("Testing download\u{2026}");
                down.set_text("\u{2026}");
                let d = gio::spawn_blocking(|| curl_number(&["-s", "-o", "/dev/null", "--max-time", "8", "-w", "%{speed_download}", "'https://speed.cloudflare.com/__down?bytes=25000000'"], None)).await.ok().flatten();
                let Some(d) = d.filter(|d| *d > 0.0) else {
                    SPEED_RUNNING.with(|r| r.set(false));
                    show("Test failed. Click to retry");
                    return;
                };
                down.set_text(&mbps(d * 8.0 / 1e6));
                hint.set_text("Testing upload\u{2026}");
                up.set_text("\u{2026}");
                let u = gio::spawn_blocking(|| curl_number(&["-s", "-o", "/dev/null", "--max-time", "10", "-X", "POST", "-H", "'Content-Type: application/octet-stream'", "--data-binary", "@-", "-w", "%{speed_upload}", "'https://speed.cloudflare.com/__up'"], Some(8_000_000))).await.ok().flatten();
                let Some(u) = u.filter(|u| *u > 0.0) else {
                    SPEED_RUNNING.with(|r| r.set(false));
                    show("Test failed. Click to retry");
                    return;
                };
                SPEED.with(|r| *r.borrow_mut() = glib::DateTime::now_local().ok().map(|at| (d * 8.0 / 1e6, u * 8.0 / 1e6, ping, at)));
                SPEED_RUNNING.with(|r| r.set(false));
                show("");
            });
        });
    }
    root.add_controller(click);
    let update: Rc<dyn Fn()> = {
        let show = show.clone();
        Rc::new(move || {
            if !SPEED_RUNNING.with(Cell::get) {
                show("");
            }
        })
    };
    Content { root: root.upcast(), update, seconds: 60 }
}

/// The Weather widget: the city from Settings, the forecast from Open-Meteo (open-meteo.com, no account or key). Only the city
/// name goes to the geocoding service, then the coordinates it gave back go to the forecast service; every 20 minutes at most.
fn weather(medium: bool) -> Content {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 2);
    root.add_css_class("wd-pad");
    root.set_valign(gtk::Align::Center);
    let (place, big, sub) = (label("WEATHER", "wd-label"), label("\u{2026}", "wd-big"), label("", "wd-sub"));
    sub.set_wrap(true);
    let days = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    for w in [place.upcast_ref::<gtk::Widget>(), big.upcast_ref(), sub.upcast_ref()] {
        root.append(w);
    }
    if medium {
        root.append(&days);
    }
    let last: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    let busy = Rc::new(Cell::new(false));
    let update: Rc<dyn Fn()> = {
        let (place, big, sub, days, last, busy) = (place.clone(), big.clone(), sub.clone(), days.clone(), last.clone(), busy.clone());
        Rc::new(move || {
            let config = pear_core::Config::load();
            let city = config.weather_city.trim().to_string();
            if city.is_empty() {
                place.set_text("WEATHER");
                big.set_text("\u{2014}");
                sub.set_text("Set a city in Settings, Desktop & Stage.");
                return;
            }
            if busy.get() || last.get().is_some_and(|t| t.elapsed() < Duration::from_secs(20 * 60) && sub.text().len() > 0 && !sub.text().starts_with("Set a city")) {
                return;
            }
            busy.set(true);
            let fahrenheit = match config.weather_units.as_str() {
                "Metric" => false,
                "Imperial" => true,
                _ => std::env::var("LANG").unwrap_or_default().starts_with("en_US"),
            };
            let (place, big, sub, days, last, busy) = (place.clone(), big.clone(), sub.clone(), days.clone(), last.clone(), busy.clone());
            glib::spawn_future_local(async move {
                let report = gio::spawn_blocking(move || fetch_weather(&city, fahrenheit)).await.ok().flatten();
                busy.set(false);
                match report {
                    Some(r) => {
                        last.set(Some(Instant::now()));
                        place.set_text(&r.place.to_uppercase());
                        big.set_text(&format!("{} {:.0}\u{00B0}", weather_symbol(r.code, r.day), r.temp));
                        sub.set_text(&format!("{}  H:{:.0}\u{00B0} L:{:.0}\u{00B0}", weather_text(r.code), r.high, r.low));
                        while let Some(c) = days.first_child() {
                            days.remove(&c);
                        }
                        for (name, code, high, low) in r.next {
                            let col = gtk::Box::new(gtk::Orientation::Vertical, 1);
                            col.append(&label(&name, "wd-sub"));
                            col.append(&label(&weather_symbol(code, true).to_string(), "wd-mid"));
                            col.append(&label(&format!("{high:.0}\u{00B0} {low:.0}\u{00B0}"), "wd-sub"));
                            days.append(&col);
                        }
                    }
                    None => sub.set_text("The weather could not be loaded."),
                }
            });
        })
    };
    // a click refreshes it
    let click = gtk::GestureClick::new();
    {
        let (update, last) = (update.clone(), last.clone());
        click.connect_released(move |_, _, _, _| {
            last.set(None);
            update();
        });
    }
    root.add_controller(click);
    update();
    Content { root: root.upcast(), update, seconds: 30 }
}

struct Report {
    place: String,
    temp: f64,
    code: i64,
    day: bool,
    high: f64,
    low: f64,
    next: Vec<(String, i64, f64, f64)>,
}

fn curl_json(url: &str) -> Option<serde_json::Value> {
    let out = std::process::Command::new("curl").args(["-s", "--max-time", "15", "-A", "PearUI", url]).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

fn fetch_weather(city: &str, fahrenheit: bool) -> Option<Report> {
    let encoded: String = city.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let geo = curl_json(&format!("https://geocoding-api.open-meteo.com/v1/search?count=1&format=json&name={encoded}"))?;
    let first = geo.get("results")?.get(0)?;
    let (name, lat, lon) = (first.get("name")?.as_str()?.to_string(), first.get("latitude")?.as_f64()?, first.get("longitude")?.as_f64()?);
    let unit = if fahrenheit { "fahrenheit" } else { "celsius" };
    let f = curl_json(&format!(
        "https://api.open-meteo.com/v1/forecast?timezone=auto&forecast_days=4&current=temperature_2m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&temperature_unit={unit}&latitude={lat:.4}&longitude={lon:.4}"
    ))?;
    let cur = f.get("current")?;
    let daily = f.get("daily")?;
    let times = daily.get("time")?.as_array()?;
    let (codes, highs, lows) = (daily.get("weather_code")?.as_array()?, daily.get("temperature_2m_max")?.as_array()?, daily.get("temperature_2m_min")?.as_array()?);
    let mut next = Vec::new();
    for i in 1..times.len().min(4) {
        let date = times[i].as_str().unwrap_or("");
        let weekday = glib::DateTime::from_iso8601(&format!("{date}T12:00:00Z"), None).ok().map(|d| fmt(&d, "%a")).unwrap_or_default();
        next.push((weekday, codes[i].as_i64().unwrap_or(3), highs[i].as_f64().unwrap_or(0.0), lows[i].as_f64().unwrap_or(0.0)));
    }
    Some(Report {
        place: name,
        temp: cur.get("temperature_2m")?.as_f64()?,
        code: cur.get("weather_code")?.as_i64()?,
        day: cur.get("is_day").and_then(|v| v.as_i64()).unwrap_or(1) == 1,
        high: highs.first()?.as_f64()?,
        low: lows.first()?.as_f64()?,
        next,
    })
}

fn weather_symbol(code: i64, day: bool) -> char {
    match code {
        0 => if day { '\u{2600}' } else { '\u{263E}' },
        1 | 2 => '\u{26C5}',
        3 => '\u{2601}',
        45 | 48 => '\u{1F32B}',
        51..=57 => '\u{1F326}',
        61..=67 | 80..=82 => '\u{1F327}',
        71..=77 | 85 | 86 => '\u{2744}',
        95..=99 => '\u{26C8}',
        _ => '\u{2601}',
    }
}

fn weather_text(code: i64) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95..=99 => "Thunderstorm",
        _ => "Cloudy",
    }
}

fn content_for(kind: &str, medium: bool) -> Content {
    match kind {
        "Weather" => weather(medium),
        "Year" => year(medium),
        "Network" => network(medium),
        "SpeedTest" => speed_test(medium),
        "Calendar" => calendar(medium),
        "Date" => date(medium),
        "Battery" => battery(medium),
        "Stats" => stats(medium),
        "Storage" => storage(medium),
        "Uptime" => uptime(medium),
        _ => clock(medium),
    }
}

// ---------------------------------------------------------------- the host

/// All the widgets live in ONE window that covers the screen (on the layer between the wallpaper and the windows) and only
/// the cards take the pointer, so dragging is smooth: the pointer position is the same in every event, whatever the card does.
struct Live {
    p: Placement,
    card: gtk::Widget,
    update: Rc<dyn Fn()>,
    seconds: u32,
    /// Where the card is in the window (kept here: it is also what the pointer is tested against).
    pos: Cell<(f64, f64)>,
}

struct Host {
    window: gtk::ApplicationWindow,
    fixed: gtk::Fixed,
    live: RefCell<Vec<Rc<Live>>>,
    enabled: Cell<bool>,
    seen: RefCell<String>,
    tick: Cell<u32>,
    /// The card being dragged, where it was when the press began, and whether the pointer has really moved.
    drag: RefCell<Option<(Rc<Live>, (f64, f64), bool)>>,
}

fn screen() -> (f64, f64) {
    gdk::Display::default()
        .and_then(|d| d.monitors().item(0))
        .and_then(|m| m.downcast::<gdk::Monitor>().ok())
        .map(|m| (m.geometry().width() as f64, m.geometry().height() as f64))
        .unwrap_or((1366.0, 768.0))
}

fn snap(v: f64) -> f64 {
    (v / GRID).round() * GRID
}

/// The first free spot, from the top right corner down, then the next column to the left.
fn free_spot(size: (i32, i32), taken: &[(f64, f64, f64, f64)]) -> (f64, f64) {
    let (sw, sh) = screen();
    let (w, h) = (size.0 as f64, size.1 as f64);
    let mut x = sw - MARGIN - w;
    while x >= MARGIN {
        let mut y = 44.0;
        while y + h <= sh - 110.0 {
            let clash = taken.iter().any(|&(tx, ty, tw, th)| x < tx + tw + 8.0 && tx < x + w + 8.0 && y < ty + th + 8.0 && ty < y + h + 8.0);
            if !clash {
                return (x, y);
            }
            y += GRID * 2.0;
        }
        x -= w + MARGIN;
    }
    (MARGIN, 44.0)
}

impl Host {
    fn pixel_pos(p: &Placement) -> (f64, f64) {
        let (sw, sh) = screen();
        let (w, h) = widgets::size_of(&p.size);
        ((p.x * sw).clamp(0.0, (sw - w as f64).max(0.0)), (p.y * sh).clamp(28.0, (sh - h as f64).max(28.0)))
    }

    fn rect_of(l: &Live) -> (f64, f64, f64, f64) {
        let (x, y) = Self::pixel_pos(&l.p);
        let (w, h) = widgets::size_of(&l.p.size);
        (x, y, w as f64, h as f64)
    }

    /// Only the cards take the pointer: everywhere else it goes on through to what is behind the widgets.
    fn update_input_region(&self) {
        let Some(surface) = self.window.surface() else { return };
        let region = gtk::cairo::Region::create();
        for l in self.live.borrow().iter() {
            let (x, y) = l.pos.get();
            let (w, h) = widgets::size_of(&l.p.size);
            let _ = region.union_rectangle(&gtk::cairo::RectangleInt::new(x as i32, y as i32, w, h));
        }
        surface.set_input_region(&region);
    }

    fn save(&self) {
        let (sw, sh) = screen();
        let items: Vec<Placement> = self
            .live
            .borrow()
            .iter()
            .map(|l| {
                let (x, y) = l.pos.get();
                let mut p = l.p.clone();
                p.x = x / sw;
                p.y = y / sh;
                p
            })
            .collect();
        widgets::save(&items);
        *self.seen.borrow_mut() = widgets::to_text(&items);
    }

    fn close_all(&self) {
        for l in self.live.borrow_mut().drain(..) {
            self.fixed.remove(&l.card);
        }
        self.window.set_visible(false);
    }

    /// Makes what is on the screen match the list (and Settings' switch).
    fn sync(self: &Rc<Self>) {
        if !self.enabled.get() {
            self.close_all();
            return;
        }
        if self.drag.borrow().as_ref().is_some_and(|d| d.2) {
            return; // being dragged: the list is saved when it is let go
        }
        let wanted = widgets::load();
        let text = widgets::to_text(&wanted);
        if *self.seen.borrow() == text && !self.live.borrow().is_empty() {
            return;
        }
        *self.seen.borrow_mut() = text;
        // gone or changed (another size): out
        self.live.borrow_mut().retain(|l| {
            let keep = wanted.iter().any(|w| w.id == l.p.id && w.kind == l.p.kind && w.size == l.p.size);
            if !keep {
                self.fixed.remove(&l.card);
            }
            keep
        });
        let mut changed = false;
        for mut p in wanted {
            let existing = self.live.borrow().iter().find(|l| l.p.id == p.id).cloned();
            if let Some(l) = existing {
                if l.p.x != p.x || l.p.y != p.y {
                    let (x, y) = Self::pixel_pos(&p);
                    self.fixed.move_(&l.card, x, y);
                    l.pos.set((x, y));
                }
                continue;
            }
            // a new widget: the first free spot
            if p.x < 0.0 || p.y < 0.0 {
                let taken: Vec<(f64, f64, f64, f64)> = self.live.borrow().iter().map(|l| Self::rect_of(l)).collect();
                let (x, y) = free_spot(widgets::size_of(&p.size), &taken);
                let (sw, sh) = screen();
                p.x = x / sw;
                p.y = y / sh;
                changed = true;
            }
            let live = self.open(p);
            self.live.borrow_mut().push(live);
        }
        if changed {
            self.save();
        }
        self.window.set_visible(!self.live.borrow().is_empty());
        self.update_input_region();
    }

    fn open(self: &Rc<Self>, p: Placement) -> Rc<Live> {
        let (w, h) = widgets::size_of(&p.size);
        let (x, y) = Self::pixel_pos(&p);
        let content = content_for(&p.kind, p.size == "Medium");
        // Every widget is exactly the standard size of its kind: the content is clipped to it and never makes the card bigger.
        let frame = gtk::ScrolledWindow::new();
        frame.set_policy(gtk::PolicyType::External, gtk::PolicyType::External);
        frame.set_propagate_natural_width(false);
        frame.set_propagate_natural_height(false);
        frame.set_size_request(w, h);
        frame.set_child(Some(&content.root));
        let no_scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        no_scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
        no_scroll.connect_scroll(|_, _, _| glib::Propagation::Stop);
        frame.add_controller(no_scroll);
        let glass = gtk::Overlay::new();
        glass.set_child(Some(&pear_ui::frost_area(22.0)));
        glass.add_overlay(&frame);
        glass.set_measure_overlay(&frame, true);
        glass.set_size_request(w, h);
        glass.set_halign(gtk::Align::Start);
        glass.set_valign(gtk::Align::Start);
        self.fixed.put(&glass, x, y);

        let live = Rc::new(Live { p, card: glass.clone().upcast(), update: content.update, seconds: content.seconds, pos: Cell::new((x, y)) });

        // right-click: size, remove
        let click = gtk::GestureClick::new();
        click.set_button(3);
        {
            let (l, host) = (Rc::clone(&live), Rc::clone(self));
            click.connect_pressed(move |g, _, x, y| {
                let popover = gtk::Popover::new();
                popover.add_css_class("wd-menu");
                popover.set_has_arrow(false);
                popover.set_parent(&l.card);
                popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
                let menu = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let mut rows: Vec<(&str, Box<dyn Fn()>)> = Vec::new();
                for size in ["Small", "Medium"] {
                    let (id, host) = (l.p.id.clone(), Rc::clone(&host));
                    rows.push((size, Box::new(move || {
                        host.save();
                        let mut items = widgets::load();
                        if let Some(it) = items.iter_mut().find(|i| i.id == id) {
                            it.size = size.to_string();
                        }
                        widgets::save(&items);
                        host.sync();
                    })));
                }
                let (id, host2) = (l.p.id.clone(), Rc::clone(&host));
                rows.push(("Remove Widget", Box::new(move || {
                    host2.save();
                    let mut items = widgets::load();
                    items.retain(|i| i.id != id);
                    widgets::save(&items);
                    host2.sync();
                })));
                for (text, run) in rows {
                    let pop = popover.clone();
                    menu.append(&pear_ui::menu_item(text, move || {
                        pop.popdown();
                        run();
                    }));
                }
                popover.set_child(Some(&menu));
                popover.popup();
                g.set_state(gtk::EventSequenceState::Claimed);
            });
        }
        glass.add_controller(click);
        live
    }

    /// The pointer pressed at (x, y) of the window: the card under it, if any, is what a drag would move.
    fn card_at(&self, x: f64, y: f64) -> Option<Rc<Live>> {
        self.live.borrow().iter().rev().find(|l| {
            let (cx, cy) = l.pos.get();
            let (w, h) = widgets::size_of(&l.p.size);
            x >= cx && y >= cy && x < cx + w as f64 && y < cy + h as f64
        }).cloned()
    }
}

fn main() -> glib::ExitCode {
    let Some(_lock) = pear_core::single_instance("widgets") else { return glib::ExitCode::SUCCESS };
    let app = gtk::Application::builder().application_id("org.pearui.widgets").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| pear_ui::install_css(CSS));
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("widget");
        window.init_layer_shell();
        window.set_namespace(Some("pear-widgets"));
        window.set_layer(Layer::Bottom);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true);
        }
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::None);
        let fixed = gtk::Fixed::new();
        window.set_child(Some(&fixed));

        let host = Rc::new(Host {
            window: window.clone(),
            fixed: fixed.clone(),
            live: RefCell::default(),
            enabled: Cell::new(false),
            seen: RefCell::default(),
            tick: Cell::new(0),
            drag: RefCell::new(None),
        });

        // Drag to move: the gesture is on the window (whose coordinates never change), not on the card.
        let drag = gtk::GestureDrag::new();
        drag.set_button(1);
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        {
            let h = Rc::clone(&host);
            drag.connect_drag_begin(move |_, x, y| {
                *h.drag.borrow_mut() = h.card_at(x, y).map(|l| {
                    let at = l.pos.get();
                    (l, at, false)
                });
            });
            let h = Rc::clone(&host);
            drag.connect_drag_update(move |g, dx, dy| {
                let mut state = h.drag.borrow_mut();
                let Some((live, (sx, sy), moved)) = state.as_mut() else { return };
                if !*moved && dx * dx + dy * dy < 25.0 {
                    return; // still a click
                }
                if !*moved {
                    *moved = true;
                    g.set_state(gtk::EventSequenceState::Claimed); // the card's own clicks (Speed Test, Weather) stand down
                }
                let (sw, sh) = screen();
                let (w, hgt) = widgets::size_of(&live.p.size);
                let (x, y) = ((*sx + dx).clamp(0.0, sw - w as f64), (*sy + dy).clamp(28.0, sh - hgt as f64));
                h.fixed.move_(&live.card, x, y);
                live.pos.set((x, y));
            });
            let h = Rc::clone(&host);
            drag.connect_drag_end(move |_, _, _| {
                let finished = h.drag.borrow_mut().take();
                if let Some((live, _, true)) = finished {
                    let (x, y) = live.pos.get();
                    h.fixed.move_(&live.card, snap(x), snap(y));
                    live.pos.set((snap(x), snap(y)));
                    h.save();
                    h.update_input_region();
                }
            });
        }
        window.add_controller(drag);
        {
            let h = Rc::clone(&host);
            window.connect_map(move |_| h.update_input_region());
        }

        {
            let host = Rc::clone(&host);
            pear_ui::watch_config(move |config| {
                let hex = pear_core::accent_hex(&config.accent);
                if let Ok(c) = gdk::RGBA::parse(hex) {
                    ACCENT.with(|a| *a.borrow_mut() = (c.red() as f64, c.green() as f64, c.blue() as f64));
                }
                host.enabled.set(config.widgets_enabled);
                host.sync();
            });
        }
        // the list changes (Settings) and the contents tick
        {
            let sync_host = Rc::clone(&host);
            glib::timeout_add_local(Duration::from_millis(500), move || {
                sync_host.sync();
                glib::ControlFlow::Continue
            });
            let tick_host = Rc::clone(&host);
            glib::timeout_add_local(Duration::from_secs(1), move || {
                let t = tick_host.tick.get() + 1;
                tick_host.tick.set(t);
                for l in tick_host.live.borrow().iter() {
                    // Efficiency mode: system stats every 10 seconds instead of every 2.
                    let every = if pear_core::efficiency::active() { l.seconds.max(1) * 5 } else { l.seconds.max(1) };
                    if t % every == 0 {
                        (l.update)();
                    }
                }
                glib::ControlFlow::Continue
            });
        }
        std::mem::forget(host);
    });
    let _hold = app.hold();
    app.run_with_args::<&str>(&[])
}
