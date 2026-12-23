//! pear-activity: Activity Monitor, after the Windows build's. Every process with its CPU, memory, energy, disk and
//! network use, a live graph under the list, a search box, and buttons to quit or look at the selected process.
//! Ctrl+Shift+Esc opens it (in place of a task manager).
//!
//! What Linux does not tell an ordinary program is left out rather than invented: per-process network traffic needs
//! a packet trace, so the Network tab shows each process's connections and the traffic of the whole machine. "Energy
//! impact" is an estimate from CPU and disk use, as in the Windows build.

mod procs;

use std::{cell::RefCell, collections::{HashMap, VecDeque}, path::PathBuf, rc::Rc, time::{Duration, Instant}};

use gtk4::{self as gtk, gio, glib, prelude::*};
use procs::Proc;

const CSS: &str = "
window.activity { background: transparent; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; font-size: 13px; color: @pear_text; }
.am-title { font-size: 14px; font-weight: 600; }
.am-sub { font-size: 11.5px; opacity: 0.6; }
.am-seg { background: alpha(@pear_text, 0.08); border-radius: 8px; padding: 2px; }
button.am-pill { background: none; border: none; box-shadow: none; outline: none; border-radius: 6px; padding: 3px 11px; min-height: 0; min-width: 0; font-size: 12.5px; color: @pear_text; }
button.am-pill.on { background: alpha(@pear_text, 0.20); font-weight: 600; }
button.am-tool { background: none; border: none; box-shadow: none; outline: none; border-radius: 6px; min-width: 30px; min-height: 28px; padding: 0; color: @pear_text; }
button.am-tool:hover { background: alpha(@pear_text, 0.13); }
entry.am-search { background: alpha(@pear_text, 0.10); border: none; box-shadow: none; outline: none; border-radius: 6px; min-height: 26px; padding: 0 8px; font-size: 12px; color: @pear_text; }
button.am-head { background: none; border: none; box-shadow: none; outline: none; border-radius: 0; border-bottom: 1px solid alpha(@pear_text, 0.15); padding: 0 14px 0 0; min-height: 26px; font-size: 11.5px; font-weight: 600; color: @pear_text; }
button.am-head.first { padding-left: 14px; }
list.am-list { background: none; }
list.am-list row { padding: 0; }
list.am-list row.alt { background: alpha(@pear_text, 0.045); }
list.am-list row:selected { background: alpha(@pear_accent, 0.6); color: white; }
.am-cell { font-size: 12.5px; }
.am-bottom { border-top: 1px solid alpha(@pear_text, 0.15); }
.am-graph-title { font-size: 10.5px; font-weight: 600; opacity: 0.7; }
.am-key { font-size: 12px; opacity: 0.75; }
.am-val { font-size: 12px; font-weight: 600; }
.am-val.red { color: #FF5F57; }
.am-val.blue { color: #4FA3FF; }
window.am-dialog { background: @pear_window; }
";

const RED: (f64, f64, f64) = (1.0, 0.373, 0.341);
const BLUE: (f64, f64, f64) = (0.31, 0.64, 1.0);
const GREEN: (f64, f64, f64) = (0.196, 0.843, 0.294);
const ORANGE: (f64, f64, f64) = (1.0, 0.624, 0.039);

const POINTS: usize = 90;
const NAME_MIN: i32 = 200;

/// The tabs: their name, and the columns (title, width) after the process name.
const TABS: [(&str, &[(&str, i32)]); 6] = [
    ("CPU", &[("% CPU", 80), ("CPU Time", 100), ("Threads", 80), ("Handles", 80), ("PID", 70)]),
    ("GPU", &[("% GPU", 80), ("GPU Memory", 110), ("Shared GPU Memory", 150), ("Engine", 110), ("PID", 70)]),
    ("Memory", &[("Memory", 100), ("Real Mem", 100), ("Commit", 100), ("Threads", 80), ("PID", 70)]),
    ("Energy", &[("Energy Impact", 110), ("Avg Energy Impact", 130), ("Threads", 80), ("PID", 70)]),
    ("Disk", &[("Bytes Written", 110), ("Bytes Read", 110), ("Writes", 90), ("Reads", 90), ("PID", 70)]),
    ("Network", &[("Connections", 100), ("Listening Ports", 120), ("PID", 70)]),
];

fn bytes(b: i64) -> String {
    let units = ["bytes", "KB", "MB", "GB", "TB"];
    let (mut v, mut u) = (b as f64, 0);
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 { format!("{} bytes", num(b)) } else if v >= 100.0 { format!("{v:.0} {}", units[u]) } else { format!("{v:.1} {}", units[u]) }
}

fn num(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn cpu_time(ticks: u64) -> String {
    let cs = ticks; // hundredths of a second
    format!("{}:{:02}:{:02}.{:02}", cs / 360000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

/// One process in the list: the numbers, and the widgets that show them.
struct RowW {
    row: gtk::ListBoxRow,
    cells: Vec<gtk::Label>,
    name: gtk::Label,
    p: Proc,
    cpu: f64,
    energy: f64,
    energy_avg: f64,
}

fn text(tab: usize, col: usize, r: &RowW) -> String {
    let p = &r.p;
    match (tab, col) {
        (0, 0) => format!("{:.1}", r.cpu),
        (0, 1) => cpu_time(p.ticks),
        (0, 2) | (2, 3) | (3, 2) => num(p.threads),
        (0, 3) => num(p.handles),
        (1, 0) => "0.0".into(),
        (1, 1) | (1, 2) => bytes(0),
        (1, 3) => String::new(),
        (2, 0) => bytes(p.mem),
        (2, 1) => bytes(p.real_mem),
        (2, 2) => bytes(p.commit),
        (3, 0) => format!("{:.1}", r.energy),
        (3, 1) => format!("{:.1}", r.energy_avg),
        (4, 0) => bytes(p.write_bytes),
        (4, 1) => bytes(p.read_bytes),
        (4, 2) => num(p.write_ops),
        (4, 3) => num(p.read_ops),
        (5, 0) => num(p.established),
        (5, 1) => num(p.listening),
        _ => p.pid.to_string(), // the PID column ends every tab
    }
}

fn key(tab: usize, col: usize, r: &RowW) -> f64 {
    let p = &r.p;
    match (tab, col) {
        (0, 0) => r.cpu,
        (0, 1) => p.ticks as f64,
        (0, 2) | (2, 3) | (3, 2) => p.threads as f64,
        (0, 3) => p.handles as f64,
        (2, 0) => p.mem as f64,
        (2, 1) => p.real_mem as f64,
        (2, 2) => p.commit as f64,
        (3, 0) => r.energy,
        (3, 1) => r.energy_avg,
        (4, 0) => p.write_bytes as f64,
        (4, 1) => p.read_bytes as f64,
        (4, 2) => p.write_ops as f64,
        (4, 3) => p.read_ops as f64,
        (5, 0) => p.established as f64,
        (5, 1) => p.listening as f64,
        (1, 0..=3) => 0.0,
        _ => p.pid as f64,
    }
}

struct Mon {
    window: gtk::ApplicationWindow,
    list: gtk::ListBox,
    header: gtk::Box,
    search: gtk::Entry,
    pills: Vec<gtk::Button>,
    graph: gtk::DrawingArea,
    graph_title: gtk::Label,
    left: gtk::Box,
    right: gtk::Box,
    rows: HashMap<i32, RowW>,
    icons: HashMap<String, gio::Icon>,
    tab: usize,
    sort_col: i32, // -1: the name
    desc: bool,
    prev: HashMap<i32, (u64, i64, i64)>,
    prev_at: Option<Instant>,
    prev_cpu: procs::CpuTimes,
    prev_net: procs::NetTotals,
    cpu_user: f64,
    cpu_system: f64,
    cpu_idle: f64,
    net_in_rate: f64,
    net_out_rate: f64,
    disk_read_rate: f64,
    disk_write_rate: f64,
    disk_read: i64,
    disk_written: i64,
    energy_sum: f64,
    mem: procs::MemInfo,
    net: procs::NetTotals,
    gpu: procs::Gpu,
    threads_total: i64,
    series: Vec<VecDeque<f64>>,
    colors: Vec<(f64, f64, f64)>,
    fixed_max: f64,
}

type Shared = Rc<RefCell<Mon>>;

fn label(t: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(t));
    l.set_xalign(0.0);
    l
}

fn icon_for(m: &Mon, p: &Proc) -> gtk::Image {
    let icon = m.icons.get(&p.exe.to_lowercase()).or_else(|| m.icons.get(&p.name.to_lowercase())).cloned();
    pear_ui::plain_icon(icon, "application-x-executable", 16)
}

fn make_row(m: &Mon, p: &Proc) -> RowW {
    let row = gtk::ListBoxRow::new();
    row.set_widget_name(&p.pid.to_string());
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    line.set_height_request(26);
    let namebox = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    namebox.set_hexpand(true);
    namebox.set_width_request(NAME_MIN);
    namebox.set_margin_start(14);
    namebox.append(&icon_for(m, p));
    let name = label(&p.name);
    name.add_css_class("am-cell");
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_hexpand(true);
    namebox.append(&name);
    line.append(&namebox);
    let mut cells = Vec::new();
    for _ in 0..5 {
        let c = gtk::Label::new(None);
        c.add_css_class("am-cell");
        c.set_xalign(1.0);
        c.set_margin_end(14);
        line.append(&c);
        cells.push(c);
    }
    for (i, c) in cells.iter().enumerate() {
        match TABS[m.tab].1.get(i) {
            Some((_, w)) => c.set_width_request(*w - 14),
            None => c.set_visible(false),
        }
    }
    row.set_child(Some(&line));
    RowW { row, cells, name, p: p.clone(), cpu: 0.0, energy: 0.0, energy_avg: 0.0 }
}

// ---------------------------------------------------------------- the tabs and the list

fn select_tab(s: &Shared, tab: usize) {
    {
        let mut m = s.borrow_mut();
        m.tab = tab;
        m.sort_col = 0;
        m.desc = true;
        for (i, b) in m.pills.iter().enumerate() {
            if i == tab { b.add_css_class("on") } else { b.remove_css_class("on") }
        }
        let (title, fixed, colors): (&str, f64, Vec<_>) = match tab {
            0 => ("CPU LOAD", 100.0, vec![RED, BLUE]),
            1 => ("GPU LOAD", 100.0, vec![ORANGE]),
            2 => ("MEMORY PRESSURE", 100.0, vec![GREEN]),
            3 => ("ENERGY IMPACT", 0.0, vec![GREEN]),
            4 => ("I/O PER SECOND", 0.0, vec![BLUE, RED]),
            _ => ("DATA PER SECOND", 0.0, vec![BLUE, RED]),
        };
        m.graph_title.set_text(title);
        m.fixed_max = fixed;
        m.series = colors.iter().map(|_| VecDeque::new()).collect();
        m.colors = colors;
        m.graph.queue_draw();
    }
    relayout(s);
    refresh_rows(s);
}

/// The columns of the current tab: widths in the header and in every row.
fn relayout(s: &Shared) {
    let m = s.borrow();
    let cols = TABS[m.tab].1;
    for r in m.rows.values() {
        for (i, c) in r.cells.iter().enumerate() {
            match cols.get(i) {
                Some((_, w)) => {
                    c.set_visible(true);
                    c.set_width_request(*w - 14);
                }
                None => c.set_visible(false),
            }
        }
    }
    while let Some(child) = m.header.first_child() {
        m.header.remove(&child);
    }
    let mut heads: Vec<(String, i32, i32)> = vec![("Process Name".into(), -1, -1)];
    heads.extend(cols.iter().enumerate().map(|(i, (t, w))| (t.to_string(), i as i32, *w)));
    let sc = Rc::clone(s);
    for (title, col, width) in heads {
        let arrow = if m.sort_col == col { if m.desc { "  \u{25BE}" } else { "  \u{25B4}" } } else { "" };
        let l = gtk::Label::new(Some(&format!("{title}{arrow}")));
        l.set_xalign(if col < 0 { 0.0 } else { 1.0 });
        let b = gtk::Button::new();
        b.set_child(Some(&l));
        b.add_css_class("am-head");
        b.set_focusable(false);
        if col < 0 {
            b.add_css_class("first");
            b.set_hexpand(true);
            b.set_width_request(NAME_MIN);
        } else {
            b.set_width_request(width);
        }
        let s2 = Rc::clone(&sc);
        b.connect_clicked(move |_| {
            {
                let mut m = s2.borrow_mut();
                if m.sort_col == col {
                    m.desc = !m.desc;
                } else {
                    m.sort_col = col;
                    m.desc = col >= 0;
                }
            }
            relayout(&s2);
            let list = s2.borrow().list.clone();
            list.invalidate_sort();
        });
        m.header.append(&b);
    }
}

fn refresh_rows(s: &Shared) {
    {
        let m = s.borrow();
        let tab = m.tab;
        let ncols = TABS[tab].1.len();
        for r in m.rows.values() {
            for i in 0..ncols {
                r.cells[i].set_text(&text(tab, i, r));
            }
        }
    }
    let list = s.borrow().list.clone();
    list.invalidate_sort();
    list.invalidate_filter();
    update_bottom(s);
}

fn kv(panel: &gtk::Box, rows: &[(&str, String, &str)]) {
    while let Some(c) = panel.first_child() {
        panel.remove(&c);
    }
    panel.set_valign(gtk::Align::Center);
    for (k, v, color) in rows {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        line.set_margin_start(6);
        line.set_margin_end(6);
        line.set_margin_top(2);
        line.set_margin_bottom(2);
        let kl = label(k);
        kl.add_css_class("am-key");
        kl.set_hexpand(true);
        let vl = gtk::Label::new(Some(v));
        vl.add_css_class("am-val");
        if !color.is_empty() {
            vl.add_css_class(color);
        }
        vl.set_xalign(1.0);
        line.append(&kl);
        line.append(&vl);
        panel.append(&line);
    }
}

fn update_bottom(s: &Shared) {
    let m = s.borrow();
    let pct = |v: f64| format!("{v:.2}%");
    let used = m.mem.total - m.mem.available;
    match TABS[m.tab].0 {
        "CPU" => {
            kv(&m.left, &[("System:", pct(m.cpu_system), "red"), ("User:", pct(m.cpu_user), "blue"), ("Idle:", pct(m.cpu_idle), "")]);
            kv(&m.right, &[("Threads:", num(m.threads_total), ""), ("Processes:", num(m.rows.len() as i64), "")]);
        }
        "GPU" => {
            if m.gpu.available {
                kv(&m.left, &[("GPU Load:", pct(m.gpu.load), ""), ("Dedicated Memory Used:", bytes(m.gpu.dedicated), "")]);
                kv(&m.right, &[("Shared Memory Used:", bytes(m.gpu.shared), "")]);
            } else {
                kv(&m.left, &[("GPU Load:", "Not available".into(), "")]);
                kv(&m.right, &[]);
            }
        }
        "Memory" => {
            kv(&m.left, &[("Physical Memory:", bytes(m.mem.total), ""), ("Memory Used:", bytes(used), ""), ("Cached Files:", bytes(m.mem.cached), "")]);
            kv(&m.right, &[("Committed:", bytes(m.mem.committed), ""), ("Commit Limit:", bytes(m.mem.commit_limit), "")]);
        }
        "Energy" => {
            let (battery, ac) = procs::power();
            kv(&m.left, &[("Total Energy Impact:", format!("{:.1}", m.energy_sum), ""), ("Estimated from CPU and disk use", String::new(), "")]);
            kv(
                &m.right,
                &[
                    ("Battery:", battery.map(|b| format!("{b}%")).unwrap_or_else(|| "No battery".into()), ""),
                    ("Power Source:", if ac { "AC Power" } else { "Battery" }.into(), ""),
                ],
            );
        }
        "Disk" => {
            kv(&m.left, &[("Reads/sec:", bytes(m.disk_read_rate as i64), "blue"), ("Writes/sec:", bytes(m.disk_write_rate as i64), "red")]);
            kv(&m.right, &[("Data read:", bytes(m.disk_read), ""), ("Data written:", bytes(m.disk_written), "")]);
        }
        _ => {
            kv(&m.left, &[("Packets in:", num(m.net.packets_in), ""), ("Packets out:", num(m.net.packets_out), "red")]);
            kv(
                &m.right,
                &[
                    ("Data received:", bytes(m.net.bytes_in), ""),
                    ("Data sent:", bytes(m.net.bytes_out), ""),
                    ("Data received/sec:", bytes(m.net_in_rate as i64), "blue"),
                    ("Data sent/sec:", bytes(m.net_out_rate as i64), "red"),
                ],
            );
        }
    }
}

// ---------------------------------------------------------------- sampling

fn tick(s: &Shared) {
    let list_of = procs::processes();
    let cpu = procs::cpu_times();
    let mem = procs::memory();
    let net = procs::network();
    let gpu = procs::gpu();
    let now = Instant::now();
    {
        let mut guard = s.borrow_mut();
        let m = &mut *guard;
        let dt = m.prev_at.map(|t| now.duration_since(t).as_secs_f64().max(0.2));
        let mut seen = std::collections::HashSet::new();
        let (mut read_rate, mut write_rate, mut energy_sum, mut threads) = (0.0, 0.0, 0.0, 0);
        for p in &list_of {
            seen.insert(p.pid);
            threads += p.threads;
            if !m.rows.contains_key(&p.pid) {
                let r = make_row(m, p);
                m.list.append(&r.row);
                m.rows.insert(p.pid, r);
            }
            let old = m.prev.get(&p.pid).copied();
            let r = m.rows.get_mut(&p.pid).expect("added above");
            r.p = p.clone();
            r.name.set_text(&p.name);
            if let (Some(dt), Some((ticks, rb, wb))) = (dt, old) {
                r.cpu = (p.ticks.saturating_sub(ticks)) as f64 / (dt * 100.0) * 100.0;
                let rr = (p.read_bytes - rb).max(0) as f64 / dt;
                let wr = (p.write_bytes - wb).max(0) as f64 / dt;
                read_rate += rr;
                write_rate += wr;
                r.energy = r.cpu + (rr + wr) / (1024.0 * 1024.0) * 1.5;
                r.energy_avg = r.energy_avg * 0.9 + r.energy * 0.1;
                energy_sum += r.energy;
            }
        }
        let gone: Vec<i32> = m.rows.keys().filter(|k| !seen.contains(k)).copied().collect();
        for pid in gone {
            if let Some(r) = m.rows.remove(&pid) {
                m.list.remove(&r.row);
            }
        }
        m.threads_total = threads;
        m.mem = mem;
        m.net = net;
        m.gpu = gpu;
        if let Some(dt) = dt {
            let total = (cpu.user + cpu.system + cpu.idle).saturating_sub(m.prev_cpu.user + m.prev_cpu.system + m.prev_cpu.idle);
            if total > 0 {
                let t = total as f64;
                m.cpu_user = 100.0 * cpu.user.saturating_sub(m.prev_cpu.user) as f64 / t;
                m.cpu_system = 100.0 * cpu.system.saturating_sub(m.prev_cpu.system) as f64 / t;
                m.cpu_idle = 100.0 * cpu.idle.saturating_sub(m.prev_cpu.idle) as f64 / t;
            }
            m.net_in_rate = (net.bytes_in - m.prev_net.bytes_in).max(0) as f64 / dt;
            m.net_out_rate = (net.bytes_out - m.prev_net.bytes_out).max(0) as f64 / dt;
            m.disk_read_rate = read_rate;
            m.disk_write_rate = write_rate;
            m.disk_read += (read_rate * dt) as i64;
            m.disk_written += (write_rate * dt) as i64;
            m.energy_sum = energy_sum;
            let used = 100.0 * (mem.total - mem.available) as f64 / mem.total.max(1) as f64;
            let values: Vec<f64> = match m.tab {
                0 => vec![m.cpu_system, m.cpu_user],
                1 => vec![m.gpu.load],
                2 => vec![used],
                3 => vec![m.energy_sum],
                4 => vec![m.disk_read_rate, m.disk_write_rate],
                _ => vec![m.net_in_rate, m.net_out_rate],
            };
            for (series, v) in m.series.iter_mut().zip(values) {
                series.push_back(v);
                if series.len() > POINTS {
                    series.pop_front();
                }
            }
            m.graph.queue_draw();
        }
        m.prev = list_of.iter().map(|p| (p.pid, (p.ticks, p.read_bytes, p.write_bytes))).collect();
        m.prev_at = Some(now);
        m.prev_cpu = cpu;
        m.prev_net = net;
    }
    refresh_rows(s);
}

// ---------------------------------------------------------------- actions

fn selected(s: &Shared) -> Option<Proc> {
    let m = s.borrow();
    let row = m.list.selected_row()?;
    let pid: i32 = row.widget_name().parse().ok()?;
    m.rows.get(&pid).map(|r| r.p.clone())
}

fn message(parent: &gtk::ApplicationWindow, text: &str) {
    let win = dialog(parent);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    body.set_margin_top(20);
    body.set_margin_bottom(20);
    body.set_margin_start(24);
    body.set_margin_end(24);
    let l = label(text);
    l.set_wrap(true);
    l.set_selectable(true);
    l.set_max_width_chars(60);
    body.append(&l);
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("suggested-action");
    ok.set_halign(gtk::Align::End);
    let w = win.clone();
    ok.connect_clicked(move |_| w.close());
    body.append(&ok);
    win.set_child(Some(&body));
    win.present();
}

fn dialog(parent: &gtk::ApplicationWindow) -> gtk::Window {
    let win = gtk::Window::new();
    win.set_transient_for(Some(parent));
    win.set_modal(true);
    win.set_title(Some("Activity Monitor"));
    win.set_resizable(false);
    win.set_decorated(false);
    win.add_css_class("activity");
    win.add_css_class("am-dialog");
    win
}

fn send(pid: i32, signal: &str) -> Result<(), String> {
    match std::process::Command::new("kill").arg(format!("-{signal}")).arg(pid.to_string()).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

fn quit_selected(s: &Shared) {
    let Some(p) = selected(s) else { return };
    let window = s.borrow().window.clone();
    if p.pid <= 1 {
        message(&window, "This is part of the system and cannot be quit.");
        return;
    }
    let win = dialog(&window);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    body.set_margin_top(22);
    body.set_margin_bottom(20);
    body.set_margin_start(24);
    body.set_margin_end(24);
    body.set_size_request(360, -1);
    let t = label("Are you sure you want to quit this process?");
    t.add_css_class("am-title");
    let n = label(&format!("\"{}\" (PID {})", p.name, p.pid));
    n.set_wrap(true);
    let hint = label("Force Quit ends it at once; any unsaved work in it is lost.");
    hint.add_css_class("am-sub");
    hint.set_wrap(true);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    buttons.set_margin_top(14);
    let cancel = gtk::Button::with_label("Cancel");
    let force = gtk::Button::with_label("Force Quit");
    let quit = gtk::Button::with_label("Quit");
    quit.add_css_class("suggested-action");
    for b in [&cancel, &force, &quit] {
        buttons.append(b);
    }
    for w in [t.upcast_ref::<gtk::Widget>(), n.upcast_ref(), hint.upcast_ref(), buttons.upcast_ref()] {
        body.append(w);
    }
    win.set_child(Some(&body));
    {
        let w = win.clone();
        cancel.connect_clicked(move |_| w.close());
    }
    for (button, signal) in [(&quit, "TERM"), (&force, "KILL")] {
        let (w, window, name) = (win.clone(), window.clone(), p.name.clone());
        let pid = p.pid;
        button.connect_clicked(move |_| {
            w.close();
            if let Err(e) = send(pid, signal) {
                message(&window, &format!("\"{name}\" could not be quit: {e}\n\nPrograms that belong to another user can only be quit by an administrator."));
            }
        });
    }
    win.present();
}

fn inspect_selected(s: &Shared) {
    let Some(p) = selected(s) else { return };
    let (window, cpu) = {
        let m = s.borrow();
        (m.window.clone(), m.rows.get(&p.pid).map(|r| r.cpu).unwrap_or(0.0))
    };
    let path = std::fs::read_link(format!("/proc/{}/exe", p.pid)).map(|p| p.display().to_string()).unwrap_or_default();
    let mut t = format!("{}\n\nProcess ID:  {}\n", p.name, p.pid);
    if !path.is_empty() {
        t.push_str(&format!("Path:  {path}\n"));
    }
    t.push_str(&format!("CPU:  {cpu:.1}%   (CPU time {})\n", cpu_time(p.ticks)));
    t.push_str(&format!("Memory:  {}   (resident {}, virtual {})\n", bytes(p.mem), bytes(p.real_mem), bytes(p.commit)));
    t.push_str(&format!("Threads:  {}     Handles:  {}\n", p.threads, p.handles));
    t.push_str(&format!("Disk:  {} read, {} written\n", bytes(p.read_bytes), bytes(p.write_bytes)));
    t.push_str(&format!("Network:  {} connections, {} listening ports", p.established, p.listening));
    message(&window, &t);
}

// ---------------------------------------------------------------- the window

fn build(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class("activity");
    window.set_title(Some("Activity Monitor"));
    window.set_default_size(1060, 560);
    window.set_decorated(false);

    let title = gtk::Box::new(gtk::Orientation::Vertical, 0);
    title.set_valign(gtk::Align::Center);
    title.set_margin_start(20);
    title.set_width_request(170);
    let t1 = label("Activity Monitor");
    t1.add_css_class("am-title");
    let t2 = label("All Processes");
    t2.add_css_class("am-sub");
    title.append(&t1);
    title.append(&t2);

    let tools = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    tools.set_valign(gtk::Align::Center);
    let quit_btn = gtk::Button::from_icon_name("process-stop-symbolic");
    quit_btn.set_tooltip_text(Some("Quit the selected process"));
    let info_btn = gtk::Button::from_icon_name("dialog-information-symbolic");
    info_btn.set_tooltip_text(Some("Show details of the selected process"));
    for b in [&quit_btn, &info_btn] {
        b.add_css_class("am-tool");
        b.set_focusable(false);
        tools.append(b);
    }

    let seg = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    seg.add_css_class("am-seg");
    seg.set_valign(gtk::Align::Center);
    seg.set_halign(gtk::Align::Center);
    seg.set_hexpand(true);
    let mut pills = Vec::new();
    for (name, _) in TABS {
        let b = gtk::Button::with_label(name);
        b.add_css_class("am-pill");
        b.set_focusable(false);
        seg.append(&b);
        pills.push(b);
    }

    let search = gtk::Entry::new();
    search.add_css_class("am-search");
    search.set_placeholder_text(Some("Search"));
    search.set_tooltip_text(Some("Search (Ctrl+F)"));
    search.set_width_request(170);
    search.set_valign(gtk::Align::Center);
    search.set_margin_end(14);

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    top.set_height_request(52);
    for w in [title.upcast_ref::<gtk::Widget>(), tools.upcast_ref(), seg.upcast_ref(), search.upcast_ref()] {
        top.append(w);
    }

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let list = gtk::ListBox::new();
    list.add_css_class("am-list");
    list.set_selection_mode(gtk::SelectionMode::Single);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_child(Some(&list));

    // the bottom panel: numbers left and right, the graph between
    let graph = gtk::DrawingArea::new();
    graph.set_vexpand(false);
    graph.set_hexpand(true);
    graph.set_content_height(80);
    let graph_title = gtk::Label::new(None);
    graph_title.add_css_class("am-graph-title");
    graph_title.set_margin_bottom(4);
    let middle = gtk::Box::new(gtk::Orientation::Vertical, 0);
    middle.set_margin_start(8);
    middle.set_margin_end(8);
    middle.set_hexpand(true);
    middle.append(&graph_title);
    middle.append(&graph);
    let left = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for side in [&left, &right] {
        side.set_hexpand(true);
        side.set_width_request(230);
    }
    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bottom.add_css_class("am-bottom");
    bottom.set_height_request(124);
    bottom.set_vexpand(false);
    middle.set_vexpand(false);
    bottom.set_margin_top(8);
    for w in [left.upcast_ref::<gtk::Widget>(), middle.upcast_ref(), right.upcast_ref()] {
        w.set_margin_top(8);
        w.set_margin_bottom(14);
        bottom.append(w);
    }
    middle.set_hexpand(true);
    middle.set_size_request(420, -1);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for w in [top.upcast_ref::<gtk::Widget>(), header.upcast_ref(), scroll.upcast_ref(), bottom.upcast_ref()] {
        root.append(w);
    }
    let glass = gtk::Overlay::new();
    glass.set_child(Some(&pear_ui::frost_window(0.0)));
    glass.add_overlay(&root);
    glass.set_measure_overlay(&root, true);
    window.set_child(Some(&glass));

    // icons by program name, from the installed applications
    let mut icons: HashMap<String, gio::Icon> = HashMap::new();
    for app_info in gio::AppInfo::all() {
        let Some(icon) = app_info.icon() else { continue };
        if let Some(exe) = app_info.executable().file_name().map(|n| n.to_string_lossy().to_lowercase()) {
            icons.entry(exe).or_insert_with(|| icon.clone());
        }
        if let Some(id) = app_info.id() {
            let id = id.trim_end_matches(".desktop").rsplit('.').next().unwrap_or("").to_lowercase();
            icons.entry(id).or_insert_with(|| icon.clone());
        }
    }

    let s: Shared = Rc::new(RefCell::new(Mon {
        window: window.clone(),
        list: list.clone(),
        header,
        search: search.clone(),
        pills,
        graph: graph.clone(),
        graph_title,
        left,
        right,
        rows: HashMap::new(),
        icons,
        tab: 0,
        sort_col: 0,
        desc: true,
        prev: HashMap::new(),
        prev_at: None,
        prev_cpu: Default::default(),
        prev_net: Default::default(),
        cpu_user: 0.0,
        cpu_system: 0.0,
        cpu_idle: 100.0,
        net_in_rate: 0.0,
        net_out_rate: 0.0,
        disk_read_rate: 0.0,
        disk_write_rate: 0.0,
        disk_read: 0,
        disk_written: 0,
        energy_sum: 0.0,
        mem: Default::default(),
        net: Default::default(),
        gpu: Default::default(),
        threads_total: 0,
        series: Vec::new(),
        colors: Vec::new(),
        fixed_max: 0.0,
    }));

    // sorting and searching
    {
        let s2 = Rc::clone(&s);
        list.set_sort_func(move |a, b| {
            let Ok(m) = s2.try_borrow() else { return gtk::Ordering::Equal };
            let (Some(ra), Some(rb)) = (a.widget_name().parse::<i32>().ok().and_then(|p| m.rows.get(&p)), b.widget_name().parse::<i32>().ok().and_then(|p| m.rows.get(&p))) else {
                return gtk::Ordering::Equal;
            };
            let by_name = ra.p.name.to_lowercase().cmp(&rb.p.name.to_lowercase());
            let mut o = if m.sort_col < 0 {
                by_name
            } else {
                let (x, y) = (key(m.tab, m.sort_col as usize, ra), key(m.tab, m.sort_col as usize, rb));
                x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal).then(by_name)
            };
            if m.desc {
                o = o.reverse();
            }
            o.into()
        });
        let s3 = Rc::clone(&s);
        list.set_filter_func(move |row| {
            let Ok(m) = s3.try_borrow() else { return true };
            let q = m.search.text().trim().to_lowercase();
            if q.is_empty() {
                return true;
            }
            let Some(r) = row.widget_name().parse::<i32>().ok().and_then(|p| m.rows.get(&p)) else { return true };
            r.p.name.to_lowercase().contains(&q) || r.p.pid.to_string() == q
        });
        let l = list.clone();
        search.connect_changed(move |_| l.invalidate_filter());
    }
    // the stripes: every other visible row
    {
        let l = list.clone();
        glib::timeout_add_local(Duration::from_millis(300), move || {
            let mut i = 0;
            let mut child = l.first_child();
            while let Some(c) = child {
                if c.is_child_visible() && c.is_mapped() && c.is::<gtk::ListBoxRow>() {
                    if i % 2 == 1 { c.add_css_class("alt") } else { c.remove_css_class("alt") }
                    i += 1;
                }
                child = c.next_sibling();
            }
            glib::ControlFlow::Continue
        });
    }

    // the graph
    {
        let s2 = Rc::clone(&s);
        graph.set_draw_func(move |_, cr, w, h| {
            let Ok(m) = s2.try_borrow() else { return };
            let (w, h) = (w as f64, h as f64);
            let (tr, tg, tb) = pear_ui::text_rgb();
            cr.set_source_rgba(tr, tg, tb, 0.15);
            cr.set_line_width(1.0);
            for i in 1..4 {
                let y = (h * i as f64 / 4.0).round() + 0.5;
                cr.move_to(0.0, y);
                cr.line_to(w, y);
                let _ = cr.stroke();
            }
            let max = if m.fixed_max > 0.0 {
                m.fixed_max
            } else {
                (m.series.iter().flat_map(|s| s.iter().copied()).fold(1.0_f64, f64::max)) * 1.15
            };
            for (series, (r, g, b)) in m.series.iter().zip(m.colors.iter()) {
                if series.len() < 2 {
                    continue;
                }
                cr.set_source_rgb(*r, *g, *b);
                cr.set_line_width(1.3);
                cr.set_line_join(gtk::cairo::LineJoin::Round);
                for (i, v) in series.iter().enumerate() {
                    let x = w - (series.len() - 1 - i) as f64 * w / (POINTS - 1) as f64;
                    let y = h - (v / max).min(1.0) * (h - 2.0) - 1.0;
                    if i == 0 { cr.move_to(x, y) } else { cr.line_to(x, y) }
                }
                let _ = cr.stroke();
            }
            cr.set_source_rgba(tr, tg, tb, 0.2);
            cr.rectangle(0.5, 0.5, w - 1.0, h - 1.0);
            let _ = cr.stroke();
        });
    }

    for (i, b) in s.borrow().pills.iter().enumerate() {
        let s2 = Rc::clone(&s);
        b.connect_clicked(move |_| select_tab(&s2, i));
    }
    {
        let s2 = Rc::clone(&s);
        quit_btn.connect_clicked(move |_| quit_selected(&s2));
        let s3 = Rc::clone(&s);
        info_btn.connect_clicked(move |_| inspect_selected(&s3));
    }

    // keys: Esc closes (unless typing in the search), Ctrl+F searches
    {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (w, entry) = (window.clone(), search.clone());
        keys.connect_key_pressed(move |_, key, _, state| {
            if key == gtk::gdk::Key::Escape && !entry.has_focus() {
                w.close();
                return glib::Propagation::Stop;
            }
            if (key == gtk::gdk::Key::f || key == gtk::gdk::Key::F) && state.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                entry.grab_focus();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add_controller(keys);
    }

    select_tab(&s, 0);
    tick(&s);
    {
        let s2 = Rc::clone(&s);
        glib::timeout_add_local(Duration::from_millis(1500), move || {
            tick(&s2);
            glib::ControlFlow::Continue
        });
    }
    window.present();
}

fn install_desktop_entry() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(apps) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))).map(|d| d.join("applications")) else { return };
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Activity Monitor\nComment=PearUI Activity Monitor\nExec={}\nIcon=utilities-system-monitor\nTerminal=false\nCategories=System;Monitor;\nStartupWMClass=org.pearui.activitymonitor\nKeywords=task manager;processes;cpu;memory;\n",
        exe.display()
    );
    let file = apps.join("org.pearui.activitymonitor.desktop");
    if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return;
    }
    let _ = std::fs::create_dir_all(&apps);
    let _ = std::fs::write(file, text);
}

fn main() -> glib::ExitCode {
    let Some(_lock) = pear_core::single_instance("activity") else {
        return glib::ExitCode::SUCCESS;
    };
    install_desktop_entry();
    let app = gtk::Application::builder().application_id("org.pearui.activitymonitor").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        pear_ui::install_css(CSS);
        pear_ui::watch_config(|_| {});
    });
    app.connect_activate(|app| {
        if app.windows().is_empty() {
            build(app);
        }
    });
    app.run_with_args::<&str>(&[])
}
