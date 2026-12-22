//! The clock's calendar popup, with the same features as the Windows PearUI one: a month grid with a
//! dot under days that have events, an upcoming list (or the events of the day you click), "+ Event"
//! (drafts an event and opens Google Calendar with it filled in), "+ Add calendar" (paste an iCal link
//! or a local `.ics` file), a refresh button, and the linked calendars with a Remove button.
//!
//! Calendars are read-only iCal feeds. Their addresses are secrets, so they are kept in
//! `~/.config/pear/calendars`, readable only by you.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use pear_core::ical::{self, Civil, RawTime, Zone};
use pear_ui::g;

const UPCOMING_DAYS: i64 = 14;
const CACHE_SECONDS: u64 = 600;

// ---- linked calendars ------------------------------------------------------------------------

#[derive(Clone, PartialEq, Debug)]
pub struct Feed {
    pub name: String,
    pub url: String,
}

fn feeds_path() -> PathBuf {
    let mut p = pear_core::Config::path();
    p.set_file_name("calendars");
    p
}

pub fn load_feeds() -> Vec<Feed> {
    let text = std::fs::read_to_string(feeds_path()).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once('\t')).map(|(name, url)| Feed { name: name.to_string(), url: url.to_string() }).collect()
}

fn save_feeds(feeds: &[Feed]) {
    use std::os::unix::fs::PermissionsExt;
    let path = feeds_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let body: String = feeds.iter().map(|f| format!("{}\t{}\n", f.name.replace(['\t', '\n'], " "), f.url)).collect();
    if std::fs::write(&path, body).is_ok() {
        // The links are secrets: only you may read them.
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
}

/// `webcal://` is just `https://` for calendars.
pub fn normalize(url: &str) -> String {
    let url = url.trim();
    match url.get(..9) {
        Some(p) if p.eq_ignore_ascii_case("webcal://") => format!("https://{}", &url[9..]),
        _ => url.to_string(),
    }
}

pub fn looks_like_feed(text: &str) -> bool {
    let u = normalize(text);
    if u.contains(char::is_whitespace) || u.is_empty() {
        return false;
    }
    u.starts_with("https://") || u.starts_with("file://") || (u.starts_with('/') && u.to_ascii_lowercase().ends_with(".ics"))
}

/// The calendar's text: downloaded with `curl` (25 s and 10 MB limits), or read from a local file.
fn download(url: &str) -> Result<String, String> {
    let url = normalize(url);
    let local = url.strip_prefix("file://").map(str::to_string).or_else(|| url.starts_with('/').then(|| url.clone()));
    if let Some(path) = local {
        return std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read {path}: {e}"));
    }
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "25", "--max-filesize", "10000000", "--proto", "=https", "--"])
        .arg(&url)
        .output()
        .map_err(|_| "Downloading needs the curl program, which isn't installed.".to_string())?;
    if !out.status.success() {
        return Err("Couldn't download that calendar. Check the link and your connection.".into());
    }
    String::from_utf8(out.stdout).map_err(|_| "That link didn't return a calendar.".to_string())
}

thread_local! {
    static CACHE: RefCell<HashMap<String, (Instant, String)>> = RefCell::new(HashMap::new());
}

// ---- events ----------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Event {
    title: String,
    location: String,
    start: i64, // unix seconds
    end: i64,
    all_day: bool,
}

impl Event {
    /// True when the event touches the local day that begins at `d0` and ends at `d1` (multi-day events show on every day).
    fn covers(&self, d0: i64, d1: i64) -> bool {
        if self.end <= self.start { self.start >= d0 && self.start < d1 } else { self.start < d1 && self.end > d0 }
    }
}

fn to_unix(t: &RawTime, c: Civil) -> Option<i64> {
    let (y, m, d, h, mi, s) = (c.y, c.m as i32, c.d as i32, c.h as i32, c.mi as i32, c.s as f64);
    let dt = match (&t.zone, t.all_day) {
        (_, true) | (Zone::Floating, _) => glib::DateTime::from_local(y, m, d, h, mi, s),
        (Zone::Utc, _) => glib::DateTime::from_utc(y, m, d, h, mi, s),
        (Zone::Named(name), _) => {
            let tz = glib::TimeZone::new(Some(name));
            glib::DateTime::new(&tz, y, m, d, h, mi, s)
        }
    };
    dt.ok().map(|d| d.to_unix())
}

fn local_midnight(day: i64) -> i64 {
    let (y, m, d) = ical::civil_from_days(day);
    glib::DateTime::from_local(y, m as i32, d as i32, 0, 0, 0.0).map(|d| d.to_unix()).unwrap_or(day * 86_400)
}

fn today_day() -> i64 {
    glib::DateTime::now_local().map(|n| ical::days_from_civil(n.year(), n.month() as u32, n.day_of_month() as u32)).unwrap_or(0)
}

/// All occurrences of the calendar's events that touch the days `from_day..to_day`.
fn events_in(parsed: &ical::Parsed, from_day: i64, to_day: i64) -> Vec<Event> {
    let mut out = Vec::new();
    for ev in &parsed.events {
        // One day of slack either side: the event's own zone may differ from ours.
        for occ in ical::occurrences(ev, from_day - 1, to_day + 1) {
            let (Some(start), Some(end)) = (to_unix(&ev.start, occ.start), to_unix(&ev.end, occ.end)) else { continue };
            let event = Event { title: ev.summary.clone(), location: ev.location.clone(), start, end, all_day: ev.start.all_day };
            if event.covers(local_midnight(from_day), local_midnight(to_day)) {
                out.push(event);
            }
        }
    }
    out
}

fn format_clock(unix: i64) -> String {
    let h24 = pear_core::Config::load().clock_24h;
    glib::DateTime::from_unix_local(unix)
        .ok()
        .and_then(|d| d.format(if h24 { "%H:%M" } else { "%-I:%M %p" }).ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn format_day(day: i64, long: bool) -> String {
    let (y, m, d) = ical::civil_from_days(day);
    glib::DateTime::from_local(y, m as i32, d as i32, 0, 0, 0.0)
        .ok()
        .and_then(|d| d.format(if long { "%A, %-d %B" } else { "%A, %-d %b" }).ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

// ---- state -----------------------------------------------------------------------------------

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    List,
    AddCalendar,
    NewEvent,
}

struct Draft {
    title: String,
    location: String,
    start: String,
    end: String,
    day: i64,
    all_day: bool,
    message: Option<String>,
}

struct State {
    year: i32,
    month: u32,
    selected: Option<i64>, // a day, or None for the upcoming list
    events: Vec<Event>,
    loaded: bool,
    error: Option<String>,
    mode: Mode,
    link: String,
    add_message: Option<String>,
    draft: Draft,
    feeds: Vec<Feed>,
    load_id: u64,
}

struct Ui {
    st: RefCell<State>,
    month_title: gtk::Label,
    grid: gtk::Grid,
    list_title: gtk::Label,
    list: gtk::Box,
}

type UiRef = Rc<Ui>;

fn text(s: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(s));
    l.add_css_class(class);
    l.set_halign(gtk::Align::Start);
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.set_max_width_chars(40);
    l
}

fn link_button(label: &str, tip: &str, on_click: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(label);
    b.add_css_class("cal-link");
    b.set_focusable(false);
    if !tip.is_empty() {
        b.set_tooltip_text(Some(tip));
    }
    b.connect_clicked(move |_| on_click());
    b
}

fn glyph_button(ch: char, tip: &str, on_click: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("cal-nav");
    b.set_focusable(false);
    b.set_tooltip_text(Some(tip));
    b.set_child(Some(&pear_ui::glyph(ch, 16)));
    b.connect_clicked(move |_| on_click());
    b
}

fn accent_button(label: &str, on_click: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(label);
    b.add_css_class("cal-accent");
    b.set_focusable(false);
    b.connect_clicked(move |_| on_click());
    b
}

fn entry(value: &str, placeholder: &str, on_change: impl Fn(String) + 'static) -> gtk::Entry {
    let e = gtk::Entry::new();
    e.add_css_class("cal-entry");
    e.set_text(value);
    e.set_placeholder_text(Some(placeholder));
    e.connect_changed(move |e| on_change(e.text().to_string()));
    e
}

fn weak(ui: &UiRef) -> Weak<Ui> {
    Rc::downgrade(ui)
}

// ---- month grid ------------------------------------------------------------------------------

/// The first day shown: the Sunday on or before the 1st of the month.
fn grid_start(year: i32, month: u32) -> i64 {
    let first = ical::days_from_civil(year, month, 1);
    first - Civil::date(year, month, 1).weekday() as i64
}

fn render_grid(ui: &UiRef) {
    let st = ui.st.borrow();
    ui.month_title.set_text(
        &glib::DateTime::from_local(st.year, st.month as i32, 1, 0, 0, 0.0)
            .ok()
            .and_then(|d| d.format("%B %Y").ok())
            .map(|s| s.to_string())
            .unwrap_or_default(),
    );
    while let Some(child) = ui.grid.first_child() {
        ui.grid.remove(&child);
    }
    for (i, letter) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        let l = gtk::Label::new(Some(letter));
        l.add_css_class("cal-weekday");
        ui.grid.attach(&l, i as i32, 0, 1, 1);
    }

    let start = grid_start(st.year, st.month);
    let today = today_day();
    for i in 0..42i64 {
        let day = start + i;
        let (y, m, d) = ical::civil_from_days(day);
        let in_month = m == st.month;
        let (d0, d1) = (local_midnight(day), local_midnight(day + 1));
        let has_events = st.events.iter().any(|e| e.covers(d0, d1));

        let number = gtk::Label::new(Some(&d.to_string()));
        number.add_css_class("cal-num");
        if !in_month {
            number.add_css_class("other");
        }
        if day == today {
            number.add_css_class("today");
        } else if st.selected == Some(day) {
            number.add_css_class("sel");
        }
        number.set_halign(gtk::Align::Center);

        let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dot.add_css_class("cal-dot");
        dot.set_halign(gtk::Align::Center);
        dot.set_size_request(4, 4);
        dot.set_opacity(if !has_events { 0.0 } else if in_month { 0.85 } else { 0.4 });

        let cell = gtk::Box::new(gtk::Orientation::Vertical, 1);
        cell.append(&number);
        cell.append(&dot);
        let button = gtk::Button::new();
        button.add_css_class("cal-cell");
        button.set_focusable(false);
        button.set_child(Some(&cell));
        let w = weak(ui);
        button.connect_clicked(move |_| {
            let Some(ui) = w.upgrade() else { return };
            let reload_needed = {
                let mut st = ui.st.borrow_mut();
                st.selected = if st.selected == Some(day) { None } else { Some(day) };
                st.mode = Mode::List;
                if m != st.month {
                    st.year = y;
                    st.month = m;
                    true
                } else {
                    false
                }
            };
            render_grid(&ui);
            render_list(&ui);
            if reload_needed {
                reload(&ui, false);
            }
        });
        ui.grid.attach(&button, (i % 7) as i32, (i / 7) as i32 + 1, 1, 1);
    }
}

// ---- list ------------------------------------------------------------------------------------

fn event_row(e: &Event) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Vertical, 0);
    bar.add_css_class("cal-bar");
    bar.set_size_request(4, -1);
    let texts = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let title = text(&e.title, "cal-ev-title");
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    texts.append(&title);
    let when = if e.all_day { "All day".to_string() } else { format!("{} \u{2013} {}", format_clock(e.start), format_clock(e.end)) };
    texts.append(&text(&when, "cal-ev-time"));
    if !e.location.trim().is_empty() {
        texts.append(&text(e.location.trim(), "cal-ev-place"));
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.set_margin_bottom(8);
    row.append(&bar);
    row.append(&texts);
    row
}

fn status_line(ui: &UiRef, empty: Option<&str>) -> bool {
    let st = ui.st.borrow();
    if !st.loaded {
        ui.list.append(&text("Loading\u{2026}", "cal-ev-time"));
        return true;
    }
    if let Some(err) = &st.error {
        ui.list.append(&text(err, "cal-ev-time"));
    }
    if let Some(msg) = empty {
        ui.list.append(&text(msg, "cal-ev-time"));
        drop(st);
        account_rows(ui);
        return true;
    }
    st.error.is_some()
}

/// The linked calendars (each with Remove), or a hint to add one.
fn account_rows(ui: &UiRef) {
    let st = ui.st.borrow();
    let footer = gtk::Box::new(gtk::Orientation::Vertical, 2);
    footer.set_margin_top(10);
    if st.feeds.is_empty() {
        footer.append(&text("Use \u{201C}+ Add calendar\u{201D} above to connect your Google Calendar.", "cal-foot"));
    }
    for feed in &st.feeds {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let name = text(&feed.name, "cal-foot");
        name.set_hexpand(true);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        row.append(&name);
        let (w, feed) = (weak(ui), feed.clone());
        row.append(&link_button("Remove", "", move || {
            let Some(ui) = w.upgrade() else { return };
            {
                let mut st = ui.st.borrow_mut();
                st.feeds.retain(|f| *f != feed);
                save_feeds(&st.feeds);
                st.events.clear();
                st.selected = None;
                st.error = None;
            }
            CACHE.with(|c| c.borrow_mut().remove(&feed.url));
            render_grid(&ui);
            render_list(&ui);
            reload(&ui, false);
        }));
        footer.append(&row);
    }
    ui.list.append(&footer);
}

fn render_list(ui: &UiRef) {
    while let Some(child) = ui.list.first_child() {
        ui.list.remove(&child);
    }
    let mode = ui.st.borrow().mode;
    match mode {
        Mode::NewEvent => {
            ui.list_title.set_text("NEW EVENT");
            ui.list.append(&event_form(ui));
            return;
        }
        Mode::AddCalendar => {
            ui.list_title.set_text("ADD A CALENDAR");
            ui.list.append(&add_panel(ui));
            return;
        }
        Mode::List => {}
    }

    let selected = ui.st.borrow().selected;
    if let Some(day) = selected {
        let today = today_day();
        ui.list_title.set_text(&if day == today { "TODAY".to_string() } else { format_day(day, true).to_uppercase() });
        let (d0, d1) = (local_midnight(day), local_midnight(day + 1));
        let items: Vec<Event> = ui.st.borrow().events.iter().filter(|e| e.covers(d0, d1)).cloned().collect();
        if !status_line(ui, items.is_empty().then_some("No events")) {
            for e in &items {
                ui.list.append(&event_row(e));
            }
            account_rows(ui);
        }
        return;
    }

    ui.list_title.set_text("UPCOMING");
    let today = today_day();
    let now = glib::DateTime::now_local().map(|n| n.to_unix()).unwrap_or(0);
    let end = local_midnight(today + UPCOMING_DAYS);
    let mut upcoming: Vec<Event> = ui.st.borrow().events.iter().filter(|e| e.end > now && e.start < end).cloned().collect();
    upcoming.sort_by_key(|e| e.start);
    let message = format!("No upcoming events in the next {UPCOMING_DAYS} days");
    if status_line(ui, upcoming.is_empty().then_some(message.as_str())) {
        return;
    }
    let mut last: Option<i64> = None;
    for e in &upcoming {
        // Events already under way sit under today.
        let day = glib::DateTime::from_unix_local(e.start.max(local_midnight(today)))
            .map(|d| ical::days_from_civil(d.year(), d.month() as u32, d.day_of_month() as u32))
            .unwrap_or(today);
        if last != Some(day) {
            last = Some(day);
            let label = if day == today {
                "Today".to_string()
            } else if day == today + 1 {
                "Tomorrow".to_string()
            } else {
                format_day(day, false)
            };
            let head = text(&label, "cal-day-head");
            head.set_margin_top(4);
            head.set_margin_bottom(4);
            ui.list.append(&head);
        }
        ui.list.append(&event_row(e));
    }
    account_rows(ui);
}

// ---- add a calendar ----------------------------------------------------------------------------

fn open_uri(uri: &str) {
    let _ = gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>);
}

fn add_panel(ui: &UiRef) -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 6);
    panel.append(&text("Add a calendar", "cal-day-head"));
    panel.append(&text(
        "Google: Settings \u{2192} your calendar \u{2192} Integrate calendar \u{2192} copy \u{201C}Secret address in iCal format\u{201D}.\n\
         Microsoft: Settings \u{2192} Calendar \u{2192} Shared calendars \u{2192} Publish a calendar \u{2192} copy the ICS link.\n\
         Or type the path of an .ics file on this computer. Then paste it below.",
        "cal-ev-time",
    ));
    let links = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    links.append(&link_button("Google settings", "", || open_uri("https://calendar.google.com/calendar/u/0/r/settings")));
    links.append(&link_button("Outlook settings", "", || open_uri("https://outlook.live.com/calendar/0/options/calendar/SharedCalendars")));
    panel.append(&links);

    let link = {
        let w = weak(ui);
        entry(&ui.st.borrow().link, "https://\u{2026} or /path/to/calendar.ics", move |v| {
            if let Some(ui) = w.upgrade() {
                ui.st.borrow_mut().link = v;
            }
        })
    };
    panel.append(&link);

    // A copied calendar link is filled in for you.
    if ui.st.borrow().link.is_empty() {
        if let Some(display) = gdk::Display::default() {
            let link = link.clone();
            glib::spawn_future_local(async move {
                if let Ok(Some(copied)) = display.clipboard().read_text_future().await {
                    if looks_like_feed(copied.as_str()) && link.text().is_empty() {
                        link.set_text(copied.trim());
                    }
                }
            });
        }
    }

    if let Some(msg) = ui.st.borrow().add_message.clone() {
        panel.append(&text(&msg, "cal-ev-time"));
    }

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let w = weak(ui);
    buttons.append(&accent_button("Add", move || {
        let Some(ui) = w.upgrade() else { return };
        add_calendar(&ui);
    }));
    let w = weak(ui);
    buttons.append(&link_button("Cancel", "", move || {
        if let Some(ui) = w.upgrade() {
            ui.st.borrow_mut().mode = Mode::List;
            render_list(&ui);
        }
    }));
    panel.append(&buttons);
    panel
}

fn add_calendar(ui: &UiRef) {
    let url = normalize(&ui.st.borrow().link);
    if !looks_like_feed(&url) {
        ui.st.borrow_mut().add_message =
            Some("That doesn't look like a calendar link. It should start with https:// or webcal://, or be the path of an .ics file.".into());
        render_list(ui);
        return;
    }
    if ui.st.borrow().feeds.iter().any(|f| f.url == url) {
        ui.st.borrow_mut().add_message = Some("That calendar is already added.".into());
        render_list(ui);
        return;
    }
    ui.st.borrow_mut().add_message = Some("Checking the link\u{2026}".into());
    render_list(ui);

    let w = weak(ui);
    glib::spawn_future_local(async move {
        let fetch_url = url.clone();
        let result = gio::spawn_blocking(move || download(&fetch_url)).await.unwrap_or_else(|_| Err("The download stopped unexpectedly.".into()));
        let Some(ui) = w.upgrade() else { return };
        match result {
            Err(e) => ui.st.borrow_mut().add_message = Some(e),
            Ok(body) if !body.contains("BEGIN:VCALENDAR") => {
                ui.st.borrow_mut().add_message = Some("That link didn't return a calendar.".into());
            }
            Ok(body) => {
                let parsed = ical::parse(&body);
                let name = parsed.name.clone().unwrap_or_else(|| {
                    url.trim_start_matches("https://").trim_start_matches("file://").split('/').find(|s| !s.is_empty()).unwrap_or("Calendar").to_string()
                });
                CACHE.with(|c| c.borrow_mut().insert(url.clone(), (Instant::now(), body)));
                {
                    let mut st = ui.st.borrow_mut();
                    st.feeds.push(Feed { name: name.trim().to_string(), url: url.clone() });
                    save_feeds(&st.feeds);
                    st.mode = Mode::List;
                    st.add_message = None;
                    st.link.clear();
                    st.loaded = false;
                }
                render_list(&ui);
                reload(&ui, false);
                return;
            }
        }
        render_list(&ui);
    });
}

// ---- new event ---------------------------------------------------------------------------------

/// "9:30 AM", "9am", "14:00", "2 pm" -> (hour, minute).
fn parse_time_of_day(text: &str) -> Option<(u32, u32)> {
    let t = text.trim().to_ascii_lowercase().replace(' ', "");
    let (body, pm, am) = match (t.strip_suffix("pm"), t.strip_suffix("am")) {
        (Some(b), _) => (b.to_string(), true, false),
        (_, Some(b)) => (b.to_string(), false, true),
        _ => (t.clone(), false, false),
    };
    let (h, m) = match body.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (body.parse::<u32>().ok()?, 0),
    };
    if m > 59 {
        return None;
    }
    let h = if pm || am {
        if h == 0 || h > 12 {
            return None;
        }
        match (h, pm) {
            (12, false) => 0,
            (12, true) => 12,
            (h, true) => h + 12,
            (h, false) => h,
        }
    } else {
        h
    };
    (h < 24).then_some((h, m))
}

fn percent_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn stamp(day: i64, h: u32, m: u32) -> String {
    let (y, mo, d) = ical::civil_from_days(day);
    format!("{y:04}{mo:02}{d:02}T{h:02}{m:02}00")
}

/// The Google Calendar "create event" address for the draft, or why it can't be made.
fn event_url(d: &Draft) -> Result<String, String> {
    if d.title.trim().is_empty() {
        return Err("Give the event a title.".into());
    }
    let dates = if d.all_day {
        let (y, m, dd) = ical::civil_from_days(d.day);
        let (y2, m2, d2) = ical::civil_from_days(d.day + 1); // the end date is exclusive
        format!("{y:04}{m:02}{dd:02}/{y2:04}{m2:02}{d2:02}")
    } else {
        let (Some((sh, sm)), Some((eh, em))) = (parse_time_of_day(&d.start), parse_time_of_day(&d.end)) else {
            return Err("Couldn't read the times. Use something like 9:30 AM or 14:00.".into());
        };
        let end_day = if (eh, em) <= (sh, sm) { d.day + 1 } else { d.day };
        format!("{}/{}", stamp(d.day, sh, sm), stamp(end_day, eh, em))
    };
    let mut url = format!("https://calendar.google.com/calendar/render?action=TEMPLATE&text={}&dates={dates}", percent_encode(d.title.trim()));
    if !d.location.trim().is_empty() {
        url.push_str(&format!("&location={}", percent_encode(d.location.trim())));
    }
    let tz = glib::TimeZone::local().identifier();
    if !tz.is_empty() {
        url.push_str(&format!("&ctz={}", percent_encode(tz.as_str())));
    }
    Ok(url)
}

fn event_form(ui: &UiRef) -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let label = |t: &str| text(t, "cal-field-label");

    let w = weak(ui);
    panel.append(&label("Title"));
    panel.append(&entry(&ui.st.borrow().draft.title, "", move |v| {
        if let Some(ui) = w.upgrade() {
            ui.st.borrow_mut().draft.title = v;
        }
    }));

    // Date with previous / next day.
    panel.append(&label("Date"));
    let date_label = text(&format_day(ui.st.borrow().draft.day, true), "cal-day-head");
    date_label.set_hexpand(true);
    date_label.set_halign(gtk::Align::Center);
    let shift = |delta: i64| {
        let (w, date_label) = (weak(ui), date_label.clone());
        move || {
            if let Some(ui) = w.upgrade() {
                let mut st = ui.st.borrow_mut();
                st.draft.day += delta;
                date_label.set_text(&format_day(st.draft.day, true));
            }
        }
    };
    let date_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    date_row.append(&glyph_button(g::CHEVRON_LEFT, "Previous day", shift(-1)));
    date_row.append(&date_label);
    date_row.append(&glyph_button(g::CHEVRON_RIGHT, "Next day", shift(1)));
    panel.append(&date_row);

    // Times, hidden for all-day events.
    let times = gtk::Box::new(gtk::Orientation::Vertical, 4);
    times.append(&label("Starts \u{00B7} Ends"));
    let pair = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    pair.set_homogeneous(true);
    let (w1, w2) = (weak(ui), weak(ui));
    pair.append(&entry(&ui.st.borrow().draft.start, "9:00 AM", move |v| {
        if let Some(ui) = w1.upgrade() {
            ui.st.borrow_mut().draft.start = v;
        }
    }));
    pair.append(&entry(&ui.st.borrow().draft.end, "10:00 AM", move |v| {
        if let Some(ui) = w2.upgrade() {
            ui.st.borrow_mut().draft.end = v;
        }
    }));
    times.append(&pair);
    times.set_visible(!ui.st.borrow().draft.all_day);

    let all_day = gtk::CheckButton::with_label("All day");
    all_day.set_active(ui.st.borrow().draft.all_day);
    {
        let (w, times) = (weak(ui), times.clone());
        all_day.connect_toggled(move |c| {
            if let Some(ui) = w.upgrade() {
                ui.st.borrow_mut().draft.all_day = c.is_active();
                times.set_visible(!c.is_active());
            }
        });
    }
    panel.append(&all_day);
    panel.append(&times);

    let w = weak(ui);
    panel.append(&label("Location (optional)"));
    panel.append(&entry(&ui.st.borrow().draft.location, "", move |v| {
        if let Some(ui) = w.upgrade() {
            ui.st.borrow_mut().draft.location = v;
        }
    }));

    if let Some(msg) = ui.st.borrow().draft.message.clone() {
        panel.append(&text(&msg, "cal-ev-time"));
    }

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_margin_top(4);
    let w = weak(ui);
    buttons.append(&accent_button("Add to Google Calendar", move || {
        let Some(ui) = w.upgrade() else { return };
        let result = event_url(&ui.st.borrow().draft);
        match result {
            Ok(url) => {
                open_uri(&url);
                ui.st.borrow_mut().mode = Mode::List;
                render_list(&ui);
            }
            Err(msg) => {
                ui.st.borrow_mut().draft.message = Some(msg);
                render_list(&ui);
            }
        }
    }));
    let w = weak(ui);
    buttons.append(&link_button("Cancel", "", move || {
        if let Some(ui) = w.upgrade() {
            ui.st.borrow_mut().mode = Mode::List;
            render_list(&ui);
        }
    }));
    panel.append(&buttons);
    panel
}

// ---- loading ---------------------------------------------------------------------------------

/// (Re)loads every linked calendar for the visible month and the upcoming days. `fresh` skips the cache.
fn reload(ui: &UiRef, fresh: bool) {
    let (feeds, from, to, id) = {
        let mut st = ui.st.borrow_mut();
        st.load_id += 1;
        let from = grid_start(st.year, st.month).min(today_day());
        let to = (grid_start(st.year, st.month) + 42).max(today_day() + UPCOMING_DAYS);
        (st.feeds.clone(), from, to, st.load_id)
    };
    if feeds.is_empty() {
        {
            let mut st = ui.st.borrow_mut();
            st.events.clear();
            st.loaded = true;
            st.error = None;
        }
        render_grid(ui);
        render_list(ui);
        return;
    }
    if fresh {
        CACHE.with(|c| c.borrow_mut().clear());
    }
    let w = weak(ui);
    glib::spawn_future_local(async move {
        let mut events = Vec::new();
        let mut errors = Vec::new();
        for feed in feeds {
            let cached = CACHE.with(|c| {
                c.borrow().get(&feed.url).filter(|(at, _)| at.elapsed() < Duration::from_secs(CACHE_SECONDS)).map(|(_, b)| b.clone())
            });
            let body = match cached {
                Some(b) => Ok(b),
                None => {
                    let url = feed.url.clone();
                    let got = gio::spawn_blocking(move || download(&url)).await.unwrap_or_else(|_| Err("The download stopped unexpectedly.".into()));
                    if let Ok(b) = &got {
                        CACHE.with(|c| c.borrow_mut().insert(feed.url.clone(), (Instant::now(), b.clone())));
                    }
                    got
                }
            };
            match body {
                Ok(body) => events.extend(events_in(&ical::parse(&body), from, to)),
                Err(e) => errors.push(format!("{}: {e}", feed.name)),
            }
        }
        let Some(ui) = w.upgrade() else { return };
        {
            let mut st = ui.st.borrow_mut();
            if st.load_id != id {
                return; // a newer load is under way
            }
            st.events = events;
            st.error = (!errors.is_empty()).then(|| errors.join("\n"));
            st.loaded = true;
        }
        render_grid(&ui);
        render_list(&ui);
    });
}

fn navigate(ui: &UiRef, delta: i32) {
    {
        let mut st = ui.st.borrow_mut();
        let months = st.year * 12 + st.month as i32 - 1 + delta;
        st.year = months.div_euclid(12);
        st.month = (months.rem_euclid(12) + 1) as u32;
        st.selected = None;
    }
    render_grid(ui);
    render_list(ui);
    reload(ui, false);
}

fn go_today(ui: &UiRef) {
    {
        let (y, m, _) = ical::civil_from_days(today_day());
        let mut st = ui.st.borrow_mut();
        st.year = y;
        st.month = m;
        st.selected = None;
    }
    render_grid(ui);
    render_list(ui);
    reload(ui, false);
}

// ---- the popup -------------------------------------------------------------------------------

/// Builds the calendar panel's contents.
pub fn build() -> gtk::Box {
    let (y, m, _) = ical::civil_from_days(today_day());
    let ui: UiRef = Rc::new(Ui {
        st: RefCell::new(State {
            year: y,
            month: m,
            selected: None,
            events: Vec::new(),
            loaded: false,
            error: None,
            mode: Mode::List,
            link: String::new(),
            add_message: None,
            draft: Draft { title: String::new(), location: String::new(), start: String::new(), end: String::new(), day: today_day(), all_day: false, message: None },
            feeds: load_feeds(),
            load_id: 0,
        }),
        month_title: gtk::Label::new(None),
        grid: gtk::Grid::new(),
        list_title: gtk::Label::new(None),
        list: gtk::Box::new(gtk::Orientation::Vertical, 0),
    });

    ui.month_title.add_css_class("cal-title");
    ui.month_title.set_halign(gtk::Align::Start);
    ui.month_title.set_hexpand(true);
    ui.grid.set_column_homogeneous(true);
    ui.grid.set_row_spacing(1);
    ui.list_title.add_css_class("cal-list-title");
    ui.list_title.set_halign(gtk::Align::Start);
    ui.list_title.set_hexpand(true);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_width_request(340);

    // Month and navigation.
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    head.set_margin_bottom(6);
    head.set_margin_start(6);
    head.append(&ui.month_title);
    let w = weak(&ui);
    head.append(&glyph_button(g::CHEVRON_LEFT, "Previous month", move || {
        if let Some(ui) = w.upgrade() {
            navigate(&ui, -1);
        }
    }));
    let w = weak(&ui);
    head.append(&link_button("Today", "", move || {
        if let Some(ui) = w.upgrade() {
            go_today(&ui);
        }
    }));
    let w = weak(&ui);
    head.append(&glyph_button(g::CHEVRON_RIGHT, "Next month", move || {
        if let Some(ui) = w.upgrade() {
            navigate(&ui, 1);
        }
    }));
    root.append(&head);
    root.append(&ui.grid);
    root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    // List header: title, refresh, + Event, + Add calendar.
    let list_head = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    list_head.set_margin_start(6);
    list_head.append(&ui.list_title);
    let w = weak(&ui);
    list_head.append(&glyph_button(g::REFRESH, "Refresh calendars", move || {
        if let Some(ui) = w.upgrade() {
            ui.st.borrow_mut().loaded = false;
            render_list(&ui);
            reload(&ui, true);
        }
    }));
    let w = weak(&ui);
    list_head.append(&link_button("+ Event", "", move || {
        let Some(ui) = w.upgrade() else { return };
        {
            let mut st = ui.st.borrow_mut();
            if st.mode == Mode::NewEvent {
                st.mode = Mode::List;
            } else {
                // Start at the next whole hour, on the selected day.
                let next = glib::DateTime::now_local().and_then(|n| n.add_hours(1)).ok();
                let hour = next.as_ref().map(|d| d.hour()).unwrap_or(9) as u32;
                let h24 = pear_core::Config::load().clock_24h;
                let fmt = |h: u32| {
                    if h24 {
                        format!("{h:02}:00")
                    } else {
                        format!("{}:00 {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
                    }
                };
                st.draft = Draft {
                    title: String::new(),
                    location: String::new(),
                    start: fmt(hour % 24),
                    end: fmt((hour + 1) % 24),
                    day: st.selected.unwrap_or_else(today_day),
                    all_day: false,
                    message: None,
                };
                st.mode = Mode::NewEvent;
            }
        }
        render_list(&ui);
    }));
    let w = weak(&ui);
    list_head.append(&link_button("+ Add calendar", "", move || {
        let Some(ui) = w.upgrade() else { return };
        {
            let mut st = ui.st.borrow_mut();
            st.mode = if st.mode == Mode::AddCalendar { Mode::List } else { Mode::AddCalendar };
            st.add_message = None;
        }
        render_list(&ui);
    }));
    root.append(&list_head);

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_min_content_height(230);
    scroller.set_max_content_height(300);
    scroller.set_propagate_natural_height(true);
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroller.set_child(Some(&ui.list));
    scroller.set_margin_start(6);
    scroller.set_margin_end(6);
    root.append(&scroller);

    render_grid(&ui);
    render_list(&ui);
    reload(&ui, false);

    // The panel keeps the state alive for as long as it exists.
    unsafe { root.set_data("pear-calendar-ui", ui) };
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_of_day_are_read_in_12_and_24_hour_forms() {
        assert_eq!(parse_time_of_day("9:30 AM"), Some((9, 30)));
        assert_eq!(parse_time_of_day("9am"), Some((9, 0)));
        assert_eq!(parse_time_of_day("12 pm"), Some((12, 0)));
        assert_eq!(parse_time_of_day("12:15 am"), Some((0, 15)));
        assert_eq!(parse_time_of_day("14:00"), Some((14, 0)));
        assert_eq!(parse_time_of_day("2 PM"), Some((14, 0)));
        assert_eq!(parse_time_of_day("25:00"), None);
        assert_eq!(parse_time_of_day("13 pm"), None);
        assert_eq!(parse_time_of_day("9:75"), None);
        assert_eq!(parse_time_of_day("noon"), None);
    }

    #[test]
    fn feed_links_are_recognised() {
        assert!(looks_like_feed("https://calendar.google.com/calendar/ical/x/basic.ics"));
        assert!(looks_like_feed("webcal://example.com/a.ics"));
        assert!(looks_like_feed("/home/me/work.ics"));
        assert!(looks_like_feed("file:///home/me/work.ics"));
        assert!(!looks_like_feed("http://insecure.example.com/a.ics"));
        assert!(!looks_like_feed("hello world"));
        assert!(!looks_like_feed(""));
        assert!(!looks_like_feed("/home/me/notes.txt"));
        assert_eq!(normalize("WEBCAL://x/y.ics"), "https://x/y.ics");
    }

    #[test]
    fn the_new_event_link_carries_title_times_and_a_next_day_end() {
        let day = ical::days_from_civil(2026, 1, 3);
        let d = Draft { title: "Dinner & movie".into(), location: "Caf\u{e9}".into(), start: "8:00 PM".into(), end: "1:00 AM".into(), day, all_day: false, message: None };
        let url = event_url(&d).unwrap();
        assert!(url.contains("text=Dinner%20%26%20movie"));
        assert!(url.contains("dates=20260103T200000/20260104T010000"), "{url}");
        assert!(url.contains("location=Caf%C3%A9"));
    }

    #[test]
    fn an_all_day_event_ends_the_next_day_and_a_blank_title_is_refused() {
        let day = ical::days_from_civil(2026, 12, 31);
        let d = Draft { title: "NYE".into(), location: String::new(), start: String::new(), end: String::new(), day, all_day: true, message: None };
        assert!(event_url(&d).unwrap().contains("dates=20261231/20270101"));
        let blank = Draft { title: "  ".into(), ..d };
        assert!(event_url(&blank).is_err());
    }
}
