//! pear-bar: the PearUI menu bar, a GTK4 layer-shell client pinned to the top of the screen.
//!
//! Metrics and colours follow the Windows PearUI menu bar (dark theme): 28 px tall,
//! `#1C1C1E` at 78 % opacity, `#F5F5F7` text, 4 px-radius buttons, a hairline along the bottom.

mod actions;
mod appmenu;
mod battery;
mod calendar;
mod clipboard;
mod extras;
mod media;

use std::{cell::{Cell, RefCell}, rc::Rc};

use gtk4::{self as gtk, glib, prelude::*};
use gtk4_layer_shell::{Edge, Layer, LayerShell};

const HEIGHT: i32 = 28;

const CSS: &str = "
window.pear-bar {
    background: transparent;
    color: @pear_text;
    font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif;
    font-size: 13px;
}
button.notif-clear { background: alpha(@pear_text, 0.10); border: none; box-shadow: none; border-radius: 11px; padding: 2px 12px 3px 12px; min-height: 0; font-size: 12px; font-weight: 500; color: @pear_text; }
button.notif-clear:hover { background: alpha(@pear_text, 0.18); }
button.notif-clear:disabled { opacity: 0.4; }
.pear-bar button.bar-btn {
    background: none;
    border: none;
    box-shadow: none;
    outline: none;
    color: @pear_text;
    padding: 0 7px;
    margin: 3px 1px;
    min-height: 0;
    min-width: 0;
    border-radius: 4px;
}
.pear-bar button.bar-btn:hover  { background: @pear_hover; }
.pear-bar button.bar-btn:active { background: @pear_pressed; }
.pear-bar .app-name { font-weight: bold; font-size: 13px; }
.pear-bar .app-menu { font-size: 13px; }
.pear-bar .battery-percent { font-size: 12px; margin-left: 5px; }
.pear-bar .privacy-dot { font-size: 11px; color: #FF9F0A; }
.pear-bar .privacy-dot.camera { color: #32D74B; }
";

use pear_ui::g;

pub fn bar_button(child: &impl IsA<gtk::Widget>, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("bar-btn");
    button.set_focusable(false);
    button.set_child(Some(child));
    if !tooltip.is_empty() {
        button.set_tooltip_text(Some(tooltip));
    }
    button
}

fn glyph_button(ch: char, size: u32, tooltip: &str) -> gtk::Button {
    bar_button(&pear_ui::glyph(ch, size), tooltip)
}

fn build(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class("pear-bar");

    // Pin to the top edge, full width, and reserve the space so windows don't cover it.
    window.init_layer_shell();
    window.set_namespace(Some("pear-bar"));
    window.set_layer(Layer::Top);
    for edge in [Edge::Top, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }
    window.set_default_size(-1, HEIGHT);
    window.auto_exclusive_zone_enable();

    // Auto-hide: the bar slides up off the screen (a 2 px strip stays) and comes back when the pointer reaches the top.
    let autohide = Rc::new(Cell::new(false));
    {
        let near = Rc::new(Cell::new(Some(std::time::Instant::now())));
        let hidden = Rc::new(Cell::new(0.0f64));
        let motion = gtk::EventControllerMotion::new();
        {
            let near = near.clone();
            motion.connect_enter(move |_, _, _| near.set(Some(std::time::Instant::now())));
        }
        {
            let near = near.clone();
            motion.connect_motion(move |_, _, _| near.set(Some(std::time::Instant::now())));
        }
        window.add_controller(motion);
        let (window, autohide) = (window.clone(), autohide.clone());
        let slow = Cell::new(0u32);
        glib::timeout_add_local(std::time::Duration::from_millis(33), move || {
            // The slide of an auto-hidden bar is drawn every time; only the idle checks are spaced out.
            if hidden.get() == if autohide.get() { 1.0 } else { 0.0 } && pear_core::efficiency::skip(&slow) {
                return glib::ControlFlow::Continue;
            }
            let want = autohide.get() && near.get().is_none_or(|t| t.elapsed() > std::time::Duration::from_millis(500));
            let target = if want { 1.0 } else { 0.0 };
            let mut v = hidden.get();
            if (target - v).abs() > 0.001 {
                v += (target - v) * 0.35;
                if (target - v).abs() < 0.02 {
                    v = target;
                }
                hidden.set(v);
                window.set_margin(Edge::Top, -(v * (HEIGHT - 2) as f64).round() as i32);
            }
            glib::ControlFlow::Continue
        });
    }

    let bar = gtk::CenterBox::new();
    bar.set_height_request(HEIGHT);

    // ---- Left: logo + app name -------------------------------------------------------------
    let left = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    left.set_margin_start(8);
    let logo = bar_button(&pear_ui::pear_logo(18, 19), "PearUI");
    {
        let app = app.clone();
        logo.connect_clicked(move |_| actions::pear_menu(&app));
    }
    left.append(&logo);
    left.append(&appmenu::build(app));
    bar.set_start_widget(Some(&left));

    // ---- Right: status items + clock -------------------------------------------------------
    let right = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    right.set_margin_end(8);

    let item = |glyph: char, size: u32, tip: &'static str, popup: fn(&gtk::Application, &gtk::Button)| {
        let button = glyph_button(glyph, size, tip);
        let app = app.clone();
        button.connect_clicked(move |b| popup(&app, b));
        right.append(&button);
        button
    };
    item(g::CHEVRON_UP, 19, "Background apps", actions::background_apps);
    let clipboard_button = item(g::CLIPBOARD, 19, "Clipboard history", actions::clipboard);
    // Now playing, between the clipboard and the other status items, as in Windows.
    {
        let app = app.clone();
        right.append(&media::bar_item(move |b| actions::media(&app, b)));
    }
    let privacy_button = extras::privacy();
    right.append(&privacy_button);
    let disks_button = extras::disks(app);
    right.append(&disks_button);
    let input_button = extras::input_source();
    right.append(&input_button);
    let brightness_button = item(g::BRIGHTNESS, 20, "Display brightness", actions::brightness);

    // The battery only shows on machines that have one, as on the Windows bar.
    let mut battery_label: Option<gtk::Label> = None;
    if let Some(percent) = actions::battery_percent() {
        let battery = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        battery.append(&pear_ui::glyph(g::BATTERY, 21));
        let label = gtk::Label::new(Some(&format!("{percent}%")));
        label.add_css_class("battery-percent");
        battery.append(&label);
        battery_label = Some(label);
        let button = bar_button(&battery, "Battery");
        let app = app.clone();
        button.connect_clicked(move |b| actions::battery(&app, b));
        right.append(&button);
    }

    let wifi_button = item(g::WIFI, 20, "Wi-Fi", actions::wifi);
    let bluetooth_button = item(g::BLUETOOTH, 20, "Bluetooth", actions::bluetooth);
    let volume_button = item(g::VOLUME, 20, "Volume", actions::volume);
    let bell_button = item(g::BELL, 19, "Notifications", actions::notifications);

    let search = glyph_button(g::SEARCH, 19, "Search");
    search.connect_clicked(|_| pear_core::spawn_sibling("pear-search"));
    right.append(&search);

    let control = glyph_button(g::TOGGLES, 20, "Control Center");
    {
        let app = app.clone();
        control.connect_clicked(move |b| actions::control_center(&app, b));
    }
    right.append(&control);

    let clock = gtk::Label::new(None);
    let config = Rc::new(RefCell::new(pear_core::Config::default()));
    let tick = {
        let clock = clock.clone();
        let config = config.clone();
        move || {
            let c = config.borrow();
            let time = match (c.clock_24h, c.clock_seconds) {
                (true, true) => "%H:%M:%S",
                (true, false) => "%H:%M",
                (false, true) => "%-I:%M:%S %p",
                (false, false) => "%-I:%M %p",
            };
            let format = if c.clock_date { format!("%a %-d %b  {time}") } else { time.to_string() };
            if let Ok(now) = glib::DateTime::now_local() {
                if let Ok(text) = now.format(&format) {
                    clock.set_text(&text);
                }
            }
        }
    };
    tick();
    glib::timeout_add_seconds_local(1, {
        let tick = tick.clone();
        move || {
            tick();
            glib::ControlFlow::Continue
        }
    });
    let clock_button = bar_button(&clock, "");
    {
        let app = app.clone();
        clock_button.connect_clicked(move |b| actions::calendar(&app, b));
    }
    right.append(&clock_button);
    bar.set_end_widget(Some(&right));

    let (bell_for_panels, clip_for_panels) = (bell_button.clone(), clipboard_button.clone());
    // Follow Settings live.
    {
        let bar = bar.clone();
        let right = right.clone();
        let clock_button = clock_button.clone();
        let config = config.clone();
        let (window, autohide) = (window.clone(), autohide.clone());
        pear_ui::watch_config(move |new| {
            if let Some(label) = &battery_label {
                label.set_visible(new.battery_percent);
            }
            brightness_button.set_visible(new.show_brightness);
            bell_button.set_visible(new.show_notifications);
            clipboard_button.set_visible(new.show_clipboard);
            wifi_button.set_visible(new.bar_show_wifi);
            bluetooth_button.set_visible(new.bar_show_bluetooth);
            volume_button.set_visible(new.bar_show_sound);
            input_button.set_visible(new.bar_show_input);
            // The disk and the privacy dot also need something to show: their own timers decide that.
            for (button, on) in [(&disks_button, new.bar_show_disks), (&privacy_button, new.bar_show_privacy)] {
                if on { button.add_css_class("wanted") } else { button.remove_css_class("wanted"); button.set_visible(false) }
            }

            // Clock in the middle of the bar, or at the right end.
            let centered_now = bar.center_widget().is_some();
            if new.clock_centered && !centered_now {
                right.remove(&clock_button);
                bar.set_center_widget(Some(&clock_button));
            } else if !new.clock_centered && centered_now {
                bar.set_center_widget(None::<&gtk::Widget>);
                right.append(&clock_button);
            }
            if new.bar_autohide != autohide.get() {
                autohide.set(new.bar_autohide);
                if new.bar_autohide {
                    window.set_exclusive_zone(0);
                } else {
                    window.auto_exclusive_zone_enable();
                    window.set_margin(Edge::Top, 0);
                }
            }
            *config.borrow_mut() = new;
            tick();
        });
    }

    // The first time PearUI runs, the Welcome tour opens by itself.
    if !pear_core::Config::load().welcome_done {
        glib::timeout_add_local_once(std::time::Duration::from_millis(2500), || pear_core::spawn_sibling_with("pear-system", &["welcome"]));
    }

    // Shortcuts that open a bar panel (clipboard history, Control Center...) leave its name in `pear/panel`.
    {
        let app = app.clone();
        let (bell, control_b, clip_b, clock_b) = (bell_for_panels, control.clone(), clip_for_panels, clock_button.clone());
        let slow = std::cell::Cell::new(0u32);
        glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
            if pear_core::efficiency::skip(&slow) {
                return glib::ControlFlow::Continue;
            }
            if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
                let path = std::path::Path::new(&dir).join("pear").join("panel");
                if let Ok(name) = std::fs::read_to_string(&path) {
                    let _ = std::fs::remove_file(&path);
                    match name.trim() {
                        "clipboard" => actions::clipboard(&app, &clip_b),
                        "control" => actions::control_center(&app, &control_b),
                        "calendar" => actions::calendar(&app, &clock_b),
                        "notifications" => actions::notifications(&app, &bell),
                        _ => {}
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    // Dragging an empty part of the bar moves the window in front (a double-click maximizes or restores it), as the title bar of
    // a window that reaches up to the bar does on a Mac.
    {
        let bar_for_pick = bar.clone();
        let press = gtk::GestureClick::new();
        press.set_button(1);
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        press.connect_pressed(move |_, n_press, x, y| {
            // Only blank space: a button (or anything inside one) keeps its click.
            let mut hit = bar_for_pick.pick(x, y, gtk::PickFlags::DEFAULT);
            while let Some(w) = hit {
                if w.is::<gtk::Button>() || w.is::<gtk::MenuButton>() || w.is::<gtk::ToggleButton>() {
                    return;
                }
                hit = w.parent();
            }
            if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("pear")) {
                let _ = std::fs::write(dir.join("cmd"), if n_press >= 2 { "zoom" } else { "dragwindow" });
            }
        });
        bar.add_controller(press);
    }

    // Frosted glass under the bar: the wallpaper, blurred, with a tint.
    let glass = gtk::Overlay::new();
    glass.set_child(Some(&pear_ui::frost_bar()));
    glass.add_overlay(&bar);
    glass.set_measure_overlay(&bar, true);
    window.set_child(Some(&glass));
    window.present();

    // `pear-bar --open <menu|calendar|volume|about|wifi|bluetooth|control|clipboard|notifications>` opens a panel at start-up, for testing.
    let mut args = std::env::args().skip(1);
    if let (Some("--open"), Some(which)) = (args.next().as_deref(), args.next()) {
        let app = app.clone();
        let dummy = gtk::Button::new();
        glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || match which.as_str() {
            "menu" => actions::pear_menu(&app),
            "calendar" => actions::calendar(&app, &dummy),
            "volume" => actions::volume(&app, &dummy),
            "about" => actions::about(&app),
            "wifi" => actions::wifi(&app, &dummy),
            "bluetooth" => actions::bluetooth(&app, &dummy),
            "control" => actions::control_center(&app, &dummy),
            "clipboard" => actions::clipboard(&app, &dummy),
            "notifications" => actions::notifications(&app, &dummy),
            "battery" => actions::battery(&app, &dummy),
            "media" => actions::media(&app, &dummy),
            "media-demo" => actions::media_demo(&app, &dummy),
            other => eprintln!("pear-bar: unknown panel {other}"),
        });
    }
}

fn main() -> glib::ExitCode {
    // The real bar runs once; `--open <panel>` (testing) starts an extra copy on purpose.
    let testing = std::env::args().any(|a| a == "--open");
    let _lock = if testing {
        None
    } else {
        match pear_core::single_instance("bar") {
            Some(lock) => Some(lock),
            None => {
                eprintln!("pear-bar is already running");
                return glib::ExitCode::SUCCESS;
            }
        }
    };
    // Our own arguments (`--open`) are not GTK's, so GTK must not parse the command line.
    let app = gtk::Application::builder()
        .application_id("org.pearui.bar")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|_| pear_ui::install_css(CSS));
    app.connect_activate(|app| {
        if app.windows().is_empty() {
            build(app);
        }
    });
    app.run_with_args::<&str>(&[])
}
