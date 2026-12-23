//! pear-settings: the PearUI pages of System Settings (the library) and the old `pear-settings` command (the binary,
//! which opens System Settings).
//!
//! Same ten pages as the Windows Settings: General, Menu Bar, Dock, Desktop & Stage, Wallpaper,
//! Launcher, Shortcuts, Performance, Support and About. Settings that already work are wired to
//! `~/.config/pear/config`, which the bar, Dock and wallpaper watch, so a change shows at once.

use std::{cell::RefCell, rc::Rc};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use pear_core::Config;

type Shared = Rc<RefCell<Config>>;

pub const CSS: &str = "
window.pear-settings { background: @pear_window; color: @pear_text; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; font-size: 13px; }
.settings-sidebar { background: @pear_sidebar; padding: 8px; }
.settings-sidebar row { border-radius: 8px; padding: 7px 10px; margin: 1px 0; color: @pear_text; }
.settings-sidebar row:hover { background: @pear_hover; }
.settings-sidebar row:selected { background: @pear_accent; color: white; }
.settings-sidebar row:selected .glyph { color: white; }
.sidebar-title { font-weight: bold; font-size: 15px; padding: 10px 12px 12px 12px; }
.page-title { font-size: 24px; font-weight: bold; margin: 18px 24px 6px 24px; }
.group-title { font-weight: bold; margin: 14px 24px 6px 28px; color: @pear_secondary; }
.card { background: @pear_card; border-radius: 10px; margin: 0 24px; }
.card separator { background: @pear_separator; }
.row { padding: 10px 14px; }
.row-title { font-size: 13px; }
.row-sub { font-size: 12px; color: @pear_secondary; }
.badge { background: alpha(@pear_text, 0.10); border-radius: 6px; padding: 2px 8px; font-size: 11px; color: @pear_secondary; }
.pinned-name { padding-left: 10px; }
button.flat-btn { background: alpha(@pear_text, 0.10); border: none; box-shadow: none; color: @pear_text; border-radius: 6px; padding: 4px 12px; min-height: 0; }
button.flat-btn:hover { background: alpha(@pear_text, 0.18); }
button.icon-btn { background: none; border: none; box-shadow: none; padding: 2px 6px; min-height: 0; min-width: 0; border-radius: 6px; }
button.icon-btn:hover { background: @pear_hover; }
.settings-body { background: @pear_window; }
.wall-preview { background-image: linear-gradient(165deg, #1b2a4e 0%, #2f4f86 32%, #8a5a8c 62%, #e0875f 85%, #f4c27a 100%); border-radius: 10px; margin: 10px 24px 0 24px; }
";

// Fluent glyphs (same MIT font the bar uses).
const G_GENERAL: char = '\u{F6A9}';
const G_MENUBAR: char = '\u{F560}';
const G_DOCK: char = '\u{E05C}';
const G_DESKTOP: char = '\u{F359}';
const G_WALLPAPER: char = '\u{F488}';
const G_LAUNCHER: char = '\u{F68F}';
const G_SHORTCUTS: char = '\u{F4B8}';
const G_PERFORMANCE: char = '\u{E618}';
const G_SUPPORT: char = '\u{F479}';
const G_ABOUT: char = '\u{F4A3}';
const G_UP: char = '\u{F2B6}';
const G_DOWN: char = '\u{F2A3}';
const G_REMOVE: char = '\u{F34C}';

// ---- building blocks -------------------------------------------------------------------------

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_halign(gtk::Align::Start);
    l.set_xalign(0.0);
    l.set_wrap(true);
    l
}

/// A settings row: title + optional subtitle on the left, `control` on the right.
fn row(title: &str, subtitle: &str, control: Option<&gtk::Widget>) -> gtk::Box {
    let r = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    r.add_css_class("row");
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    text.append(&label(title, "row-title"));
    if !subtitle.is_empty() {
        text.append(&label(subtitle, "row-sub"));
    }
    r.append(&text);
    if let Some(c) = control {
        c.set_valign(gtk::Align::Center);
        r.append(c);
    }
    r
}

/// A rounded card holding rows separated by hairlines.
fn card(rows: Vec<gtk::Box>) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card.add_css_class("card");
    let last = rows.len().saturating_sub(1);
    for (i, r) in rows.iter().enumerate() {
        card.append(r);
        if i != last {
            card.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
    }
    card
}

fn page(title: &str) -> gtk::Box {
    let p = gtk::Box::new(gtk::Orientation::Vertical, 0);
    p.append(&label(title, "page-title"));
    p.set_margin_bottom(24);
    p
}

fn group(p: &gtk::Box, title: &str, c: &gtk::Box) {
    if !title.is_empty() {
        p.append(&label(title, "group-title"));
    } else {
        c.set_margin_top(10);
    }
    p.append(c);
}

/// Change the shared config, then save it; the bar, Dock and wallpaper pick the file up.
fn update(shared: &Shared, change: impl FnOnce(&mut Config)) {
    let mut c = shared.borrow_mut();
    change(&mut c);
    if let Err(e) = c.save() {
        eprintln!("pear-settings: could not save {}: {e}", Config::path().display());
    }
}

fn switch_row(
    shared: &Shared,
    title: &str,
    subtitle: &str,
    get: fn(&Config) -> bool,
    set: fn(&mut Config, bool),
) -> gtk::Box {
    let sw = gtk::Switch::new();
    sw.set_active(get(&shared.borrow()));
    let shared = shared.clone();
    sw.connect_state_set(move |_, on| {
        update(&shared, |c| set(c, on));
        glib::Propagation::Proceed
    });
    row(title, subtitle, Some(sw.upcast_ref()))
}

fn spin_row(
    shared: &Shared,
    title: &str,
    subtitle: &str,
    range: (f64, f64, f64),
    get: fn(&Config) -> f64,
    set: fn(&mut Config, f64),
) -> gtk::Box {
    let spin = gtk::SpinButton::with_range(range.0, range.1, range.2);
    spin.set_value(get(&shared.borrow()));
    let shared = shared.clone();
    spin.connect_value_changed(move |s| update(&shared, |c| set(c, s.value())));
    row(title, subtitle, Some(spin.upcast_ref()))
}

// ---- pages -----------------------------------------------------------------------------------

fn theme_row(shared: &Shared) -> gtk::Box {
    let drop = gtk::DropDown::from_strings(&["System", "Light", "Dark"]);
    drop.set_selected(match shared.borrow().theme {
        pear_core::Theme::System => 0,
        pear_core::Theme::Light => 1,
        pear_core::Theme::Dark => 2,
    });
    let shared = shared.clone();
    drop.connect_selected_notify(move |d| {
        let theme = match d.selected() {
            1 => pear_core::Theme::Light,
            2 => pear_core::Theme::Dark,
            _ => pear_core::Theme::System,
        };
        update(&shared, |c| c.theme = theme);
    });
    row("Theme", "Light, Dark, or follow the desktop's setting.", Some(drop.upcast_ref()))
}

fn general_page(shared: &Shared) -> gtk::Box {
    let p = page("General");
    let mut rows = vec![theme_row(shared)];
    let swatches = pear_ui::accent_swatches();
    rows.extend([
        row("Accent colour", "The colour of selections, switches and highlights in every PearUI app.", Some(swatches.upcast_ref())),
        switch_row(shared, "Frosted glass", "Panels (the bar, Dock, windows) show the blurred wallpaper. Off makes them a plain, nearly solid colour.", |c| c.frosted_glass, |c, v| c.frosted_glass = v),
    ]);
    group(&p, "Appearance", &card(rows));
    group(&p, "Efficiency", &card(vec![efficiency_row(shared)]));
    group(&p, "System", &card(vec![language_row(shared), updates_row()]));
    p
}

fn menubar_page(shared: &Shared) -> gtk::Box {
    let p = page("Menu Bar");
    group(
        &p,
        "Clock",
        &card(vec![
            switch_row(shared, "Show seconds", "", |c| c.clock_seconds, |c, v| c.clock_seconds = v),
            switch_row(shared, "Show the date", "Day and month next to the time.", |c| c.clock_date, |c, v| c.clock_date = v),
            switch_row(shared, "24-hour clock", "", |c| c.clock_24h, |c, v| c.clock_24h = v),
            switch_row(
                shared,
                "Show the clock in the middle",
                "Keep the date and time in the centre of the bar.",
                |c| c.clock_centered,
                |c, v| c.clock_centered = v,
            ),
        ]),
    );
    group(
        &p,
        "Status items",
        &card(vec![
            switch_row(shared, "Battery percentage", "Only on machines with a battery.", |c| c.battery_percent, |c, v| c.battery_percent = v),
            switch_row(shared, "Brightness", "", |c| c.show_brightness, |c, v| c.show_brightness = v),
            switch_row(shared, "Notifications", "", |c| c.show_notifications, |c, v| c.show_notifications = v),
            switch_row(shared, "Clipboard history", "", |c| c.show_clipboard, |c, v| c.show_clipboard = v),
        ]),
    );
    group(
        &p,
        "Clipboard",
        &card(vec![
            switch_row(
                shared,
                "Clipboard history",
                "Remember what you copy so you can paste it again from the clipboard icon.",
                |c| c.clipboard_history,
                |c, v| c.clipboard_history = v,
            ),
            switch_row(
                shared,
                "Keep copied images",
                "Pictures can be large and private. They stay in memory only and are gone when you log out.",
                |c| c.clipboard_images,
                |c, v| c.clipboard_images = v,
            ),
        ]),
    );
    group(
        &p,
        "Behaviour",
        &card(vec![switch_row(shared, "Automatically hide the menu bar", "The bar slides away until the pointer reaches the top edge of the screen.", |c| c.bar_autohide, |c, v| c.bar_autohide = v)]),
    );
    group(
        &p,
        "Items",
        &card(vec![
            switch_row(shared, "Wi-Fi", "The network icon.", |c| c.bar_show_wifi, |c, v| c.bar_show_wifi = v),
            switch_row(shared, "Bluetooth", "The Bluetooth icon.", |c| c.bar_show_bluetooth, |c, v| c.bar_show_bluetooth = v),
            switch_row(shared, "Sound", "The volume icon.", |c| c.bar_show_sound, |c, v| c.bar_show_sound = v),
            switch_row(shared, "Removable disks", "A disk icon while a USB stick or card is plugged in; click it to open or eject.", |c| c.bar_show_disks, |c, v| c.bar_show_disks = v),
            switch_row(shared, "Input source", "The keyboard layout (US, DE ...).", |c| c.bar_show_input, |c, v| c.bar_show_input = v),
            switch_row(shared, "Privacy indicators", "A dot while a program is using the microphone (orange) or a camera (green).", |c| c.bar_show_privacy, |c, v| c.bar_show_privacy = v),
        ]),
    );
    p
}

fn app_name(id: &str) -> String {
    gio::DesktopAppInfo::new(id).map(|i| i.name().to_string()).unwrap_or_else(|| id.to_string())
}

fn app_icon(id: &str) -> gtk::Image {
    let image = gtk::Image::new();
    match gio::DesktopAppInfo::new(id).and_then(|i| i.icon()) {
        Some(icon) => image.set_from_gicon(&icon),
        None => image.set_icon_name(Some("application-x-executable")),
    }
    image.set_pixel_size(28);
    image
}

fn icon_button(ch: char, tip: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("icon-btn");
    b.set_tooltip_text(Some(tip));
    b.set_child(Some(&pear_ui::glyph(ch, 16)));
    b
}

/// Fills `list` with the pinned apps, each with move up / move down / remove buttons.
fn refill_pinned(list: &gtk::Box, shared: &Shared) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    let apps = shared.borrow().dock.clone();
    if apps.is_empty() {
        list.append(&row("No pinned apps", "Add some with the button below.", None));
        return;
    }
    let last = apps.len() - 1;
    for (i, id) in apps.iter().enumerate() {
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        for (glyph, tip, enabled) in [(G_UP, "Move up", i > 0), (G_DOWN, "Move down", i < last), (G_REMOVE, "Remove", true)] {
            let b = icon_button(glyph, tip);
            b.set_sensitive(enabled);
            let (shared, list) = (shared.clone(), list.clone());
            b.connect_clicked(move |_| {
                update(&shared, |c| match tip {
                    "Move up" => c.dock.swap(i, i - 1),
                    "Move down" => c.dock.swap(i, i + 1),
                    _ => {
                        c.dock.remove(i);
                    }
                });
                refill_pinned(&list, &shared);
            });
            controls.append(&b);
        }
        let r = row(&app_name(id), "", Some(controls.upcast_ref()));
        // App icon at the start of the row.
        if let Some(text) = r.first_child() {
            let icon = app_icon(id);
            r.insert_child_after(&icon, None::<&gtk::Widget>);
            let _ = text;
        }
        list.append(&r);
        if i != last {
            list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
    }
}

/// A small window listing installed apps; picking one pins it.
fn add_app_dialog(parent: &gtk::Window, shared: &Shared, on_added: impl Fn() + 'static) {
    let dialog = gtk::Window::builder().transient_for(parent).modal(true).title("Add to Dock").default_width(380).default_height(460).build();
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    let pinned = shared.borrow().dock.clone();
    let mut apps: Vec<gio::AppInfo> = pear_ui::user_apps();
    apps.sort_by_key(|a| a.name().to_lowercase());
    let on_added = Rc::new(on_added);
    for info in apps {
        let Some(id) = info.id().map(|i| i.to_string()) else { continue };
        if pinned.contains(&id) {
            continue;
        }
        let r = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        r.set_margin_top(6);
        r.set_margin_bottom(6);
        r.set_margin_start(10);
        r.append(&app_icon(&id));
        r.append(&gtk::Label::new(Some(&info.name())));
        let click = gtk::GestureClick::new();
        let (shared, dialog, on_added) = (shared.clone(), dialog.clone(), on_added.clone());
        click.connect_released(move |_, _, _, _| {
            update(&shared, |c| c.dock.push(id.clone()));
            on_added();
            dialog.close();
        });
        r.add_controller(click);
        list.append(&r);
    }
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(&list));
    dialog.set_child(Some(&scroller));
    dialog.present();
}

fn dock_page(shared: &Shared, window: &gtk::ApplicationWindow) -> gtk::Box {
    let p = page("Dock");
    group(
        &p,
        "Icons",
        &card(vec![
            spin_row(shared, "Icon size", "Size of resting icons, in pixels.", (24.0, 128.0, 2.0), |c| c.dock_icon_size, |c, v| c.dock_icon_size = v),
            switch_row(shared, "Magnification", "Icons grow as the pointer passes over them.", |c| c.dock_magnification, |c, v| c.dock_magnification = v),
            spin_row(shared, "Magnified size", "Size under the pointer, in pixels.", (32.0, 160.0, 2.0), |c| c.dock_magnified_size, |c, v| c.dock_magnified_size = v),
            spin_row(shared, "Corner radius", "How round the Dock's plate is.", (0.0, 40.0, 1.0), |c| c.dock_corner_radius, |c, v| c.dock_corner_radius = v),
            switch_row(shared, "Show All Apps", "The All Apps icon at the start of the Dock.", |c| c.dock_show_all_apps, |c, v| c.dock_show_all_apps = v),
            switch_row(shared, "Automatically hide the Dock", "The Dock slides away until the pointer reaches the bottom edge of the screen.", |c| c.dock_autohide, |c, v| c.dock_autohide = v),
            switch_row(shared, "Show running apps", "A dot under apps that have a window open. Hover for previews.", |c| c.dock_running_dots, |c, v| c.dock_running_dots = v),
        ]),
    );

    let packs = gtk::Box::new(gtk::Orientation::Vertical, 0);
    packs.add_css_class("card");
    fill_icon_packs(&packs);
    {
        // installed in Terminal: the list is read again when this window is looked at again
        let packs = packs.clone();
        window.connect_is_active_notify(move |w| {
            if w.is_active() {
                fill_icon_packs(&packs);
            }
        });
    }
    group(&p, "Icon pack", &packs);

    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list.add_css_class("card");
    refill_pinned(&list, shared);
    group(&p, "Pinned apps", &list);

    let add = gtk::Button::with_label("Add app\u{2026}");
    add.add_css_class("flat-btn");
    add.set_halign(gtk::Align::Start);
    add.set_margin_start(24);
    add.set_margin_top(10);
    {
        let (shared, list, window) = (shared.clone(), list.clone(), window.clone());
        add.connect_clicked(move |_| {
            let (shared2, list2) = (shared.clone(), list.clone());
            add_app_dialog(window.upcast_ref(), &shared, move || refill_pinned(&list2, &shared2));
        });
    }
    p.append(&add);

    p
}

fn desktop_page(shared: &Shared) -> gtk::Box {
    let p = page("Desktop & Stage");
    group(
        &p,
        "Stage Manager",
        &card(vec![switch_row(shared, "Stage Manager", "Keep one app in front; the others wait in a strip at the left edge. Click one to bring it forward.", |c| c.stage_manager, |c, v| c.stage_manager = v)]),
    );
    group(
        &p,
        "Windows",
        &card(vec![choice_row(shared, "Window buttons", "Which side of the title bar the close, minimize and zoom buttons are on.", &["Left", "Right"], |c| c.window_buttons.clone(), |c, v| c.window_buttons = v)]),
    );
    group(
        &p,
        "Widgets",
        &card(vec![
            switch_row(shared, "Widgets", "Clock, calendar and other cards on the desktop, above the wallpaper. Drag one to move it; right-click it to resize or remove it.", |c| c.widgets_enabled, |c, v| c.widgets_enabled = v),
            widget_add_row(),
            entry_row(shared, "Weather city", "The Weather widget shows this city. Only its name is sent, to open-meteo.com.", |c| c.weather_city.clone(), |c, v| c.weather_city = v),
            choice_row(shared, "Temperature", "Auto uses the units of your region.", &["Auto", "Metric", "Imperial"], |c| c.weather_units.clone(), |c, v| c.weather_units = v),
        ]),
    );
    group(
        &p,
        "Shelf",
        &card(vec![
            switch_row(shared, "Shelf", "A place to hold files while you gather them. Drag files onto it, go to another app, then drag them all out. Super+Shift+Y shows or hides it.", |c| c.shelf_enabled, |c, v| c.shelf_enabled = v),
            switch_row(shared, "Edge Tab", "A thin tab at the right edge of the screen that opens the Shelf when you drag files onto it.", |c| c.shelf_edge_tab, |c, v| c.shelf_edge_tab = v),
        ]),
    );
    let corner = |title: &str, at: usize| -> gtk::Box {
        let labels = gtk::StringList::new(&pear_core::CORNER_ACTIONS);
        let drop = gtk::DropDown::new(Some(labels), gtk::Expression::NONE);
        let current = shared.borrow().hot_corners[at].clone();
        drop.set_selected(pear_core::CORNER_ACTIONS.iter().position(|a| *a == current).unwrap_or(0) as u32);
        let shared = shared.clone();
        drop.connect_selected_notify(move |d| {
            let choice = pear_core::CORNER_ACTIONS.get(d.selected() as usize).copied().unwrap_or("None").to_string();
            update(&shared, |c| c.hot_corners[at] = choice);
        });
        row(title, "", Some(drop.upcast_ref()))
    };
    group(&p, "Hot Corners", &card(vec![corner("Top left", 0), corner("Top right", 1), corner("Bottom left", 2), corner("Bottom right", 3)]));
    group(
        &p,
        "Notifications",
        &card(vec![
            switch_row(shared, "Show notification banners", "A banner in the top right corner for each new notification.", |c| c.notification_banners, |c, v| c.notification_banners = v),
            switch_row(shared, "Focus", "Do not disturb: banners stay away, and notifications wait in the bell in the menu bar.", |c| c.focus_mode, |c, v| {
                c.focus_mode = v;
                c.focus_until = 0;
            }),
        ]),
    );
    p
}

fn wallpaper_page(shared: &Shared, window: &gtk::ApplicationWindow) -> gtk::Box {
    let p = page("Wallpaper");
    let preview = gtk::Picture::new();
    preview.set_size_request(320, 180);
    preview.set_content_fit(gtk::ContentFit::Cover);
    preview.set_halign(gtk::Align::Fill);
    preview.set_overflow(gtk::Overflow::Hidden);
    // The frame shows the built-in gradient whenever no image is chosen.
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("wall-preview");
    frame.set_halign(gtk::Align::Start);
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.append(&preview);

    let show = {
        let preview = preview.clone();
        move |path: &Option<std::path::PathBuf>| match path.as_ref().filter(|p| p.is_file()) {
            Some(path) => preview.set_filename(Some(path)),
            None => preview.set_filename(None::<&std::path::Path>),
        }
    };
    show(&shared.borrow().wallpaper);
    p.append(&frame);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_margin_start(24);
    buttons.set_margin_top(12);

    let choose = gtk::Button::with_label("Choose image\u{2026}");
    choose.add_css_class("flat-btn");
    {
        let (shared, window, show) = (shared.clone(), window.clone(), show.clone());
        choose.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::builder().title("Choose a wallpaper").modal(true).build();
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Images"));
            filter.add_mime_type("image/*");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));
            let (shared, show) = (shared.clone(), show.clone());
            dialog.open(Some(&window), gio::Cancellable::NONE, move |result| {
                if let Some(path) = result.ok().and_then(|f| f.path()) {
                    update(&shared, |c| c.wallpaper = Some(path));
                    show(&shared.borrow().wallpaper);
                }
            });
        });
    }
    buttons.append(&choose);

    let reset = gtk::Button::with_label("Use the default");
    reset.add_css_class("flat-btn");
    {
        let (shared, show) = (shared.clone(), show.clone());
        reset.connect_clicked(move |_| {
            update(&shared, |c| c.wallpaper = None);
            show(&None);
        });
    }
    buttons.append(&reset);
    p.append(&buttons);

    group(&p, "Automatic", &automatic_wallpaper_card(shared, window));
    p
}

fn launcher_page(shared: &Shared, window: &gtk::ApplicationWindow) -> gtk::Box {
    let p = page("Launcher");
    group(
        &p,
        "Search and All Apps",
        &card(vec![
            shortcut_row(window, "Search shortcut", "The keys that open search.", "search", &["Super+S", "Alt+Space"]),
            shortcut_row(window, "All Apps shortcut", "The keys that open All Apps (tapping Super on its own does too).", "allapps", &["Alt+F1"]),
            switch_row(shared, "Search files", "Include documents and folders in search results.", |c| c.search_files, |c, v| c.search_files = v),
            switch_row(shared, "Folders first", "Show app folders before apps in All Apps.", |c| c.folders_first, |c, v| c.folders_first = v),
        ]),
    );
    p
}

fn shortcuts_page(window: &gtk::ApplicationWindow) -> gtk::Box {
    let p = page("Shortcuts");
    let keys = |text: &str| {
        let l = gtk::Label::new(Some(text));
        l.add_css_class("badge");
        l.upcast::<gtk::Widget>()
    };
    group(
        &p,
        "Apps and system",
        &card(vec![
            row("Search", "Apps, files, settings pages, calculator", Some(&keys("Alt + Space   or   Super + S"))),
            row("All Apps", "Or tap the Super key on its own", Some(&keys("Alt + F1"))),
            row("Terminal", "Show it, hide it, or start it", Some(&keys("Super + T"))),
            row("Finder", "Show it, hide it, or start it", Some(&keys("Super + E"))),
            row("Clipboard history", "", Some(&keys("Super + Shift + V"))),
            row("Control Center", "", Some(&keys("Super + A"))),
            row("Notifications", "", Some(&keys("Super + N"))),
            row("Settings", "", Some(&keys("Super + I"))),
            row("Activity Monitor", "", Some(&keys("Ctrl + Shift + Esc"))),
            row("Mission Control", "", Some(&keys("Super + Tab   or   F3"))),
            row("Lock the screen", "", Some(&keys("Super + L"))),
            row("Snap layouts", "Or rest on the green button of a window", Some(&keys("Super + Z"))),
            row("The Shelf", "Turn it on in Desktop & Stage", Some(&keys("Super + Shift + Y"))),
            row("Screenshot", "Needs grim and slurp", Some(&keys("Super + Shift + S"))),
        ]),
    );
    group(
        &p,
        "Desktops",
        &card(vec![
            row("Go to desktop 1\u{2013}10", "Super and a number key, 0 is desktop 10", Some(&keys("Super + 1 \u{2026} 0"))),
            row("Move the window to desktop 1\u{2013}10", "", Some(&keys("Super + Shift + 1 \u{2026} 0"))),
            row("Jump to window 1\u{2013}10 on this desktop", "Windows are numbered in the order they were opened", Some(&keys("Alt + 1 \u{2026} 0"))),
            row("Show the desktop", "Press again to bring the windows back", Some(&keys("Super + D"))),
        ]),
    );
    group(
        &p,
        "Windows",
        &card(vec![
            row("Switch app", "Hold Alt and press Tab again to go on; add Shift to go back", Some(&keys("Alt + Tab"))),
            row("Next window of the same app", "", Some(&keys("Alt + `"))),
            row("Tile to the left or right half", "", Some(&keys("Super + \u{2190} / \u{2192}"))),
            row("Maximize", "", Some(&keys("Super + \u{2191}"))),
            row("Restore, or minimize", "", Some(&keys("Super + \u{2193}"))),
            row("Tile to a half or a corner", "", Some(&keys("Super + Alt + arrows / Home / End / PgUp / PgDn"))),
            row("Center the window", "", Some(&keys("Super + Alt + C"))),
            row("Close the focused window", "", Some(&keys("Alt + Q   or   Alt + F4"))),
            row("Bring back a minimized window", "", Some(&keys("Alt + Z"))),
            row("Quit the session", "", Some(&keys("Alt + Esc"))),
            row("Move a window", "Drag anywhere on it", Some(&keys("Alt + left drag"))),
            row("Resize a window", "Drag anywhere on it", Some(&keys("Alt + right drag"))),
        ]),
    );
    group(
        &p,
        "Terminal",
        &card(vec![
            row("New tab", "", Some(&keys("Ctrl + Shift + T"))),
            row("Close tab", "", Some(&keys("Ctrl + Shift + W"))),
            row("Next / previous tab", "", Some(&keys("Ctrl + Tab / Ctrl + Shift + Tab"))),
            row("Copy / paste", "", Some(&keys("Ctrl + Shift + C / V"))),
            row("Make text bigger / smaller / actual size", "", Some(&keys("Ctrl + = / - / 0"))),
            row("Show history", "", Some(&keys("Ctrl + Shift + H"))),
            row("Clear the screen", "", Some(&keys("Ctrl + K"))),
        ]),
    );
    let own = gtk::Box::new(gtk::Orientation::Vertical, 0);
    own.add_css_class("card");
    fill_own_shortcuts(&own);
    group(&p, "Your own", &own);
    let add = gtk::Button::with_label("Add a shortcut\u{2026}");
    add.add_css_class("flat-btn");
    add.set_halign(gtk::Align::Start);
    add.set_margin_start(24);
    add.set_margin_top(10);
    {
        let (own, window) = (own.clone(), window.clone());
        add.connect_clicked(move |_| add_shortcut_dialog(&window, &own));
    }
    p.append(&add);
    p
}

fn performance_page(shared: &Shared) -> gtk::Box {
    let p = page("Performance");
    group(
        &p,
        "Power",
        &card(vec![
            efficiency_row(shared),
            switch_row(shared, "Window animations", "The genie when a window is minimized and the glass when snapping. Off saves power.", |c| c.window_animations, |c, v| c.window_animations = v),
        ]),
    );
    p
}

fn open_uri(uri: &'static str) -> impl Fn(&gtk::Button) + 'static {
    move |_| {
        if let Err(e) = gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>) {
            eprintln!("pear-settings: could not open {uri}: {e}");
        }
    }
}

fn link_row(title: &str, subtitle: &str, uri: &'static str) -> gtk::Box {
    let b = gtk::Button::with_label("Open");
    b.add_css_class("flat-btn");
    b.connect_clicked(open_uri(uri));
    row(title, subtitle, Some(b.upcast_ref()))
}

fn support_page() -> gtk::Box {
    let p = page("Support");
    group(
        &p,
        "",
        &card(vec![
            link_row("PearUI on GitHub", "Source code, releases and the roadmap.", "https://github.com/guruswarupa/PearUI"),
            link_row("Report a problem", "Open an issue and describe what went wrong.", "https://github.com/guruswarupa/PearUI/issues/new/choose"),
            link_row("Request a feature", "Tell us what you'd like to see next.", "https://github.com/guruswarupa/PearUI/issues/new/choose"),
        ]),
    );
    p
}

fn about_page() -> gtk::Box {
    let info = pear_core::system_info();
    let p = page("About");
    let logo = pear_ui::pear_logo(72, 72);
    logo.set_halign(gtk::Align::Start);
    logo.set_margin_start(24);
    logo.set_margin_top(12);
    p.append(&logo);
    p.append(&label("PearUI for Linux", "page-title"));
    group(
        &p,
        "",
        &card(vec![
            row("Version", "", Some(gtk::Label::new(Some(env!("CARGO_PKG_VERSION"))).upcast_ref())),
            row("System", "", Some(gtk::Label::new(Some(&info.os)).upcast_ref())),
            row("Kernel", "", Some(gtk::Label::new(Some(&info.kernel)).upcast_ref())),
            row("Memory", "", Some(gtk::Label::new(Some(&info.memory)).upcast_ref())),
            row("Config file", "", Some(gtk::Label::new(Some(&Config::path().display().to_string())).upcast_ref())),
        ]),
    );
    p
}

// ---- pages for System Settings ----------------------------------------------------------------

/// The PearUI pages, in order: name, sidebar glyph and the page itself. `window` is the window they sit in (dialogs
/// such as "Add an app to the Dock" are attached to it).
pub fn pages(window: &gtk::ApplicationWindow) -> Vec<(&'static str, char, gtk::Box)> {
    // Only show pinned apps that are installed; the saved list is trimmed the first time you change it.
    let mut config = Config::load();
    config.dock.retain(|id| gio::DesktopAppInfo::new(id).is_some());
    let shared: Shared = Rc::new(RefCell::new(config));
    vec![
        ("General", G_GENERAL, general_page(&shared)),
        ("Menu Bar", G_MENUBAR, menubar_page(&shared)),
        ("Dock", G_DOCK, dock_page(&shared, window)),
        ("Desktop & Stage", G_DESKTOP, desktop_page(&shared)),
        ("Wallpaper", G_WALLPAPER, wallpaper_page(&shared, window)),
        ("Launcher", G_LAUNCHER, launcher_page(&shared, window)),
        ("Shortcuts", G_SHORTCUTS, shortcuts_page(window)),
        ("Performance", G_PERFORMANCE, performance_page(&shared)),
        ("Support", G_SUPPORT, support_page()),
        ("About", G_ABOUT, about_page()),
    ]
}

/// A row to add a widget: pick a kind and a size, press Add.
fn widget_add_row() -> gtk::Box {
    let kinds = gtk::StringList::new(&pear_core::widgets::KINDS);
    let kind = gtk::DropDown::new(Some(kinds), gtk::Expression::NONE);
    let sizes = gtk::StringList::new(&["Small", "Medium"]);
    let size = gtk::DropDown::new(Some(sizes), gtk::Expression::NONE);
    let add = gtk::Button::with_label("Add");
    add.add_css_class("suggested-action");
    {
        let (kind, size) = (kind.clone(), size.clone());
        add.connect_clicked(move |_| {
            let k = pear_core::widgets::KINDS.get(kind.selected() as usize).copied().unwrap_or("Clock");
            let s = if size.selected() == 1 { "Medium" } else { "Small" };
            pear_core::widgets::add(k, s);
            let mut c = pear_core::Config::load();
            if !c.widgets_enabled {
                c.widgets_enabled = true;
                let _ = c.save();
            }
        });
    }
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.set_margin_top(8);
    line.set_margin_bottom(8);
    line.set_margin_start(14);
    line.set_margin_end(14);
    let label = gtk::Label::new(Some("Add a widget"));
    label.set_xalign(0.0);
    label.set_hexpand(true);
    line.append(&label);
    for w in [kind.upcast_ref::<gtk::Widget>(), size.upcast_ref(), add.upcast_ref()] {
        line.append(w);
    }
    line.upcast()
}

/// Efficiency mode: Auto (while the battery is low or the power-saver profile is on), On or Off.
fn efficiency_row(shared: &Shared) -> gtk::Box {
    let labels = gtk::StringList::new(&["Auto", "On", "Off"]);
    let drop = gtk::DropDown::new(Some(labels), gtk::Expression::NONE);
    drop.set_selected(match shared.borrow().efficiency_mode.as_str() {
        "On" => 1,
        "Off" => 2,
        _ => 0,
    });
    let shared = shared.clone();
    drop.connect_selected_notify(move |d| {
        let mode = ["Auto", "On", "Off"].get(d.selected() as usize).copied().unwrap_or("Auto");
        update(&shared, |c| c.efficiency_mode = mode.to_string());
    });
    row("Efficiency mode", "PearUI checks things less often, to save power. Auto: while the battery is low or Battery saver is on.", Some(drop.upcast_ref()))
}

/// The icon pack in use (a dropdown of what is installed) and the packs that can be installed.
fn fill_icon_packs(card: &gtk::Box) {
    while let Some(c) = card.first_child() {
        card.remove(&c);
    }
    let installed = pear_core::icon_themes();
    let current = pear_core::Config::load().icon_theme;
    let mut names = vec!["System default".to_string()];
    names.extend(installed.iter().cloned());
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let drop = gtk::DropDown::new(Some(gtk::StringList::new(&refs)), gtk::Expression::NONE);
    drop.set_selected(installed.iter().position(|t| *t == current).map(|i| i as u32 + 1).unwrap_or(0));
    {
        let installed = installed.clone();
        drop.connect_selected_notify(move |d| {
            let mut c = pear_core::Config::load();
            c.icon_theme = match d.selected() {
                0 => String::new(),
                n => installed.get(n as usize - 1).cloned().unwrap_or_default(),
            };
            let _ = c.save();
        });
    }
    card.append(&row("Icon pack", &format!("{} installed. Changes the Dock, All Apps, search and Settings.", installed.len()), Some(drop.upcast_ref())));
    for pack in pear_core::ICON_PACKS.iter() {
        let theme = pear_core::icon_pack_theme(pack, &installed);
        let button = gtk::Button::with_label(match (&theme, theme.as_deref() == Some(current.as_str())) {
            (Some(_), true) => "In use",
            (Some(_), false) => "Use",
            (None, _) => "Install",
        });
        button.set_sensitive(theme.as_deref() != Some(current.as_str()) || theme.is_none());
        {
            let (theme, command) = (theme.clone(), pack.command);
            let card = card.clone();
            button.connect_clicked(move |_| match &theme {
                Some(t) => {
                    let mut c = pear_core::Config::load();
                    c.icon_theme = t.clone();
                    let _ = c.save();
                    fill_icon_packs(&card);
                }
                None => pear_core::run_in_terminal(command),
            });
        }
        let note = if theme.is_some() { format!("{} (installed)", pack.about) } else { pack.about.to_string() };
        card.append(&row(pack.name, &note, Some(button.upcast_ref())));
    }
}

// ---- General: language and updates ----------------------------------------------------------------

fn language_row(shared: &Shared) -> gtk::Box {
    let mut names = vec!["System".to_string()];
    names.extend(pear_core::loc::LANGUAGES.iter().map(|(_, n)| n.to_string()));
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let drop = gtk::DropDown::new(Some(gtk::StringList::new(&refs)), gtk::Expression::NONE);
    let current = shared.borrow().language.clone();
    drop.set_selected(pear_core::loc::LANGUAGES.iter().position(|(c, _)| *c == current).map(|i| i as u32 + 1).unwrap_or(0));
    let shared = shared.clone();
    drop.connect_selected_notify(move |d| {
        let code = match d.selected() {
            0 => "System".to_string(),
            n => pear_core::loc::LANGUAGES.get(n as usize - 1).map(|(c, _)| c.to_string()).unwrap_or_default(),
        };
        update(&shared, |c| c.language = code.clone());
        pear_core::loc::set(&code);
    });
    row("Language", "The language of PearUI's menus, windows and settings.", Some(drop.upcast_ref()))
}

fn updates_row() -> gtk::Box {
    let b = gtk::Button::with_label("Open");
    b.add_css_class("flat-btn");
    b.connect_clicked(|_| pear_core::spawn_sibling_with("pear-system", &["settings", "update"]));
    row("Check for updates", "PearUI is updated with the rest of the system, from its package repository.", Some(b.upcast_ref()))
}

// ---- Wallpaper: dynamic and slideshow ---------------------------------------------------------------

fn path_button(window: &gtk::ApplicationWindow, shared: &Shared, folder: bool, get: fn(&Config) -> Option<std::path::PathBuf>, set: fn(&mut Config, Option<std::path::PathBuf>)) -> gtk::Button {
    let name = move |c: &Config| get(c).and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_else(|| "Choose\u{2026}".into());
    let b = gtk::Button::with_label(&name(&shared.borrow()));
    b.add_css_class("flat-btn");
    let (window, shared2) = (window.clone(), shared.clone());
    b.connect_clicked(move |b| {
        let dialog = gtk::FileDialog::builder().title(if folder { "Choose a folder" } else { "Choose a picture" }).modal(true).build();
        if !folder {
            let filter = gtk::FileFilter::new();
            filter.add_mime_type("image/*");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));
        }
        let (shared, b) = (shared2.clone(), b.clone());
        let done = move |result: Result<gio::File, glib::Error>| {
            if let Some(path) = result.ok().and_then(|f| f.path()) {
                update(&shared, |c| set(c, Some(path.clone())));
                b.set_label(&name(&shared.borrow()));
            }
        };
        if folder {
            dialog.select_folder(Some(&window), gio::Cancellable::NONE, done);
        } else {
            dialog.open(Some(&window), gio::Cancellable::NONE, done);
        }
    });
    b
}

fn automatic_wallpaper_card(shared: &Shared, window: &gtk::ApplicationWindow) -> gtk::Box {
    let labels = gtk::StringList::new(&["Fixed", "Dynamic", "Slideshow"]);
    let drop = gtk::DropDown::new(Some(labels), gtk::Expression::NONE);
    drop.set_selected(match shared.borrow().wallpaper_mode.as_str() {
        "Dynamic" => 1,
        "Slideshow" => 2,
        _ => 0,
    });
    {
        let shared = shared.clone();
        drop.connect_selected_notify(move |d| {
            let mode = ["Fixed", "Dynamic", "Slideshow"].get(d.selected() as usize).copied().unwrap_or("Fixed");
            update(&shared, |c| c.wallpaper_mode = mode.to_string());
        });
    }
    card(vec![
        row("Change the wallpaper", "Fixed: the picture chosen above. Dynamic: a day picture from 6:00 and a night picture from 18:00. Slideshow: a folder, one picture after another.", Some(drop.upcast_ref())),
        row("Day picture", "Dynamic: shown from 6:00 to 18:00.", Some(path_button(window, shared, false, |c| c.wallpaper_day.clone(), |c, p| c.wallpaper_day = p).upcast_ref())),
        row("Night picture", "Dynamic: shown from 18:00 to 6:00.", Some(path_button(window, shared, false, |c| c.wallpaper_night.clone(), |c, p| c.wallpaper_night = p).upcast_ref())),
        row("Slideshow folder", "The pictures in it are shown in turn.", Some(path_button(window, shared, true, |c| c.slideshow_folder.clone(), |c, p| c.slideshow_folder = p).upcast_ref())),
        spin_row(shared, "Change every", "Slideshow: minutes between pictures.", (1.0, 1440.0, 1.0), |c| c.slideshow_minutes, |c, v| c.slideshow_minutes = v),
    ])
}

// ---- Shortcuts: your own, and rebinding the Launcher's ---------------------------------------------

fn shortcuts_file() -> std::path::PathBuf {
    pear_core::Config::path().with_file_name("shortcuts")
}

fn shortcut_lines() -> Vec<String> {
    std::fs::read_to_string(shortcuts_file()).unwrap_or_default().lines().map(str::to_string).collect()
}

fn save_shortcut_lines(lines: &[String]) {
    let path = shortcuts_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, lines.join("\n") + if lines.is_empty() { "" } else { "\n" });
}

fn line_action(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    line.split_once('=').map(|(k, a)| (k.trim(), a.trim()))
}

/// The keys of a key press as a shortcut ("Ctrl+Alt+K"), or None while only modifiers are down.
fn chord_of(key: gdk::Key, state: gdk::ModifierType) -> Option<String> {
    let name = key.name()?.to_string();
    if matches!(name.as_str(), "Control_L" | "Control_R" | "Shift_L" | "Shift_R" | "Alt_L" | "Alt_R" | "Super_L" | "Super_R" | "Meta_L" | "Meta_R" | "ISO_Level3_Shift" | "Caps_Lock") {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if state.contains(gdk::ModifierType::CONTROL_MASK) {
        parts.push("Ctrl".into());
    }
    if state.contains(gdk::ModifierType::ALT_MASK) {
        parts.push("Alt".into());
    }
    if state.contains(gdk::ModifierType::SHIFT_MASK) {
        parts.push("Shift".into());
    }
    if state.contains(gdk::ModifierType::SUPER_MASK) {
        parts.push("Super".into());
    }
    parts.push(if name.len() == 1 { name.to_uppercase() } else { name });
    Some(parts.join("+"))
}

/// A small window that waits for a key combination.
fn record_keys(parent: &gtk::ApplicationWindow, done: impl Fn(String) + 'static) {
    let win = gtk::Window::new();
    win.set_transient_for(Some(parent));
    win.set_modal(true);
    win.set_title(Some("Record a shortcut"));
    win.set_default_size(340, 120);
    let label = gtk::Label::new(Some("Press the keys you want\u{2026}\nEsc to cancel"));
    label.set_justify(gtk::Justification::Center);
    label.set_margin_top(30);
    label.set_margin_bottom(30);
    win.set_child(Some(&label));
    let keys = gtk::EventControllerKey::new();
    {
        let win = win.clone();
        keys.connect_key_pressed(move |_, key, _, state| {
            if key == gdk::Key::Escape && !state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK) {
                win.close();
                return glib::Propagation::Stop;
            }
            if let Some(chord) = chord_of(key, state) {
                win.close();
                done(chord);
            }
            glib::Propagation::Stop
        });
    }
    win.add_controller(keys);
    win.present();
}

/// A shortcut for one of the built-in actions: shows the keys now in use, and a button to record other ones.
fn shortcut_row(window: &gtk::ApplicationWindow, title: &str, subtitle: &str, action: &'static str, defaults: &'static [&'static str]) -> gtk::Box {
    let current = || {
        shortcut_lines().iter().find_map(|l| line_action(l).filter(|(_, a)| *a == action).map(|(k, _)| k.to_string())).unwrap_or_else(|| defaults.join("  or  "))
    };
    let shown = gtk::Label::new(Some(&current()));
    shown.add_css_class("keys");
    let button = gtk::Button::with_label("Change\u{2026}");
    button.add_css_class("flat-btn");
    {
        let (window, shown) = (window.clone(), shown.clone());
        button.connect_clicked(move |_| {
            let shown = shown.clone();
            record_keys(&window, move |chord| {
                let mut lines: Vec<String> = shortcut_lines().into_iter().filter(|l| line_action(l).is_none_or(|(_, a)| a != action)).collect();
                // the built-in keys of this action go away, then the new ones are added
                for d in defaults {
                    if !d.eq_ignore_ascii_case(&chord) {
                        lines.retain(|l| line_action(l).is_none_or(|(k, _)| !k.eq_ignore_ascii_case(d)));
                        lines.push(format!("{d} ="));
                    }
                }
                lines.retain(|l| line_action(l).is_none_or(|(k, _)| !k.eq_ignore_ascii_case(&chord)));
                lines.push(format!("{chord} = {action}"));
                save_shortcut_lines(&lines);
                shown.set_text(&chord);
            });
        });
    }
    let reset = gtk::Button::with_label("Reset");
    reset.add_css_class("flat-btn");
    {
        let shown = shown.clone();
        reset.connect_clicked(move |_| {
            let lines: Vec<String> = shortcut_lines()
                .into_iter()
                .filter(|l| line_action(l).is_none_or(|(k, a)| a != action && !(a.is_empty() && defaults.iter().any(|d| d.eq_ignore_ascii_case(k)))))
                .collect();
            save_shortcut_lines(&lines);
            shown.set_text(&defaults.join("  or  "));
        });
    }
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    controls.append(&shown);
    controls.append(&button);
    controls.append(&reset);
    row(title, subtitle, Some(controls.upcast_ref()))
}

fn fill_own_shortcuts(list: &gtk::Box) {
    while let Some(c) = list.first_child() {
        list.remove(&c);
    }
    let built_in = ["search", "allapps"];
    let mut any = false;
    for (i, line) in shortcut_lines().iter().enumerate() {
        let Some((keys, action)) = line_action(line) else { continue };
        if action.is_empty() || built_in.contains(&action.split_whitespace().next().unwrap_or("")) {
            continue;
        }
        any = true;
        let remove = gtk::Button::with_label("Remove");
        remove.add_css_class("flat-btn");
        {
            let (list, i) = (list.clone(), i);
            remove.connect_clicked(move |_| {
                let mut lines = shortcut_lines();
                if i < lines.len() {
                    lines.remove(i);
                }
                save_shortcut_lines(&lines);
                fill_own_shortcuts(&list);
            });
        }
        list.append(&row(keys, action, Some(remove.upcast_ref())));
    }
    if !any {
        list.append(&row("Nothing yet", "Add shortcuts that open a program or run a command.", None));
    }
}

fn add_shortcut_dialog(parent: &gtk::ApplicationWindow, list: &gtk::Box) {
    let win = gtk::Window::new();
    win.set_transient_for(Some(parent));
    win.set_modal(true);
    win.set_title(Some("New shortcut"));
    win.set_default_size(420, 200);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for f in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        f(body.upcast_ref(), 18);
    }
    let chord = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let keys_button = gtk::Button::with_label("Record keys\u{2026}");
    {
        let (parent, chord, win, keys_button) = (parent.clone(), chord.clone(), win.clone(), keys_button.clone());
        keys_button.clone().connect_clicked(move |_| {
            let (chord, keys_button) = (chord.clone(), keys_button.clone());
            let _ = &win;
            record_keys(&parent, move |c| {
                keys_button.set_label(&c);
                *chord.borrow_mut() = c;
            });
        });
    }
    let action = gtk::Entry::new();
    action.set_placeholder_text(Some("open firefox   or   run notify-send hi   or   a built-in action like terminal"));
    let save = gtk::Button::with_label("Add");
    save.add_css_class("suggested-action");
    save.set_halign(gtk::Align::End);
    {
        let (win, list, chord, action) = (win.clone(), list.clone(), chord.clone(), action.clone());
        save.connect_clicked(move |_| {
            let (c, a) = (chord.borrow().clone(), action.text().trim().to_string());
            if c.is_empty() || a.is_empty() {
                return;
            }
            let mut lines = shortcut_lines();
            lines.retain(|l| line_action(l).is_none_or(|(k, _)| !k.eq_ignore_ascii_case(&c)));
            lines.push(format!("{c} = {a}"));
            save_shortcut_lines(&lines);
            fill_own_shortcuts(&list);
            win.close();
        });
    }
    body.append(&gtk::Label::new(Some("Keys")));
    body.append(&keys_button);
    body.append(&gtk::Label::new(Some("What it does")));
    body.append(&action);
    body.append(&save);
    win.set_child(Some(&body));
    win.present();
}

/// "Change the wallpaper: Fixed, Dynamic or Slideshow", for the Personalization page of System Settings.
pub fn automatic_wallpaper_section(window: &gtk::ApplicationWindow) -> gtk::Box {
    let shared: Shared = Rc::new(RefCell::new(Config::load()));
    automatic_wallpaper_card(&shared, window)
}

fn entry_row(shared: &Shared, title: &str, subtitle: &str, get: fn(&Config) -> String, set: fn(&mut Config, String)) -> gtk::Box {
    let entry = gtk::Entry::new();
    entry.set_text(&get(&shared.borrow()));
    entry.set_width_chars(18);
    entry.set_placeholder_text(Some("City"));
    let shared2 = shared.clone();
    let shared = shared.clone();
    entry.connect_activate(move |e| update(&shared, |c| set(c, e.text().trim().to_string())));
    let focus = gtk::EventControllerFocus::new();
    {
        let entry = entry.clone();
        focus.connect_leave(move |_| update(&shared2, |c| set(c, entry.text().trim().to_string())));
    }
    entry.add_controller(focus);
    row(title, subtitle, Some(entry.upcast_ref()))
}

fn choice_row(shared: &Shared, title: &str, subtitle: &str, options: &'static [&'static str], get: fn(&Config) -> String, set: fn(&mut Config, String)) -> gtk::Box {
    let drop = gtk::DropDown::new(Some(gtk::StringList::new(options)), gtk::Expression::NONE);
    let current = get(&shared.borrow());
    drop.set_selected(options.iter().position(|o| *o == current).unwrap_or(0) as u32);
    let shared = shared.clone();
    drop.connect_selected_notify(move |d| {
        if let Some(v) = options.get(d.selected() as usize) {
            update(&shared, |c| set(c, v.to_string()));
        }
    });
    row(title, subtitle, Some(drop.upcast_ref()))
}
