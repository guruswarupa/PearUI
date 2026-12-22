//! What each menu bar button opens: Windows-style glass panels (overlay windows from `pear-ui`).
//! System state comes from the usual Linux tools (`nmcli`, `bluetoothctl`, `wpctl`, `pactl`,
//! `brightnessctl`, `playerctl`) and `/sys`. When a tool or device is missing the panel says so
//! instead of staying silent.

use std::{process::Command, rc::Rc, time::Duration};

use gtk4::{self as gtk, glib, prelude::*};
use pear_core::{Config, Theme};
use pear_ui::{g, glyph, menu_item, show_popup};

const BAR: i32 = 34; // the bar is 28 px tall; panels start a few pixels below it

// ---- system helpers ------------------------------------------------------------------------

/// Runs a command and returns its trimmed stdout, or `None` if it is missing or fails.
fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn spawn(program: &str, args: &[&str]) {
    if let Err(e) = Command::new(program).args(args).spawn() {
        eprintln!("pear-bar: could not run {program}: {e}");
    }
}

fn have(program: &str) -> bool {
    Command::new(program).arg("--version").output().is_ok()
}

/// Opens `content` under `button`, the way the Windows bar does: the panel's left edge sits just left of the
/// button (centred under it for the clock when the clock is in the middle), and it slides left only as far as
/// needed to stay 8 px inside the right edge of the screen.
fn panel_under(app: &gtk::Application, button: &gtk::Button, name: &str, content: &impl IsA<gtk::Widget>) -> gtk::ApplicationWindow {
    let (left, _) = place_under(button, content, false);
    show_popup(app, name, content, gtk::Align::Start, gtk::Align::Start, (BAR, 0, 0, left))
}

pub fn panel_under_pub(app: &gtk::Application, button: &gtk::Button, name: &str, content: &impl IsA<gtk::Widget>) -> gtk::ApplicationWindow {
    panel_under(app, button, name, content)
}

/// Like [`panel_under`], centred under the button (used by the calendar when the clock is in the middle of the bar).
fn panel_centered_under(app: &gtk::Application, button: &gtk::Button, name: &str, content: &impl IsA<gtk::Widget>) -> gtk::ApplicationWindow {
    let (left, _) = place_under(button, content, true);
    show_popup(app, name, content, gtk::Align::Start, gtk::Align::Start, (BAR, 0, 0, left))
}

/// (left margin, panel width) that puts the panel under `button`.
fn place_under(button: &gtk::Button, content: &impl IsA<gtk::Widget>, centered: bool) -> (i32, i32) {
    let natural = content.measure(gtk::Orientation::Horizontal, -1).1;
    let Some(root) = button.root().map(|r| r.upcast::<gtk::Widget>()) else { return (8, natural) };
    let screen = root.width();
    let Some(bounds) = button.compute_bounds(&root) else { return (8, natural) };
    let mut left = if centered { (bounds.x() + bounds.width() / 2.0 - natural as f32 / 2.0).round() as i32 } else { bounds.x().round() as i32 - 2 };
    if left + natural > screen - 8 {
        left = screen - 8 - natural;
    }
    (left.max(4), natural)
}

// ---- small building blocks -----------------------------------------------------------------

fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

fn text(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_halign(gtk::Align::Start);
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.set_max_width_chars(34);
    l
}

fn info_label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("info");
    label.set_halign(gtk::Align::Start);
    label.set_wrap(true);
    label.set_max_width_chars(34);
    label
}

fn title_label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("info-title");
    label.set_halign(gtk::Align::Start);
    label
}

fn cc_card() -> gtk::Box {
    let card = vbox(4);
    card.add_css_class("cc-card");
    card
}

/// The round icon badge of a Control Center row: accent-filled when "on".
fn circle(glyph_char: char, on: bool) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    b.add_css_class("cc-circle");
    if on {
        b.add_css_class("on");
    }
    let icon = glyph(glyph_char, 17);
    icon.set_hexpand(true);
    icon.set_halign(gtk::Align::Center);
    icon.set_valign(gtk::Align::Center);
    b.append(&icon);
    // A fixed round badge, never stretched to the row's width.
    b.set_size_request(30, 30);
    b.set_halign(gtk::Align::Start);
    b.set_valign(gtk::Align::Center);
    b.set_hexpand(false);
    b
}

/// A button-shaped row: circle, title, subtitle. Returns the button and its subtitle label so
/// the state can be refreshed.
struct Toggle {
    button: gtk::Button,
    circle: gtk::Box,
    sub: gtk::Label,
}

fn toggle_row(glyph_char: char, title: &str, sub: &str, on: bool, dim: bool) -> Toggle {
    let circle = circle(glyph_char, on);
    let labels = vbox(0);
    labels.set_valign(gtk::Align::Center);
    labels.append(&text(title, "cc-title"));
    let sub = text(sub, "cc-sub");
    labels.append(&sub);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.append(&circle);
    row.append(&labels);
    row.set_margin_top(3);
    row.set_margin_bottom(3);
    row.set_margin_start(2);
    row.set_margin_end(8);
    let button = gtk::Button::new();
    button.add_css_class("cc-button");
    button.set_focusable(false);
    button.set_child(Some(&row));
    if dim {
        button.set_opacity(0.55);
    }
    Toggle { button, circle, sub }
}

fn set_on(circle: &gtk::Box, on: bool) {
    if on {
        circle.add_css_class("on");
    } else {
        circle.remove_css_class("on");
    }
}

/// A pill slider (white thumb) with a glyph on the left, like the Windows Control Center's.
/// It always moves under your finger. `value` is the current level, or `None` when this machine has
/// no way to read it; the slider then starts in the middle and its tooltip says that changes have no effect.
fn pill_slider(icon: char, value: Option<f64>, on_change: impl Fn(f64) + 'static) -> gtk::Overlay {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.add_css_class("pear-scale");
    scale.set_draw_value(false);
    scale.set_hexpand(true);
    scale.set_width_request(150);
    scale.set_value(value.unwrap_or(50.0));
    scale.connect_value_changed(move |s| on_change(s.value()));
    if value.is_none() {
        scale.set_tooltip_text(Some("No device found here, so this only moves the slider"));
    }
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&scale));
    let ic = glyph(icon, 16);
    ic.set_halign(gtk::Align::Start);
    ic.set_valign(gtk::Align::Center);
    ic.set_margin_start(10);
    ic.set_can_target(false);
    ic.add_css_class("pill-glyph");
    overlay.add_overlay(&ic);
    overlay
}

/// The round speaker button beside the Sound slider: mutes and unmutes.
fn mute_button() -> gtk::Button {
    let mute = gtk::Button::new();
    mute.add_css_class("cc-round");
    mute.set_focusable(false);
    mute.set_tooltip_text(Some("Mute"));
    mute.set_valign(gtk::Align::Center);
    mute.set_halign(gtk::Align::End);
    mute.set_size_request(30, 30);
    mute.set_hexpand(false);
    mute.set_child(Some(&glyph(g::VOLUME, 15)));
    mute.connect_clicked(|_| spawn("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]));
    mute
}

// ---- Pear menu -----------------------------------------------------------------------------

/// One row of the Pear menu: its name on the left, its shortcut (if any) on the right. Choosing it closes the menu.
fn pear_entry(text: &str, shortcut: &str, close: &std::rc::Rc<dyn Fn()>, action: impl Fn() + 'static) -> gtk::Button {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    // The Windows menu keeps an 18 px column in front of the names for a check mark.
    let gutter = gtk::Label::new(None);
    gutter.set_width_request(18);
    line.append(&gutter);
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_hexpand(true);
    line.append(&label);
    if !shortcut.is_empty() {
        let keys = gtk::Label::new(Some(shortcut));
        keys.add_css_class("menu-shortcut");
        line.append(&keys);
    }
    let button = gtk::Button::new();
    button.add_css_class("menu-item");
    button.set_focusable(false);
    button.set_child(Some(&line));
    let close = close.clone();
    button.connect_clicked(move |_| {
        close();
        action();
    });
    button
}

/// The menu under the pear: the same entries, in the same order, as the Windows build's logo menu.
pub fn pear_menu(app: &gtk::Application) {
    let slot: std::rc::Rc<std::cell::RefCell<Option<gtk::ApplicationWindow>>> = Default::default();
    let close: std::rc::Rc<dyn Fn()> = {
        let slot = slot.clone();
        std::rc::Rc::new(move || {
            if let Some(w) = slot.borrow_mut().take() {
                w.close();
            }
        })
    };
    let content = vbox(0);
    content.add_css_class("menu");
    content.set_width_request(250);
    let sep = || gtk::Separator::new(gtk::Orientation::Horizontal);
    let system = |args: &'static [&'static str]| move || pear_core::spawn_sibling_with("pear-system", args);
    let user = std::env::var("USER").unwrap_or_else(|_| "user".into());

    content.append(&pear_entry("About This PC", "", &close, system(&["about"])));
    content.append(&sep());
    content.append(&pear_entry("System Settings\u{2026}", "", &close, system(&["settings"])));
    content.append(&pear_entry("All Apps", "Alt+F1", &close, || pear_core::spawn_sibling("pear-launcher")));
    content.append(&pear_entry("Terminal", "Super+T", &close, || pear_core::spawn_sibling("pear-terminal")));
    content.append(&sep());
    content.append(&pear_entry("Recent Files", "", &close, || {
        let _ = gtk::gio::AppInfo::launch_default_for_uri("recent:///", None::<&gtk::gio::AppLaunchContext>);
    }));
    content.append(&sep());
    content.append(&pear_entry("Force Quit\u{2026}", "Ctrl+Shift+Esc", &close, system(&["forcequit"])));
    content.append(&sep());
    content.append(&pear_entry("Sleep", "", &close, system(&["power", "sleep"])));
    content.append(&pear_entry("Restart\u{2026}", "", &close, system(&["power", "restart"])));
    content.append(&pear_entry("Shut Down\u{2026}", "", &close, system(&["power", "shutdown"])));
    content.append(&sep());
    content.append(&pear_entry("Lock Screen", "Super+L", &close, system(&["power", "lock"])));
    content.append(&pear_entry(&format!("Log Out {user}\u{2026}"), "", &close, system(&["power", "logout"])));
    content.append(&sep());
    content.append(&pear_entry("Welcome to PearUI\u{2026}", "", &close, system(&["welcome"])));
    content.append(&pear_entry("Check for Updates\u{2026}", "", &close, system(&["updates"])));
    content.append(&pear_entry("Restart PearUI", "", &close, system(&["restart-ui"])));
    content.append(&pear_entry("Quit PearUI", "", &close, system(&["quit"])));
    *slot.borrow_mut() = Some(show_popup(app, "pear-menu", &content, gtk::Align::Start, gtk::Align::Start, (BAR, 0, 0, 8)));
}

pub fn about(app: &gtk::Application) {
    let info = pear_core::system_info();
    let content = vbox(0);
    content.set_width_request(320);
    content.append(&pear_ui::pear_logo(48, 48));
    content.append(&title_label("PearUI for Linux"));
    content.append(&info_label(&format!("System: {}", info.os)));
    content.append(&info_label(&format!("Kernel: {}", info.kernel)));
    content.append(&info_label(&format!("Memory: {}", info.memory)));
    show_popup(app, "pear-about", &content, gtk::Align::Center, gtk::Align::Center, (0, 0, 0, 0));
}

// ---- Clock ---------------------------------------------------------------------------------

pub fn calendar(app: &gtk::Application, button: &gtk::Button) {
    let content = crate::calendar::build();
    if pear_core::Config::load().clock_centered {
        panel_centered_under(app, button, "pear-calendar", &content);
    } else {
        panel_under(app, button, "pear-calendar", &content);
    }
}

// ---- Wi-Fi and Bluetooth state ---------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Radio {
    Unavailable,
    Off,
    On,
}

fn wifi_state() -> Radio {
    match run("nmcli", &["radio", "wifi"]).as_deref() {
        Some("enabled") => Radio::On,
        Some(_) => Radio::Off,
        None => Radio::Unavailable,
    }
}

fn wifi_network() -> Option<String> {
    let out = run("nmcli", &["-t", "-f", "ACTIVE,SSID", "dev", "wifi"])?;
    out.lines().find_map(|l| l.strip_prefix("yes:").map(str::to_string))
}

fn bluetooth_state() -> Radio {
    match run("bluetoothctl", &["show"]) {
        Some(out) if out.lines().any(|l| l.trim() == "Powered: yes") => Radio::On,
        Some(_) => Radio::Off,
        None => Radio::Unavailable,
    }
}

fn radio_text(state: Radio, active: Option<String>) -> String {
    match (state, active) {
        (Radio::Unavailable, _) => "Unavailable".into(),
        (Radio::Off, _) => "Off".into(),
        (Radio::On, Some(name)) => name,
        (Radio::On, None) => "On".into(),
    }
}

// ---- Sliders: volume, brightness ---------------------------------------------------------------

fn volume_now() -> Option<f64> {
    // "Volume: 0.50" or "Volume: 0.50 [MUTED]"
    let t = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])?;
    let value: f64 = t.split_whitespace().nth(1)?.parse().ok()?;
    Some((value * 100.0).round())
}

fn set_volume(percent: f64) {
    spawn("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", percent / 100.0)]);
}

fn brightness_now() -> Option<f64> {
    // `brightnessctl -m` prints "device,class,current,percent%,max"
    let t = run("brightnessctl", &["-m"])?;
    t.split(',').nth(3)?.trim_end_matches('%').parse().ok()
}

fn set_brightness(percent: f64) {
    spawn("brightnessctl", &["set", &format!("{}%", percent.round() as u32)]);
}

// ---- Control Center ----------------------------------------------------------------------------

fn save_theme(theme: Theme) {
    let mut config = pear_core::Config::load();
    config.theme = theme;
    if let Err(e) = config.save() {
        eprintln!("pear-bar: could not save the theme: {e}");
    }
}

pub fn control_center(app: &gtk::Application, button: &gtk::Button) {
    // No outer panel: every card floats on its own, as in the Windows Control Center.
    let content = vbox(10);
    content.add_css_class("pear-flow");
    content.set_width_request(276);

    // Row 1: connectivity card (left) + Focus, Stage Manager, Screen Mirroring (right).
    let grid = gtk::Grid::new();
    grid.set_column_spacing(10);
    grid.set_row_spacing(10);
    // Two fixed columns (138 + 10 + 128 = 276), so the panel keeps its width whatever the labels say.
    grid.set_column_homogeneous(false);

    let connectivity = cc_card();
    connectivity.set_spacing(0);
    connectivity.set_size_request(138, -1);
    connectivity.set_hexpand(false);
    let wifi = toggle_row(g::WIFI, "Wi-Fi", "", false, false);
    let bluetooth = toggle_row(g::BLUETOOTH, "Bluetooth", "", false, false);
    let dark = pear_ui::is_dark();
    let theme_row = toggle_row(g::DARK_THEME, "Dark Mode", if dark { "On" } else { "Off" }, dark, false);
    for t in [&wifi, &bluetooth, &theme_row] {
        connectivity.append(&t.button);
    }

    let refresh_wifi = {
        let (circle, sub) = (wifi.circle.clone(), wifi.sub.clone());
        move || {
            let state = wifi_state();
            set_on(&circle, state == Radio::On);
            sub.set_text(&radio_text(state, wifi_network()));
        }
    };
    let refresh_bt = {
        let (circle, sub) = (bluetooth.circle.clone(), bluetooth.sub.clone());
        move || {
            let state = bluetooth_state();
            set_on(&circle, state == Radio::On);
            sub.set_text(&radio_text(state, None));
        }
    };
    refresh_wifi();
    refresh_bt();
    let refresh_wifi = Rc::new(refresh_wifi);
    let refresh_bt = Rc::new(refresh_bt);
    {
        let refresh = refresh_wifi.clone();
        wifi.button.connect_clicked(move |_| {
            match wifi_state() {
                Radio::On => spawn("nmcli", &["radio", "wifi", "off"]),
                Radio::Off => spawn("nmcli", &["radio", "wifi", "on"]),
                Radio::Unavailable => return,
            }
            let refresh = refresh.clone();
            glib::timeout_add_local_once(Duration::from_millis(900), move || refresh());
        });
    }
    {
        let refresh = refresh_bt.clone();
        bluetooth.button.connect_clicked(move |_| {
            match bluetooth_state() {
                Radio::On => spawn("bluetoothctl", &["power", "off"]),
                Radio::Off => spawn("bluetoothctl", &["power", "on"]),
                Radio::Unavailable => return,
            }
            let refresh = refresh.clone();
            glib::timeout_add_local_once(Duration::from_millis(900), move || refresh());
        });
    }
    {
        let (circle, sub) = (theme_row.circle.clone(), theme_row.sub.clone());
        theme_row.button.connect_clicked(move |_| {
            let to_dark = !pear_ui::is_dark();
            save_theme(if to_dark { Theme::Dark } else { Theme::Light });
            set_on(&circle, to_dark);
            sub.set_text(if to_dark { "On" } else { "Off" });
        });
    }
    grid.attach(&connectivity, 0, 0, 1, 2);

    // Focus: banners stay away while it is on (the notification service follows the config).
    let focus = cc_card();
    let focus_on = Config::load().focus_active();
    let focus_row = toggle_row(g::MOON, "Focus", if focus_on { "On" } else { "Off" }, focus_on, false);
    focus.append(&focus_row.button);
    focus.set_size_request(128, -1);
    focus.set_hexpand(false);
    {
        let (circle, sub) = (focus_row.circle.clone(), focus_row.sub.clone());
        focus_row.button.connect_clicked(move |_| {
            let mut c = Config::load();
            let on = !c.focus_active();
            c.focus_mode = on;
            c.focus_until = 0;
            let _ = c.save();
            set_on(&circle, on);
            sub.set_text(if on { "On" } else { "Off" });
        });
    }
    grid.attach(&focus, 1, 0, 1, 1);

    let tiles = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    tiles.set_homogeneous(true);
    tiles.set_size_request(128, -1);
    tiles.set_hexpand(false);
    for (icon, title) in [(g::STAGE, "Stage Manager"), (g::CAST, "Screen Mirroring")] {
        let card = cc_card();
        card.add_css_class("cc-tile");
        card.set_spacing(4);
        let live = title == "Stage Manager";
        if !live {
            card.set_opacity(0.8);
            card.set_tooltip_text(Some("Coming soon"));
        }
        let stage_on = live && Config::load().stage_manager;
        let c = circle(icon, stage_on);
        if live {
            let c2 = c.clone();
            let click = gtk::GestureClick::new();
            click.connect_released(move |_, _, _, _| {
                let mut cfg = Config::load();
                cfg.stage_manager = !cfg.stage_manager;
                let _ = cfg.save();
                set_on(&c2, cfg.stage_manager);
            });
            card.add_controller(click);
        }
        c.set_halign(gtk::Align::Center);
        card.append(&c);
        // Two short lines ("Stage / Manager"), as in the Windows panel.
        let label = gtk::Label::new(Some(title));
        label.add_css_class("cc-tile-title");
        label.set_wrap(true);
        label.set_wrap_mode(gtk::pango::WrapMode::Word);
        label.set_max_width_chars(8);
        label.set_width_chars(8);
        label.set_lines(2);
        label.set_justify(gtk::Justification::Center);
        label.set_halign(gtk::Align::Center);
        label.set_xalign(0.5);
        card.append(&label);
        tiles.append(&card);
    }
    grid.attach(&tiles, 1, 1, 1, 1);
    content.append(&grid);

    // Display and Sound.
    let display = cc_card();
    display.append(&text("Display", "cc-title"));
    display.append(&pill_slider(g::BRIGHTNESS, brightness_now(), set_brightness));
    content.append(&display);

    let sound = cc_card();
    sound.append(&text("Sound", "cc-title"));
    let sound_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let sound_slider = pill_slider(g::VOLUME, volume_now(), set_volume);
    sound_slider.set_hexpand(true);
    sound_row.append(&sound_slider);
    sound_row.append(&mute_button());
    sound.append(&sound_row);
    content.append(&sound);

    content.append(&media_card());

    // The pill under the cards. Control Center's tiles are chosen with the bar's other items in Settings.
    let edit = gtk::Button::with_label("Edit Controls");
    edit.add_css_class("cc-pill");
    edit.set_focusable(false);
    edit.set_halign(gtk::Align::Center);
    edit.connect_clicked(|_| pear_core::spawn_sibling_with("pear-settings", &["--page", "Menu Bar"]));
    content.append(&edit);

    panel_under(app, button, "pear-control", &content);
}

/// "Not Playing", or title and artist, with transport buttons, via `playerctl` (MPRIS).
fn media_card() -> gtk::Box {
    let card = cc_card();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);

    let art = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    art.add_css_class("cc-art");
    art.set_size_request(40, 40);
    art.set_halign(gtk::Align::Start);
    art.set_valign(gtk::Align::Center);
    art.set_hexpand(false);
    let note = glyph(g::MUSIC, 22);
    note.set_hexpand(true);
    art.append(&note);
    row.append(&art);

    let status = if have("playerctl") { run("playerctl", &["status"]) } else { None };
    let playing = status.as_deref() == Some("Playing");
    let meta = |field: &str| {
        status.as_ref().and_then(|_| run("playerctl", &["metadata", "--format", &format!("{{{{{field}}}}}")])).filter(|t| !t.is_empty())
    };
    let title = meta("title").unwrap_or_else(|| "Not Playing".into());
    let artist = meta("artist");

    let labels = vbox(0);
    labels.set_hexpand(true);
    labels.set_valign(gtk::Align::Center);
    let name = text(&title, "cc-title");
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_max_width_chars(14);
    labels.append(&name);
    if let Some(artist) = artist {
        let sub = text(&artist, "cc-sub");
        sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
        sub.set_max_width_chars(16);
        labels.append(&sub);
    }
    row.append(&labels);

    let middle = if playing { g::PAUSE } else { g::PLAY };
    for (icon, size, cmd, tip) in
        [(g::PREVIOUS, 18, "previous", "Previous"), (middle, 21, "play-pause", "Play / Pause"), (g::NEXT, 18, "next", "Next")]
    {
        let b = gtk::Button::new();
        b.add_css_class("cc-transport");
        b.set_focusable(false);
        b.set_tooltip_text(Some(tip));
        b.set_child(Some(&glyph(icon, size)));
        b.connect_clicked(move |_| spawn("playerctl", &[cmd]));
        row.append(&b);
    }
    card.append(&row);
    card
}

// ---- Volume ------------------------------------------------------------------------------------

struct AppStream {
    id: String,
    name: String,
    icon: Option<String>,
    percent: f64,
}

/// Apps currently playing sound, from `pactl list sink-inputs` (PipeWire or PulseAudio).
fn app_streams() -> Vec<AppStream> {
    let Some(out) = run("pactl", &["list", "sink-inputs"]) else { return Vec::new() };
    let mut streams = Vec::new();
    let (mut id, mut name, mut icon, mut percent): (Option<String>, Option<String>, Option<String>, f64) = (None, None, None, 100.0);
    let mut flush = |id: &mut Option<String>, name: &mut Option<String>, icon: &mut Option<String>, percent: f64| {
        if let (Some(i), Some(n)) = (id.take(), name.take()) {
            streams.push(AppStream { id: i, name: n, icon: icon.take(), percent });
        }
        *icon = None;
    };
    for line in out.lines() {
        let line = line.trim();
        if let Some(n) = line.strip_prefix("Sink Input #") {
            flush(&mut id, &mut name, &mut icon, percent);
            id = Some(n.to_string());
            name = None;
            percent = 100.0;
        } else if let Some(v) = line.strip_prefix("application.name = ") {
            name = Some(v.trim_matches('"').to_string());
        } else if let Some(v) = line.strip_prefix("application.icon_name = ") {
            icon = Some(v.trim_matches('"').to_string());
        } else if line.starts_with("Volume:") {
            percent = line.split('/').nth(1).and_then(|p| p.trim().trim_end_matches('%').parse().ok()).unwrap_or(100.0);
        }
    }
    flush(&mut id, &mut name, &mut icon, percent);
    streams
}

/// A centred empty-state line.
fn empty_note(msg: &str) -> gtk::Label {
    let l = text(msg, "cc-empty");
    l.set_halign(gtk::Align::Center);
    l.set_xalign(0.5);
    l.set_margin_top(4);
    l.set_margin_bottom(4);
    l
}

pub fn volume(app: &gtk::Application, button: &gtk::Button) {
    let content = vbox(4);
    content.set_width_request(340);

    content.append(&text("Sound", "section-title"));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_margin_start(8);
    row.set_margin_end(8);
    row.set_margin_bottom(6);
    let main = pill_slider(g::VOLUME, volume_now(), set_volume);
    main.set_hexpand(true);
    row.append(&main);
    row.append(&mute_button());
    content.append(&row);

    content.append(&text("Apps", "section-title"));
    let streams = app_streams();
    if streams.is_empty() {
        content.append(&empty_note("No apps are playing sound."));
    }
    for stream in streams {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        line.set_margin_start(8);
        line.set_margin_end(8);
        line.set_margin_bottom(6);
        let image = gtk::Image::from_icon_name(stream.icon.as_deref().unwrap_or("audio-x-generic"));
        image.set_pixel_size(28);
        image.set_valign(gtk::Align::End);
        image.set_margin_bottom(2);
        line.append(&image);
        let column = vbox(3);
        column.set_hexpand(true);
        column.append(&text(&stream.name, "app-row-name"));
        let id = stream.id.clone();
        column.append(&pill_slider(g::VOLUME, Some(stream.percent), move |v| {
            spawn("pactl", &["set-sink-input-volume", &id, &format!("{}%", v.round() as u32)]);
        }));
        line.append(&column);
        content.append(&line);
    }
    panel_under(app, button, "pear-volume", &content);
}

pub fn brightness(app: &gtk::Application, button: &gtk::Button) {
    let content = vbox(4);
    content.set_width_request(300);
    content.append(&text("Display", "section-title"));
    let slider = pill_slider(g::BRIGHTNESS, brightness_now(), set_brightness);
    slider.set_margin_start(8);
    slider.set_margin_end(8);
    slider.set_margin_bottom(6);
    content.append(&slider);
    panel_under(app, button, "pear-brightness", &content);
}

// ---- Wi-Fi, Bluetooth ---------------------------------------------------------------------------

/// A panel with a title, an on/off switch and a list below it.
fn radio_panel(
    app: &gtk::Application,
    button: &gtk::Button,
    name: &str,
    title: &str,
    state: Radio,
    toggle: fn(bool),
    list: Vec<gtk::Widget>,
    empty: &str,
) {
    let content = vbox(4);
    content.set_width_request(280);

    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let t = title_label(title);
    t.set_hexpand(true);
    head.append(&t);
    let sw = gtk::Switch::new();
    sw.set_valign(gtk::Align::Center);
    sw.set_margin_end(8);
    sw.set_active(state == Radio::On);
    sw.set_sensitive(state != Radio::Unavailable);
    sw.connect_state_set(move |_, on| {
        toggle(on);
        glib::Propagation::Proceed
    });
    head.append(&sw);
    content.append(&head);

    if state == Radio::Unavailable {
        content.append(&info_label(&format!("{title} isn't available on this device.")));
    } else if state == Radio::Off {
        content.append(&info_label(&format!("{title} is off.")));
    } else if list.is_empty() {
        content.append(&info_label(empty));
    } else {
        content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        for row in list {
            content.append(&row);
        }
    }
    panel_under(app, button, name, &content);
}

fn network_row(ssid: &str, signal: &str, active: bool, secured: bool) -> gtk::Widget {
    let label = format!("{}{}", if active { "\u{2713}  " } else { "     " }, ssid);
    let b = menu_item(&label, {
        let ssid = ssid.to_string();
        move || spawn("nmcli", &["dev", "wifi", "connect", &ssid])
    });
    b.set_tooltip_text(Some(&format!("Signal {signal}%{}", if secured { ", secured" } else { "" })));
    b.upcast()
}

pub fn wifi(app: &gtk::Application, button: &gtk::Button) {
    let state = wifi_state();
    let mut rows: Vec<gtk::Widget> = Vec::new();
    if state == Radio::On {
        if let Some(out) = run("nmcli", &["-t", "-f", "ACTIVE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list"]) {
            let mut seen = std::collections::HashSet::new();
            for line in out.lines() {
                let mut f = line.splitn(4, ':');
                let (active, ssid, signal, security) = (f.next().unwrap_or(""), f.next().unwrap_or(""), f.next().unwrap_or(""), f.next().unwrap_or(""));
                if !ssid.is_empty() && seen.insert(ssid.to_string()) {
                    rows.push(network_row(ssid, signal, active == "yes", !security.is_empty()));
                }
                if rows.len() >= 8 {
                    break;
                }
            }
        }
    }
    radio_panel(
        app,
        button,
        "pear-wifi",
        "Wi-Fi",
        state,
        |on| spawn("nmcli", &["radio", "wifi", if on { "on" } else { "off" }]),
        rows,
        "No Wi-Fi networks in range.",
    );
}

pub fn bluetooth(app: &gtk::Application, button: &gtk::Button) {
    let state = bluetooth_state();
    let mut rows: Vec<gtk::Widget> = Vec::new();
    if state == Radio::On {
        if let Some(out) = run("bluetoothctl", &["devices", "Paired"]).or_else(|| run("bluetoothctl", &["devices"])) {
            for line in out.lines().take(8) {
                // "Device AA:BB:CC:DD:EE:FF Name"
                let mut parts = line.splitn(3, ' ');
                let (_, Some(mac), Some(name)) = (parts.next(), parts.next(), parts.next()) else { continue };
                let connected = run("bluetoothctl", &["info", mac]).is_some_and(|i| i.contains("Connected: yes"));
                let label = format!("{}{}", if connected { "\u{2713}  " } else { "     " }, name);
                let mac = mac.to_string();
                rows.push(
                    menu_item(&label, move || spawn("bluetoothctl", &[if connected { "disconnect" } else { "connect" }, &mac])).upcast(),
                );
            }
        }
    }
    radio_panel(
        app,
        button,
        "pear-bluetooth",
        "Bluetooth",
        state,
        |on| spawn("bluetoothctl", &["power", if on { "on" } else { "off" }]),
        rows,
        "No paired devices.",
    );
}

// ---- Battery, clipboard, notifications, background apps -------------------------------------------





/// The notification history the service keeps: (id, app, time, summary, body, icon), newest first.
fn read_notes() -> Vec<(u32, String, i64, String, String, String)> {
    let Some(path) = std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("pear").join("notifications")) else { return Vec::new() };
    let unescape = |s: &str| s.replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\");
    let mut v: Vec<_> = std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 6).then(|| (f[0].parse().unwrap_or(0), unescape(f[1]), f[2].parse().unwrap_or(0), unescape(f[3]), unescape(f[4]), unescape(f[5])))
        })
        .collect();
    v.reverse();
    v
}

fn notify_cmd(text: &str) {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("pear")) {
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("notify-cmd");
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::write(file, format!("{old}{text}\n"));
    }
}

fn ago(secs: i64) -> String {
    let now = glib::real_time() / 1_000_000;
    let d = (now - secs).max(0);
    match d {
        0..=59 => "now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86399 => format!("{} h ago", d / 3600),
        _ => format!("{} d ago", d / 86400),
    }
}

pub fn notifications(app: &gtk::Application, button: &gtk::Button) {
    let content = vbox(6);
    content.set_width_request(320);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title = title_label("Notifications");
    title.set_hexpand(true);
    head.append(&title);
    let clear = gtk::Button::with_label("Clear All");
    clear.add_css_class("notif-clear");
    clear.set_focusable(false);
    clear.set_valign(gtk::Align::Center);
    head.append(&clear);
    content.append(&head);

    let notes = read_notes();
    // What shows when there is nothing (at first, or after Clear All).
    let empty = vbox(4);
    empty.set_margin_top(24);
    empty.set_margin_bottom(28);
    let bell = glyph(g::BELL, 22);
    bell.set_opacity(0.6);
    empty.append(&bell);
    let l = text("No Notifications", "cc-title");
    l.set_halign(gtk::Align::Center);
    empty.append(&l);
    empty.set_visible(notes.is_empty());
    content.append(&empty);
    clear.set_sensitive(!notes.is_empty());
    if !notes.is_empty() {
        let list = vbox(4);
        for (id, app_name, time, summary, body, _icon) in notes.into_iter().take(20) {
            let card = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            card.add_css_class("cc-card");
            let col = vbox(1);
            col.set_hexpand(true);
            let top = text(&format!("{}  \u{B7}  {}", app_name, ago(time)), "cc-sub");
            top.set_xalign(0.0);
            let s = text(&summary, "cc-title");
            s.set_xalign(0.0);
            s.set_wrap(true);
            col.append(&top);
            col.append(&s);
            if !body.is_empty() {
                let b = text(&body, "cc-sub");
                b.set_xalign(0.0);
                b.set_wrap(true);
                b.set_lines(3);
                b.set_ellipsize(gtk::pango::EllipsizeMode::End);
                col.append(&b);
            }
            let x = gtk::Button::from_icon_name("window-close-symbolic");
            x.add_css_class("flat-btn");
            x.set_focusable(false);
            x.set_valign(gtk::Align::Start);
            let (card2, list2, empty2, clear2) = (card.clone(), list.clone(), empty.clone(), clear.clone());
            x.connect_clicked(move |_| {
                notify_cmd(&format!("dismiss {id}"));
                list2.remove(&card2);
                if list2.first_child().is_none() {
                    empty2.set_visible(true);
                    clear2.set_sensitive(false);
                }
            });
            card.append(&col);
            card.append(&x);
            list.append(&card);
        }
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_min_content_height(80);
        scroll.set_max_content_height(380);
        scroll.set_propagate_natural_height(true);
        scroll.set_child(Some(&list));
        content.append(&scroll);
        let empty3 = empty.clone();
        clear.connect_clicked(move |b| {
            notify_cmd("clear");
            b.set_sensitive(false);
            scroll.set_visible(false);
            empty3.set_visible(true);
        });
    }
    panel_under(app, button, "pear-notifications", &content);
}

pub fn background_apps(app: &gtk::Application, button: &gtk::Button) {
    let content = vbox(2);
    content.set_width_request(280);
    content.append(&title_label("Background apps"));
    content.append(&info_label("No apps are running without a window."));
    panel_under(app, button, "pear-background", &content);
}

/// The charge for the bar's battery item, or `None` on a machine with no battery.
pub fn battery_percent() -> Option<u32> {
    crate::battery::read_info().map(|i| i.percent)
}

pub fn battery(app: &gtk::Application, button: &gtk::Button) {
    let content = crate::battery::build();
    panel_under(app, button, "pear-battery", &content);
}

pub fn media(app: &gtk::Application, button: &gtk::Button) {
    let content = crate::media::build(false);
    panel_under(app, button, "pear-media", &content);
}

pub fn media_demo(app: &gtk::Application, button: &gtk::Button) {
    let content = crate::media::build(true);
    panel_under(app, button, "pear-media", &content);
}

/// The clipboard manager: search, tabs, history. Picking an entry copies it back and closes the panel.
pub fn clipboard(app: &gtk::Application, button: &gtk::Button) {
    let slot: std::rc::Rc<std::cell::RefCell<Option<gtk::ApplicationWindow>>> = Default::default();
    let close: std::rc::Rc<dyn Fn()> = {
        let slot = slot.clone();
        std::rc::Rc::new(move || {
            if let Some(w) = slot.borrow().as_ref() {
                w.close();
            }
        })
    };
    let content = crate::clipboard::build(close);
    let window = panel_under(app, button, "pear-clipboard", &content);
    *slot.borrow_mut() = Some(window);
}
