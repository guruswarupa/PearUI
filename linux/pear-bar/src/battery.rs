//! The battery popup, laid out like the Windows one: a battery picture with the charge and a status
//! line, then Power source, Health and Charge cycles, a Battery saver switch and Battery Settings.
//!
//! Everything comes from `/sys/class/power_supply`; Battery saver uses `powerprofilesctl`
//! (power-profiles-daemon) when it is installed.

use std::{fs, path::PathBuf, process::Command};

use gtk4::{self as gtk, prelude::*};

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub percent: u32,
    pub status: String, // Charging, Discharging, Full, Not charging, Unknown
    pub on_ac: bool,
    pub health: Option<u32>,
    pub cycles: Option<u32>,
    pub minutes_left: Option<u32>,
}

fn supplies() -> Vec<PathBuf> {
    fs::read_dir("/sys/class/power_supply").map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

fn read(dir: &std::path::Path, file: &str) -> Option<String> {
    fs::read_to_string(dir.join(file)).ok().map(|s| s.trim().to_string())
}

fn read_num(dir: &std::path::Path, file: &str) -> Option<f64> {
    read(dir, file)?.parse().ok()
}

pub fn battery_dir() -> Option<PathBuf> {
    supplies().into_iter().find(|p| read(p, "type").as_deref() == Some("Battery"))
}

/// Reads the battery and the mains adapter. `None` on a machine with no battery.
pub fn read_info() -> Option<Info> {
    let dir = battery_dir()?;
    let percent = read_num(&dir, "capacity")? as u32;
    let status = read(&dir, "status").unwrap_or_else(|| "Unknown".into());
    let on_ac = supplies().iter().any(|p| read(p, "type").as_deref() == Some("Mains") && read(p, "online").as_deref() == Some("1"));

    // Health: what the battery holds now against what it held new (energy or charge, whichever it reports).
    let health = [("energy_full", "energy_full_design"), ("charge_full", "charge_full_design")]
        .iter()
        .find_map(|(now, design)| Some(read_num(&dir, now)? / read_num(&dir, design)? * 100.0))
        .map(|h| h.round().clamp(0.0, 100.0) as u32);
    let cycles = read_num(&dir, "cycle_count").map(|c| c as u32).filter(|c| *c > 0);

    // Time left, only while it is running down.
    let minutes_left = (status == "Discharging")
        .then(|| {
            let (now, rate) = [("energy_now", "power_now"), ("charge_now", "current_now")].iter().find_map(|(n, r)| Some((read_num(&dir, n)?, read_num(&dir, r)?)))?;
            (rate > 0.0).then(|| (now / rate * 60.0).round() as u32)
        })
        .flatten();

    Some(Info { percent, status, on_ac, health, cycles, minutes_left })
}

/// "Plugged in, not charging", "Charging", "On battery, 2 h 10 min left" ...
pub fn status_line(i: &Info) -> String {
    match i.status.as_str() {
        "Charging" => "Charging".into(),
        "Full" => "Fully charged".into(),
        "Discharging" => match i.minutes_left {
            Some(m) if m >= 60 => format!("On battery, {} h {} min left", m / 60, m % 60),
            Some(m) => format!("On battery, {m} min left"),
            None => "On battery".into(),
        },
        _ if i.on_ac => "Plugged in, not charging".into(),
        _ => "Not charging".into(),
    }
}

fn power_profile() -> Option<String> {
    let out = Command::new("powerprofilesctl").arg("get").output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The battery picture: an outline, the charge as a green (or red when low) fill, and the little contact.
fn battery_picture(percent: u32, low: bool) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(46).content_height(26).build();
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        use std::f64::consts::{FRAC_PI_2, PI};
        let (w, h) = (w as f64, h as f64);
        let body_w = w - 4.0;
        let round = |cr: &gtk::cairo::Context, x: f64, y: f64, bw: f64, bh: f64, r: f64| {
            cr.new_sub_path();
            cr.arc(x + bw - r, y + r, r, -FRAC_PI_2, 0.0);
            cr.arc(x + bw - r, y + bh - r, r, 0.0, FRAC_PI_2);
            cr.arc(x + r, y + bh - r, r, FRAC_PI_2, PI);
            cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
            cr.close_path();
        };
        // Outline.
        let rgb = pear_ui::text_rgb();
        cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 0.55);
        cr.set_line_width(1.6);
        round(cr, 1.0, 1.0, body_w - 1.0, h - 2.0, 5.0);
        let _ = cr.stroke();
        // Contact.
        cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 0.55);
        round(cr, body_w + 0.5, h / 2.0 - 4.0, 3.0, 8.0, 1.5);
        let _ = cr.fill();
        // Charge.
        let inner_w = (body_w - 1.0 - 5.0) * (percent.min(100) as f64 / 100.0);
        if inner_w > 0.5 {
            let (r, g, b): (f64, f64, f64) = if low { (0.92, 0.26, 0.21) } else { (0.20, 0.78, 0.29) };
            let gradient = gtk::cairo::LinearGradient::new(0.0, 3.0, 0.0, h - 3.0);
            gradient.add_color_stop_rgb(0.0, (r + 0.12).min(1.0), (g + 0.12).min(1.0), (b + 0.12).min(1.0));
            gradient.add_color_stop_rgb(1.0, r, g, b);
            let _ = cr.set_source(&gradient);
            round(cr, 3.5, 3.5, inner_w.max(3.0), h - 7.0, 3.0);
            let _ = cr.fill();
        }
    });
    pear_ui::register_drawing(&area);
    area
}

fn kv_row(key: &str, value: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("kv-row");
    let k = gtk::Label::new(Some(key));
    k.set_hexpand(true);
    k.set_halign(gtk::Align::Start);
    let v = gtk::Label::new(Some(value));
    v.add_css_class("kv-value");
    row.append(&k);
    row.append(&v);
    row
}

/// The popup's contents.
pub fn build() -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_width_request(300);
    content.add_css_class("bat-panel");

    let Some(info) = read_info() else {
        let l = gtk::Label::new(Some("No battery was found."));
        l.add_css_class("info");
        content.append(&l);
        return content;
    };

    // Picture, charge and status.
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    head.set_margin_bottom(10);
    head.append(&battery_picture(info.percent, info.percent <= 20 && info.status != "Charging" && !info.on_ac));
    let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
    words.set_valign(gtk::Align::Center);
    let percent = gtk::Label::new(Some(&format!("{}%", info.percent)));
    percent.add_css_class("bat-percent");
    percent.set_halign(gtk::Align::Start);
    words.append(&percent);
    let sub = gtk::Label::new(Some(&status_line(&info)));
    sub.add_css_class("bat-sub");
    sub.set_halign(gtk::Align::Start);
    words.append(&sub);
    head.append(&words);
    content.append(&head);

    content.append(&kv_row("Power source", if info.on_ac { "Power adapter" } else { "Battery" }));
    content.append(&kv_row("Health", &info.health.map(|h| format!("{h}%")).unwrap_or_else(|| "\u{2014}".into())));
    content.append(&kv_row("Charge cycles", &info.cycles.map(|c| c.to_string()).unwrap_or_else(|| "\u{2014}".into())));
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    // Battery saver: power-profiles-daemon's "power-saver" profile.
    let saver_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    saver_row.add_css_class("kv-row");
    let label = gtk::Label::new(Some("Battery saver"));
    label.set_hexpand(true);
    label.set_halign(gtk::Align::Start);
    saver_row.append(&label);
    let switch = gtk::Switch::new();
    switch.set_valign(gtk::Align::Center);
    match power_profile() {
        Some(profile) => {
            switch.set_active(profile == "power-saver");
            switch.connect_state_set(|_, on| {
                let _ = Command::new("powerprofilesctl").args(["set", if on { "power-saver" } else { "balanced" }]).status();
                gtk::glib::Propagation::Proceed
            });
        }
        None => {
            switch.set_sensitive(false);
            switch.set_tooltip_text(Some("Needs power-profiles-daemon, which isn't running here"));
        }
    }
    saver_row.append(&switch);
    content.append(&saver_row);

    let settings = gtk::Button::with_label("Battery Settings\u{2026}");
    settings.add_css_class("menu-item");
    settings.set_halign(gtk::Align::Start);
    settings.set_focusable(false);
    settings.connect_clicked(|_| pear_core::spawn_sibling_with("pear-settings", &["--page", "Performance"]));
    content.append(&settings);
    content
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(status: &str, on_ac: bool, minutes_left: Option<u32>) -> Info {
        Info { percent: 80, status: status.into(), on_ac, health: None, cycles: None, minutes_left }
    }

    #[test]
    fn the_status_line_says_what_the_battery_is_doing() {
        assert_eq!(status_line(&info("Charging", true, None)), "Charging");
        assert_eq!(status_line(&info("Full", true, None)), "Fully charged");
        assert_eq!(status_line(&info("Not charging", true, None)), "Plugged in, not charging");
        assert_eq!(status_line(&info("Not charging", false, None)), "Not charging");
        assert_eq!(status_line(&info("Discharging", false, Some(130))), "On battery, 2 h 10 min left");
        assert_eq!(status_line(&info("Discharging", false, Some(45))), "On battery, 45 min left");
        assert_eq!(status_line(&info("Discharging", false, None)), "On battery");
    }
}
