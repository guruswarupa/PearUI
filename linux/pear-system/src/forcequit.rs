//! Force Quit: an Activity Monitor listing every process of yours (name, CPU, memory, PID), with a search field and a
//! Force Quit button, as the Windows build's Activity Monitor does. Updates every two seconds.

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

use gtk4::{self as gtk, glib, prelude::*};

#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub ticks: u64,
    pub rss_kb: u64,
    pub cpu: f64,
}

/// (name, utime + stime in clock ticks) from the contents of /proc/<pid>/stat.
pub fn parse_stat(stat: &str) -> Option<(String, u64)> {
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let name = stat[open + 1..close].to_string();
    // After "(name) ": state ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime stime ...
    let rest: Vec<&str> = stat[close + 1..].split_whitespace().collect();
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    Some((name, utime + stime))
}

/// (uid, resident memory in kB) from /proc/<pid>/status.
pub fn parse_status(status: &str) -> (Option<u32>, u64) {
    let mut uid = None;
    let mut rss = 0;
    for line in status.lines() {
        if let Some(v) = line.strip_prefix("Uid:") {
            uid = v.split_whitespace().next().and_then(|n| n.parse().ok());
        } else if let Some(v) = line.strip_prefix("VmRSS:") {
            rss = v.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
        }
    }
    (uid, rss)
}

pub fn memory_text(kb: u64) -> String {
    if kb >= 1024 * 1024 {
        format!("{:.1} GB", kb as f64 / 1024.0 / 1024.0)
    } else if kb >= 1024 {
        format!("{:.1} MB", kb as f64 / 1024.0)
    } else {
        format!("{kb} KB")
    }
}

fn my_uid() -> Option<u32> {
    parse_status(&std::fs::read_to_string("/proc/self/status").ok()?).0
}

/// Every process of the user, with CPU measured against the previous reading.
fn read_all(previous: &HashMap<u32, u64>, seconds: f64) -> Vec<Proc> {
    let uid = my_uid();
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir("/proc") else { return out };
    for entry in dir.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        let base = entry.path();
        let Ok(status) = std::fs::read_to_string(base.join("status")) else { continue };
        let (owner, rss_kb) = parse_status(&status);
        if owner != uid {
            continue;
        }
        let Some((name, ticks)) = std::fs::read_to_string(base.join("stat")).ok().and_then(|s| parse_stat(&s)) else { continue };
        if rss_kb == 0 && name.starts_with("kworker") {
            continue;
        }
        let cpu = previous.get(&pid).map(|before| ticks.saturating_sub(*before) as f64 / 100.0 / seconds.max(0.1) * 100.0).unwrap_or(0.0);
        out.push(Proc { pid, name, ticks, rss_kb, cpu });
    }
    out
}

pub fn show(app: &gtk::Application) {
    let window = crate::window(app, "Activity Monitor", 780, 540);

    let title = gtk::Label::new(Some("Activity Monitor"));
    title.set_xalign(0.0);
    title.set_markup("<b>Activity Monitor</b>");
    let sub = gtk::Label::new(Some("All Processes"));
    sub.add_css_class("sys-sub");
    sub.set_xalign(0.0);
    let names = gtk::Box::new(gtk::Orientation::Vertical, 0);
    names.set_hexpand(true);
    names.append(&title);
    names.append(&sub);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Search"));
    search.set_width_chars(22);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    top.set_margin_top(12);
    top.set_margin_bottom(10);
    top.set_margin_start(16);
    top.set_margin_end(16);
    top.append(&names);
    top.append(&search);

    // Column headers, then the rows.
    let header = gtk::Grid::new();
    header.set_margin_start(16);
    header.set_margin_end(16);
    header.set_column_homogeneous(false);
    let cell = |text: &str, col: i32, width: i32, right: bool, grid: &gtk::Grid, class: Option<&str>| {
        let label = gtk::Label::new(Some(text));
        label.set_xalign(if right { 1.0 } else { 0.0 });
        label.set_width_request(width);
        if width == 0 {
            label.set_hexpand(true);
        }
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        if let Some(c) = class {
            label.add_css_class(c);
        }
        grid.attach(&label, col, 0, 1, 1);
    };
    cell("PROCESS NAME", 0, 0, false, &header, Some("sys-heading"));
    cell("% CPU", 1, 80, true, &header, Some("sys-heading"));
    cell("MEMORY", 2, 100, true, &header, Some("sys-heading"));
    cell("PID", 3, 80, true, &header, Some("sys-heading"));

    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&list));

    let count = gtk::Label::new(None);
    count.add_css_class("sys-sub");
    count.set_hexpand(true);
    count.set_xalign(0.0);
    let quit = gtk::Button::with_label("Force Quit");
    quit.add_css_class("sys-danger");
    quit.set_sensitive(false);
    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bottom.set_margin_top(10);
    bottom.set_margin_bottom(12);
    bottom.set_margin_start(16);
    bottom.set_margin_end(16);
    bottom.append(&count);
    bottom.append(&quit);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&top);
    root.append(&header);
    root.append(&scroll);
    root.append(&bottom);
    window.set_child(Some(&root));

    // ---- data ----
    let procs: Rc<RefCell<Vec<Proc>>> = Rc::default();
    let last_read: Rc<RefCell<(HashMap<u32, u64>, Instant)>> = Rc::new(RefCell::new((HashMap::new(), Instant::now())));
    let selected: Rc<RefCell<Option<u32>>> = Rc::default();

    let rebuild: Rc<dyn Fn()> = {
        let (list, procs, selected, search, count) = (list.clone(), procs.clone(), selected.clone(), search.clone(), count.clone());
        Rc::new(move || {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let q = search.text().to_lowercase();
            let mut rows: Vec<Proc> = procs.borrow().iter().filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.pid.to_string() == q).cloned().collect();
            rows.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.rss_kb.cmp(&a.rss_kb)));
            for p in &rows {
                let line = gtk::Grid::new();
                line.set_margin_top(5);
                line.set_margin_bottom(5);
                line.set_margin_start(16);
                line.set_margin_end(16);
                let put = |text: String, col: i32, width: i32, right: bool| {
                    let l = gtk::Label::new(Some(&text));
                    l.set_xalign(if right { 1.0 } else { 0.0 });
                    l.set_width_request(width);
                    if width == 0 {
                        l.set_hexpand(true);
                        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    }
                    line.attach(&l, col, 0, 1, 1);
                };
                put(p.name.clone(), 0, 0, false);
                put(format!("{:.1}", p.cpu), 1, 80, true);
                put(memory_text(p.rss_kb), 2, 100, true);
                put(p.pid.to_string(), 3, 80, true);
                let row = gtk::ListBoxRow::new();
                row.set_child(Some(&line));
                row.set_widget_name(&p.pid.to_string());
                list.append(&row);
                if *selected.borrow() == Some(p.pid) {
                    list.select_row(Some(&row));
                }
            }
            count.set_text(&format!("{} processes", procs.borrow().len()));
        })
    };

    let refresh: Rc<dyn Fn()> = {
        let (procs, last_read, rebuild) = (procs.clone(), last_read.clone(), rebuild.clone());
        Rc::new(move || {
            let (before, at) = {
                let l = last_read.borrow();
                (l.0.clone(), l.1)
            };
            let now = read_all(&before, at.elapsed().as_secs_f64());
            *last_read.borrow_mut() = (now.iter().map(|p| (p.pid, p.ticks)).collect(), Instant::now());
            *procs.borrow_mut() = now;
            rebuild();
        })
    };
    refresh();
    // The first reading has no CPU yet; read again soon so the numbers fill in.
    {
        let refresh = refresh.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || refresh());
    }
    {
        let refresh = refresh.clone();
        glib::timeout_add_seconds_local(2, move || {
            refresh();
            glib::ControlFlow::Continue
        });
    }
    {
        let rebuild = rebuild.clone();
        search.connect_search_changed(move |_| rebuild());
    }
    {
        let (selected, quit) = (selected.clone(), quit.clone());
        list.connect_row_selected(move |_, row| {
            *selected.borrow_mut() = row.and_then(|r| r.widget_name().parse().ok());
            quit.set_sensitive(row.is_some());
        });
    }
    {
        let (selected, procs, window, refresh) = (selected.clone(), procs.clone(), window.clone(), refresh.clone());
        quit.connect_clicked(move |_| {
            let Some(pid) = *selected.borrow() else { return };
            let name = procs.borrow().iter().find(|p| p.pid == pid).map(|p| p.name.clone()).unwrap_or_default();
            let dialog = gtk::AlertDialog::builder()
                .message(format!("Force quit \u{201c}{name}\u{201d}?"))
                .detail("Force Quit ends it at once; any unsaved work in it is lost.")
                .buttons(["Cancel", "Force Quit"])
                .cancel_button(0)
                .default_button(0)
                .build();
            let refresh = refresh.clone();
            dialog.choose(Some(&window), None::<&gtk::gio::Cancellable>, move |answer| {
                if answer == Ok(1) {
                    let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).status();
                    let refresh = refresh.clone();
                    glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || refresh());
                }
            });
        });
    }

    let keys = gtk::EventControllerKey::new();
    {
        let window = window.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(keys);
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stat_line_gives_the_name_and_cpu_time() {
        // A name can hold spaces and parentheses.
        let line = "4321 (Web Content (x)) S 1 4321 4321 0 -1 4194560 100 0 0 0 250 50 0 0 20 0 5 0 1000 1000 1000 18446744073709551615";
        assert_eq!(parse_stat(line), Some(("Web Content (x)".to_string(), 300)));
        assert_eq!(parse_stat("garbage"), None);
    }

    #[test]
    fn a_status_file_gives_the_owner_and_memory() {
        let text = "Name:\tfoo\nUid:\t1000\t1000\t1000\t1000\nVmRSS:\t  2048 kB\n";
        assert_eq!(parse_status(text), (Some(1000), 2048));
        assert_eq!(parse_status("Name:\tkthreadd\n"), (None, 0));
    }

    #[test]
    fn memory_reads_in_the_right_unit() {
        assert_eq!(memory_text(512), "512 KB");
        assert_eq!(memory_text(2048), "2.0 MB");
        assert_eq!(memory_text(3 * 1024 * 1024), "3.0 GB");
    }
}
