//! Server-side window decoration: the title bar with macOS-style traffic lights.
//!
//! The bar is drawn into a small memory buffer with Cairo and shown as a render element above
//! each window. It is redrawn only when something it shows changes (title, focus, hover over the
//! lights, width, theme).

use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface};
use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::{Buffer, Logical, Point, Rectangle, Size, Transform},
};

/// Height of the title bar in logical pixels.
pub const TITLE_H: i32 = 28;

pub const CORNER: f64 = 10.0;
const LIGHT_DIAMETER: f64 = 12.0;
const LIGHT_FIRST_X: f64 = 14.0; // centre of the first light
const LIGHT_STEP: f64 = 20.0;
const LIGHT_HIT: f64 = 9.0; // click radius

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Light {
    Close,
    Minimize,
    Zoom,
}

const LIGHTS: [Light; 3] = [Light::Close, Light::Minimize, Light::Zoom];

thread_local! {
    static RIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the lights are on the right of the title bar (Settings, Desktop & Stage, Window buttons).
pub fn lights_right() -> bool {
    RIGHT.with(|r| r.get())
}

pub fn set_lights_right(right: bool) {
    RIGHT.with(|r| r.set(right));
}

/// Centre of light `i` (close, minimize, zoom) in a bar `width` wide. On the right the order reads minimize, zoom, close.
fn light_center(i: usize, width: f64) -> (f64, f64) {
    let y = TITLE_H as f64 / 2.0;
    if lights_right() {
        let from_right = [0.0, 2.0, 1.0][i];
        (width - LIGHT_FIRST_X - LIGHT_STEP * from_right, y)
    } else {
        (LIGHT_FIRST_X + LIGHT_STEP * i as f64, y)
    }
}

/// Which traffic light is at (x, y) in title-bar coordinates, if any.
pub fn light_at(x: f64, y: f64, width: f64) -> Option<Light> {
    LIGHTS.iter().enumerate().find_map(|(i, light)| {
        let (cx, cy) = light_center(i, width);
        ((x - cx).hypot(y - cy) <= LIGHT_HIT).then_some(*light)
    })
}

/// Whether (x, y) is over the group of lights, which shows their glyphs on hover.
pub fn over_lights(x: f64, y: f64, width: f64) -> bool {
    let xs = [light_center(0, width).0, light_center(1, width).0, light_center(2, width).0];
    let lo = xs.iter().cloned().fold(f64::MAX, f64::min) - LIGHT_HIT - 4.0;
    let hi = xs.iter().cloned().fold(f64::MIN, f64::max) + LIGHT_HIT + 4.0;
    (0.0..TITLE_H as f64).contains(&y) && (lo..hi).contains(&x)
}

/// Everything the title bar depends on, kept with the window.
pub struct DecoState {
    title: String,
    focused: bool,
    hover: bool,
    dark: bool,
    width: i32,
    dirty: bool,
    buffer: Option<MemoryRenderBuffer>,
    /// Where the window was (and how big) before it was zoomed, while it is zoomed.
    pub restore: Option<(Point<i32, Logical>, Size<i32, Logical>)>,
    /// A zoomed (maximized) window has square corners.
    square: bool,
}

impl DecoState {
    pub fn new(dark: bool) -> Self {
        DecoState { title: String::new(), focused: false, hover: false, dark, width: 0, dirty: true, buffer: None, restore: None, square: false }
    }

    /// Each setter returns whether anything changed.
    pub fn set_title(&mut self, title: String) -> bool {
        let changed = self.title != title;
        if changed {
            self.title = title;
            self.dirty = true;
        }
        changed
    }

    pub fn set_focused(&mut self, focused: bool) -> bool {
        let changed = self.focused != focused;
        self.focused = focused;
        self.dirty |= changed;
        changed
    }

    pub fn set_hover(&mut self, hover: bool) -> bool {
        let changed = self.hover != hover;
        self.hover = hover;
        self.dirty |= changed;
        changed
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn set_square(&mut self, square: bool) -> bool {
        let changed = self.square != square;
        self.square = square;
        self.dirty |= changed;
        changed
    }

    pub fn set_dark(&mut self, dark: bool) -> bool {
        let changed = self.dark != dark;
        self.dark = dark;
        self.dirty |= changed;
        changed
    }

    /// The bar's pixels for a window `width` logical pixels wide, redrawn if needed.
    pub fn buffer(&mut self, width: i32) -> &MemoryRenderBuffer {
        let width = width.max(1);
        if self.buffer.is_none() || self.width != width {
            self.buffer = Some(MemoryRenderBuffer::new(Fourcc::Argb8888, (width, TITLE_H), 1, Transform::Normal, None));
            self.width = width;
            self.dirty = true;
        }
        if self.dirty {
            self.dirty = false;
            self.redraw();
        }
        self.buffer.as_ref().expect("buffer created above")
    }

    fn redraw(&mut self) {
        let (width, height) = (self.width, TITLE_H);
        let Ok(mut surface) = ImageSurface::create(Format::ARgb32, width, height) else { return };
        if let Ok(cr) = Context::new(&surface) {
            self.paint(&cr, width as f64);
        }
        surface.flush();
        let Ok(data) = surface.data() else { return };
        let Some(buffer) = self.buffer.as_mut() else { return };
        let mut ctx = buffer.render();
        let damage = Rectangle::<i32, Buffer>::from_size((width, height).into());
        // Cairo's ARGB32 (premultiplied, native endian) is exactly Argb8888.
        let _ = ctx.draw(|mem| {
            let n = mem.len().min(data.len());
            mem[..n].copy_from_slice(&data[..n]);
            Ok::<_, ()>(vec![damage])
        });
    }

    fn paint(&self, cr: &Context, w: f64) {
        let h = TITLE_H as f64;
        let (text, bg_top, bg_bottom, line) = if self.dark {
            ((0.96, 0.96, 0.97), if self.focused { (0.200, 0.200, 0.216) } else { (0.157, 0.157, 0.169) }, if self.focused { (0.169, 0.169, 0.184) } else { (0.141, 0.141, 0.153) }, (1.0, 1.0, 1.0, 0.10))
        } else {
            ((0.11, 0.11, 0.12), if self.focused { (0.925, 0.925, 0.937) } else { (0.953, 0.953, 0.961) }, if self.focused { (0.882, 0.882, 0.898) } else { (0.929, 0.929, 0.941) }, (0.0, 0.0, 0.0, 0.14))
        };

        // Bar with rounded top corners.
        use std::f64::consts::{FRAC_PI_2, PI};
        cr.new_sub_path();
        let corner = if self.square { 0.0 } else { CORNER };
        cr.arc(w - corner, corner, corner, -FRAC_PI_2, 0.0);
        cr.line_to(w, h);
        cr.line_to(0.0, h);
        cr.arc(corner, corner, corner, PI, 3.0 * FRAC_PI_2);
        cr.close_path();
        let gradient = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
        gradient.add_color_stop_rgb(0.0, bg_top.0, bg_top.1, bg_top.2);
        gradient.add_color_stop_rgb(1.0, bg_bottom.0, bg_bottom.1, bg_bottom.2);
        let _ = cr.set_source(&gradient);
        let _ = cr.fill();

        // Hairline under the bar.
        cr.set_source_rgba(line.0, line.1, line.2, line.3);
        cr.rectangle(0.0, h - 1.0, w, 1.0);
        let _ = cr.fill();

        // Traffic lights: coloured while the window is focused or the pointer is over them.
        let coloured = self.focused || self.hover;
        let palette = [(1.0, 0.373, 0.341), (0.996, 0.737, 0.180), (0.157, 0.784, 0.251)];
        let inactive = if self.dark { (0.33, 0.33, 0.345) } else { (0.78, 0.78, 0.795) };
        for (i, light) in LIGHTS.iter().enumerate() {
            let (cx, cy) = light_center(i, w);
            let fill = if coloured { palette[i] } else { inactive };
            cr.arc(cx, cy, LIGHT_DIAMETER / 2.0, 0.0, 2.0 * PI);
            cr.set_source_rgb(fill.0, fill.1, fill.2);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.18);
            cr.set_line_width(0.6);
            let _ = cr.stroke();

            if self.hover {
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.55);
                cr.set_line_width(1.3);
                cr.set_line_cap(cairo::LineCap::Round);
                let r = 2.6;
                match light {
                    Light::Close => {
                        cr.move_to(cx - r, cy - r);
                        cr.line_to(cx + r, cy + r);
                        cr.move_to(cx + r, cy - r);
                        cr.line_to(cx - r, cy + r);
                    }
                    Light::Minimize => {
                        cr.move_to(cx - r - 0.4, cy);
                        cr.line_to(cx + r + 0.4, cy);
                    }
                    Light::Zoom => {
                        cr.move_to(cx - r - 0.4, cy);
                        cr.line_to(cx + r + 0.4, cy);
                        cr.move_to(cx, cy - r - 0.4);
                        cr.line_to(cx, cy + r + 0.4);
                    }
                }
                let _ = cr.stroke();
            }
        }

        // Title, centred between the lights and the right edge, shortened with "..." to fit.
        if !self.title.is_empty() {
            cr.select_font_face("Inter", FontSlant::Normal, FontWeight::Bold);
            cr.set_font_size(13.0);
            let alpha = if self.focused { 0.92 } else { 0.45 };
            cr.set_source_rgba(text.0, text.1, text.2, alpha);
            let room = (w - 2.0 * (LIGHT_FIRST_X + LIGHT_STEP * 2.0 + 24.0)).max(20.0);
            let fits = |t: &str| cr.text_extents(t).map(|e| e.width()).unwrap_or(0.0) <= room;
            let chars: Vec<char> = self.title.chars().collect();
            let shown = if fits(&self.title) {
                self.title.clone()
            } else {
                // The longest prefix that fits once "..." is added.
                (1..chars.len())
                    .rev()
                    .map(|n| format!("{}\u{2026}", chars[..n].iter().collect::<String>().trim_end()))
                    .find(|t| fits(t))
                    .unwrap_or_else(|| "\u{2026}".to_string())
            };
            if let Ok(ext) = cr.text_extents(&shown) {
                cr.move_to((w - ext.width()) / 2.0 - ext.x_bearing(), h / 2.0 + 4.6);
                let _ = cr.show_text(&shown);
            }
        }
    }
}
