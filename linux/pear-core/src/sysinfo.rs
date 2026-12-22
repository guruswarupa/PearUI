//! The `info` command of PearUI Terminal: a system summary next to a pixel pear, in the style of
//! fastfetch and neofetch (the same fields as the Windows build: OS, Host, Kernel, Uptime, Apps, Shell,
//! Display, Desktop, Theme, Terminal, CPU, GPU, Memory, Disk, Battery, Network).
//!
//! Everything that reads the machine is split from the parts that turn text into fields, so the
//! parsers can be tested without a real machine.

use std::{fs, process::Command};

/// A used / total pair in GiB, drawn as a bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub used: f64,
    pub total: f64,
    pub note: String,
}

impl Usage {
    pub fn percent(&self) -> u32 {
        if self.total <= 0.0 { 0 } else { ((self.used / self.total) * 100.0).round().clamp(0.0, 100.0) as u32 }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub user: String,
    pub host: String,
    pub os: String,
    pub model: Option<String>,
    pub kernel: String,
    pub uptime: String,
    pub apps: Option<String>,
    pub shell: String,
    pub display: Option<String>,
    pub desktop: String,
    pub theme: String,
    pub terminal: String,
    pub cpu: String,
    pub gpu: Option<String>,
    pub memory: Option<Usage>,
    pub disk: Option<Usage>,
    pub battery: Option<(u32, String)>,
    pub network: Option<String>,
    /// Light theme: darker colours.
    pub light: bool,
    /// Terminal width in columns.
    pub width: usize,
}

// ---- parsers ----------------------------------------------------------------------------------

/// `PRETTY_NAME` from /etc/os-release.
pub fn os_name(os_release: &str) -> String {
    os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .unwrap_or_else(|| "Linux".into())
}

/// "11th Gen Intel(R) Core(TM) i5 @ 2.40GHz" and the thread count, from /proc/cpuinfo.
pub fn cpu(cpuinfo: &str) -> (String, usize) {
    let mut name = String::new();
    let mut threads = 0;
    for line in cpuinfo.lines() {
        if line.starts_with("processor") {
            threads += 1;
        }
        if name.is_empty() && (line.starts_with("model name") || line.starts_with("Hardware") || line.starts_with("cpu model")) {
            if let Some((_, v)) = line.split_once(':') {
                name = v.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
    }
    (if name.is_empty() { "Unknown CPU".into() } else { name }, threads)
}

/// Used and total memory in GiB from /proc/meminfo (used = total - available).
pub fn memory(meminfo: &str) -> Option<Usage> {
    let kb = |key: &str| -> Option<f64> {
        meminfo.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<f64>().ok())
    };
    let total = kb("MemTotal:")?;
    let avail = kb("MemAvailable:").or_else(|| kb("MemFree:"))?;
    let gib = 1024.0 * 1024.0;
    Some(Usage { used: (total - avail) / gib, total: total / gib, note: String::new() })
}

/// "3 hours, 15 mins" from seconds.
pub fn uptime_text(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    let part = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut parts = Vec::new();
    if d > 0 {
        parts.push(part(d, "day", "days"));
    }
    if h > 0 {
        parts.push(part(h, "hour", "hours"));
    }
    if m > 0 || parts.is_empty() {
        parts.push(part(m, "min", "mins"));
    }
    parts.join(", ")
}

/// The root filesystem from `df -B1 /` (second line: device size used avail pct mount).
pub fn disk(df: &str) -> Option<Usage> {
    let line = df.lines().nth(1)?;
    let f: Vec<&str> = line.split_whitespace().collect();
    if f.len() < 6 {
        return None;
    }
    let gib = 1024.0 * 1024.0 * 1024.0;
    Some(Usage { used: f[2].parse::<f64>().ok()? / gib, total: f[1].parse::<f64>().ok()? / gib, note: format!("({})", f[5]) })
}

/// Graphics adapters from `lspci -mm`, e.g. `Intel Corporation Iris Xe Graphics`. Several are joined by ", ".
pub fn gpus(lspci_mm: &str) -> Option<String> {
    let mut names: Vec<String> = Vec::new();
    for line in lspci_mm.lines() {
        let q: Vec<&str> = line.split('"').collect();
        // 0: slot, 1: class, 3: vendor, 5: device
        if q.len() < 6 {
            continue;
        }
        let class = q[1];
        if !(class.contains("VGA") || class.contains("3D controller") || class.contains("Display controller")) {
            continue;
        }
        let vendor = q[3].replace(" Corporation", "").replace(" Inc.", "").replace("Advanced Micro Devices, Inc. [AMD/ATI]", "AMD");
        let device = q[5];
        let device = device.rsplit_once('[').map(|(_, d)| d.trim_end_matches(']')).unwrap_or(device);
        names.push(format!("{} {}", vendor.trim(), device.trim()).trim().to_string());
    }
    names.dedup();
    if names.is_empty() { None } else { Some(names.join(", ")) }
}

/// The first non-loopback IPv4 address from `ip -4 -o addr`, with the interface name.
pub fn network(ip_out: &str) -> Option<(String, String)> {
    for line in ip_out.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 || f[1] == "lo" {
            continue;
        }
        let addr = f.iter().position(|x| *x == "inet").and_then(|i| f.get(i + 1))?;
        return Some((addr.split('/').next().unwrap_or(addr).to_string(), f[1].to_string()));
    }
    None
}

// ---- reading the machine ----------------------------------------------------------------------

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn installed_apps() -> Option<String> {
    let count = |program: &str, args: &[&str]| run(program, args).map(|o| o.lines().filter(|l| !l.trim().is_empty()).count());
    if let Some(n) = count("pacman", &["-Qq"]) {
        return Some(format!("{n} installed \x1b[90m(pacman)\x1b[0m"));
    }
    if let Some(n) = count("dpkg-query", &["-f", ".\n", "-W"]) {
        return Some(format!("{n} installed \x1b[90m(dpkg)\x1b[0m"));
    }
    if let Some(n) = count("rpm", &["-qa"]) {
        return Some(format!("{n} installed \x1b[90m(rpm)\x1b[0m"));
    }
    None
}

fn battery() -> Option<(u32, String)> {
    for entry in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let path = entry.path();
        if fs::read_to_string(path.join("type")).ok()?.trim() != "Battery" {
            continue;
        }
        let percent = fs::read_to_string(path.join("capacity")).ok()?.trim().parse().ok()?;
        let status = fs::read_to_string(path.join("status")).unwrap_or_default().trim().to_lowercase();
        return Some((percent, status));
    }
    None
}

/// Reads this machine. `display` is the screen size, if the caller knows it (the terminal does).
pub fn gather(display: Option<String>, dark: bool, width: usize) -> Report {
    let read = |p: &str| fs::read_to_string(p).unwrap_or_default();
    let (cpu_name, threads) = cpu(&read("/proc/cpuinfo"));
    let model = {
        let vendor = read("/sys/devices/virtual/dmi/id/sys_vendor");
        let product = read("/sys/devices/virtual/dmi/id/product_name");
        let joined = format!("{} {}", vendor.trim(), product.trim()).trim().to_string();
        (!joined.is_empty()).then_some(joined)
    };
    let uptime = read("/proc/uptime").split_whitespace().next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) as u64;
    let shell = std::env::var("SHELL").ok().and_then(|s| s.rsplit('/').next().map(str::to_string)).unwrap_or_else(|| "sh".into());
    let net = run("ip", &["-4", "-o", "addr"]).and_then(|o| network(&o)).map(|(ip, iface)| {
        let kind = if std::path::Path::new(&format!("/sys/class/net/{iface}/wireless")).exists() { "Wi-Fi" } else { "Ethernet" };
        format!("{ip} ({kind})")
    });
    Report {
        user: std::env::var("USER").unwrap_or_else(|_| "user".into()),
        host: read("/proc/sys/kernel/hostname").trim().to_string(),
        os: format!("{} {}", os_name(&read("/etc/os-release")), run("uname", &["-m"]).unwrap_or_default().trim()).trim().to_string(),
        model,
        kernel: format!("Linux {}", read("/proc/sys/kernel/osrelease").trim()),
        uptime: uptime_text(uptime),
        apps: installed_apps(),
        shell: shell_name(&shell),
        display,
        desktop: format!("PearUI {}", env!("CARGO_PKG_VERSION")),
        theme: if dark { "Dark" } else { "Light" }.into(),
        terminal: "PearUI Terminal".into(),
        cpu: if threads > 0 { format!("{} \x1b[90m({threads} threads)\x1b[0m", clean_cpu(&cpu_name)) } else { clean_cpu(&cpu_name) },
        gpu: run("lspci", &["-mm"]).and_then(|o| gpus(&o)),
        memory: memory(&read("/proc/meminfo")),
        disk: run("df", &["-B1", "/"]).and_then(|o| disk(&o)),
        battery: battery(),
        network: net,
        light: !dark,
        width,
    }
}

// ---- drawing ----------------------------------------------------------------------------------
//
// This follows the Windows build's `info` (SystemInfo.cs): the pear from the app icon drawn with
// quadrant blocks (2 x 2 pixels per character), colours that change with the theme, 10-cell bars that
// turn yellow and red as they fill, and the same field order.

type Rgb = (i32, i32, i32);
type Pt = (f64, f64);

fn rgb(c: Rgb) -> String {
    format!("\x1b[38;2;{};{};{}m", c.0, c.1, c.2)
}

/// A closed shape made of straight segments.
fn flatten(start: Pt, curves: &[[Pt; 3]]) -> Vec<Pt> {
    let mut out = vec![start];
    let mut p0 = start;
    for [c1, c2, p3] in curves {
        for i in 1..=24 {
            let t = i as f64 / 24.0;
            let u = 1.0 - t;
            let x = u * u * u * p0.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * p3.0;
            let y = u * u * u * p0.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * p3.1;
            out.push((x, y));
        }
        p0 = *p3;
    }
    out
}

fn inside(poly: &[Pt], p: Pt) -> bool {
    let mut hit = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            hit = !hit;
        }
        j = i;
    }
    hit
}

/// The pear of the PearUI mark (16 x 16 box): body with a bite out of the right side, stem and leaf.
struct Pear {
    body: Vec<Pt>,
    leaf: Vec<Pt>,
    stem: Vec<Pt>,
}

impl Pear {
    fn new() -> Pear {
        let body = flatten(
            (8.0, 3.0),
            &[
                [(9.3, 3.0), (10.0, 4.2), (10.3, 5.6)],
                [(10.6, 7.0), (13.2, 8.6), (13.2, 11.4)],
                [(13.2, 14.2), (10.9, 15.6), (8.0, 15.6)],
                [(5.1, 15.6), (2.8, 14.2), (2.8, 11.4)],
                [(2.8, 8.6), (5.4, 7.0), (5.7, 5.6)],
                [(6.0, 4.2), (6.7, 3.0), (8.0, 3.0)],
            ],
        );
        let leaf = flatten((8.5, 2.6), &[[(8.9, 1.2), (10.5, 0.5), (11.8, 0.8)], [(11.4, 2.2), (9.9, 2.9), (8.5, 2.6)]]);
        Pear { body, leaf, stem: vec![(7.75, 3.3), (8.05, 1.1), (8.55, 1.15), (8.3, 3.3)] }
    }

    /// The colour at a point of the 16-unit box, or None where there is nothing.
    fn colour_at(&self, p: Pt, light: bool) -> Option<Rgb> {
        if inside(&self.leaf, p) {
            return Some(if light { (0x14, 0x6A, 0x2C) } else { (0x46, 0xC4, 0x60) });
        }
        if inside(&self.stem, p) {
            return Some((0x9A, 0x66, 0x38));
        }
        let bite = (p.0 - 13.7).powi(2) + (p.1 - 9.8).powi(2) <= 2.3 * 2.3;
        if inside(&self.body, p) && !bite {
            // A gradient across the body from its upper left to its lower right.
            let (u, v) = ((p.0 - 2.8) / 10.4, (p.1 - 3.0) / 12.6);
            let t = (((u - 0.25) * 0.5 + v) / 1.25).clamp(0.0, 1.0);
            let (from, to): (Rgb, Rgb) = if light { ((0x4E, 0x96, 0x24), (0x1A, 0x66, 0x2C)) } else { ((0xC6, 0xF0, 0x6E), (0x4C, 0xA8, 0x4A)) };
            let mix = |a: i32, b: i32| (a as f64 + (b - a) as f64 * t).round() as i32;
            return Some((mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2)));
        }
        None
    }

    /// One pixel of a `w` x `h` grid (the pear stretched over it), anti-aliased with 4 x 4 samples.
    /// Returns the colour blended against `bg`, or None when it is almost empty.
    fn pixel(&self, x: usize, y: usize, w: usize, h: usize, light: bool, bg: Rgb) -> Option<Rgb> {
        const N: usize = 4;
        let (mut count, mut r, mut g, mut b) = (0, 0.0, 0.0, 0.0);
        for sy in 0..N {
            for sx in 0..N {
                let fx = (x as f64 + (sx as f64 + 0.5) / N as f64) * 256.0 / w as f64;
                let fy = (y as f64 + (sy as f64 + 0.5) / N as f64) * 256.0 / h as f64;
                let p = ((fx - 128.0) / 16.2 + 8.0, (fy - 128.0) / 16.2 + 8.05);
                if let Some(c) = self.colour_at(p, light) {
                    count += 1;
                    r += c.0 as f64;
                    g += c.1 as f64;
                    b += c.2 as f64;
                }
            }
        }
        let alpha = count as f64 / (N * N) as f64;
        if alpha * 255.0 < 28.0 {
            return None;
        }
        let n = count as f64;
        let blend = |c: f64, back: i32| (c / n * alpha + back as f64 * (1.0 - alpha)) as i32;
        Some((blend(r, bg.0), blend(g, bg.1), blend(b, bg.2)))
    }
}

const QUADRANTS: [char; 16] = [' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█'];

fn mean(p: &[Option<Rgb>; 4], mask: usize) -> Rgb {
    let (mut n, mut r, mut g, mut b) = (0, 0, 0, 0);
    for i in 0..4 {
        if mask & (1 << i) != 0 {
            if let Some(c) = p[i] {
                n += 1;
                r += c.0;
                g += c.1;
                b += c.2;
            }
        }
    }
    if n == 0 { (0, 0, 0) } else { (r / n, g / n, b / n) }
}

/// How far the pixels in `mask` are from their own average colour.
fn cost(p: &[Option<Rgb>; 4], mask: usize) -> f64 {
    let m = mean(p, mask);
    let mut sum = 0.0;
    for i in 0..4 {
        if mask & (1 << i) != 0 {
            if let Some(c) = p[i] {
                sum += ((c.0 - m.0).pow(2) + (c.1 - m.1).pow(2) + (c.2 - m.2).pow(2)) as f64;
            }
        }
    }
    sum
}

/// The pear as `cols` characters wide lines. A cell is about 8 x 19 pixels, so the height follows from that.
pub fn logo(cols: usize, light: bool) -> Vec<String> {
    let rows = (cols as f64 * 8.0 / 19.0).round() as usize;
    let (w, h) = (cols * 2, rows * 2);
    let pear = Pear::new();
    let bg: Rgb = if light { (247, 247, 248) } else { (28, 30, 36) };
    let mut lines = Vec::new();
    for cy in 0..rows {
        let mut line = String::new();
        for cx in 0..cols {
            // bit 0 top-left, 1 top-right, 2 bottom-left, 3 bottom-right
            let p: [Option<Rgb>; 4] = [
                pear.pixel(cx * 2, cy * 2, w, h, light, bg),
                pear.pixel(cx * 2 + 1, cy * 2, w, h, light, bg),
                pear.pixel(cx * 2, cy * 2 + 1, w, h, light, bg),
                pear.pixel(cx * 2 + 1, cy * 2 + 1, w, h, light, bg),
            ];
            let solid = (0..4).filter(|i| p[*i].is_some()).fold(0usize, |m, i| m | (1 << i));
            if solid == 0 {
                line.push_str("\x1b[0m ");
                continue;
            }
            if solid != 15 {
                let c = mean(&p, solid);
                line.push_str(&format!("\x1b[0;38;2;{};{};{}m{}", c.0, c.1, c.2, QUADRANTS[solid]));
                continue;
            }
            // A full cell: the split into two colours that loses the least detail.
            let (mut best, mut best_cost) = (15usize, f64::MAX);
            for mask in 1..15usize {
                let c = cost(&p, mask) + cost(&p, 15 ^ mask);
                if c < best_cost {
                    best_cost = c;
                    best = mask;
                }
            }
            if cost(&p, 15) <= best_cost + 12.0 {
                best = 15;
            }
            let fg = mean(&p, best);
            if best == 15 {
                line.push_str(&format!("\x1b[0;38;2;{};{};{}m{}", fg.0, fg.1, fg.2, QUADRANTS[15]));
            } else {
                let b = mean(&p, 15 ^ best);
                line.push_str(&format!("\x1b[38;2;{};{};{};48;2;{};{};{}m{}", fg.0, fg.1, fg.2, b.0, b.1, b.2, QUADRANTS[best]));
            }
        }
        line.push_str("\x1b[0m");
        lines.push(line);
    }
    lines
}

/// A 10-cell bar. Green, then yellow, then red as `fraction` fills; for a battery a low charge is the warning.
fn bar(fraction: f64, light: bool, full_is_good: bool) -> String {
    let fraction = fraction.clamp(0.0, 1.0);
    let cells = 10usize;
    let filled = (fraction * cells as f64).round() as usize;
    let load = if full_is_good { 1.0 - fraction } else { fraction };
    let colour = if light {
        if load < 0.6 { (20, 112, 44) } else if load < 0.85 { (140, 90, 0) } else { (170, 34, 26) }
    } else if load < 0.6 {
        (110, 214, 110)
    } else if load < 0.85 {
        (236, 200, 80)
    } else {
        (236, 100, 90)
    };
    let empty = if light { (184, 187, 196) } else { (70, 70, 78) };
    format!("{}{}{}{}\x1b[0m", rgb(colour), "█".repeat(filled), rgb(empty), "█".repeat(cells - filled))
}

fn percent(fraction: f64) -> String {
    format!("{}%", (fraction.clamp(0.0, 1.0) * 100.0).round() as u32)
}

/// "11th Gen Intel(R) Core(TM) i5-1135G7 CPU @ 2.40GHz" -> "11th Gen Intel Core i5-1135G7 @ 2.40GHz"
pub fn clean_cpu(name: &str) -> String {
    let no_marks = name.replace("(R)", " ").replace("(TM)", " ").replace("(tm)", " ").replace("(r)", " ");
    no_marks.split_whitespace().filter(|w| *w != "CPU").collect::<Vec<_>>().join(" ")
}

/// "bash" -> "Bash": the same friendly shell names as the Windows build.
pub fn shell_name(shell: &str) -> String {
    match shell {
        "pwsh" => "PowerShell".into(),
        "nu" => "Nushell".into(),
        "bash" => "Bash".into(),
        "zsh" => "Zsh".into(),
        "fish" => "Fish".into(),
        other => other.to_string(),
    }
}

/// The detail lines (to the right of the pear).
fn details(r: &Report) -> Vec<String> {
    let light = r.light;
    let label = if light { rgb((16, 88, 38)) } else { rgb((126, 214, 106)) };
    let dim = if light { rgb((72, 72, 84)) } else { rgb((140, 140, 150)) };
    let accent = if light { rgb((30, 78, 12)) } else { rgb((190, 240, 120)) };
    let reset = "\x1b[0m";
    let mut lines: Vec<String> = Vec::new();
    let mut add = |name: &str, value: String| {
        if !value.trim().is_empty() {
            lines.push(format!("{label}{name:<10}{reset}{value}"));
        }
    };
    let usage = |u: &Usage, decimals: usize| {
        let note = if u.note.is_empty() { String::new() } else { format!(" {}", u.note) };
        let f = u.used / u.total.max(0.0001);
        format!("{:.d$} / {:.d$} GiB{note}  {} {dim}{}{reset}", u.used, u.total, bar(f, light, false), percent(f), d = decimals)
    };
    add("OS", r.os.clone());
    if let Some(m) = &r.model {
        add("Host", m.clone());
    }
    add("Kernel", r.kernel.clone());
    add("Uptime", r.uptime.clone());
    if let Some(a) = &r.apps {
        add("Apps", a.clone());
    }
    add("Shell", r.shell.clone());
    if let Some(d) = &r.display {
        add("Display", d.clone());
    }
    add("Desktop", r.desktop.clone());
    add("Theme", r.theme.clone());
    add("Terminal", r.terminal.clone());
    add("CPU", r.cpu.clone());
    if let Some(g) = &r.gpu {
        add("GPU", g.clone());
    }
    if let Some(m) = &r.memory {
        add("Memory", usage(m, 1));
    }
    if let Some(d) = &r.disk {
        add("Disk", usage(d, 0).replace(&format!(" {}", d.note), &format!(" {dim}{}{reset}", d.note)));
    }
    if let Some((p, state)) = &r.battery {
        let f = *p as f64 / 100.0;
        add("Battery", format!("{} {} {dim}{state}{reset}", percent(f), bar(f, light, true)));
    }
    if let Some(n) = &r.network {
        add("Network", n.replace(" (", &format!(" {dim}(")).replace(')', &format!("){reset}")));
    }
    let mut out = Vec::new();
    out.push(format!("{accent}\x1b[1m{}{reset}{dim}@{reset}{accent}\x1b[1m{}{reset}", r.user, r.host));
    out.push(format!("{dim}{}{reset}", "─".repeat(r.user.chars().count() + r.host.chars().count() + 1)));
    out.extend(lines);
    out.push(String::new());
    let swatch = |base: u32| format!("{}{reset}", (0..8).map(|i| format!("\x1b[{}m   ", base + i)).collect::<String>());
    out.push(swatch(40));
    out.push(swatch(100));
    out
}

/// The finished screen: the pear on the left, the fields on the right. The pear is as wide as the
/// terminal allows (up to 44 columns), leaving room for the details.
pub fn render(r: &Report) -> String {
    let info = details(r);
    let cols = 44usize.min(r.width.saturating_sub(70));
    let show_logo = cols >= 16;
    let art = if show_logo { logo(cols, r.light) } else { Vec::new() };
    let rows = art.len().max(info.len());
    let mut out = String::from("\n");
    for i in 0..rows {
        out.push_str("  ");
        if show_logo {
            match art.get(i) {
                Some(line) => out.push_str(line),
                None => out.push_str(&" ".repeat(cols)),
            }
            out.push_str("   ");
        }
        if let Some(line) = info.get(i) {
            out.push_str(line);
        }
        out.push_str("\x1b[0m\n");
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_os_name_comes_from_pretty_name() {
        assert_eq!(os_name("NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\n"), "Arch Linux");
        assert_eq!(os_name("ID=x\n"), "Linux");
    }

    #[test]
    fn cpu_name_and_threads() {
        let info = "processor\t: 0\nmodel name\t: 11th Gen   Intel(R) Core(TM) i5-1135G7 @ 2.40GHz\nprocessor\t: 1\nmodel name\t: same\n";
        assert_eq!(cpu(info), ("11th Gen Intel(R) Core(TM) i5-1135G7 @ 2.40GHz".to_string(), 2));
        assert_eq!(cpu("").0, "Unknown CPU");
    }

    #[test]
    fn memory_uses_available_not_free() {
        let m = memory("MemTotal:       16777216 kB\nMemFree:         1000000 kB\nMemAvailable:    8388608 kB\n").unwrap();
        assert!((m.total - 16.0).abs() < 0.001);
        assert!((m.used - 8.0).abs() < 0.001);
        assert_eq!(m.percent(), 50);
    }

    #[test]
    fn uptime_reads_like_the_windows_one() {
        assert_eq!(uptime_text(3 * 3600 + 15 * 60 + 4), "3 hours, 15 mins");
        assert_eq!(uptime_text(86_400 + 3600), "1 day, 1 hour");
        assert_eq!(uptime_text(5), "0 mins");
        assert_eq!(uptime_text(60), "1 min");
    }

    #[test]
    fn the_disk_is_the_root_filesystem() {
        let df = "Filesystem 1B-blocks Used Available Use% Mounted on\n/dev/sda1 511705088000 85899345920 400000000000 18% /\n";
        let d = disk(df).unwrap();
        assert!((d.total - 476.55).abs() < 0.1);
        assert!((d.used - 80.0).abs() < 0.01);
        assert_eq!(d.note, "(/)");
        assert!(disk("only one line").is_none());
    }

    #[test]
    fn graphics_adapters_are_named_plainly() {
        let out = "00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"TigerLake-LP GT2 [Iris Xe Graphics]\" -r01 \"Dell\" \"x\"\n\
                   01:00.0 \"3D controller\" \"NVIDIA Corporation\" \"GP108M [GeForce MX350]\" -ra1 \"Dell\" \"y\"\n\
                   00:1f.3 \"Audio device\" \"Intel Corporation\" \"Tiger Lake\" -r01 \"Dell\" \"z\"\n";
        assert_eq!(gpus(out).as_deref(), Some("Intel Iris Xe Graphics, NVIDIA GeForce MX350"));
        assert_eq!(gpus("nothing"), None);
    }

    #[test]
    fn the_first_real_address_wins() {
        let out = "1: lo    inet 127.0.0.1/8 scope host lo\n2: wlan0    inet 192.168.0.7/24 brd 192.168.0.255 scope global wlan0\n";
        assert_eq!(network(out), Some(("192.168.0.7".to_string(), "wlan0".to_string())));
        assert_eq!(network("1: lo    inet 127.0.0.1/8 scope host lo\n"), None);
    }

    #[test]
    fn the_screen_has_the_pear_the_fields_and_a_palette() {
        let r = Report {
            user: "arch".into(), host: "box".into(), os: "Arch Linux x86_64".into(), kernel: "Linux 6.1".into(), uptime: "1 min".into(),
            shell: "Bash".into(), desktop: "PearUI 0.1.0".into(), theme: "Dark".into(), terminal: "PearUI Terminal".into(), cpu: "CPU".into(),
            memory: Some(Usage { used: 1.0, total: 4.0, note: String::new() }), width: 100, ..Default::default()
        };
        let text = render(&r);
        for needle in ["arch", "OS", "Arch Linux", "Kernel", "PearUI Terminal", "Memory", "25%", "1.0 / 4.0 GiB", "\x1b[40m", "\x1b[107m"] {
            assert!(text.contains(needle), "missing {needle}");
        }
        assert!(!text.contains("Battery"), "no battery: no battery line");
        assert!(text.lines().count() >= 14, "the pear and the details are both drawn");
    }

    #[test]
    fn a_narrow_terminal_leaves_the_pear_out() {
        let r = Report { user: "a".into(), host: "b".into(), width: 60, ..Default::default() };
        assert!(!render(&r).contains('▀'));
    }

    #[test]
    fn the_pear_has_a_bite_a_stem_and_a_leaf_and_follows_the_theme() {
        let dark = logo(30, false).join("\n");
        let light = logo(30, true).join("\n");
        assert_ne!(dark, light);
        assert_eq!(logo(30, false).len(), 13);
        let pear = Pear::new();
        assert!(pear.colour_at((8.0, 10.0), false).is_some(), "the body");
        assert!(pear.colour_at((8.3, 2.0), false).is_some(), "the stem");
        assert!(pear.colour_at((10.5, 1.4), false).is_some(), "the leaf");
        assert!(pear.colour_at((13.0, 9.8), false).is_none(), "the bite out of the right side");
        assert!(pear.colour_at((1.0, 1.0), false).is_none());
    }

    #[test]
    fn bars_change_colour_as_they_fill() {
        let low = bar(0.3, false, false);
        let high = bar(0.9, false, false);
        assert!(low.contains("38;2;110;214;110"));
        assert!(high.contains("38;2;236;100;90"));
        // a nearly empty battery is the warning
        assert!(bar(0.1, false, true).contains("38;2;236;100;90"));
        assert_eq!(percent(0.666), "67%");
    }

    #[test]
    fn the_cpu_name_is_tidied_like_on_windows() {
        assert_eq!(clean_cpu("11th Gen Intel(R) Core(TM) i5-1135G7 CPU @ 2.40GHz"), "11th Gen Intel Core i5-1135G7 @ 2.40GHz");
        assert_eq!(shell_name("pwsh"), "PowerShell");
        assert_eq!(shell_name("dash"), "dash");
    }
}
