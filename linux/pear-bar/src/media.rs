//! Now playing: the item in the menu bar and the popup it opens, laid out like the Windows one: album
//! art, title and artist, a seek bar with the elapsed and total time, and previous / pause / next.
//!
//! Playback comes from `playerctl` (any MPRIS player: Spotify, Firefox, mpv, VLC, ...).

use std::{cell::Cell, hash::{Hash, Hasher}, path::PathBuf, process::Command, rc::Rc, time::Duration};

use gtk4::{self as gtk, gio, glib, prelude::*};
use pear_ui::g;

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub art_url: String,
    pub length: f64,   // seconds, 0 when unknown (a live stream)
    pub position: f64, // seconds
}

const FORMAT: &str = "{{status}}\t{{title}}\t{{artist}}\t{{mpris:artUrl}}\t{{mpris:length}}\t{{position}}";

/// Reads `playerctl`'s tab-separated line.
pub fn parse_track(line: &str) -> Option<Track> {
    let mut f = line.trim_end_matches('\n').split('\t');
    let status = f.next()?;
    if status != "Playing" && status != "Paused" {
        return None;
    }
    let title = f.next()?.trim().to_string();
    let artist = f.next().unwrap_or("").trim().to_string();
    let art_url = f.next().unwrap_or("").trim().to_string();
    let micros = |s: Option<&str>| s.and_then(|v| v.trim().parse::<f64>().ok()).map(|v| v / 1_000_000.0).unwrap_or(0.0);
    let length = micros(f.next());
    let position = micros(f.next());
    (!title.is_empty()).then_some(Track { playing: status == "Playing", title, artist, art_url, length, position })
}

/// The current track, or `None` when nothing is playing or paused (or `playerctl` is missing).
pub fn current() -> Option<Track> {
    let out = Command::new("playerctl").args(["metadata", "--format", FORMAT]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_track(&String::from_utf8_lossy(&out.stdout))
}

/// "28:14", or "1:02:03" past an hour.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn control(args: &[&str]) {
    let _ = Command::new("playerctl").args(args).spawn();
}

/// The cover picture as a local file: `file://` as it is, web addresses downloaded once.
fn art_file(url: &str) -> Option<PathBuf> {
    if url.starts_with("file://") {
        // file:// addresses are percent-encoded ("My%20Music"), so let glib turn them into a real path.
        return gio::File::for_uri(url).path().filter(|p| p.exists());
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("pear-art");
    let _ = std::fs::create_dir_all(&dir);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    let file = dir.join(format!("{:016x}", h.finish()));
    if !file.exists() {
        let ok = Command::new("curl").args(["-fsSL", "--max-time", "10", "--max-filesize", "5000000", "-o"]).arg(&file).arg("--").arg(url).status().is_ok_and(|s| s.success());
        if !ok {
            let _ = std::fs::remove_file(&file);
            return None;
        }
    }
    Some(file)
}

fn round_button(icon: char, size: u32, tip: &str, big: bool, on_click: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class(if big { "media-play" } else { "media-skip" });
    b.set_focusable(false);
    b.set_tooltip_text(Some(tip));
    b.set_child(Some(&pear_ui::glyph(icon, size)));
    b.connect_clicked(move |_| on_click());
    b
}

/// The popup's contents. With `demo`, a made-up track is shown (used to look at the layout without a player).
pub fn build(demo: bool) -> gtk::Box {
    let get = move || if demo { Some(demo_track()) } else { current() };

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_width_request(290);
    content.add_css_class("media-panel");

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    let art = gtk::Picture::new();
    art.add_css_class("media-art");
    art.set_size_request(56, 56);
    art.set_content_fit(gtk::ContentFit::Cover);
    art.set_can_shrink(true);
    art.set_overflow(gtk::Overflow::Hidden);
    art.set_valign(gtk::Align::Start);
    top.append(&art);

    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_valign(gtk::Align::Center);
    words.set_hexpand(true);
    let title = gtk::Label::new(None);
    title.add_css_class("media-title");
    title.set_halign(gtk::Align::Start);
    title.set_xalign(0.0);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_max_width_chars(18);
    let artist = gtk::Label::new(None);
    artist.add_css_class("media-artist");
    artist.set_halign(gtk::Align::Start);
    artist.set_xalign(0.0);
    artist.set_ellipsize(gtk::pango::EllipsizeMode::End);
    artist.set_max_width_chars(20);
    words.append(&title);
    words.append(&artist);
    top.append(&words);
    content.append(&top);

    // Seek bar with the times under it.
    let seek = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0);
    seek.add_css_class("pear-seek");
    seek.set_draw_value(false);
    seek.set_margin_top(14);
    content.append(&seek);
    let times = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let elapsed = gtk::Label::new(None);
    let total = gtk::Label::new(None);
    for l in [&elapsed, &total] {
        l.add_css_class("media-time");
    }
    elapsed.set_hexpand(true);
    elapsed.set_halign(gtk::Align::Start);
    times.append(&elapsed);
    times.append(&total);
    content.append(&times);

    // Previous, play or pause, next.
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 22);
    controls.set_halign(gtk::Align::Center);
    controls.set_margin_top(8);
    controls.append(&round_button(g::PREVIOUS, 22, "Previous", false, move || if !demo { control(&["previous"]) }));
    let play = round_button(g::PAUSE, 24, "Play / Pause", true, move || if !demo { control(&["play-pause"]) });
    controls.append(&play);
    controls.append(&round_button(g::NEXT, 22, "Next", false, move || if !demo { control(&["next"]) }));
    content.append(&controls);

    // Dragging the bar seeks.
    let programmatic = Rc::new(Cell::new(false));
    {
        let programmatic = programmatic.clone();
        seek.connect_value_changed(move |s| {
            if !programmatic.get() && !demo {
                control(&["position", &format!("{:.0}", s.value())]);
            }
        });
    }

    let shown_art: Rc<std::cell::RefCell<String>> = Rc::new(std::cell::RefCell::new(String::new()));
    let refresh = {
        let (title, artist, art, seek, elapsed, total, play, programmatic, shown_art) =
            (title.clone(), artist.clone(), art.clone(), seek.clone(), elapsed.clone(), total.clone(), play.clone(), programmatic.clone(), shown_art.clone());
        move || {
            let Some(t) = get() else {
                title.set_text("Not Playing");
                artist.set_text("");
                return;
            };
            title.set_text(&t.title);
            artist.set_text(&t.artist);
            programmatic.set(true);
            seek.set_range(0.0, t.length.max(1.0));
            seek.set_value(t.position.min(t.length.max(1.0)));
            programmatic.set(false);
            elapsed.set_text(&clock(t.position));
            total.set_text(&if t.length > 0.0 { clock(t.length) } else { String::new() });
            play.set_child(Some(&pear_ui::glyph(if t.playing { g::PAUSE } else { g::PLAY }, 24)));

            // Cover art, fetched off the main thread, only when the track changes.
            if *shown_art.borrow() != t.art_url {
                *shown_art.borrow_mut() = t.art_url.clone();
                let (art, url) = (art.clone(), t.art_url.clone());
                glib::spawn_future_local(async move {
                    let file = gio::spawn_blocking(move || art_file(&url)).await.ok().flatten();
                    art.set_filename(file.as_deref());
                });
            }
        }
    };
    refresh();

    // Keep it live while it is on screen.
    let weak = content.downgrade();
    glib::timeout_add_local(Duration::from_secs(1), move || match weak.upgrade() {
        Some(c) if c.root().is_some() || c.parent().is_none() => {
            refresh();
            glib::ControlFlow::Continue
        }
        Some(_) => glib::ControlFlow::Continue,
        None => glib::ControlFlow::Break,
    });
    content
}

fn demo_track() -> Track {
    Track {
        playing: true,
        title: "AKON FULL PLAYLIST HITS TOP SONGS".into(),
        artist: "Rain Melody".into(),
        art_url: std::env::var("PEAR_DEMO_ART").unwrap_or_default(),
        length: 3016.0,
        position: 1694.0,
    }
}

/// The menu bar item: a play or pause mark and the title. Hidden when nothing is playing.
pub fn bar_item(on_click: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let mark = pear_ui::glyph(g::PAUSE, 15);
    let label = gtk::Label::new(None);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(26);
    label.set_margin_start(5);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.append(&mark);
    row.append(&label);

    let button = crate::bar_button(&row, "");
    button.set_visible(false);
    button.connect_clicked(move |b| on_click(b));

    let (button_w, label_w) = (button.downgrade(), label.downgrade());
    let mark_w = mark.downgrade();
    let tick = move || {
        let (button_w, label_w, mark_w) = (button_w.clone(), label_w.clone(), mark_w.clone());
        glib::spawn_future_local(async move {
            let track = gio::spawn_blocking(current).await.ok().flatten();
            let (Some(button), Some(label), Some(mark)) = (button_w.upgrade(), label_w.upgrade(), mark_w.upgrade()) else { return };
            match track {
                Some(t) => {
                    label.set_text(&if t.artist.is_empty() { t.title.clone() } else { format!("{} \u{2013} {}", t.title, t.artist) });
                    mark.set_text(&(if t.playing { g::PAUSE } else { g::PLAY }).to_string());
                    button.set_tooltip_text(Some(&t.title));
                    button.set_visible(true);
                }
                None => button.set_visible(false),
            }
        });
    };
    if Command::new("playerctl").arg("--version").output().is_ok() {
        tick();
        glib::timeout_add_seconds_local(3, move || {
            tick();
            glib::ControlFlow::Continue
        });
    }
    button
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playerctl_line_becomes_a_track() {
        let t = parse_track("Playing\tAKON FULL PLAYLIST\tRain Melody\thttps://i.ytimg.com/x.jpg\t3016000000\t1694500000\n").unwrap();
        assert!(t.playing);
        assert_eq!(t.title, "AKON FULL PLAYLIST");
        assert_eq!(t.artist, "Rain Melody");
        assert_eq!(t.art_url, "https://i.ytimg.com/x.jpg");
        assert_eq!(t.length, 3016.0);
        assert!((t.position - 1694.5).abs() < 1e-9);
    }

    #[test]
    fn paused_and_missing_fields_are_fine_but_stopped_or_empty_is_nothing() {
        let t = parse_track("Paused\tSong\t\t\t\t\n").unwrap();
        assert!(!t.playing);
        assert_eq!(t.length, 0.0);
        assert!(parse_track("Stopped\tSong\tx\t\t1\t1").is_none());
        assert!(parse_track("Playing\t\tx\t\t1\t1").is_none(), "no title");
        assert!(parse_track("").is_none());
    }

    #[test]
    fn times_are_minutes_and_seconds_then_hours() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(1694.0), "28:14");
        assert_eq!(clock(3016.0), "50:16");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(clock(-5.0), "0:00");
    }

    #[test]
    fn file_art_addresses_are_decoded() {
        let dir = std::env::temp_dir().join("pear art test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cover 1.png");
        std::fs::write(&file, b"x").unwrap();
        let url = format!("file://{}", file.to_string_lossy().replace(' ', "%20"));
        assert_eq!(art_file(&url), Some(file));
        assert_eq!(art_file("file:///definitely/missing%20file.png"), None);
        assert_eq!(art_file("spotify:thing"), None);
    }
}
