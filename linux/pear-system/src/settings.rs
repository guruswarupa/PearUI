//! System Settings, in the layout of Windows 11 Settings: a sidebar with your name and the categories, and on the
//! right a page of rows (icon, name, a line of explanation, and the control). Home, System, Bluetooth & devices,
//! Network & internet, Personalization, Apps, Accounts, Time & language, Privacy & security and Software Update.
//!
//! It changes the computer itself (sound, Wi-Fi, Bluetooth, time zone, power mode) through the tools Linux already
//! has: pactl, nmcli, bluetoothctl, timedatectl, powerprofilesctl and brightnessctl. Where one is missing, the page
//! says so instead of showing a dead control. PearUI's own options (Dock, menu bar, wallpaper) stay in PearUI Settings.

use std::{cell::RefCell, process::Command, rc::Rc};

use gtk4::{self as gtk, gio, glib, prelude::*};

// ---- running tools ----------------------------------------------------------------------------

/// stdout of a command, trimmed; empty if it is missing, fails or takes longer than `secs`.
fn run(program: &str, args: &[&str], secs: u32) -> String {
    Command::new("timeout")
        .arg(secs.to_string())
        .arg(program)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn have(program: &str) -> bool {
    std::env::var("PATH").unwrap_or_default().split(':').any(|d| std::path::Path::new(d).join(program).is_file())
}

fn fire(program: &str, args: &[&str]) {
    let _ = Command::new(program).args(args).spawn();
}

// ---- parsers (tested) ---------------------------------------------------------------------------

/// The first volume percentage in `pactl get-sink-volume` output.
pub fn parse_volume(out: &str) -> Option<u32> {
    out.split_whitespace().find_map(|w| w.strip_suffix('%')?.parse().ok())
}

/// "Mute: yes" -> true.
pub fn parse_mute(out: &str) -> bool {
    out.trim().ends_with("yes")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    pub in_use: bool,
    pub ssid: String,
    pub signal: u32,
    pub secured: bool,
}

/// `nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY dev wifi list`: fields are separated by ':' and a literal ':' is "\:".
pub fn parse_networks(out: &str) -> Vec<Network> {
    let mut seen = std::collections::HashSet::new();
    let mut list: Vec<Network> = out
        .lines()
        .filter_map(|line| {
            let mut fields: Vec<String> = Vec::new();
            let mut cur = String::new();
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\\' if chars.peek() == Some(&':') => {
                        cur.push(':');
                        chars.next();
                    }
                    ':' => fields.push(std::mem::take(&mut cur)),
                    c => cur.push(c),
                }
            }
            fields.push(cur);
            if fields.len() < 4 || fields[1].is_empty() {
                return None;
            }
            Some(Network { in_use: fields[0] == "*", ssid: fields[1].clone(), signal: fields[2].parse().unwrap_or(0), secured: !fields[3].is_empty() && fields[3] != "--" })
        })
        .filter(|n| seen.insert(n.ssid.clone()))
        .collect();
    list.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    list
}

/// `bluetoothctl devices`: "Device AA:BB:CC:DD:EE:FF Name".
pub fn parse_devices(out: &str) -> Vec<(String, String)> {
    out.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("Device ")?;
            let (mac, name) = rest.split_once(' ')?;
            Some((mac.to_string(), name.trim().to_string()))
        })
        .collect()
}

/// The first percentage of `brightnessctl -m`: "intel_backlight,backlight,500,50%,1000".
pub fn parse_brightness(out: &str) -> Option<u32> {
    out.split(',').find_map(|f| f.trim().strip_suffix('%')?.parse().ok())
}

/// Number of lines that name a package in an "updates available" listing.
pub fn count_updates(out: &str) -> usize {
    out.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("Listing") && !l.starts_with("Last metadata") && !l.starts_with("Obsoleting")).count()
}

// ---- building blocks ------------------------------------------------------------------------------

fn icon(name: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(name);
    i.set_pixel_size(20);
    i.add_css_class("set-icon");
    i
}

/// A line icon drawn in the text colour, so it matches the other sidebar icons in every theme and icon pack.
/// "dock": a screen with the Dock and its apps along the bottom. "personalize": a palette with paint dabs.
fn drawn_icon(kind: &'static str) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(20);
    area.set_content_height(20);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(move |w, cr, width, height| {
        use std::f64::consts::PI;
        let c = w.color();
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
        cr.set_line_width(1.5);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.translate((width as f64 - 20.0) / 2.0, (height as f64 - 20.0) / 2.0);
        match kind {
            "dock" => {
                // The screen.
                rounded(cr, 2.0, 3.0, 16.0, 14.0, 2.5);
                let _ = cr.stroke();
                // The Dock: a plate near the bottom with three apps on it.
                rounded(cr, 5.0, 11.5, 10.0, 4.0, 1.8);
                let _ = cr.stroke();
                for x in [7.5, 10.0, 12.5] {
                    cr.arc(x, 13.5, 0.7, 0.0, 2.0 * PI);
                    let _ = cr.fill();
                }
            }
            _ => {
                // A palette: a round outline with a notch for the thumb, and four dabs of paint.
                cr.new_sub_path();
                cr.arc(10.0, 10.0, 8.0, -0.15 * PI, 1.55 * PI);
                cr.curve_to(10.5, 17.0, 11.5, 15.0, 13.0, 15.0);
                cr.curve_to(15.5, 15.0, 17.2, 14.8, 18.0, 12.5);
                let _ = cr.stroke();
                for (x, y) in [(6.3, 9.0), (8.4, 5.8), (12.3, 5.8), (14.7, 9.0)] {
                    cr.arc(x, y, 1.2, 0.0, 2.0 * PI);
                    let _ = cr.fill();
                }
            }
        }
    });
    area
}

fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// One row: icon, name and explanation on the left, the control on the right.
fn row(icon_name: &str, title: &str, description: &str, control: Option<&gtk::Widget>) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    line.add_css_class("set-row");
    line.append(&icon(icon_name));
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    text.append(&t);
    if !description.is_empty() {
        let d = gtk::Label::new(Some(description));
        d.add_css_class("set-desc");
        d.set_xalign(0.0);
        d.set_wrap(true);
        text.append(&d);
    }
    line.append(&text);
    if let Some(c) = control {
        c.set_valign(gtk::Align::Center);
        line.append(c);
    }
    line
}

fn group(rows: &[gtk::Box]) -> gtk::Box {
    let g = gtk::Box::new(gtk::Orientation::Vertical, 0);
    g.add_css_class("set-group");
    for r in rows {
        g.append(r);
    }
    g
}

fn switch(on: bool, changed: impl Fn(bool) + 'static) -> gtk::Switch {
    let s = gtk::Switch::new();
    s.set_active(on);
    s.connect_state_set(move |_, state| {
        changed(state);
        glib::Propagation::Proceed
    });
    s
}

fn slider(value: u32, changed: impl Fn(u32) + 'static) -> gtk::Scale {
    let s = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    s.set_value(value as f64);
    s.set_draw_value(false);
    s.set_width_request(240);
    s.connect_value_changed(move |s| changed(s.value() as u32));
    s
}

fn button(label: &str, on_click: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(label);
    b.add_css_class("sys-pill");
    b.connect_clicked(move |_| on_click());
    b
}

fn title(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class("set-title");
    l.set_xalign(0.0);
    l
}

fn section(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class("set-section");
    l.set_xalign(0.0);
    l
}

fn page_of(widgets: Vec<gtk::Widget>) -> gtk::ScrolledWindow {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.set_margin_top(24);
    body.set_margin_bottom(28);
    body.set_margin_start(36);
    body.set_margin_end(36);
    for w in widgets {
        body.append(&w);
    }
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);
    scroll.set_child(Some(&body));
    scroll
}

/// A box a page can fill in later (after a slow command finishes).
fn placeholder(text: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let l = gtk::Label::new(Some(text));
    l.add_css_class("set-desc");
    l.set_xalign(0.0);
    b.append(&l);
    b
}

fn replace(target: &gtk::Box, content: &gtk::Widget) {
    while let Some(c) = target.first_child() {
        target.remove(&c);
    }
    target.append(content);
}

fn open_terminal_with(command: &str) {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = std::path::Path::new(&dir).join("pear");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("terminal-run"), command);
    }
    pear_core::spawn_sibling("pear-terminal");
}

fn user_name() -> String {
    std::env::var("USER").unwrap_or_else(|_| "user".into())
}

/// The name in the passwd file's comment field, else the login name.
fn full_name() -> String {
    let entry = run("getent", &["passwd", &user_name()], 2);
    entry.split(':').nth(4).map(|g| g.split(',').next().unwrap_or("").trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(user_name)
}


// ---- the profile: photo and display name -----------------------------------------------------------

thread_local! {
    /// Every avatar on screen, so a new photo shows everywhere at once.
    static AVATARS: RefCell<Vec<glib::WeakRef<gtk::DrawingArea>>> = const { RefCell::new(Vec::new()) };
    /// Your photo, loaded.
    static FACE: RefCell<Option<Option<gtk::gdk_pixbuf::Pixbuf>>> = const { RefCell::new(None) };
}

/// `~/.face`, the picture login screens and other desktops use for your account.
fn face_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".face")
}

fn profile_file() -> std::path::PathBuf {
    pear_core::Config::path().with_file_name("profile")
}

/// The name shown for you: the one you set here, else the account's full name, else the login name.
pub fn display_name() -> String {
    std::fs::read_to_string(profile_file())
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("name=").map(|n| n.trim().to_string())))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(full_name)
}

fn save_display_name(name: &str) {
    let path = profile_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, format!("name={}\n", name.trim().replace('\n', " ")));
}

fn face() -> Option<gtk::gdk_pixbuf::Pixbuf> {
    FACE.with(|f| f.borrow_mut().get_or_insert_with(|| gtk::gdk_pixbuf::Pixbuf::from_file(face_path()).ok()).clone())
}

/// A round picture of you: your photo (cropped to fill the circle), or a person if there is none.
fn avatar(size: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_halign(gtk::Align::Start);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let r = w.min(h) / 2.0;
        cr.arc(w / 2.0, h / 2.0, r, 0.0, std::f64::consts::TAU);
        match face() {
            Some(pixbuf) => {
                let _ = cr.save();
                cr.clip();
                let (pw, ph) = (pixbuf.width() as f64, pixbuf.height() as f64);
                let scale = (w / pw).max(h / ph);
                cr.translate((w - pw * scale) / 2.0, (h - ph * scale) / 2.0);
                cr.scale(scale, scale);
                cr.set_source_pixbuf(&pixbuf, 0.0, 0.0);
                cr.source().set_filter(gtk::cairo::Filter::Bilinear);
                let _ = cr.paint();
                let _ = cr.restore();
            }
            None => {
                let (tr, tg, tb) = pear_ui::text_rgb();
                cr.set_source_rgba(tr, tg, tb, 0.16);
                let _ = cr.fill();
                // Head and shoulders.
                cr.set_source_rgba(tr, tg, tb, 0.8);
                cr.arc(w / 2.0, h * 0.40, r * 0.30, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                let _ = cr.save();
                cr.arc(w / 2.0, h / 2.0, r, 0.0, std::f64::consts::TAU);
                cr.clip();
                cr.arc(w / 2.0, h * 0.98, r * 0.62, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                let _ = cr.restore();
            }
        }
    });
    pear_ui::register_drawing(&area);
    AVATARS.with(|a| a.borrow_mut().push(area.downgrade()));
    area
}

/// Reads the photo again and redraws every avatar.
fn refresh_avatars() {
    FACE.with(|f| *f.borrow_mut() = None);
    AVATARS.with(|a| {
        a.borrow_mut().retain(|w| w.upgrade().is_some());
        for w in a.borrow().iter() {
            if let Some(area) = w.upgrade() {
                area.queue_draw();
            }
        }
    });
}

/// Crops a picture to a square, scales it to 256 px and saves it as the profile photo.
fn store_photo(source: &std::path::Path) -> bool {
    let Ok(pixbuf) = gtk::gdk_pixbuf::Pixbuf::from_file(source) else { return false };
    let side = pixbuf.width().min(pixbuf.height());
    let square = pixbuf.new_subpixbuf((pixbuf.width() - side) / 2, (pixbuf.height() - side) / 2, side, side);
    let Some(scaled) = square.scale_simple(256, 256, gtk::gdk_pixbuf::InterpType::Bilinear) else { return false };
    scaled.savev(face_path(), "png", &[]).is_ok()
}

fn choose_photo(window: &gtk::Window) {
    let filter = gtk::FileFilter::new();
    filter.add_mime_type("image/*");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title("Choose a profile picture").filters(&filters).build();
    dialog.open(Some(window), None::<&gio::Cancellable>, |result| {
        if let Some(path) = result.ok().and_then(|f| f.path()) {
            if store_photo(&path) {
                refresh_avatars();
            }
        }
    });
}

// ---- pages ------------------------------------------------------------------------------------------

fn home(go: Rc<dyn Fn(&str)>) -> gtk::Widget {
    let report = pear_core::sysinfo::gather(None, pear_ui::is_dark(), 100);
    let pc = run("hostname", &[], 1);

    let card = |icon_name: &str, head: &str, sub: &str, target: &'static str, go: &Rc<dyn Fn(&str)>| {
        let b = gtk::Button::new();
        b.add_css_class("set-card");
        b.set_focusable(false);
        let col = gtk::Box::new(gtk::Orientation::Vertical, 6);
        col.set_halign(gtk::Align::Start);
        let i = gtk::Image::from_icon_name(icon_name);
        i.set_pixel_size(30);
        i.set_halign(gtk::Align::Start);
        let h = gtk::Label::new(Some(head));
        h.set_xalign(0.0);
        h.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let s = gtk::Label::new(Some(sub));
        s.add_css_class("set-desc");
        s.set_xalign(0.0);
        s.set_ellipsize(gtk::pango::EllipsizeMode::End);
        col.append(&i);
        col.append(&h);
        col.append(&s);
        b.set_child(Some(&col));
        let go = go.clone();
        b.connect_clicked(move |_| go(target));
        b
    };

    let wifi = run("nmcli", &["-t", "-f", "ACTIVE,SSID", "dev", "wifi"], 2).lines().find_map(|l| l.strip_prefix("yes:").map(str::to_string));
    let network = match (&wifi, report.network.is_some()) {
        (Some(ssid), _) => ssid.clone(),
        (None, true) => "Connected".into(),
        _ => "Not connected".into(),
    };
    let bt = run("bluetoothctl", &["show"], 2);
    let bluetooth = if bt.is_empty() { "No adapter" } else if bt.contains("Powered: yes") { "On" } else { "Off" };

    let cards = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    cards.set_homogeneous(true);
    cards.append(&card("computer-symbolic", if pc.is_empty() { "This PC" } else { &pc }, report.model.as_deref().unwrap_or("Linux PC"), "system", &go));
    cards.append(&card("network-wireless-symbolic", "Network", &network, "network", &go));
    cards.append(&card("bluetooth-symbolic", "Bluetooth", bluetooth, "bluetooth", &go));
    cards.append(&card("software-update-available-symbolic", "Software Update", "Check for updates", "update", &go));

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let big = avatar(72);
    let names = gtk::Box::new(gtk::Orientation::Vertical, 2);
    names.set_valign(gtk::Align::Center);
    let n = gtk::Label::new(Some(&display_name()));
    n.add_css_class("set-title");
    n.set_xalign(0.0);
    n.set_margin_bottom(0);
    let m = gtk::Label::new(Some(&format!("{}  \u{b7}  {}", if pc.is_empty() { "This PC".to_string() } else { pc.clone() }, report.model.as_deref().unwrap_or("Linux PC"))));
    m.add_css_class("set-desc");
    m.set_xalign(0.0);
    names.append(&n);
    names.append(&m);
    top.append(&big);
    top.append(&names);
    top.set_margin_bottom(10);

    let more = group(&[
        {
            let line = row("preferences-desktop-theme-symbolic", "Personalization", "Theme, wallpaper, Dock and menu bar", Some(&button("Open", { let go = go.clone(); move || go("personalization") }).upcast()));
            if let Some(old) = line.first_child() {
                line.remove(&old);
            }
            line.prepend(&drawn_icon("personalize"));
            line
        },
        row("system-users-symbolic", "Accounts", &display_name(), Some(&button("Open", { let go = go.clone(); move || go("accounts") }).upcast())),
    ]);
    let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 8);
    wrapper.append(&top);
    wrapper.append(&cards);
    wrapper.append(&section("Quick links"));
    wrapper.append(&more);
    page_of(vec![wrapper.upcast()]).upcast()
}

fn system_page() -> gtk::Widget {
    let mut out: Vec<gtk::Widget> = vec![title("System").upcast()];

    // Display
    let monitor = gtk::gdk::Display::default().and_then(|d| d.monitors().item(0)).and_then(|m| m.downcast::<gtk::gdk::Monitor>().ok());
    let resolution = monitor.map(|m| format!("{} \u{d7} {}", m.geometry().width(), m.geometry().height())).unwrap_or_default();
    let brightness = run("brightnessctl", &["-m"], 2);
    let mut display_rows = vec![row("video-display-symbolic", "Display", &format!("Resolution {resolution}"), None)];
    match parse_brightness(&brightness) {
        Some(b) => display_rows.push(row("display-brightness-symbolic", "Brightness", "Adjust the brightness of the built-in display", Some(&slider(b, |v| fire("brightnessctl", &["set", &format!("{v}%")])).upcast()))),
        None => display_rows.push(row("display-brightness-symbolic", "Brightness", "This display has no brightness control", None)),
    }
    out.push(section("Display").upcast());
    out.push(group(&display_rows).upcast());

    // Sound
    out.push(section("Sound").upcast());
    let have_pactl = have("pactl");
    let mut sound_rows = Vec::new();
    if have_pactl {
        let vol = parse_volume(&run("pactl", &["get-sink-volume", "@DEFAULT_SINK@"], 2));
        let muted = parse_mute(&run("pactl", &["get-sink-mute", "@DEFAULT_SINK@"], 2));
        match vol {
            Some(v) => {
                sound_rows.push(row("audio-volume-high-symbolic", "Output volume", &run("pactl", &["get-default-sink"], 2), Some(&slider(v, |v| fire("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &format!("{v}%")])).upcast())));
                sound_rows.push(row("audio-volume-muted-symbolic", "Mute", "Silence the output", Some(&switch(muted, |on| fire("pactl", &["set-sink-mute", "@DEFAULT_SINK@", if on { "1" } else { "0" }])).upcast())));
            }
            None => sound_rows.push(row("audio-volume-muted-symbolic", "Output", "No sound output was found", None)),
        }
        for (kind, label, icon_name) in [("sinks", "Output device", "audio-speakers-symbolic"), ("sources", "Input device", "audio-input-microphone-symbolic")] {
            let devices: Vec<String> = run("pactl", &["list", "short", kind], 2)
                .lines()
                .filter_map(|l| l.split('\t').nth(1).map(str::to_string))
                .filter(|n| !n.ends_with(".monitor"))
                .collect();
            if devices.len() > 1 {
                let current = run("pactl", &[if kind == "sinks" { "get-default-sink" } else { "get-default-source" }], 2);
                let refs: Vec<&str> = devices.iter().map(String::as_str).collect();
                let drop = gtk::DropDown::new(Some(gtk::StringList::new(&refs)), gtk::Expression::NONE);
                drop.set_width_request(260);
                if let Some(i) = devices.iter().position(|d| *d == current) {
                    drop.set_selected(i as u32);
                }
                let command = if kind == "sinks" { "set-default-sink" } else { "set-default-source" };
                let devices = Rc::new(devices);
                drop.connect_selected_notify(move |d| {
                    if let Some(name) = devices.get(d.selected() as usize) {
                        fire("pactl", &[command, name]);
                    }
                });
                sound_rows.push(row(icon_name, label, "Choose where sound goes or comes from", Some(&drop.upcast())));
            }
        }
        if let Some(v) = parse_volume(&run("pactl", &["get-source-volume", "@DEFAULT_SOURCE@"], 2)) {
            sound_rows.push(row("audio-input-microphone-symbolic", "Input volume", &run("pactl", &["get-default-source"], 2), Some(&slider(v, |v| fire("pactl", &["set-source-volume", "@DEFAULT_SOURCE@", &format!("{v}%")])).upcast())));
        }
    } else {
        sound_rows.push(row("audio-volume-muted-symbolic", "Sound", "pactl (PulseAudio or PipeWire) is not installed", None));
    }
    out.push(group(&sound_rows).upcast());

    // Notifications
    out.push(section("Notifications").upcast());
    let config = pear_core::Config::load();
    out.push(group(&[row("preferences-system-notifications-symbolic", "Notifications", "Show the notification bell in the menu bar", Some(&switch(config.show_notifications, |on| {
        let mut c = pear_core::Config::load();
        c.show_notifications = on;
        let _ = c.save();
    }).upcast()))]).upcast());

    // Power & battery
    out.push(section("Power & battery").upcast());
    let mut power_rows = Vec::new();
    if let Some(b) = std::fs::read_dir("/sys/class/power_supply").ok().and_then(|d| {
        d.flatten().find_map(|e| {
            let p = e.path();
            (std::fs::read_to_string(p.join("type")).ok()?.trim() == "Battery").then(|| {
                let cap = std::fs::read_to_string(p.join("capacity")).unwrap_or_default().trim().to_string();
                let st = std::fs::read_to_string(p.join("status")).unwrap_or_default().trim().to_string();
                format!("{cap}% \u{b7} {st}")
            })
        })
    }) {
        power_rows.push(row("battery-symbolic", "Battery", &b, None));
    }
    if have("powerprofilesctl") {
        let now = run("powerprofilesctl", &["get"], 2);
        let names = ["power-saver", "balanced", "performance"];
        let labels = gtk::StringList::new(&["Best power efficiency", "Balanced", "Best performance"]);
        let drop = gtk::DropDown::new(Some(labels), gtk::Expression::NONE);
        drop.set_selected(names.iter().position(|n| *n == now).unwrap_or(1) as u32);
        drop.connect_selected_notify(move |d| fire("powerprofilesctl", &["set", names[(d.selected() as usize).min(2)]]));
        power_rows.push(row("preferences-system-power-symbolic", "Power mode", "Balance performance and battery life", Some(&drop.upcast())));
    }
    if power_rows.is_empty() {
        power_rows.push(row("preferences-system-power-symbolic", "Power", "No battery or power profiles on this computer", None));
    }
    out.push(group(&power_rows).upcast());

    // Storage
    out.push(section("Storage").upcast());
    let report = pear_core::sysinfo::gather(None, pear_ui::is_dark(), 100);
    let storage_text = report.disk.as_ref().map(|d| format!("{:.0} GB used of {:.0} GB", d.used, d.total)).unwrap_or_else(|| "Unknown".into());
    let bar = gtk::LevelBar::new();
    bar.add_css_class("sys-meter");
    bar.set_value(report.disk.as_ref().map(|d| d.used / d.total.max(0.001)).unwrap_or(0.0).clamp(0.0, 1.0));
    bar.set_width_request(220);
    out.push(group(&[row("drive-harddisk-symbolic", "Storage", &storage_text, Some(&bar.upcast()))]).upcast());

    // About
    out.push(section("About").upcast());
    out.push(group(&[row("help-about-symbolic", "About This PC", "Specifications of this computer", Some(&button("Open", || pear_core::spawn_sibling_with("pear-system", &["about"])).upcast()))]).upcast());
    page_of(out).upcast()
}

fn bluetooth_page() -> gtk::Widget {
    let mut out: Vec<gtk::Widget> = vec![title("Bluetooth & devices").upcast()];
    let show = run("bluetoothctl", &["show"], 2);
    if show.is_empty() {
        out.push(group(&[row("bluetooth-disabled-symbolic", "Bluetooth", "No Bluetooth adapter was found (or the Bluetooth service is not running)", None)]).upcast());
        return page_of(out).upcast();
    }
    let powered = show.contains("Powered: yes");
    out.push(group(&[row("bluetooth-symbolic", "Bluetooth", "Connect to wireless devices", Some(&switch(powered, |on| fire("bluetoothctl", &["power", if on { "on" } else { "off" }])).upcast()))]).upcast());
    out.push(section("Your devices").upcast());
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let devices = parse_devices(&run("bluetoothctl", &["devices"], 3));
    if devices.is_empty() {
        list.append(&group(&[row("bluetooth-symbolic", "No devices", "Pair a device with bluetoothctl or its pairing button", None)]));
    }
    let mut rows = Vec::new();
    for (mac, name) in devices {
        let connected = run("bluetoothctl", &["info", &mac], 2).contains("Connected: yes");
        let b = gtk::Button::with_label(if connected { "Disconnect" } else { "Connect" });
        b.add_css_class("sys-pill");
        let mac2 = mac.clone();
        b.connect_clicked(move |b| {
            let now_connected = b.label().as_deref() == Some("Disconnect");
            fire("bluetoothctl", &[if now_connected { "disconnect" } else { "connect" }, &mac2]);
            b.set_label(if now_connected { "Connect" } else { "Disconnect" });
        });
        rows.push(row("input-mouse-symbolic", &name, &if connected { format!("Connected \u{b7} {mac}") } else { mac }, Some(&b.upcast())));
    }
    if !rows.is_empty() {
        list.append(&group(&rows));
    }
    out.push(list.upcast());
    page_of(out).upcast()
}

fn network_page(window: gtk::Window) -> gtk::Widget {
    let mut out: Vec<gtk::Widget> = vec![title("Network & internet").upcast()];
    if !have("nmcli") {
        out.push(group(&[row("network-wireless-symbolic", "Network", "NetworkManager (nmcli) is not installed", None)]).upcast());
        return page_of(out).upcast();
    }
    let on = run("nmcli", &["radio", "wifi"], 2) == "enabled";
    let list = placeholder("Looking for networks\u{2026}");
    out.push(group(&[row("network-wireless-symbolic", "Wi-Fi", "Connect to wireless networks", Some(&switch(on, |state| fire("nmcli", &["radio", "wifi", if state { "on" } else { "off" }])).upcast()))]).upcast());
    out.push(section("Available networks").upcast());
    out.push(list.clone().upcast());

    // Wired connections.
    let mut wired = Vec::new();
    if let Ok(dir) = std::fs::read_dir("/sys/class/net") {
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "lo" || e.path().join("wireless").exists() {
                continue;
            }
            let state = std::fs::read_to_string(e.path().join("operstate")).unwrap_or_default().trim().to_string();
            wired.push(row("network-wired-symbolic", &name, &state, None));
        }
    }
    if !wired.is_empty() {
        out.push(section("Ethernet").upcast());
        out.push(group(&wired).upcast());
    }

    // The scan can take seconds, so it runs off the main thread.
    glib::spawn_future_local(async move {
        let listing = gio::spawn_blocking(|| run("nmcli", &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list"], 12)).await.unwrap_or_default();
        let networks = parse_networks(&listing);
        if networks.is_empty() {
            replace(&list, &group(&[row("network-wireless-offline-symbolic", "No networks", if on { "Nothing in range" } else { "Turn Wi-Fi on to see networks" }, None)]).upcast());
            return;
        }
        let mut rows = Vec::new();
        for n in networks.into_iter().take(12) {
            let level = if n.signal > 66 { "excellent" } else if n.signal > 33 { "good" } else { "weak" };
            let name = n.ssid.clone();
            let b = gtk::Button::with_label(if n.in_use { "Disconnect" } else { "Connect" });
            b.add_css_class("sys-pill");
            let window = window.clone();
            let (ssid, secured, in_use) = (n.ssid.clone(), n.secured, n.in_use);
            b.connect_clicked(move |_| {
                if in_use {
                    fire("nmcli", &["connection", "down", "id", &ssid]);
                } else if secured {
                    ask_password(&window, &ssid);
                } else {
                    fire("nmcli", &["dev", "wifi", "connect", &ssid]);
                }
            });
            let desc = format!("{}{}", if n.in_use { "Connected \u{b7} " } else { "" }, if n.secured { format!("Secured \u{b7} {level}") } else { format!("Open \u{b7} {level}") });
            rows.push(row(if n.signal > 50 { "network-wireless-signal-good-symbolic" } else { "network-wireless-signal-ok-symbolic" }, &name, &desc, Some(&b.upcast())));
        }
        replace(&list, &group(&rows).upcast());
    });
    page_of(out).upcast()
}

/// A small window asking for the network's password, then joining it.
fn ask_password(parent: &gtk::Window, ssid: &str) {
    let dialog = gtk::Window::builder().transient_for(parent).modal(true).title("Join network").default_width(360).build();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    body.set_margin_top(18);
    body.set_margin_bottom(18);
    body.set_margin_start(20);
    body.set_margin_end(20);
    let label = gtk::Label::new(Some(&format!("Enter the password for \u{201c}{ssid}\u{201d}")));
    label.set_xalign(0.0);
    let entry = gtk::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    let cancel = button("Cancel", { let d = dialog.clone(); move || d.close() });
    let join = button("Join", {
        let (d, entry, ssid) = (dialog.clone(), entry.clone(), ssid.to_string());
        move || {
            fire("nmcli", &["dev", "wifi", "connect", &ssid, "password", &entry.text()]);
            d.close();
        }
    });
    buttons.append(&cancel);
    buttons.append(&join);
    body.append(&label);
    body.append(&entry);
    body.append(&buttons);
    dialog.set_child(Some(&body));
    dialog.present();
}

fn personalization_page(window: &gtk::ApplicationWindow) -> gtk::Widget {
    let config = pear_core::Config::load();
    let labels = gtk::StringList::new(&["Light", "Dark", "Automatic"]);
    let drop = gtk::DropDown::new(Some(labels), gtk::Expression::NONE);
    drop.set_selected(match config.theme {
        pear_core::Theme::Light => 0,
        pear_core::Theme::Dark => 1,
        pear_core::Theme::System => 2,
    });
    drop.connect_selected_notify(|d| {
        let mut c = pear_core::Config::load();
        c.theme = match d.selected() {
            0 => pear_core::Theme::Light,
            1 => pear_core::Theme::Dark,
            _ => pear_core::Theme::System,
        };
        let _ = c.save();
    });

    // Icon theme: any theme installed on this computer, applied to the Dock, All Apps, search and these settings.
    let themes = pear_core::icon_themes();
    let mut labels: Vec<&str> = vec!["Automatic"];
    labels.extend(themes.iter().map(String::as_str));
    let icon_drop = gtk::DropDown::new(Some(gtk::StringList::new(&labels)), gtk::Expression::NONE);
    icon_drop.set_width_request(230);
    icon_drop.set_enable_search(true);
    icon_drop.set_selected(themes.iter().position(|t| *t == config.icon_theme).map(|i| i as u32 + 1).unwrap_or(0));
    {
        let themes = themes.clone();
        icon_drop.connect_selected_notify(move |d| {
            let mut c = pear_core::Config::load();
            c.icon_theme = match d.selected() {
                0 => String::new(),
                n => themes.get(n as usize - 1).cloned().unwrap_or_default(),
            };
            let _ = c.save();
        });
    }
    let whitesur_installed = themes.iter().any(|t| t.starts_with("WhiteSur"));
    let get_whitesur = button(if whitesur_installed { "Update" } else { "Install" }, || {
        open_terminal_with("rm -rf /tmp/WhiteSur-icons && git clone --depth 1 https://github.com/vinceliuice/WhiteSur-icon-theme /tmp/WhiteSur-icons && /tmp/WhiteSur-icons/install.sh -d \"$HOME/.local/share/icons\" && echo && echo 'Done. Choose WhiteSur in System Settings > Personalization > Icon theme.'");
    });

    // One app's own icon: pick the app, then a picture, a macOSicons icon, or back to the original.
    let apps = pear_ui::user_apps();
    let names: Vec<String> = apps.iter().map(|a| a.name().to_string()).collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let app_drop = gtk::DropDown::new(Some(gtk::StringList::new(&name_refs)), gtk::Expression::NONE);
    app_drop.set_width_request(230);
    app_drop.set_enable_search(true);
    let chosen_id = {
        let (apps, app_drop) = (apps.clone(), app_drop.clone());
        move || apps.get(app_drop.selected() as usize).and_then(|a| a.id()).map(|i| i.to_string())
    };
    let overrides = gtk::Box::new(gtk::Orientation::Vertical, 0);
    overrides.add_css_class("set-group");
    let refill: Rc<dyn Fn()> = {
        let (overrides, apps) = (overrides.clone(), apps.clone());
        let slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
        let slot2 = slot.clone();
        let f: Rc<dyn Fn()> = Rc::new(move || {
            while let Some(child) = overrides.first_child() {
                overrides.remove(&child);
            }
            let config = pear_core::Config::load();
            if config.app_icons.is_empty() {
                overrides.set_visible(false);
                return;
            }
            overrides.set_visible(true);
            for (id, file) in &config.app_icons {
                let name = apps.iter().find(|a| a.id().is_some_and(|i| i.as_str() == id)).map(|a| a.name().to_string()).unwrap_or_else(|| id.trim_end_matches(".desktop").to_string());
                let picture = gtk::Image::from_file(file);
                picture.set_pixel_size(32);
                let reset = {
                    let (id, slot) = (id.clone(), slot2.clone());
                    button("Use original", move || {
                        pear_ui::set_app_icon(&id, None);
                        if let Some(f) = slot.borrow().as_ref() {
                            f();
                        }
                    })
                };
                let line = row("", &name, &file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), Some(&reset.upcast()));
                if let Some(first) = line.first_child() {
                    if let Some(img) = first.downcast_ref::<gtk::Image>() {
                        img.set_from_file(Some(file));
                        img.set_pixel_size(32);
                    } else {
                        line.prepend(&picture);
                    }
                }
                overrides.append(&line);
            }
        });
        *slot.borrow_mut() = Some(f.clone());
        f
    };
    refill();
    let pick = {
        let chosen_id = chosen_id.clone();
        button("Choose icon\u{2026}", move || {
            if let Some(id) = chosen_id() {
                pear_core::spawn_sibling_with("pear-system", &["pickicon", &id]);
            }
        })
    };
    let mac = {
        let chosen_id = chosen_id.clone();
        button("macOS icon\u{2026}", move || {
            if let Some(id) = chosen_id() {
                pear_core::spawn_sibling_with("pear-system", &["macicon", &id]);
            }
        })
    };
    let reset_one = {
        let (chosen_id, refill) = (chosen_id.clone(), refill.clone());
        button("Use original", move || {
            if let Some(id) = chosen_id() {
                pear_ui::set_app_icon(&id, None);
                refill();
            }
        })
    };
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    buttons.append(&pick);
    buttons.append(&mac);
    buttons.append(&reset_one);
    // The page does not follow outside changes, so the list of changed apps is refreshed when you come back to it.
    let key = gtk::Entry::new();
    key.set_visibility(false);
    key.set_width_request(230);
    key.set_placeholder_text(Some("Paste your key"));
    key.set_text(&config.macicons_key);
    key.connect_changed(|e| {
        let mut c = pear_core::Config::load();
        c.macicons_key = e.text().trim().to_string();
        let _ = c.save();
    });
    let get_key = button("Get a free key", || {
        let _ = gio::AppInfo::launch_default_for_uri("https://macosicons.com", None::<&gio::AppLaunchContext>);
    });
    let key_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    key_box.append(&key);
    key_box.append(&get_key);

    let app_row = row("applications-graphics-symbolic", "Change one app's icon", "Pick the app, then a picture of your own or one from macOSicons. You can also right-click an icon in the Dock or in All Apps.", Some(&app_drop.upcast()));
    buttons.add_css_class("set-row");

    page_of(vec![
        title("Personalization").upcast(),
        section("Background").upcast(),
        crate::wallpapers::embedded(window),
        section("Appearance").upcast(),
        group(&[row("display-brightness-symbolic", "Choose your mode", "Light, dark, or follow the system", Some(&drop.upcast()))]).upcast(),
        section("Accent colour").upcast(),
        group(&[row("applications-graphics-symbolic", "Accent colour", "Colours selections, switches and highlights in every PearUI app", Some(&accent_swatches().upcast()))]).upcast(),
        section("Icon theme").upcast(),
        group(&[
            row("applications-graphics-symbolic", "Icon theme", &format!("{} installed. Changes the Dock, All Apps, search and Settings.", themes.len()), Some(&icon_drop.upcast())),
            row("folder-download-symbolic", "WhiteSur icons", "The macOS-style icon theme (downloads from GitHub, about 100 MB)", Some(&get_whitesur.upcast())),
        ])
        .upcast(),
        section("App icons").upcast(),
        group(&[app_row, buttons]).upcast(),
        overrides.upcast(),
        group(&[row("dialog-password-symbolic", "macOSicons key", "Your own free key from macosicons.com. It stays on this computer.", Some(&key_box.upcast()))]).upcast(),
    ])
    .upcast()
}

/// A row with a dropdown of the apps that can open `mime`, set as the default when you choose one.
fn default_app_row(icon_name: &str, label: &str, mime: &'static str) -> gtk::Box {
    let apps = gio::AppInfo::all_for_type(mime);
    let names: Vec<String> = apps.iter().map(|a| a.name().to_string()).collect();
    if apps.is_empty() {
        return row(icon_name, label, "No app installed for this", None);
    }
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let drop = gtk::DropDown::new(Some(gtk::StringList::new(&refs)), gtk::Expression::NONE);
    drop.set_width_request(220);
    let current = gio::AppInfo::default_for_type(mime, false).and_then(|d| d.id());
    if let Some(i) = apps.iter().position(|a| a.id() == current) {
        drop.set_selected(i as u32);
    }
    let apps = Rc::new(apps);
    drop.connect_selected_notify(move |d| {
        if let Some(app) = apps.get(d.selected() as usize) {
            let _ = app.set_as_default_for_type(mime);
        }
    });
    row(icon_name, label, mime, Some(&drop.upcast()))
}

fn apps_page() -> gtk::Widget {
    let count = pear_ui::user_apps().len();
    page_of(vec![
        title("Apps").upcast(),
        group(&[
            row("view-app-grid-symbolic", "All Apps", &format!("{count} apps are shown in All Apps"), Some(&button("Open", || pear_core::spawn_sibling("pear-launcher")).upcast())),
            row("system-software-install-symbolic", "Install or remove apps", "Use the pm shortcuts in Terminal, for example pm i vlc or pm s firefox", Some(&button("Open Terminal", || open_terminal_with("pm help")).upcast())),
        ])
        .upcast(),
        section("Default apps").upcast(),
        group(&[
            default_app_row("web-browser-symbolic", "Web browser", "x-scheme-handler/https"),
            default_app_row("system-file-manager-symbolic", "File manager", "inode/directory"),
            default_app_row("text-editor-symbolic", "Text editor", "text/plain"),
            default_app_row("image-x-generic-symbolic", "Photos", "image/png"),
            default_app_row("video-x-generic-symbolic", "Videos", "video/mp4"),
            default_app_row("audio-x-generic-symbolic", "Music", "audio/mpeg"),
            default_app_row("mail-unread-symbolic", "Email", "x-scheme-handler/mailto"),
        ])
        .upcast(),
    ])
    .upcast()
}

fn accounts_page(window: gtk::Window) -> gtk::Widget {
    let user = user_name();
    let home_dir = std::env::var("HOME").unwrap_or_default();
    let admin = run("id", &["-nG"], 1).split_whitespace().any(|g| g == "wheel" || g == "sudo");

    // Your picture and name, large.
    let photo = avatar(96);
    let name = gtk::Entry::new();
    name.set_text(&display_name());
    name.set_width_request(260);
    name.add_css_class("set-name-entry");
    let save_name = {
        let name = name.clone();
        move || {
            save_display_name(&name.text());
        }
    };
    {
        let save = save_name.clone();
        name.connect_activate(move |_| save());
    }
    let focus = gtk::EventControllerFocus::new();
    {
        let save = save_name.clone();
        focus.connect_leave(move |_| save());
    }
    name.add_controller(focus);
    let sub = gtk::Label::new(Some(&format!("{user}  \u{b7}  {}", if admin { "Administrator" } else { "Standard user" })));
    sub.add_css_class("set-desc");
    sub.set_xalign(0.0);
    let who = gtk::Box::new(gtk::Orientation::Vertical, 6);
    who.set_valign(gtk::Align::Center);
    who.append(&name);
    who.append(&sub);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 20);
    top.set_margin_bottom(14);
    top.append(&photo);
    top.append(&who);

    let pick = button("Choose a photo", { let w = window.clone(); move || choose_photo(&w) });
    let clear = button("Remove", || {
        let _ = std::fs::remove_file(face_path());
        refresh_avatars();
    });
    let both = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    both.append(&pick);
    both.append(&clear);

    page_of(vec![
        title("Accounts").upcast(),
        top.upcast(),
        section("Your info").upcast(),
        group(&[
            row("camera-photo-symbolic", "Profile photo", "Shown in System Settings and on the sign-in screen of other desktops (~/.face)", Some(&both.upcast())),
            row("avatar-default-symbolic", "Name", "How you are shown in PearUI (type above and press Enter)", None),
            row("system-users-symbolic", "Account type", if admin { "Administrator" } else { "Standard user" }, None),
            row("folder-symbolic", "Home folder", &home_dir, Some(&button("Open", { let h = home_dir.clone(); move || { let _ = gio::AppInfo::launch_default_for_uri(&format!("file://{h}"), None::<&gio::AppLaunchContext>); } }).upcast())),
        ])
        .upcast(),
        section("Sign-in").upcast(),
        group(&[row("dialog-password-symbolic", "Password", "Change the password for this account", Some(&button("Change\u{2026}", || open_terminal_with("passwd")).upcast()))]).upcast(),
    ])
    .upcast()
}

fn time_page() -> gtk::Widget {
    let config = pear_core::Config::load();
    let zone = run("timedatectl", &["show", "-p", "Timezone", "--value"], 2);
    let ntp = run("timedatectl", &["show", "-p", "NTP", "--value"], 2) == "yes";
    let now = glib::DateTime::now_local().ok().and_then(|d| d.format("%A, %d %B %Y, %H:%M").ok()).map(|s| s.to_string()).unwrap_or_default();

    let mut rows = vec![row("preferences-system-time-symbolic", "Current time", &now, None)];
    rows.push(row("emblem-synchronizing-symbolic", "Set time automatically", "Use the network to keep the clock right", Some(&switch(ntp, |on| fire("timedatectl", &["set-ntp", if on { "true" } else { "false" }])).upcast())));
    let zones: Vec<String> = run("timedatectl", &["list-timezones", "--no-pager"], 3).lines().map(str::to_string).collect();
    if !zones.is_empty() {
        let refs: Vec<&str> = zones.iter().map(String::as_str).collect();
        let drop = gtk::DropDown::new(Some(gtk::StringList::new(&refs)), gtk::Expression::NONE);
        drop.set_enable_search(true);
        drop.set_width_request(260);
        if let Some(i) = zones.iter().position(|z| *z == zone) {
            drop.set_selected(i as u32);
        }
        let zones = Rc::new(zones);
        drop.connect_selected_notify(move |d| {
            if let Some(z) = zones.get(d.selected() as usize) {
                fire("timedatectl", &["set-timezone", z]);
            }
        });
        rows.push(row("find-location-symbolic", "Time zone", &zone, Some(&drop.upcast())));
    }
    rows.push(row("preferences-system-time-symbolic", "24-hour clock", "Show the menu bar clock in 24-hour time", Some(&switch(config.clock_24h, |on| {
        let mut c = pear_core::Config::load();
        c.clock_24h = on;
        let _ = c.save();
    }).upcast())));
    let layout = run("localectl", &["status"], 2).lines().find_map(|l| l.trim().strip_prefix("X11 Layout:").map(|s| s.trim().to_string())).or_else(|| std::env::var("XKB_DEFAULT_LAYOUT").ok()).unwrap_or_default();
    let mut lang = vec![row("input-keyboard-symbolic", "Keyboard layout", if layout.is_empty() { "Default" } else { &layout }, None)];
    // The language of PearUI's own text: "System" follows the desktop; the others are the Windows build's 16.
    let mut names: Vec<String> = vec!["System".into()];
    names.extend(pear_core::loc::LANGUAGES.iter().map(|(_, n)| n.to_string()));
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let lang_drop = gtk::DropDown::new(Some(gtk::StringList::new(&refs)), gtk::Expression::NONE);
    lang_drop.set_width_request(230);
    lang_drop.set_selected(pear_core::loc::LANGUAGES.iter().position(|(c, _)| *c == config.language).map(|i| i as u32 + 1).unwrap_or(0));
    lang_drop.connect_selected_notify(|d| {
        let mut c = pear_core::Config::load();
        c.language = match d.selected() {
            0 => "System".to_string(),
            n => pear_core::loc::LANGUAGES.get(n as usize - 1).map(|(code, _)| code.to_string()).unwrap_or_else(|| "System".into()),
        };
        let _ = c.save();
        pear_core::loc::set(&c.language);
    });
    lang.push(row("preferences-desktop-locale-symbolic", "Language", "The language of PearUI's menus, windows and settings", Some(&lang_drop.upcast())));
    lang.push(row("preferences-desktop-locale-symbolic", "Welcome tour", "Show the tour again", Some(&button("Open", || pear_core::spawn_sibling_with("pear-system", &["welcome"])).upcast())));
    page_of(vec![title("Time & language").upcast(), section("Date & time").upcast(), group(&rows).upcast(), section("Language & region").upcast(), group(&lang).upcast()]).upcast()
}

fn privacy_page() -> gtk::Widget {
    let config = pear_core::Config::load();
    let firewall = ["ufw", "firewalld", "nftables"].iter().find(|s| run("systemctl", &["is-active", s], 2) == "active").map(|s| format!("On ({s})")).unwrap_or_else(|| "No firewall service is running".into());
    page_of(vec![
        title("Privacy & security").upcast(),
        section("Security").upcast(),
        group(&[row("security-high-symbolic", "Firewall", &firewall, None)]).upcast(),
        section("Clipboard").upcast(),
        group(&[
            row("edit-paste-symbolic", "Clipboard history", "Remember what you copy so you can use it again", Some(&switch(config.clipboard_history, |on| {
                let mut c = pear_core::Config::load();
                c.clipboard_history = on;
                let _ = c.save();
            }).upcast())),
            row("image-x-generic-symbolic", "Keep copied images", "Include pictures in the clipboard history", Some(&switch(config.clipboard_images, |on| {
                let mut c = pear_core::Config::load();
                c.clipboard_images = on;
                let _ = c.save();
            }).upcast())),
        ])
        .upcast(),
    ])
    .upcast()
}

fn update_page() -> gtk::Widget {
    let status = placeholder("Checking for updates\u{2026}");
    let check: Rc<dyn Fn()> = {
        let status = status.clone();
        Rc::new(move || {
            replace(&status, &gtk::Label::new(Some("Checking for updates\u{2026}")).upcast());
            let status = status.clone();
            glib::spawn_future_local(async move {
                let text = gio::spawn_blocking(|| {
                    let out = if have("checkupdates") {
                        run("checkupdates", &[], 60)
                    } else if have("pacman") {
                        run("pacman", &["-Qu"], 20)
                    } else if have("apt") {
                        run("apt", &["list", "--upgradable"], 30)
                    } else if have("dnf") {
                        run("dnf", &["-q", "check-update"], 60)
                    } else {
                        return "No supported package manager was found".to_string();
                    };
                    match count_updates(&out) {
                        0 => "You are up to date".to_string(),
                        1 => "1 update is available".to_string(),
                        n => format!("{n} updates are available"),
                    }
                })
                .await
                .unwrap_or_default();
                replace(&status, &group(&[row("software-update-available-symbolic", &text, "Last checked just now", Some(&button("Update now", || open_terminal_with("update")).upcast()))]).upcast());
            });
        })
    };
    check();
    page_of(vec![
        title("Software Update").upcast(),
        status.upcast(),
        group(&[row("view-refresh-symbolic", "Check again", "Look for new updates", Some(&button("Check for updates", { let check = check.clone(); move || check() }).upcast()))]).upcast(),
        group(&[row("emblem-system-symbolic", "PearUI", "Check for a newer PearUI", Some(&button("Check", || pear_core::spawn_sibling_with("pear-system", &["updates"])).upcast()))]).upcast(),
    ])
    .upcast()
}

/// Where a second launch leaves the page it wants shown.
fn goto_file() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("pear").join("settings-page"))
}

/// A second `pear-system settings [page]`: tell the open window which page to show.
pub fn ask_open_window(page: Option<&str>) {
    if let Some(file) = goto_file() {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, page.unwrap_or(""));
    }
}

// ---- the window ---------------------------------------------------------------------------------------

const PAGES: [(&str, &str, &str); 10] = [
    ("home", "Home", "go-home-symbolic"),
    ("system", "System", "computer-symbolic"),
    ("bluetooth", "Bluetooth & devices", "bluetooth-symbolic"),
    ("network", "Network & internet", "network-wireless-symbolic"),
    ("personalization", "Personalization", "preferences-desktop-theme-symbolic"),
    ("apps", "Apps", "view-app-grid-symbolic"),
    ("accounts", "Accounts", "system-users-symbolic"),
    ("time", "Time & language", "preferences-system-time-symbolic"),
    ("privacy", "Privacy & security", "security-high-symbolic"),
    ("update", "Software Update", "software-update-available-symbolic"),
];

pub const CSS: &str = "
.set-side { padding: 14px 10px; background: alpha(@pear_text, 0.04); }
button.set-nav { background: none; border: none; box-shadow: none; border-radius: 8px; padding: 7px 10px; min-height: 0; color: @pear_text; }
button.set-nav:hover { background: alpha(@pear_text, 0.08); }
button.set-nav.on { background: alpha(@pear_text, 0.14); font-weight: 600; }
.set-user-name { font-weight: 600; }
.set-avatar { border-radius: 999px; background: alpha(@pear_text, 0.14); }
entry.set-name-entry { font-size: 22px; font-weight: 600; background: none; border: 1px solid transparent; box-shadow: none; padding: 2px 6px; min-height: 0; }
entry.set-name-entry:focus { border-color: alpha(@pear_text, 0.3); }
.set-wallpaper { border-radius: 8px; }
.set-title { font-size: 28px; font-weight: 600; margin-bottom: 10px; }
.set-section { font-size: 13px; font-weight: 600; margin-top: 10px; margin-bottom: 2px; }
.set-group { background: alpha(@pear_text, 0.06); border-radius: 10px; }
.set-row { padding: 12px 16px; border-top: 1px solid alpha(@pear_text, 0.07); }
.set-group > .set-row:first-child { border-top: none; }
.set-desc { font-size: 12px; opacity: 0.65; }
.set-icon { opacity: 0.85; }
button.set-card { background: alpha(@pear_text, 0.06); border: none; border-radius: 10px; padding: 14px; box-shadow: none; color: @pear_text; min-height: 0; }
button.set-card:hover { background: alpha(@pear_text, 0.11); }
";

pub fn show(app: &gtk::Application, page: Option<&str>) {
    let window = crate::window(app, "System Settings", 1000, 660);
    window.add_css_class("glass");

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    let nav: Rc<RefCell<Vec<(String, gtk::Button)>>> = Rc::default();

    // Switching pages builds them when first shown, so slow commands run only when you look.
    let built: Rc<RefCell<Vec<String>>> = Rc::default();
    let go_slot: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>> = Rc::default();
    let go: Rc<dyn Fn(&str)> = {
        let (stack, nav, built, window, slot) = (stack.clone(), nav.clone(), built.clone(), window.clone(), go_slot.clone());
        Rc::new(move |id: &str| {
            // Wallpapers live inside Personalization now.
            let id = if id == "pear:Wallpaper" { "personalization" } else { id };
            if !built.borrow().iter().any(|b| b == id) {
                let go_for_home: Rc<dyn Fn(&str)> = {
                    let slot = slot.clone();
                    Rc::new(move |p: &str| {
                        if let Some(g) = slot.borrow().as_ref() {
                            g(p)
                        }
                    })
                };
                let widget: gtk::Widget = match id {
                    "home" => home(go_for_home),
                    "system" => system_page(),
                    "bluetooth" => bluetooth_page(),
                    "network" => network_page(window.clone().upcast()),
                    "personalization" => personalization_page(&window),
                    "apps" => apps_page(),
                    "accounts" => accounts_page(window.clone().upcast()),
                    "time" => time_page(),
                    "privacy" => privacy_page(),
                    "update" => update_page(),
                    _ => return,
                };
                stack.add_named(&widget, Some(id));
                built.borrow_mut().push(id.to_string());
            }
            stack.set_visible_child_name(id);
            for (name, b) in nav.borrow().iter() {
                if name == id { b.add_css_class("on") } else { b.remove_css_class("on") }
            }
        })
    };
    *go_slot.borrow_mut() = Some(go.clone());

    // The sidebar: who you are, then the categories.
    let side = gtk::Box::new(gtk::Orientation::Vertical, 2);
    side.add_css_class("set-side");
    let who = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    who.set_margin_bottom(14);
    who.set_margin_start(6);
    let avatar = avatar(46);
    let names = gtk::Box::new(gtk::Orientation::Vertical, 0);
    names.set_valign(gtk::Align::Center);
    let n = gtk::Label::new(Some(&display_name()));
    n.add_css_class("set-user-name");
    n.set_xalign(0.0);
    let sub = gtk::Label::new(Some("Local account"));
    sub.add_css_class("set-desc");
    sub.set_xalign(0.0);
    names.append(&n);
    names.append(&sub);
    who.append(&avatar);
    who.append(&names);
    side.append(&who);
    // The pages of PearUI itself (Dock, menu bar, shortcuts...), kept in the same stack as the system ones.
    let pear_pages: Vec<_> = pear_settings::pages(&window).into_iter().filter(|(n, _, _)| *n != "Wallpaper").collect();
    let pear_ids: Vec<(String, String, char)> = pear_pages.iter().map(|(n, g, _)| (format!("pear:{n}"), n.to_string(), *g)).collect();
    for ((id, name, _), (_, _, content)) in pear_ids.iter().zip(pear_pages.iter()) {
        // The wallpaper page is the gallery (macOS, Windows and Linux wallpapers), not the small picker.
        let _ = name;
        let widget: gtk::Widget = {
            let scroll = gtk::ScrolledWindow::new();
            scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
            scroll.set_child(Some(content));
            scroll.upcast()
        };
        stack.add_named(&widget, Some(id));
        built.borrow_mut().push(id.clone());
    }
    for (id, label, icon_name) in PAGES {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        if id == "personalization" {
            line.append(&drawn_icon("personalize"));
        } else {
            line.append(&icon(icon_name));
        }
        let l = gtk::Label::new(Some(label));
        l.set_xalign(0.0);
        line.append(&l);
        let b = gtk::Button::new();
        b.add_css_class("set-nav");
        b.set_focusable(false);
        b.set_child(Some(&line));
        let go = go.clone();
        b.connect_clicked(move |_| go(id));
        side.append(&b);
        nav.borrow_mut().push((id.to_string(), b));
    }

    let group_label = gtk::Label::new(Some("PearUI"));
    group_label.add_css_class("set-section");
    group_label.set_xalign(0.0);
    group_label.set_margin_top(14);
    group_label.set_margin_start(10);
    side.append(&group_label);
    for (id, name, glyph) in &pear_ids {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        if name == "Dock" {
            line.append(&drawn_icon("dock"));
        } else {
            let g = pear_ui::glyph(*glyph, 18);
            g.set_width_chars(2);
            line.append(&g);
        }
        let l = gtk::Label::new(Some(name));
        l.set_xalign(0.0);
        line.append(&l);
        let b = gtk::Button::new();
        b.add_css_class("set-nav");
        b.set_focusable(false);
        b.set_child(Some(&line));
        let (go, id) = (go.clone(), id.clone());
        let id_for_nav = id.clone();
        b.connect_clicked(move |_| go(&id));
        side.append(&b);
        nav.borrow_mut().push((id_for_nav, b));
    }
    let side_scroll = gtk::ScrolledWindow::new();
    side_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    side_scroll.set_child(Some(&side));
    side_scroll.set_width_request(250);

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.append(&side_scroll);
    root.append(&stack);
    let glass = gtk::Overlay::new();
    glass.set_child(Some(&pear_ui::frost_window(0.0)));
    glass.add_overlay(&root);
    glass.set_measure_overlay(&root, true);
    window.set_child(Some(&glass));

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
    // A page can be named by id (`pear:Dock`, `network`) or by its name (`Dock`).
    let resolve = {
        let pear_ids = pear_ids.clone();
        move |wanted: &str| -> String {
            if PAGES.iter().any(|(id, _, _)| *id == wanted) {
                return wanted.to_string();
            }
            pear_ids.iter().find(|(id, name, _)| id.eq_ignore_ascii_case(wanted) || name.eq_ignore_ascii_case(wanted)).map(|(id, _, _)| id.clone()).unwrap_or_else(|| "home".into())
        }
    };
    go(&resolve(page.unwrap_or("home")));
    // A later `pear-system settings <page>` (from the Dock, search, a menu...) asks this window to show a page.
    if let Some(file) = goto_file() {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
            if let Ok(monitor) = gio::File::for_path(dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
                let (go, window, file) = (go.clone(), window.clone(), file.clone());
                monitor.connect_changed(move |_, changed, _, _| {
                    if changed.basename().is_some_and(|n| n.as_os_str() == "settings-page") {
                        let wanted = std::fs::read_to_string(&file).unwrap_or_default();
                        let _ = std::fs::remove_file(&file);
                        if !wanted.is_empty() {
                            go(&resolve(wanted.trim()));
                        }
                        window.present();
                    }
                });
                std::mem::forget(monitor);
            }
        }
    }
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_and_mute_are_read_from_pactl() {
        assert_eq!(parse_volume("Volume: front-left: 42598 /  65% / -11.22 dB,   front-right: 42598 /  65% / -11.22 dB"), Some(65));
        assert_eq!(parse_volume("nothing"), None);
        assert!(parse_mute("Mute: yes"));
        assert!(!parse_mute("Mute: no"));
    }

    #[test]
    fn wifi_networks_are_listed_strongest_first_with_the_current_one_on_top() {
        let out = " :Cafe\\: Guest:72:WPA2\n*:Home:55:WPA2 WPA3\n :Home:40:WPA2\n :OpenNet:80:\n :Weak:10:--\n::99:WPA2";
        let list = parse_networks(out);
        assert_eq!(list[0], Network { in_use: true, ssid: "Home".into(), signal: 55, secured: true });
        assert_eq!(list[1].ssid, "OpenNet");
        assert!(!list[1].secured);
        assert_eq!(list.iter().filter(|n| n.ssid == "Home").count(), 1, "a network seen twice is listed once");
        assert!(list.iter().any(|n| n.ssid == "Cafe: Guest"), "an escaped colon belongs to the name");
        assert!(list.iter().all(|n| !n.ssid.is_empty()), "hidden networks are left out");
    }

    #[test]
    fn bluetooth_devices_and_brightness_are_parsed() {
        let list = parse_devices("Device AA:BB:CC:DD:EE:FF My Headphones\nDevice 11:22:33:44:55:66 Mouse\nnoise");
        assert_eq!(list, vec![("AA:BB:CC:DD:EE:FF".to_string(), "My Headphones".to_string()), ("11:22:33:44:55:66".to_string(), "Mouse".to_string())]);
        assert_eq!(parse_brightness("intel_backlight,backlight,500,50%,1000"), Some(50));
        assert_eq!(parse_brightness(""), None);
    }

    #[test]
    fn updates_are_counted_without_headers() {
        assert_eq!(count_updates("Listing...\nfoo/stable 1.2 amd64 [upgradable from: 1.1]\nbar/stable 2 amd64\n"), 2);
        assert_eq!(count_updates(""), 0);
        assert_eq!(count_updates("linux 6.1-1 -> 6.2-1\nglibc 2.38 -> 2.39\n"), 2);
    }
}

/// The accent colours as round swatches; the chosen one has a ring.
fn accent_swatches() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let current = Rc::new(RefCell::new(pear_core::Config::load().accent));
    let areas: Rc<RefCell<Vec<gtk::DrawingArea>>> = Rc::default();
    for (name, hex) in pear_core::ACCENTS {
        let area = gtk::DrawingArea::new();
        area.set_content_width(26);
        area.set_content_height(26);
        let rgba = gtk::gdk::RGBA::parse(hex).unwrap_or(gtk::gdk::RGBA::BLUE);
        {
            let current = Rc::clone(&current);
            area.set_draw_func(move |_, cr, w, h| {
                let (w, h) = (w as f64, h as f64);
                cr.set_source_rgba(rgba.red() as f64, rgba.green() as f64, rgba.blue() as f64, 1.0);
                cr.arc(w / 2.0, h / 2.0, w / 2.0 - 4.0, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                if current.borrow().eq_ignore_ascii_case(name) {
                    let (tr, tg, tb) = pear_ui::text_rgb();
                    cr.set_source_rgba(tr, tg, tb, 0.9);
                    cr.set_line_width(2.0);
                    cr.arc(w / 2.0, h / 2.0, w / 2.0 - 1.5, 0.0, std::f64::consts::TAU);
                    let _ = cr.stroke();
                }
            });
        }
        pear_ui::register_drawing(&area);
        let button = gtk::Button::new();
        button.set_child(Some(&area));
        button.add_css_class("flat");
        button.set_tooltip_text(Some(name));
        button.set_focusable(false);
        {
            let (current, areas) = (Rc::clone(&current), Rc::clone(&areas));
            button.connect_clicked(move |_| {
                *current.borrow_mut() = name.to_string();
                let mut c = pear_core::Config::load();
                c.accent = name.to_string();
                let _ = c.save();
                pear_ui::set_accent(name);
                for a in areas.borrow().iter() {
                    a.queue_draw();
                }
            });
        }
        areas.borrow_mut().push(area);
        row.append(&button);
    }
    row
}
