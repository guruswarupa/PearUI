//! pear-settings: the PearUI pages of System Settings (the library) and the old `pear-settings` command (the binary,
//! which opens System Settings).
//!
//! Same ten pages as the Windows Settings: General, Menu Bar, Dock, Desktop & Stage, Wallpaper,
//! Launcher, Shortcuts, Performance, Support and About. Settings that already work are wired to
//! `~/.config/pear/config`, which the bar, Dock and wallpaper watch, so a change shows at once.
//! Settings whose feature is not built yet are listed, greyed out, with "Coming soon".

use std::{cell::RefCell, rc::Rc};

use gtk4::{self as gtk, gio, glib, prelude::*};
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

/// A setting whose feature is not built yet: shown, greyed out, with a badge.
fn soon_row(title: &str, subtitle: &str) -> gtk::Box {
    let badge = gtk::Label::new(Some("Coming soon"));
    badge.add_css_class("badge");
    let r = row(title, subtitle, Some(badge.upcast_ref()));
    r.set_opacity(0.55);
    r
}

fn soon_card(rows: &[(&str, &str)]) -> gtk::Box {
    card(rows.iter().map(|(t, s)| soon_row(t, s)).collect())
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
        soon_row("Frosted glass", "Blur behind the bar, Dock and windows."),
    ]);
    group(&p, "Appearance", &card(rows));
    group(&p, "Efficiency", &card(vec![efficiency_row(shared)]));
    group(
        &p,
        "System",
        &soon_card(&[
            ("Efficiency mode", "Lighter on battery: slower refresh and no animations."),
            ("Language", "The language PearUI's own windows use."),
            ("Check for updates", "Look for a newer PearUI automatically."),
        ]),
    );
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
        "More",
        &soon_card(&[
            ("Disks, input source and privacy indicators", "Extra items on the right of the bar."),
            ("Item order and hidden items", "Rearrange or tuck away bar items."),
            ("Show on all displays", ""),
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
        "Widgets",
        &card(vec![
            switch_row(shared, "Widgets", "Clock, calendar and other cards on the desktop, above the wallpaper. Drag one to move it; right-click it to resize or remove it.", |c| c.widgets_enabled, |c, v| c.widgets_enabled = v),
            widget_add_row(),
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
    group(&p, "Extras", &soon_card(&[("The Shelf", "Hold files while you gather them."), ("Widgets", "Clock, calendar and system stats on the desktop.")]));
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

    group(
        &p,
        "",
        &soon_card(&[("Dynamic wallpaper", "Change with the time of day."), ("Slideshow", "Rotate through a folder of pictures.")]),
    );
    p
}

fn launcher_page() -> gtk::Box {
    let p = page("Launcher");
    group(
        &p,
        "Search and All Apps",
        &soon_card(&[
            ("Search shortcut", "The keys that open search. Alt+Space on Windows."),
            ("Search files", "Include documents and folders in results."),
            ("All Apps shortcut", "The keys that open All Apps."),
            ("Folders first", "Show app folders before apps in All Apps."),
        ]),
    );
    p
}

fn shortcuts_page() -> gtk::Box {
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
            row("Force Quit", "", Some(&keys("Ctrl + Shift + Esc"))),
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
        "Your own",
        &soon_card(&[
            ("Record your own shortcuts", "For now: add lines such as \"Ctrl+Alt+K = open firefox\" to ~/.config/pear/shortcuts."),
            ("Terminal keys", "New tab, copy, paste, zoom and history."),
        ]),
    );
    p
}

fn performance_page() -> gtk::Box {
    let p = page("Performance");
    group(
        &p,
        "Power",
        &soon_card(&[
            ("Efficiency mode", "Check the network, battery and windows less often."),
            ("Window animations", "Turn animations off to save power."),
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
        ("Launcher", G_LAUNCHER, launcher_page()),
        ("Shortcuts", G_SHORTCUTS, shortcuts_page()),
        ("Performance", G_PERFORMANCE, performance_page()),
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
