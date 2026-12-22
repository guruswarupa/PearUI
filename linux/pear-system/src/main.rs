//! pear-system: the pages behind the Pear menu, the same set as the Windows build's logo menu.
//!
//!   pear-system about        About This PC (tabs: Overview, Processor, Memory, Graphics, Storage, Battery, Network)
//!   pear-system forcequit    Force Quit (an Activity Monitor: every process, with Force Quit)
//!   pear-system power [sleep|restart|shutdown|logout|lock]
//!                            the full-screen power menu, counting down when an action is chosen from the menu
//!   pear-system welcome      the Welcome tour
//!   pear-system updates      check for a newer PearUI
//!   pear-system settings [page]   System Settings (home, system, bluetooth, network, personalization, apps, accounts, time, privacy, update)
//!   pear-system restart-ui   restart the bar, Dock and wallpaper
//!   pear-system quit         end the PearUI session

mod about;
mod appicons;
mod forcequit;
mod hwicons;
mod power;
mod session;
mod settings;
mod updates;
mod wallpapers;
mod welcome;

use gtk4::{self as gtk, gio, glib, prelude::*};

pub const CSS: &str = "
window.pear-system.dark { background: rgb(40, 40, 46); color: @pear_text; }
window.pear-system.light { background: rgb(244, 244, 247); color: @pear_text; }
window.pear-system.glass { background: transparent; }
window.pear-system { border-radius: 0; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; font-size: 13px; }
.sys-tabs { background: alpha(@pear_text, 0.08); border-radius: 8px; padding: 2px; }
button.sys-tab { background: none; border: none; box-shadow: none; border-radius: 6px; padding: 3px 12px; min-height: 0; color: @pear_text; opacity: 0.72; }
button.sys-tab.on { background: alpha(@pear_text, 0.16); opacity: 1; font-weight: 600; }
.sys-card { background: alpha(@pear_text, 0.07); border-radius: 10px; padding: 12px 18px; }
.sys-heading { font-size: 11px; font-weight: 600; opacity: 0.5; }
.sys-key { font-size: 12.5px; opacity: 0.6; }
.sys-big { font-size: 34px; font-weight: 700; }
.sys-sub { font-size: 12.5px; opacity: 0.75; }
.sys-fact-key { font-weight: 600; font-size: 12.5px; }
.sys-fact-val { font-size: 12.5px; opacity: 0.9; }
.sys-note { font-size: 10.5px; opacity: 0.4; }
button.sys-pill { background: alpha(@pear_text, 0.12); border: 1px solid alpha(@pear_text, 0.12); border-radius: 6px; padding: 3px 14px; min-height: 0; color: @pear_text; box-shadow: none; }
button.sys-pill:hover { background: alpha(@pear_text, 0.2); }
button.sys-danger { background: #d9453b; color: white; border: none; border-radius: 6px; padding: 4px 16px; min-height: 0; box-shadow: none; }
.sys-meter trough { background: alpha(@pear_text, 0.14); border-radius: 4px; min-height: 8px; }
.sys-meter block.filled { background: @pear_accent; border-radius: 4px; min-height: 8px; }
.sys-meter block.full { background: @pear_text; }
.sys-circle { background: alpha(white, 0.15); border: 1px solid alpha(white, 0.2); border-radius: 46px; min-width: 92px; min-height: 92px; padding: 0; box-shadow: none; color: white; }
.sys-circle:hover { background: alpha(white, 0.27); }
.sys-circle.pending { background: alpha(white, 0.4); border-color: alpha(white, 0.7); }
.sys-circle-label { color: white; font-size: 14px; margin-top: 12px; }
.sys-status { color: white; font-size: 18px; margin-top: 30px; min-height: 26px; }
button.sys-cancel { background: alpha(white, 0.15); color: white; border: none; border-radius: 17px; padding: 8px 26px; min-height: 0; box-shadow: none; margin-top: 24px; }
button.sys-cancel:hover { background: alpha(white, 0.27); }
.sys-title { font-size: 29px; font-weight: 600; }
.sys-hint { font-size: 11px; opacity: 0.42; }
.sys-toast { background: alpha(@pear_popup_bg, 0.98); border: 1px solid @pear_popup_border; border-radius: 12px; padding: 12px 18px; color: @pear_text; box-shadow: 0 10px 34px rgba(0,0,0,0.35); }
row.proc-head { font-size: 11px; font-weight: 600; opacity: 0.55; }
";

/// A normal window (title bar and lights come from the compositor) in the theme's colours.
pub fn window(app: &gtk::Application, title: &str, width: i32, height: i32) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class("pear-system");
    window.add_css_class(if pear_ui::is_dark() { "dark" } else { "light" });
    window.set_title(Some(title));
    window.set_default_size(width, height);
    window.set_decorated(false);
    // The colours follow the theme while the window is open (a theme chosen in Settings or in the Welcome tour).
    {
        let weak = window.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            let Some(w) = weak.upgrade() else { return glib::ControlFlow::Break };
            let (want, other) = if pear_ui::is_dark() { ("dark", "light") } else { ("light", "dark") };
            if !w.has_css_class(want) {
                w.remove_css_class(other);
                w.add_css_class(want);
            }
            glib::ControlFlow::Continue
        });
    }
    window
}

pub fn heading(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(&text.to_uppercase()));
    l.add_css_class("sys-heading");
    l.set_halign(gtk::Align::Start);
    l.set_margin_top(6);
    l.set_margin_bottom(8);
    l
}

/// "Label    value" row, the value selectable.
pub fn row(label: &str, value: &str) -> Option<gtk::Box> {
    if value.trim().is_empty() {
        return None;
    }
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    line.set_margin_top(4);
    line.set_margin_bottom(4);
    let l = gtk::Label::new(Some(label));
    l.add_css_class("sys-key");
    l.set_xalign(0.0);
    l.set_valign(gtk::Align::Start);
    l.set_width_request(150);
    let v = gtk::Label::new(Some(value));
    v.set_xalign(0.0);
    v.set_wrap(true);
    v.set_selectable(true);
    v.set_hexpand(true);
    line.append(&l);
    line.append(&v);
    Some(line)
}

pub fn card(children: &[gtk::Widget]) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card.add_css_class("sys-card");
    card.set_margin_bottom(12);
    for c in children {
        card.append(c);
    }
    card
}

fn main() -> glib::ExitCode {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let option = args.next();

    // These need no window.
    match command.as_str() {
        "restart-ui" => return session::restart_ui(),
        "quit" => return session::quit(),
        _ => {}
    }

    // One of each page at a time (the power screen toggles).
    let _guard = match command.as_str() {
        "power" => match pear_core::toggle_instance("power") {
            Some(g) => Some(g),
            None => return glib::ExitCode::SUCCESS,
        },
        "settings" => match pear_core::single_instance("system-settings") {
            Some(g) => Some(g),
            None => {
                // Already open: ask that window to show this page.
                settings::ask_open_window(option.as_deref());
                return glib::ExitCode::SUCCESS;
            }
        },
        "pickicon" | "macicon" => None,
        "about" | "forcequit" | "welcome" | "updates" => match pear_core::single_instance(&format!("system-{command}")) {
            Some(g) => Some(g),
            None => return glib::ExitCode::SUCCESS,
        },
        _ => {
            eprintln!("usage: pear-system about | forcequit | power [action] | welcome | updates | restart-ui | quit");
            return glib::ExitCode::FAILURE;
        }
    };

    let app = gtk::Application::builder().application_id("org.pearui.system").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        pear_ui::install_css(&format!("{CSS}{}{}{}", settings::CSS, pear_settings::CSS, wallpapers::CSS));
        pear_ui::watch_config(|_| {});
    });
    app.connect_activate(move |app| match command.as_str() {
        "about" => about::show(app),
        "forcequit" => forcequit::show(app),
        "power" => power::show(app, option.as_deref()),
        "welcome" => welcome::show(app),
        "updates" => updates::show(app),
        "settings" => settings::show(app, option.as_deref()),
        "pickicon" => appicons::pick(app, option.as_deref().unwrap_or("")),
        "macicon" => appicons::macos(app, option.as_deref().unwrap_or("")),
        _ => {}
    });
    app.run_with_args::<&str>(&[])
}
