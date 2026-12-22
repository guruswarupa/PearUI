//! Illustrated, full-colour pictures of computer parts for About This PC, ported from the Windows build's
//! HardwareIcons.cs: a processor with its metal lid, a green memory stick with black chips and gold contacts, a
//! graphics card with fans, an open hard disk, an SSD, a glossy battery, a router, a Bluetooth adapter and a
//! monitor. Each is drawn in a 64 x 64 box and scaled to the size asked for.

use gtk4::{self as gtk, cairo, prelude::*};

type Stops<'a> = &'a [(f64, &'a str)];

/// "#RRGGBB" and an opacity as cairo components.
fn rgba(hex: &str, opacity: f64) -> (f64, f64, f64, f64) {
    let h = hex.trim_start_matches('#');
    let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
    (v(0), v(2), v(4), opacity)
}

/// What a shape is filled or stroked with.
enum Paint<'a> {
    Solid(&'a str, f64),
    /// Start and end as fractions of the shape's box (as WPF does).
    Linear(f64, f64, f64, f64, Stops<'a>),
    /// Centre and radius as fractions of the shape's box; the bright spot sits a little up and left.
    Radial(f64, f64, f64, Stops<'a>),
}

fn solid(hex: &str) -> Paint<'_> {
    Paint::Solid(hex, 1.0)
}
fn alpha(hex: &str, a: f64) -> Paint<'_> {
    Paint::Solid(hex, a)
}
fn down<'a>(stops: Stops<'a>) -> Paint<'a> {
    Paint::Linear(0.0, 0.0, 0.0, 1.0, stops)
}
fn diag<'a>(stops: Stops<'a>) -> Paint<'a> {
    Paint::Linear(0.0, 0.0, 1.0, 1.0, stops)
}
fn across<'a>(stops: Stops<'a>) -> Paint<'a> {
    Paint::Linear(0.0, 0.0, 1.0, 0.0, stops)
}

/// Makes `paint` the current source for a shape whose box is (x, y, w, h).
fn set_source(cr: &cairo::Context, paint: &Paint, (x, y, w, h): (f64, f64, f64, f64)) {
    match paint {
        Paint::Solid(hex, a) => {
            let (r, g, b, a) = rgba(hex, *a);
            cr.set_source_rgba(r, g, b, a);
        }
        Paint::Linear(x1, y1, x2, y2, stops) => {
            let g = cairo::LinearGradient::new(x + x1 * w, y + y1 * h, x + x2 * w, y + y2 * h);
            for (at, hex) in stops.iter() {
                let (r, gr, b, a) = rgba(hex, 1.0);
                g.add_color_stop_rgba(*at, r, gr, b, a);
            }
            let _ = cr.set_source(&g);
        }
        Paint::Radial(cx, cy, r, stops) => {
            let (px, py) = (x + cx * w, y + cy * h);
            let radius = r * w.max(h);
            let g = cairo::RadialGradient::new(px - 0.12 * w, py - 0.15 * h, 0.0, px, py, radius);
            for (at, hex) in stops.iter() {
                let (r, gr, b, a) = rgba(hex, 1.0);
                g.add_color_stop_rgba(*at, r, gr, b, a);
            }
            let _ = cr.set_source(&g);
        }
    }
}

/// Fills and strokes the path already on the context.
fn paint_path(cr: &cairo::Context, bounds: (f64, f64, f64, f64), fill: Option<&Paint>, stroke: Option<(&Paint, f64)>) {
    if let Some(fill) = fill {
        set_source(cr, fill, bounds);
        let _ = cr.fill_preserve();
    }
    if let Some((paint, width)) = stroke {
        if width > 0.0 {
            set_source(cr, paint, bounds);
            cr.set_line_width(width);
            cr.set_line_join(cairo::LineJoin::Round);
            let _ = cr.stroke_preserve();
        }
    }
    cr.new_path();
}

fn rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64, fill: Paint, stroke: Option<(Paint, f64)>) {
    let r = r.min(w / 2.0).min(h / 2.0);
    use std::f64::consts::{FRAC_PI_2, PI};
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
    paint_path(cr, (x, y, w, h), Some(&fill), stroke.as_ref().map(|(p, t)| (p, *t)));
}

fn circle(cr: &cairo::Context, cx: f64, cy: f64, r: f64, fill: Paint, stroke: Option<(Paint, f64)>) {
    cr.new_sub_path();
    cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
    paint_path(cr, (cx - r, cy - r, r * 2.0, r * 2.0), Some(&fill), stroke.as_ref().map(|(p, t)| (p, *t)));
}

/// The commands the icons use: M, L, H, V, C and Z, with absolute coordinates.
fn path_points(data: &str) -> Vec<(char, Vec<f64>)> {
    let mut out: Vec<(char, Vec<f64>)> = Vec::new();
    let mut cmd = ' ';
    let mut num = String::new();
    let flush = |num: &mut String, out: &mut Vec<(char, Vec<f64>)>| {
        if !num.is_empty() {
            if let (Ok(v), Some(last)) = (num.parse::<f64>(), out.last_mut()) {
                last.1.push(v);
            }
            num.clear();
        }
    };
    for ch in data.chars() {
        match ch {
            'M' | 'L' | 'H' | 'V' | 'C' | 'Z' => {
                flush(&mut num, &mut out);
                cmd = ch;
                out.push((cmd, Vec::new()));
            }
            ',' | ' ' => flush(&mut num, &mut out),
            '-' => {
                flush(&mut num, &mut out);
                num.push('-');
            }
            _ => num.push(ch),
        }
    }
    flush(&mut num, &mut out);
    out
}

/// Draws an SVG-style path at its own coordinates; `fill`/`stroke` as for the other shapes.
fn shape(cr: &cairo::Context, data: &str, fill: Option<Paint>, stroke: Option<(Paint, f64)>) {
    let cmds = path_points(data);
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let (mut cx, mut cy) = (0.0, 0.0);
    for (c, v) in &cmds {
        let mut at = |x: f64, y: f64| {
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
        };
        match c {
            'M' | 'L' if v.len() >= 2 => {
                cx = v[0];
                cy = v[1];
                at(cx, cy);
                if *c == 'M' { cr.move_to(cx, cy) } else { cr.line_to(cx, cy) }
            }
            'H' if !v.is_empty() => {
                cx = v[0];
                at(cx, cy);
                cr.line_to(cx, cy);
            }
            'V' if !v.is_empty() => {
                cy = v[0];
                at(cx, cy);
                cr.line_to(cx, cy);
            }
            'C' if v.len() >= 6 => {
                for k in 0..3 {
                    at(v[k * 2], v[k * 2 + 1]);
                }
                cr.curve_to(v[0], v[1], v[2], v[3], v[4], v[5]);
                cx = v[4];
                cy = v[5];
            }
            'Z' => cr.close_path(),
            _ => {}
        }
    }
    let bounds = (minx, miny, (maxx - minx).max(0.001), (maxy - miny).max(0.001));
    if let Some(stroke_pair) = stroke.as_ref() {
        cr.set_line_cap(cairo::LineCap::Round);
        let _ = stroke_pair;
    }
    paint_path(cr, bounds, fill.as_ref(), stroke.as_ref().map(|(p, t)| (p, *t)));
}

/// A 64 x 64 picture drawn by `draw`, shown at `size` pixels, with a soft shadow under it.
fn picture(size: i32, draw: impl Fn(&cairo::Context) + 'static) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_halign(gtk::Align::Start);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        let s = w.min(h) as f64 / 64.0;
        cr.scale(s, s);
        draw(cr);
    });
    area
}

// ---------- processor ----------
pub fn cpu(size: i32) -> gtk::DrawingArea {
    picture(size, |cr| {
        rect(cr, 6.0, 6.0, 52.0, 52.0, 5.0, down(&[(0.0, "#3B8C63"), (1.0, "#1F5E40")]), Some((solid("#12402B"), 1.0)));
        for i in 0..9 {
            let p = 11.0 + i as f64 * 5.2;
            for (x, y) in [(p, 7.6), (p, 53.8), (7.6, p), (53.8, p)] {
                rect(cr, x, y, 2.6, 2.6, 0.6, solid("#E9C46A"), None);
            }
        }
        rect(cr, 13.0, 13.0, 38.0, 38.0, 3.5, diag(&[(0.0, "#FBFBFD"), (0.45, "#B5BAC3"), (1.0, "#E7E9EE")]), Some((solid("#6F7580"), 0.8)));
        rect(cr, 15.5, 15.5, 33.0, 33.0, 2.2, diag(&[(0.0, "#E4E7EC"), (0.5, "#C6CAD2"), (1.0, "#F3F4F7")]), Some((alpha("#FFFFFF", 0.7), 0.8)));
        rect(cr, 21.0, 24.0, 22.0, 1.8, 0.9, alpha("#6C727C", 0.55), None);
        rect(cr, 21.0, 29.0, 16.0, 1.8, 0.9, alpha("#6C727C", 0.45), None);
        rect(cr, 21.0, 34.0, 20.0, 1.8, 0.9, alpha("#6C727C", 0.45), None);
        shape(cr, "M10,10 L17,10 L10,17 Z", Some(solid("#F4D58D")), None);
    })
}

// ---------- memory ----------
pub fn ram(size: i32) -> gtk::DrawingArea {
    picture(size, |cr| {
        rect(cr, 2.5, 19.0, 59.0, 25.0, 2.0, down(&[(0.0, "#33A06B"), (1.0, "#1A7048")]), Some((solid("#0F4A2F"), 0.9)));
        rect(cr, 2.5, 19.0, 59.0, 3.0, 2.0, alpha("#FFFFFF", 0.22), None);
        for i in 0..26 {
            let x = 4.2 + i as f64 * 2.2;
            if x > 29.2 && x < 33.4 {
                continue;
            }
            rect(cr, x, 38.4, 1.4, 5.2, 0.3, down(&[(0.0, "#F7DD94"), (1.0, "#C9972E")]), None);
        }
        for i in 0..6 {
            let x = 6.0 + i as f64 * 9.1 + if i >= 3 { 1.6 } else { 0.0 };
            rect(cr, x, 23.2, 7.6, 11.2, 1.0, down(&[(0.0, "#474A52"), (1.0, "#16171B")]), Some((solid("#0B0B0D"), 0.5)));
            rect(cr, x + 0.9, 24.1, 5.8, 1.4, 0.5, alpha("#FFFFFF", 0.18), None);
            circle(cr, x + 1.7, 32.8, 0.5, alpha("#FFFFFF", 0.35), None);
        }
        rect(cr, 58.0, 24.0, 2.0, 4.0, 0.4, alpha("#D9D4C7", 0.9), None);
        rect(cr, 58.0, 30.0, 2.0, 2.0, 0.4, alpha("#D9D4C7", 0.7), None);
    })
}

// ---------- graphics card ----------
pub fn gpu(size: i32) -> gtk::DrawingArea {
    picture(size, |cr| {
        rect(cr, 1.5, 13.0, 5.0, 30.0, 1.0, across(&[(0.0, "#F1F2F5"), (1.0, "#A7ACB4")]), Some((solid("#6A6F78"), 0.7)));
        rect(cr, 2.8, 17.0, 2.4, 3.0, 0.4, solid("#2A2C31"), None);
        rect(cr, 2.8, 24.0, 2.4, 3.0, 0.4, solid("#2A2C31"), None);
        for i in 0..13 {
            rect(cr, 13.0 + i as f64 * 2.5, 46.0, 1.5, 6.0, 0.3, down(&[(0.0, "#F7DD94"), (1.0, "#C9972E")]), None);
        }
        rect(cr, 6.0, 13.0, 56.0, 33.0, 3.5, down(&[(0.0, "#4B4F59"), (0.5, "#2D3037"), (1.0, "#1B1D22")]), Some((solid("#0E0F12"), 0.9)));
        rect(cr, 8.0, 14.2, 52.0, 2.2, 1.1, alpha("#FFFFFF", 0.2), None);
        rect(cr, 8.0, 42.0, 52.0, 2.2, 1.1, solid("#E5483C"), None);
        for cx in [22.5, 46.5] {
            circle(cr, cx, 29.0, 11.5, Paint::Radial(0.5, 0.5, 0.7, &[(0.0, "#15171A"), (1.0, "#050506")]), Some((solid("#5C606A"), 1.2)));
            for b in 0..9 {
                let _ = cr.save();
                cr.translate(cx, 29.0);
                cr.rotate((b as f64 * 40.0).to_radians());
                shape(cr, "M0,0 C4,-3 9,-5 10,-9.5 C6.6,-8.6 2.4,-6 0,0 Z", Some(diag(&[(0.0, "#9EA3AE"), (1.0, "#3A3D45")])), None);
                let _ = cr.restore();
            }
            circle(cr, cx, 29.0, 3.6, Paint::Radial(0.5, 0.5, 0.7, &[(0.0, "#4A4E58"), (1.0, "#16171A")]), Some((solid("#6C707A"), 0.6)));
            circle(cr, cx, 29.0, 1.2, alpha("#C9CDD6", 0.9), None);
        }
    })
}

// ---------- storage ----------
pub fn hard_disk(size: i32) -> gtk::DrawingArea {
    picture(size, |cr| {
        rect(cr, 3.0, 12.0, 58.0, 40.0, 4.0, diag(&[(0.0, "#F2F3F6"), (0.5, "#B7BCC5"), (1.0, "#E2E4E9")]), Some((solid("#6C727C"), 1.0)));
        rect(cr, 6.5, 15.5, 51.0, 33.0, 2.6, down(&[(0.0, "#34373E"), (1.0, "#1B1D22")]), Some((solid("#0C0D0F"), 0.8)));
        for (x, y) in [(4.6, 13.6), (57.4, 13.6), (4.6, 48.4), (57.4, 48.4)] {
            circle(cr, x, y, 1.15, Paint::Radial(0.5, 0.5, 0.7, &[(0.0, "#E9EBF0"), (1.0, "#7B808A")]), None);
        }
        circle(cr, 27.0, 32.0, 14.5, Paint::Radial(0.5, 0.5, 0.75, &[(0.0, "#F7F8FA"), (0.35, "#C5C9D1"), (0.7, "#8C919B"), (1.0, "#E1E3E8")]), Some((solid("#5E636D"), 0.9)));
        circle(cr, 27.0, 32.0, 9.6, Paint::Radial(0.5, 0.5, 0.7, &[(0.0, "#E8EAEE"), (1.0, "#A2A7B0")]), Some((alpha("#FFFFFF", 0.35), 0.6)));
        circle(cr, 27.0, 32.0, 3.5, Paint::Radial(0.5, 0.5, 0.7, &[(0.0, "#7C818B"), (1.0, "#2B2D33")]), Some((solid("#C9CDD6"), 0.7)));
        circle(cr, 27.0, 32.0, 1.1, solid("#E7E9EE"), None);
        shape(cr, "M51,21.5 L36,31 L37.8,33.4 L53,24 Z", Some(diag(&[(0.0, "#E9EBEF"), (1.0, "#8D929C")])), Some((solid("#4C5059"), 0.5)));
        circle(cr, 52.2, 22.6, 2.8, Paint::Radial(0.5, 0.5, 0.7, &[(0.0, "#E9EBEF"), (1.0, "#6E737D")]), Some((solid("#33363D"), 0.5)));
        rect(cr, 9.5, 44.0, 7.0, 2.0, 1.0, solid("#4EC27A"), None);
    })
}

pub fn ssd(size: i32, nvme: bool) -> gtk::DrawingArea {
    picture(size, move |cr| {
        if nvme {
            rect(cr, 3.0, 22.0, 58.0, 20.0, 2.0, down(&[(0.0, "#3B4049"), (1.0, "#1F2227")]), Some((solid("#0C0D0F"), 0.9)));
            for i in 0..8 {
                let y = 24.2 + i as f64 * 2.1 + if i >= 5 { 1.8 } else { 0.0 };
                rect(cr, 3.6, y, 6.0, 1.3, 0.3, across(&[(0.0, "#C9972E"), (1.0, "#F7DD94")]), None);
            }
            rect(cr, 15.0, 25.0, 12.0, 14.0, 1.2, down(&[(0.0, "#D9DCE2"), (1.0, "#8D929C")]), Some((solid("#4C5059"), 0.6)));
            rect(cr, 29.0, 25.0, 12.0, 14.0, 1.2, down(&[(0.0, "#D9DCE2"), (1.0, "#8D929C")]), Some((solid("#4C5059"), 0.6)));
            rect(cr, 43.0, 27.0, 9.0, 10.0, 1.0, down(&[(0.0, "#4A4E58"), (1.0, "#16171A")]), Some((solid("#0B0B0D"), 0.5)));
            circle(cr, 58.2, 32.0, 1.8, solid("#12141A"), Some((solid("#C9CDD6"), 0.8)));
            return;
        }
        rect(cr, 5.0, 12.0, 54.0, 38.0, 4.0, diag(&[(0.0, "#5A5F69"), (0.5, "#2F3238"), (1.0, "#464B54")]), Some((solid("#0F1013"), 1.0)));
        rect(cr, 7.0, 13.4, 50.0, 3.0, 1.5, alpha("#FFFFFF", 0.2), None);
        rect(cr, 12.0, 20.0, 30.0, 18.0, 2.0, down(&[(0.0, "#F4F5F8"), (1.0, "#C9CCD3")]), Some((solid("#8C919B"), 0.6)));
        rect(cr, 15.0, 24.0, 18.0, 2.6, 1.3, solid("#E5483C"), None);
        rect(cr, 15.0, 29.5, 24.0, 1.8, 0.9, alpha("#5C616B", 0.7), None);
        rect(cr, 15.0, 33.0, 14.0, 1.8, 0.9, alpha("#5C616B", 0.5), None);
        rect(cr, 46.0, 40.0, 11.0, 7.0, 1.0, solid("#16171B"), Some((solid("#0B0B0D"), 0.5)));
        for i in 0..5 {
            rect(cr, 47.3 + i as f64 * 1.9, 43.0, 1.1, 3.0, 0.3, solid("#E9C46A"), None);
        }
    })
}

// ---------- battery ----------
pub fn battery(size: i32, percent: u32, charging: bool) -> gtk::DrawingArea {
    picture(size, move |cr| {
        let percent = percent.min(100);
        rect(cr, 57.0, 24.0, 5.0, 16.0, 2.0, down(&[(0.0, "#F2F3F6"), (1.0, "#8D929C")]), Some((solid("#5C616B"), 0.7)));
        rect(cr, 2.0, 14.0, 56.0, 36.0, 7.0, down(&[(0.0, "#F7F8FA"), (0.5, "#C9CDD5"), (1.0, "#9EA3AD")]), Some((solid("#5C616B"), 1.0)));
        rect(cr, 5.5, 17.5, 49.0, 29.0, 4.5, down(&[(0.0, "#2A2D33"), (1.0, "#16171B")]), Some((solid("#0B0B0D"), 0.6)));
        let width = 49.0 * percent as f64 / 100.0 - 3.0;
        if percent > 0 && width > 2.0 {
            let (top, mid, bottom) = if percent <= 20 {
                ("#FF7A6E", "#E5483C", "#A8281F")
            } else if percent <= 40 {
                ("#FFC165", "#F2A12B", "#B8700F")
            } else {
                ("#6BE08C", "#34C759", "#1E8E3E")
            };
            rect(cr, 7.0, 19.0, width, 26.0, 3.0, down(&[(0.0, top), (0.45, mid), (1.0, bottom)]), None);
            rect(cr, 8.2, 19.8, (width - 2.4).max(0.0), 7.0, 2.4, alpha("#FFFFFF", 0.32), None);
        }
        if charging {
            shape(cr, "M33.5,17 L22,34 H29.5 L26.5,48 L40,28.5 H32 Z", Some(down(&[(0.0, "#FFFFFF"), (1.0, "#E7E9EE")])), Some((alpha("#16171B", 0.75), 1.1)));
        }
    })
}

// ---------- wireless ----------
pub fn wifi(size: i32, on: bool) -> gtk::DrawingArea {
    picture(size, move |cr| {
        let wave = if on { "#2F7BFF" } else { "#8B919C" };
        for r in [5.5f64, 10.5, 15.5] {
            let d = r * 0.7071;
            let (r_, g_, b_, a_) = rgba(wave, 1.0);
            cr.set_source_rgba(r_, g_, b_, a_);
            cr.set_line_width(2.6);
            cr.set_line_cap(cairo::LineCap::Round);
            cr.new_path();
            // An arc of `r` from the lower left to the lower right of the circle around (32, 27 + d..).
            let centre_y = 27.0 - d + d; // the arc's ends are at y = 27 - d
            let _ = centre_y;
            let (x0, y0) = (32.0 - d, 27.0 - d);
            let cy = y0 + d; // circle centre, d below the ends
            let a0 = (y0 - cy).atan2(x0 - 32.0);
            let a1 = (y0 - cy).atan2(32.0 + d - 32.0);
            cr.arc(32.0, cy, r, a0, a1);
            let _ = cr.stroke();
        }
        circle(cr, 32.0, 27.0, 1.9, solid(wave), None);
        for x in [11.5, 50.5] {
            rect(cr, x - 2.2, 5.0, 4.4, 30.0, 2.2, across(&[(0.0, "#2A2C31"), (0.4, "#5B606B"), (1.0, "#1B1D22")]), Some((solid("#0B0B0D"), 0.5)));
            rect(cr, x - 1.2, 6.5, 1.2, 14.0, 0.6, alpha("#FFFFFF", 0.28), None);
            circle(cr, x, 36.0, 3.2, Paint::Radial(0.5, 0.5, 0.7, &[(0.0, "#7C818B"), (1.0, "#2B2D33")]), Some((solid("#0B0B0D"), 0.5)));
        }
        rect(cr, 11.0, 52.0, 8.0, 3.0, 1.0, solid("#16171B"), None);
        rect(cr, 45.0, 52.0, 8.0, 3.0, 1.0, solid("#16171B"), None);
        rect(cr, 5.0, 34.0, 54.0, 20.0, 6.0, down(&[(0.0, "#FFFFFF"), (0.55, "#DDE0E6"), (1.0, "#A9AEB8")]), Some((solid("#6C727C"), 0.9)));
        rect(cr, 8.0, 35.2, 48.0, 4.0, 3.0, alpha("#FFFFFF", 0.7), None);
        rect(cr, 10.0, 42.0, 44.0, 8.0, 3.0, down(&[(0.0, "#2E3138"), (1.0, "#16171B")]), Some((solid("#0B0B0D"), 0.5)));
        let leds = if on { ["#43D17A", "#43D17A", "#4DA2FF", "#43D17A"] } else { ["#4B4F58"; 4] };
        for (i, led) in leds.iter().enumerate() {
            circle(cr, 17.0 + i as f64 * 7.0, 46.0, 1.9, solid(led), None);
            if on {
                circle(cr, 17.0 + i as f64 * 7.0 - 0.5, 45.4, 0.6, alpha("#FFFFFF", 0.7), None);
            }
        }
    })
}

pub fn bluetooth(size: i32, on: bool) -> gtk::DrawingArea {
    picture(size, move |cr| {
        rect(cr, 2.0, 24.0, 17.0, 16.0, 1.5, down(&[(0.0, "#F6F7F9"), (0.5, "#B9BEC7"), (1.0, "#E4E6EB")]), Some((solid("#6C727C"), 0.9)));
        for (x, y) in [(5.5, 28.0), (11.5, 28.0), (5.5, 33.4), (11.5, 33.4)] {
            rect(cr, x, y, 4.5, 3.2, 0.5, solid("#1B1D22"), None);
        }
        rect(cr, 17.0, 19.0, 44.0, 26.0, 8.0, down(&[(0.0, "#4A4F59"), (0.5, "#2A2D33"), (1.0, "#16171B")]), Some((solid("#0B0B0D"), 1.0)));
        rect(cr, 20.0, 20.4, 38.0, 4.4, 3.0, alpha("#FFFFFF", 0.22), None);
        let (top, bottom) = if on { ("#6CB6FF", "#1F5BE0") } else { ("#B3B8C2", "#6A707B") };
        circle(cr, 43.0, 32.0, 9.6, Paint::Radial(0.5, 0.45, 0.8, &[(0.0, top), (1.0, bottom)]), Some((alpha("#0B1E4A", 0.6), 0.9)));
        cr.set_line_join(cairo::LineJoin::Round);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_width(1.9);
        cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
        for (i, (x, y)) in [(39.6, 28.6), (46.4, 35.2), (43.0, 38.4), (43.0, 25.6), (46.4, 28.8), (39.6, 35.4)].iter().enumerate() {
            if i == 0 { cr.move_to(*x, *y) } else { cr.line_to(*x, *y) }
        }
        let _ = cr.stroke();
        circle(cr, 56.0, 25.5, 1.4, solid(if on { "#4DA2FF" } else { "#5B606B" }), None);
    })
}

// ---------- display ----------
pub fn monitor(size: i32) -> gtk::DrawingArea {
    picture(size, |cr| {
        rect(cr, 24.0, 46.0, 16.0, 6.0, 1.0, across(&[(0.0, "#C9CDD5"), (0.5, "#F4F5F8"), (1.0, "#A7ACB5")]), None);
        rect(cr, 15.0, 52.0, 34.0, 4.0, 2.0, down(&[(0.0, "#F4F5F8"), (1.0, "#8D929C")]), Some((solid("#5C616B"), 0.6)));
        rect(cr, 4.0, 8.0, 56.0, 40.0, 4.0, down(&[(0.0, "#3A3D44"), (1.0, "#16171B")]), Some((solid("#0B0B0D"), 1.0)));
        rect(cr, 7.0, 11.0, 50.0, 31.0, 1.5, diag(&[(0.0, "#4FA3FF"), (0.5, "#7B5CFF"), (1.0, "#FF7AB6")]), None);
        shape(cr, "M7,11 L33,11 L7,34 Z", Some(alpha("#FFFFFF", 0.14)), None);
        circle(cr, 32.0, 45.0, 0.8, alpha("#9EA3AE", 0.9), None);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_parse_with_their_opacity() {
        assert_eq!(rgba("#FF8000", 0.5), (1.0, 128.0 / 255.0, 0.0, 0.5));
    }

    #[test]
    fn path_data_splits_into_commands_and_numbers() {
        let cmds = path_points("M0,0 C4,-3 9,-5 10,-9.5 Z");
        assert_eq!(cmds.len(), 3);
        assert_eq!(cmds[0], ('M', vec![0.0, 0.0]));
        assert_eq!(cmds[1], ('C', vec![4.0, -3.0, 9.0, -5.0, 10.0, -9.5]));
        assert_eq!(cmds[2].0, 'Z');
        let bolt = path_points("M33.5,17 L22,34 H29.5 L26.5,48 L40,28.5 H32 Z");
        assert_eq!(bolt.iter().filter(|(c, _)| *c == 'H').count(), 2);
    }
}
