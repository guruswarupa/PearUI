//! What Activity Monitor shows, read from `/proc` and `/sys`: every process with its CPU, memory, disk and
//! network use, and the same for the machine as a whole.

use std::{collections::HashMap, fs};

const PAGE: i64 = 4096;

#[derive(Clone, Default)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    pub name: String,
    pub exe: String,
    pub threads: i64,
    /// utime + stime, in clock ticks (100 a second).
    pub ticks: u64,
    pub mem: i64,
    pub real_mem: i64,
    pub commit: i64,
    pub read_bytes: i64,
    pub write_bytes: i64,
    pub read_ops: i64,
    pub write_ops: i64,
    pub handles: i64,
    pub established: i64,
    pub listening: i64,
}

#[derive(Clone, Copy, Default)]
pub struct CpuTimes {
    pub user: u64,
    pub system: u64,
    pub idle: u64,
}

#[derive(Clone, Copy, Default)]
pub struct MemInfo {
    pub total: i64,
    pub available: i64,
    pub cached: i64,
    pub committed: i64,
    pub commit_limit: i64,
}

#[derive(Clone, Copy, Default)]
pub struct NetTotals {
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub packets_in: i64,
    pub packets_out: i64,
}

#[derive(Clone, Default)]
pub struct Gpu {
    pub available: bool,
    pub load: f64,
    pub dedicated: i64,
    pub shared: i64,
}

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

/// Sockets by inode: (established, listening) tells what each one is.
fn sockets() -> HashMap<u64, bool> {
    let mut map = HashMap::new();
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        for line in read(file).lines().skip(1) {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() > 9 {
                let inode: u64 = f[9].parse().unwrap_or(0);
                match f[3] {
                    "01" => {
                        map.insert(inode, false);
                    }
                    "0A" => {
                        map.insert(inode, true);
                    }
                    _ => {}
                }
            }
        }
    }
    map
}

pub fn processes() -> Vec<Proc> {
    let socks = sockets();
    let mut out = Vec::new();
    let Ok(dir) = fs::read_dir("/proc") else { return out };
    for entry in dir.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        let base = format!("/proc/{pid}");
        let stat = read(&format!("{base}/stat"));
        // "pid (comm) S ppid ..." where comm may contain spaces and brackets.
        let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else { continue };
        let comm = stat[open + 1..close].to_string();
        let rest: Vec<&str> = stat[close + 1..].split_whitespace().collect();
        if rest.len() < 22 {
            continue;
        }
        let ppid: i32 = rest[1].parse().unwrap_or(0);
        if pid == 2 || ppid == 2 {
            continue; // kernel threads
        }
        let utime: u64 = rest[11].parse().unwrap_or(0);
        let stime: u64 = rest[12].parse().unwrap_or(0);
        let threads: i64 = rest[17].parse().unwrap_or(1);

        let cmdline = fs::read(format!("{base}/cmdline")).unwrap_or_default();
        let arg0 = cmdline.split(|b| *b == 0).next().map(|a| String::from_utf8_lossy(a).to_string()).unwrap_or_default();
        let arg0_base = arg0.rsplit('/').next().unwrap_or("").to_string();
        // comm stops at 15 characters: the command line has the whole name, when it agrees.
        let name = if !arg0_base.is_empty() && arg0_base.starts_with(&comm) { arg0_base.clone() } else { comm.clone() };
        let exe = fs::read_link(format!("{base}/exe")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_else(|| comm.clone());

        let statm: Vec<i64> = read(&format!("{base}/statm")).split_whitespace().filter_map(|n| n.parse().ok()).collect();
        let (size, resident, shared) = (statm.first().copied().unwrap_or(0), statm.get(1).copied().unwrap_or(0), statm.get(2).copied().unwrap_or(0));

        let mut p = Proc {
            pid,
            ppid,
            name,
            exe,
            threads,
            ticks: utime + stime,
            mem: (resident - shared).max(0) * PAGE,
            real_mem: resident * PAGE,
            commit: size * PAGE,
            ..Default::default()
        };
        for line in read(&format!("{base}/io")).lines() {
            let mut it = line.split(':');
            let (k, v) = (it.next().unwrap_or(""), it.next().unwrap_or("").trim().parse::<i64>().unwrap_or(0));
            match k {
                "read_bytes" => p.read_bytes = v,
                "write_bytes" => p.write_bytes = v,
                "syscr" => p.read_ops = v,
                "syscw" => p.write_ops = v,
                _ => {}
            }
        }
        if let Ok(fds) = fs::read_dir(format!("{base}/fd")) {
            for fd in fds.flatten() {
                p.handles += 1;
                if let Ok(link) = fs::read_link(fd.path()) {
                    let l = link.to_string_lossy();
                    if let Some(inode) = l.strip_prefix("socket:[").and_then(|s| s.strip_suffix(']')).and_then(|s| s.parse::<u64>().ok()) {
                        match socks.get(&inode) {
                            Some(true) => p.listening += 1,
                            Some(false) => p.established += 1,
                            None => {}
                        }
                    }
                }
            }
        }
        out.push(p);
    }
    out
}

pub fn cpu_times() -> CpuTimes {
    let text = read("/proc/stat");
    let f: Vec<u64> = text.lines().next().unwrap_or("").split_whitespace().skip(1).filter_map(|n| n.parse().ok()).collect();
    let g = |i: usize| f.get(i).copied().unwrap_or(0);
    CpuTimes { user: g(0) + g(1), system: g(2) + g(5) + g(6), idle: g(3) + g(4) }
}

pub fn memory() -> MemInfo {
    let mut m = MemInfo::default();
    for line in read("/proc/meminfo").lines() {
        let mut it = line.split_whitespace();
        let (k, v) = (it.next().unwrap_or(""), it.next().and_then(|n| n.parse::<i64>().ok()).unwrap_or(0) * 1024);
        match k {
            "MemTotal:" => m.total = v,
            "MemAvailable:" => m.available = v,
            "Cached:" => m.cached = v,
            "Committed_AS:" => m.committed = v,
            "CommitLimit:" => m.commit_limit = v,
            _ => {}
        }
    }
    m
}

pub fn network() -> NetTotals {
    let mut n = NetTotals::default();
    for line in read("/proc/net/dev").lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else { continue };
        if iface.trim() == "lo" {
            continue;
        }
        let f: Vec<i64> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        if f.len() >= 10 {
            n.bytes_in += f[0];
            n.packets_in += f[1];
            n.bytes_out += f[8];
            n.packets_out += f[9];
        }
    }
    n
}

pub fn gpu() -> Gpu {
    let mut g = Gpu::default();
    if let Ok(cards) = fs::read_dir("/sys/class/drm") {
        for card in cards.flatten() {
            let name = card.file_name().to_string_lossy().to_string();
            if name.contains('-') || !name.starts_with("card") {
                continue;
            }
            let dev = card.path().join("device");
            if let Ok(busy) = fs::read_to_string(dev.join("gpu_busy_percent")) {
                g.available = true;
                g.load = busy.trim().parse().unwrap_or(0.0);
                g.dedicated = fs::read_to_string(dev.join("mem_info_vram_used")).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                g.shared = fs::read_to_string(dev.join("mem_info_gtt_used")).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                break;
            }
        }
    }
    g
}

/// Battery percent and whether the machine is on mains power, when there is a battery.
pub fn power() -> (Option<i32>, bool) {
    let mut battery = None;
    let mut ac = true;
    if let Ok(dir) = fs::read_dir("/sys/class/power_supply") {
        for e in dir.flatten() {
            let kind = read(&e.path().join("type").to_string_lossy());
            match kind.trim() {
                "Battery" => battery = read(&e.path().join("capacity").to_string_lossy()).trim().parse().ok(),
                "Mains" => ac = read(&e.path().join("online").to_string_lossy()).trim() == "1",
                _ => {}
            }
        }
    }
    (battery, ac)
}
