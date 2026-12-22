//! The Welcome tour (the Windows build's onboarding): a few pages you move through with the arrow keys or the
//! buttons: welcome, make it yours (theme), pick a wallpaper, the shortcuts, and done. Changes apply right away.

use std::{cell::Cell, rc::Rc};

use gtk4::{self as gtk, gdk, glib, prelude::*};

fn centered(widgets: &[gtk::Widget]) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.set_halign(gtk::Align::Center);
    page.set_valign(gtk::Align::Center);
    page.set_vexpand(true);
    page.set_margin_start(48);
    page.set_margin_end(48);
    for w in widgets {
        page.append(w);
    }
    page
}

fn title(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class("sys-title");
    l.set_margin_bottom(8);
    l
}

fn subtitle(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class("sys-sub");
    l.set_wrap(true);
    l.set_justify(gtk::Justification::Center);
    l.set_max_width_chars(60);
    l.set_margin_bottom(20);
    l
}

/// The soft accent disc with a line drawing in it, bobbing slowly (as the Windows tour's pages do).
fn hero(name: &'static str) -> gtk::Widget {
    let area = gtk::DrawingArea::new();
    area.set_content_width(104);
    area.set_content_height(112);
    area.set_halign(gtk::Align::Center);
    let bob = Rc::new(Cell::new(0.0f64));
    {
        let bob = bob.clone();
        area.add_tick_callback(move |area, clock| {
            let t = clock.frame_time() as f64 / 1_000_000.0;
            let y = 4.0 * (t * std::f64::consts::TAU / 6.4).sin();
            if (y - bob.get()).abs() > 0.05 {
                bob.set(y);
                area.queue_draw();
            }
            glib::ControlFlow::Continue
        });
    }
    area.set_draw_func(move |w, cr, width, height| {
        use std::f64::consts::TAU;
        let accent = w.style_context().lookup_color("pear_accent").map(|c| (c.red() as f64, c.green() as f64, c.blue() as f64)).unwrap_or((0.04, 0.52, 1.0));
        let (r, g, b) = if name == "pear" { (0.435, 0.604, 0.239) } else { accent };
        cr.translate(width as f64 / 2.0, height as f64 / 2.0 + bob.get());
        cr.set_source_rgba(r, g, b, 0.15);
        cr.arc(0.0, 0.0, 52.0, 0.0, TAU);
        let _ = cr.fill();
        if name == "pear" {
            return;
        }
        // The icons are drawn on a 48 grid, shown at 52.
        cr.scale(52.0 / 48.0, 52.0 / 48.0);
        cr.translate(-24.0, -24.0);
        cr.set_source_rgb(r, g, b);
        cr.set_line_width(2.3);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        let rr = |cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, rad: f64| {
            use std::f64::consts::{FRAC_PI_2, PI};
            cr.new_sub_path();
            cr.arc(x + w - rad, y + rad, rad, -FRAC_PI_2, 0.0);
            cr.arc(x + w - rad, y + h - rad, rad, 0.0, FRAC_PI_2);
            cr.arc(x + rad, y + h - rad, rad, FRAC_PI_2, PI);
            cr.arc(x + rad, y + rad, rad, PI, 3.0 * FRAC_PI_2);
            cr.close_path();
        };
        let dot = |cr: &gtk::cairo::Context, x: f64, y: f64, rad: f64| {
            cr.new_sub_path();
            cr.arc(x, y, rad, 0.0, TAU);
        };
        let seg = |cr: &gtk::cairo::Context, x1: f64, y1: f64, x2: f64, y2: f64| {
            cr.new_sub_path();
            cr.move_to(x1, y1);
            cr.line_to(x2, y2);
        };
        let mut filled = false;
        match name {
            "dock" => {
                rr(cr, 6.0, 8.0, 36.0, 27.0, 4.5);
                seg(cr, 6.0, 14.5, 42.0, 14.5);
                rr(cr, 14.0, 39.0, 20.0, 5.0, 2.5);
            }
            "search" => {
                dot(cr, 21.0, 21.0, 12.0);
                seg(cr, 29.8, 29.8, 39.0, 39.0);
            }
            "control" => {
                rr(cr, 8.0, 9.5, 32.0, 12.0, 6.0);
                rr(cr, 8.0, 26.5, 32.0, 12.0, 6.0);
                filled = true;
            }
            "stage" => {
                rr(cr, 18.0, 9.0, 24.0, 30.0, 3.5);
                rr(cr, 6.0, 11.0, 7.0, 8.0, 2.0);
                rr(cr, 6.0, 20.0, 7.0, 8.0, 2.0);
                rr(cr, 6.0, 29.0, 7.0, 8.0, 2.0);
            }
            "desktops" => {
                rr(cr, 7.0, 9.0, 15.0, 13.0, 3.5);
                rr(cr, 26.0, 9.0, 15.0, 13.0, 3.5);
                rr(cr, 7.0, 26.0, 15.0, 13.0, 3.5);
                rr(cr, 26.0, 26.0, 15.0, 13.0, 3.5);
                filled = true;
            }
            "terminal" => {
                rr(cr, 6.0, 9.0, 36.0, 30.0, 4.5);
                seg(cr, 13.5, 19.5, 19.5, 25.0);
                seg(cr, 19.5, 25.0, 13.5, 30.5);
                seg(cr, 24.0, 31.0, 33.0, 31.0);
            }
            "language" => {
                dot(cr, 24.0, 24.0, 16.0);
                seg(cr, 8.0, 24.0, 40.0, 24.0);
                seg(cr, 24.0, 8.0, 24.0, 40.0);
                cr.save().ok();
                cr.translate(24.0, 24.0);
                cr.scale(7.0 / 16.0, 1.0);
                cr.new_sub_path();
                cr.arc(0.0, 0.0, 16.0, 0.0, TAU);
                cr.restore().ok();
            }
            _ => {
                // "check"
                dot(cr, 24.0, 24.0, 17.0);
                seg(cr, 15.5, 24.5, 21.5, 30.5);
                seg(cr, 21.5, 30.5, 33.0, 18.0);
            }
        }
        let _ = cr.stroke();
        if filled {
            if name == "control" {
                dot(cr, 33.5, 15.5, 3.4);
                dot(cr, 14.5, 32.5, 3.4);
            } else {
                rr(cr, 10.5, 12.5, 8.0, 6.0, 1.5);
            }
            let _ = cr.fill();
        }
    });
    area.upcast()
}

/// "Alt", "Space": the keys as little caps with "+" between them, and what they do.
fn shortcut(keys: &[&str], what: &str) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.set_halign(gtk::Align::Center);
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            let plus = gtk::Label::new(Some("+"));
            plus.set_opacity(0.5);
            row.append(&plus);
        }
        let cap = gtk::Label::new(Some(k));
        cap.add_css_class("keycap");
        row.append(&cap);
    }
    let label = gtk::Label::new(Some(&format!("   {what}")));
    row.append(&label);
    row.upcast()
}

/// A bold line and a quieter one under it.
fn hint(head: &str, sub: &str) -> gtk::Widget {
    let col = gtk::Box::new(gtk::Orientation::Vertical, 1);
    col.set_halign(gtk::Align::Center);
    col.add_css_class("tour-hint");
    let h = gtk::Label::new(Some(head));
    h.add_css_class("tour-hint-head");
    let s = gtk::Label::new(Some(sub));
    s.set_opacity(0.65);
    col.append(&h);
    col.append(&s);
    col.upcast()
}

/// A page: a drawing, a title, a paragraph, and optional shortcuts or hints.
fn page(hero_name: &'static str, heading: &str, body: &str, extras: Vec<gtk::Widget>) -> gtk::Widget {
    let hero = hero(hero_name);
    let mut widgets: Vec<gtk::Widget> = Vec::new();
    if hero_name == "pear" {
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&hero));
        let logo = pear_ui::pear_logo(46, 49);
        logo.set_halign(gtk::Align::Center);
        logo.set_valign(gtk::Align::Center);
        overlay.add_overlay(&logo);
        overlay.set_halign(gtk::Align::Center);
        widgets.push(overlay.upcast());
    } else {
        widgets.push(hero);
    }
    let t = title(heading);
    t.set_margin_top(14);
    widgets.push(t.upcast());
    let b = subtitle(body);
    b.set_max_width_chars(58);
    b.set_margin_bottom(8);
    widgets.push(b.upcast());
    for e in extras {
        e.set_margin_top(10);
        widgets.push(e);
    }
    centered(&widgets).upcast()
}

fn language_page() -> gtk::Widget {
    let grid = gtk::Grid::new();
    grid.set_column_homogeneous(true);
    grid.set_row_spacing(6);
    grid.set_column_spacing(6);
    grid.set_halign(gtk::Align::Center);
    let current = pear_core::loc::current();
    let buttons: Rc<std::cell::RefCell<Vec<(String, gtk::Button)>>> = Default::default();
    for (i, (code, name)) in pear_core::loc::LANGUAGES.iter().enumerate() {
        let b = gtk::Button::with_label(name);
        b.add_css_class("sys-pill");
        b.set_width_request(160);
        if *code == current {
            b.add_css_class("suggested-action");
        }
        let (code_owned, buttons2) = (code.to_string(), buttons.clone());
        b.connect_clicked(move |_| {
            let code = code_owned.clone();
            let mut c = pear_core::Config::load();
            c.language = code.clone();
            let _ = c.save();
            pear_core::loc::set(&code);
            for (k, btn) in buttons2.borrow().iter() {
                if *k == code { btn.add_css_class("suggested-action") } else { btn.remove_css_class("suggested-action") }
            }
        });
        grid.attach(&b, (i % 3) as i32, (i / 3) as i32, 1, 1);
        buttons.borrow_mut().push((code.to_string(), b));
    }
    let t = title("Choose your language");
    t.set_margin_top(14);
    let sub = subtitle("PearUI will use it for its menus, windows and settings.");
    centered(&[hero("language"), t.upcast(), sub.upcast(), grid.upcast()]).upcast()
}

/// A little picture of the desktop in light, dark, or both (Automatic).
fn appearance_card(theme: pear_core::Theme, label: &str, on: bool, cards: Rc<std::cell::RefCell<Vec<(pear_core::Theme, gtk::DrawingArea)>>>) -> gtk::Box {
    let area = gtk::DrawingArea::new();
    area.set_content_width(150);
    area.set_content_height(96);
    let selected = Rc::new(Cell::new(on));
    {
        let selected = selected.clone();
        area.set_draw_func(move |w, cr, width, height| {
            let (w_, h_) = (width as f64, height as f64);
            let accent = w.style_context().lookup_color("pear_accent").map(|c| (c.red() as f64, c.green() as f64, c.blue() as f64)).unwrap_or((0.04, 0.52, 1.0));
            // One half of the picture: a wallpaper gradient, a menu bar, a window with a title bar, a Dock.
            let draw = |cr: &gtk::cairo::Context, dark: bool, x0: f64, x1: f64| {
                let _ = cr.save();
                cr.rectangle(x0, 0.0, x1 - x0, h_);
                cr.clip();
                let g = gtk::cairo::LinearGradient::new(0.0, 0.0, w_, h_);
                if dark {
                    g.add_color_stop_rgb(0.0, 0.14, 0.18, 0.30);
                    g.add_color_stop_rgb(1.0, 0.20, 0.12, 0.28);
                } else {
                    g.add_color_stop_rgb(0.0, 0.55, 0.72, 0.95);
                    g.add_color_stop_rgb(1.0, 0.95, 0.72, 0.60);
                }
                let _ = cr.set_source(&g);
                let _ = cr.paint();
                // menu bar
                if dark { cr.set_source_rgba(0.1, 0.1, 0.12, 0.8) } else { cr.set_source_rgba(1.0, 1.0, 1.0, 0.7) }
                cr.rectangle(0.0, 0.0, w_, 8.0);
                let _ = cr.fill();
                // window
                if dark { cr.set_source_rgb(0.17, 0.17, 0.19) } else { cr.set_source_rgb(0.97, 0.97, 0.98) }
                cr.rectangle(w_ * 0.2, 18.0, w_ * 0.6, h_ * 0.5);
                let _ = cr.fill();
                if dark { cr.set_source_rgb(0.24, 0.24, 0.27) } else { cr.set_source_rgb(0.88, 0.88, 0.9) }
                cr.rectangle(w_ * 0.2, 18.0, w_ * 0.6, 7.0);
                let _ = cr.fill();
                cr.set_source_rgb(accent.0, accent.1, accent.2);
                cr.rectangle(w_ * 0.25, 32.0, w_ * 0.18, 5.0);
                let _ = cr.fill();
                // dock
                if dark { cr.set_source_rgba(0.1, 0.1, 0.12, 0.75) } else { cr.set_source_rgba(1.0, 1.0, 1.0, 0.65) }
                cr.rectangle(w_ * 0.28, h_ - 14.0, w_ * 0.44, 9.0);
                let _ = cr.fill();
                let _ = cr.restore();
            };
            // The picture has rounded corners.
            let r = 9.0;
            use std::f64::consts::{FRAC_PI_2, PI};
            let round = |cr: &gtk::cairo::Context| {
                cr.new_sub_path();
                cr.arc(w_ - r, r, r, -FRAC_PI_2, 0.0);
                cr.arc(w_ - r, h_ - r, r, 0.0, FRAC_PI_2);
                cr.arc(r, h_ - r, r, FRAC_PI_2, PI);
                cr.arc(r, r, r, PI, 3.0 * FRAC_PI_2);
                cr.close_path();
            };
            round(cr);
            let _ = cr.save();
            cr.clip();
            match theme {
                pear_core::Theme::Light => draw(cr, false, 0.0, w_),
                pear_core::Theme::Dark => draw(cr, true, 0.0, w_),
                pear_core::Theme::System => {
                    draw(cr, false, 0.0, w_ / 2.0);
                    draw(cr, true, w_ / 2.0, w_);
                }
            }
            let _ = cr.restore();
            // The ring says which one is chosen (the outline is made again: filling used it up).
            round(cr);
            if selected.get() {
                cr.set_source_rgb(accent.0, accent.1, accent.2);
                cr.set_line_width(3.0);
            } else {
                cr.set_source_rgba(0.5, 0.5, 0.5, 0.35);
                cr.set_line_width(1.0);
            }
            let _ = cr.stroke();
        });
    }
    let click = gtk::GestureClick::new();
    {
        let cards = cards.clone();
        click.connect_released(move |_, _, _, _| {
            let mut config = pear_core::Config::load();
            config.theme = theme;
            let _ = config.save();
            for (t, a) in cards.borrow().iter() {
                a.queue_draw();
                let _ = t;
            }
        });
    }
    area.add_controller(click);
    area.set_cursor_from_name(Some("pointer"));
    cards.borrow_mut().push((theme, area.clone()));
    // Redraw all of them with the right ring whenever the theme in the config changes.
    {
        let selected = selected.clone();
        area.add_tick_callback(move |a, _| {
            let now = pear_core::Config::load().theme == theme;
            if now != selected.get() {
                selected.set(now);
                a.queue_draw();
            }
            glib::ControlFlow::Continue
        });
    }
    let caption = gtk::Label::new(Some(label));
    caption.set_margin_top(6);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 0);
    col.append(&area);
    col.append(&caption);
    col
}

fn theme_page(_window: &gtk::ApplicationWindow) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    row.set_halign(gtk::Align::Center);
    let current = pear_core::Config::load().theme;
    let cards: Rc<std::cell::RefCell<Vec<(pear_core::Theme, gtk::DrawingArea)>>> = Default::default();
    for (theme, label) in [(pear_core::Theme::Light, "Light"), (pear_core::Theme::Dark, "Dark"), (pear_core::Theme::System, "Automatic")] {
        row.append(&appearance_card(theme, label, theme == current, cards.clone()));
    }
    centered(&[title("Make it yours").upcast(), subtitle("Changes apply right away. You can adjust them any time in Settings.").upcast(), row.upcast()]).upcast()
}

/// Pick a wallpaper: the same gallery as Settings, with the macOS, Windows and Linux pictures to click.
fn wallpaper_page(window: &gtk::ApplicationWindow) -> gtk::Widget {
    let optional = gtk::Label::new(Some("Optional"));
    optional.add_css_class("sys-heading");
    let gallery = crate::wallpapers::embedded(window);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&gallery));
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_min_content_height(310);
    scroll.set_max_content_height(310);
    scroll.set_width_request(640);
    let sub = subtitle("Wallpapers from macOS, Windows and Linux, fetched from the internet. Click one to set it, or just continue to keep yours.");
    sub.set_margin_bottom(8);
    let t = title("Pick a wallpaper");
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.set_halign(gtk::Align::Center);
    page.set_valign(gtk::Align::Center);
    page.set_vexpand(true);
    page.set_margin_top(4);
    t.set_halign(gtk::Align::Center);
    optional.set_halign(gtk::Align::Center);
    page.append(&t);
    page.append(&optional);
    page.append(&sub);
    page.append(&scroll);
    page.upcast()
}

fn done_page() -> gtk::Widget {
    page("check", "You're all set", "Everything is ready. You can change any of this later from the pear menu \u{2192} System Settings, and bring this tour back from the same menu.", vec![])
}

pub fn show(app: &gtk::Application) {
    let window = crate::window(app, "PearUI Welcome", 800, 620);
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
    stack.set_vexpand(true);
    let pages: Vec<(&str, gtk::Widget)> = vec![
        ("language", language_page()),
        (
            "welcome",
            page("pear", "Welcome to PearUI", "A calm desktop with a menu bar, a Dock, and everything in its place. Here is a quick look around. It takes less than a minute.", vec![]),
        ),
        (
            "dock",
            page(
                "dock",
                "Your menu bar and Dock",
                "The menu bar on top shows the active app, battery, Wi\u{2011}Fi, volume and the clock. Hover over the Dock and the icons grow. Right-click any icon for more.",
                vec![hint("Dock", "Drag an icon off the Dock to take it out, or choose to hide it in Settings")],
            ),
        ),
        (
            "search",
            page(
                "search",
                "Find anything, fast",
                "Search apps, files, settings and even do quick math. Or see every app on one screen and organize them into folders.",
                vec![shortcut(&["Alt", "Space"], "Search"), shortcut(&["Super"], "All Apps"), shortcut(&["Alt", "F1"], "All Apps")],
            ),
        ),
        (
            "control",
            page(
                "control",
                "Control Center",
                "Click the toggle icon in the menu bar for volume, brightness, dark mode and media. Click Wi\u{2011}Fi or Bluetooth to turn them on or off, and right-click them to pick a network or device.",
                vec![hint("Wi\u{2011}Fi and Bluetooth", "Left-click turns on or off, right-click chooses")],
            ),
        ),
        (
            "stage",
            page(
                "stage",
                "Stage Manager and gestures",
                "Turn on Stage Manager in Control Center to keep one app in focus. Push the pointer to the left edge to bring the others back. In All Apps, swipe with two fingers to change page and drag one app onto another to make a folder.",
                vec![hint("Hot corners", "Choose what each corner does in Settings \u{2192} Desktop & Stage")],
            ),
        ),
        (
            "desktops",
            page(
                "desktops",
                "Works like a Linux window manager",
                "Like i3, Hyprland or GNOME: your windows live on numbered desktops, and you move between them and carry windows along without touching the mouse. Every key is a shortcut you can change in Settings \u{2192} Shortcuts.",
                vec![
                    shortcut(&["Super", "1 \u{2026} 0"], "Go to desktop 1\u{2013}10"),
                    shortcut(&["Super", "Shift", "1 \u{2026} 0"], "Move the window to a desktop"),
                    shortcut(&["Alt", "1 \u{2026} 0"], "Jump to window 1\u{2013}10 on this desktop"),
                ],
            ),
        ),
        (
            "terminal",
            page(
                "terminal",
                "A few extras",
                "A frosted Terminal that remembers your commands, a clipboard history you can search, and previews of an app's windows when you hover its icon in the Dock.",
                vec![shortcut(&["Super", "T"], "Terminal"), shortcut(&["Super", "Shift", "V"], "Clipboard history"), hint("Window previews", "Hover over a Dock icon to peek at its windows")],
            ),
        ),
        ("theme", theme_page(&window)),
        ("wallpaper", wallpaper_page(&window)),
        ("done", done_page()),
    ];
    let names: Vec<&str> = pages.iter().map(|(n, _)| *n).collect();
    for (name, widget) in &pages {
        stack.add_named(widget, Some(name));
    }
    let at = Rc::new(Cell::new(0usize));

    let dots = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    dots.set_halign(gtk::Align::Center);
    for _ in &names {
        let d = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        d.add_css_class("tour-dot");
        d.set_size_request(8, 8);
        dots.append(&d);
    }
    let back = gtk::Button::with_label("Back");
    let next = gtk::Button::with_label("Continue");
    for b in [&back, &next] {
        b.add_css_class("sys-pill");
    }
    let nav = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    nav.set_halign(gtk::Align::Center);
    nav.append(&back);
    nav.append(&next);
    let hint = gtk::Label::new(Some("\u{2190} \u{2192} to move"));
    hint.add_css_class("sys-hint");
    let footer = gtk::Box::new(gtk::Orientation::Vertical, 10);
    footer.set_margin_bottom(20);
    footer.append(&dots);
    footer.append(&nav);
    footer.append(&hint);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&stack);
    root.append(&footer);
    window.set_child(Some(&root));

    let provider = gtk::CssProvider::new();
    provider.load_from_string(".tour-dot { background: alpha(@pear_text, 0.25); border-radius: 4px; } .tour-dot.on { background: alpha(@pear_text, 0.9); } .keycap { background: alpha(@pear_text, 0.08); border: 1px solid alpha(@pear_text, 0.18); border-radius: 7px; padding: 4px 10px 5px 10px; min-width: 18px; font-weight: 600; } .tour-hint-head { font-weight: 600; }");
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }

    let go: Rc<dyn Fn(i32)> = {
        let (stack, at, dots, back, next, window) = (stack.clone(), at.clone(), dots.clone(), back.clone(), next.clone(), window.clone());
        let names = names.clone();
        Rc::new(move |delta| {
            let target = at.get() as i32 + delta;
            if target >= names.len() as i32 {
                window.close();
                return;
            }
            let target = target.max(0) as usize;
            at.set(target);
            stack.set_visible_child_name(names[target]);
            let mut i = 0;
            let mut d = dots.first_child();
            while let Some(dot) = d {
                if i == target { dot.add_css_class("on") } else { dot.remove_css_class("on") }
                i += 1;
                d = dot.next_sibling();
            }
            back.set_sensitive(target > 0);
            next.set_label(if target + 1 == names.len() { "Get Started" } else { "Continue" });
        })
    };
    go(0);
    {
        let go = go.clone();
        next.connect_clicked(move |_| go(1));
    }
    {
        let go = go.clone();
        back.connect_clicked(move |_| go(-1));
    }
    let keys = gtk::EventControllerKey::new();
    {
        let (go, window) = (go.clone(), window.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            match key {
                gdk::Key::Right | gdk::Key::Return => go(1),
                gdk::Key::Left => go(-1),
                gdk::Key::Escape => window.close(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }
    window.add_controller(keys);
    window.connect_close_request(|_| {
        let mut c = pear_core::Config::load();
        if !c.welcome_done {
            c.welcome_done = true;
            let _ = c.save();
        }
        glib::Propagation::Proceed
    });
    window.present();
}
