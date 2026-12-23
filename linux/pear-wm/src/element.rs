//! A window as the compositor sees it: the client's surface plus, when the client agreed to
//! server-side decoration, a title bar with traffic lights drawn above it.

use std::{cell::RefCell, time::Duration};

use smithay::{
    backend::renderer::{
        element::{AsRenderElements, Kind, memory::MemoryRenderBufferRenderElement, surface::WaylandSurfaceRenderElement},
        gles::GlesRenderer,
    },
    desktop::{Window, WindowSurfaceType, space::SpaceElement},
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    render_elements,
    utils::{IsAlive, Logical, Physical, Point, Rectangle, Scale, Size},
    wayland::{
        compositor::{SurfaceData, with_states},
        shell::xdg::{ToplevelSurface, XdgToplevelSurfaceData},
    },
};

use crate::deco::{DecoState, TITLE_H};

#[derive(Debug, Clone, PartialEq)]
pub struct WindowElement(pub Window);

render_elements!(
    pub WindowRenderElement<=GlesRenderer>;
    Window=WaylandSurfaceRenderElement<GlesRenderer>,
    Rounded=crate::round::RoundedSurface,
    Decoration=MemoryRenderBufferRenderElement<GlesRenderer>,
);

impl WindowElement {
    fn deco(&self) -> std::cell::RefMut<'_, DecoState> {
        let data = self.0.user_data();
        data.insert_if_missing(|| RefCell::new(DecoState::new(crate::state::dark_theme())));
        data.get::<RefCell<DecoState>>().expect("inserted above").borrow_mut()
    }

    pub fn toplevel(&self) -> Option<&ToplevelSurface> {
        self.0.toplevel()
    }

    pub fn on_commit(&self) {
        self.0.on_commit();
    }

    /// Whether the compositor draws this window's title bar (the client accepted server-side decoration).
    pub fn is_ssd(&self) -> bool {
        self.0.toplevel().is_some_and(|t| t.with_pending_state(|s| s.decoration_mode) == Some(DecorationMode::ServerSide))
    }

    /// The client's own geometry (without the title bar).
    pub fn client_geometry(&self) -> Rectangle<i32, Logical> {
        SpaceElement::geometry(&self.0)
    }

    /// A small picture of the window's contents (its visible frame, without the title bar), as RGB bytes, for the
    /// Dock's hover previews. Every surface of the window is composed (apps such as Firefox draw into a child
    /// surface). Only surfaces that hand over their pixels through shared memory can be read this way.
    pub fn thumbnail(&self, max_w: usize, max_h: usize) -> Option<(usize, usize, Vec<u8>)> {
        use smithay::backend::renderer::utils::RendererSurfaceStateUserData;
        use smithay::reexports::wayland_server::protocol::wl_shm::Format;
        use smithay::wayland::compositor::{TraversalAction, with_surface_tree_downward};
        let frame = SpaceElement::geometry(&self.0);
        let surface = self.0.toplevel()?.wl_surface().clone();
        let (fw, fh) = (frame.size.w.max(1) as f64, frame.size.h.max(1) as f64);
        let scale = (fw / max_w as f64).max(fh / max_h as f64).max(1.0);
        let (ow, oh) = (((fw / scale) as usize).max(1), ((fh / scale) as usize).max(1));
        let mut rgb = vec![40u8; ow * oh * 3];
        let mut drew = false;

        with_surface_tree_downward(
            &surface,
            Point::<i32, Logical>::from((0, 0)),
            |_, states, parent| {
                let mut loc = *parent;
                let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else { return TraversalAction::SkipChildren };
                let state = data.lock().unwrap();
                let Some(view) = state.view() else { return TraversalAction::SkipChildren };
                loc += view.offset;
                if let Some(buffer) = state.buffer() {
                    let done = smithay::wayland::shm::with_buffer_contents(buffer, |ptr, len, bd| {
                        if !matches!(bd.format, Format::Argb8888 | Format::Xrgb8888) {
                            return false;
                        }
                        let has_alpha = bd.format == Format::Argb8888;
                        let (bw, bh, stride, offset) = (bd.width as i64, bd.height as i64, bd.stride as i64, bd.offset as i64);
                        let (dw, dh) = (view.dst.w.max(1) as f64, view.dst.h.max(1) as f64);
                        for oy in 0..oh {
                            for ox in 0..ow {
                                // Where this thumbnail pixel is in the surface, then in the buffer.
                                let lx = frame.loc.x as f64 + (ox as f64 + 0.5) * scale - loc.x as f64;
                                let ly = frame.loc.y as f64 + (oy as f64 + 0.5) * scale - loc.y as f64;
                                if lx < 0.0 || ly < 0.0 || lx >= dw || ly >= dh {
                                    continue;
                                }
                                let (bx, by) = (((lx * bw as f64 / dw) as i64).min(bw - 1), ((ly * bh as f64 / dh) as i64).min(bh - 1));
                                let at = offset + by * stride + bx * 4;
                                if at < 0 || at as usize + 3 >= len {
                                    continue;
                                }
                                // SAFETY: `at + 3 < len`, inside the pool this buffer lives in.
                                let px = unsafe { std::slice::from_raw_parts(ptr.add(at as usize), 4) };
                                let a = if has_alpha { px[3] as u32 } else { 255 };
                                if a == 0 {
                                    continue;
                                }
                                let out = &mut rgb[(oy * ow + ox) * 3..(oy * ow + ox) * 3 + 3];
                                // Colours are premultiplied: source + what shows through.
                                for (o, c) in out.iter_mut().zip([px[2], px[1], px[0]]) {
                                    *o = (c as u32 + *o as u32 * (255 - a) / 255).min(255) as u8;
                                }
                            }
                        }
                        true
                    });
                    drew |= done.unwrap_or(false);
                }
                TraversalAction::DoChildren(loc)
            },
            |_, _, _| {},
            |_, _, _| true,
        );
        drew.then_some((ow, oh, rgb))
    }

    /// A point given relative to the window's surface origin, as relative to the title bar's top left corner.
    /// They differ when the client draws a margin of its own (a shadow, as Firefox does) around the window.
    pub fn bar_local(&self, point: Point<f64, Logical>) -> Point<f64, Logical> {
        point - SpaceElement::geometry(&self.0).loc.to_f64()
    }

    pub fn surface_under(&self, location: Point<f64, Logical>, kind: WindowSurfaceType) -> Option<(WlSurface, Point<i32, Logical>)> {
        if self.is_ssd() {
            let g = SpaceElement::geometry(&self.0);
            if location.y < (g.loc.y + TITLE_H) as f64 {
                return None;
            }
            let offset = Point::from((0, TITLE_H));
            return self.0.surface_under(location - offset.to_f64(), kind).map(|(s, p)| (s, p + offset));
        }
        self.0.surface_under(location, kind)
    }

    pub fn send_frame<T, F>(&self, output: &Output, time: T, throttle: Option<Duration>, primary_scan_out_output: F)
    where
        T: Into<Duration>,
        F: FnMut(&WlSurface, &SurfaceData) -> Option<Output> + Copy,
    {
        self.0.send_frame(output, time, throttle, primary_scan_out_output);
    }

    pub fn set_activated(&self, activated: bool) {
        self.0.set_activated(activated);
        self.deco().set_focused(activated);
    }

    pub fn close(&self) {
        if let Some(t) = self.0.toplevel() {
            t.send_close();
        }
    }

    /// Copies the window's current title into the title bar. Returns whether it changed.
    pub fn sync_title(&self) -> bool {
        let Some(top) = self.0.toplevel() else { return false };
        let title = with_states(top.wl_surface(), |states| {
            states.data_map.get::<XdgToplevelSurfaceData>().and_then(|d| d.lock().unwrap().title.clone())
        })
        .unwrap_or_default();
        self.deco().set_title(title)
    }

    /// Shows or hides the glyphs on the traffic lights. Returns whether that changed.
    pub fn set_lights_hover(&self, hover: bool) -> bool {
        self.deco().set_hover(hover)
    }

    /// Draw the title bar again (the lights moved to the other side).
    pub fn redraw_bar(&self) {
        self.deco().mark_dirty();
    }

    pub fn set_dark(&self, dark: bool) -> bool {
        self.deco().set_dark(dark)
    }

    /// Where the window was before it was zoomed, if it is zoomed now.
    pub fn restore_point(&self) -> Option<(Point<i32, Logical>, Size<i32, Logical>)> {
        self.deco().restore
    }

    pub fn set_restore_point(&self, restore: Option<(Point<i32, Logical>, Size<i32, Logical>)>) {
        self.deco().restore = restore;
    }
}

impl IsAlive for WindowElement {
    fn alive(&self) -> bool {
        self.0.alive()
    }
}

impl SpaceElement for WindowElement {
    fn geometry(&self) -> Rectangle<i32, Logical> {
        let mut g = SpaceElement::geometry(&self.0);
        if self.is_ssd() {
            g.size.h += TITLE_H;
        }
        g
    }

    fn bbox(&self) -> Rectangle<i32, Logical> {
        let mut b = SpaceElement::bbox(&self.0);
        if self.is_ssd() {
            b.size.h += TITLE_H;
        }
        b
    }

    fn is_in_input_region(&self, point: &Point<f64, Logical>) -> bool {
        if self.is_ssd() {
            let g = SpaceElement::geometry(&self.0);
            if point.y < (g.loc.y + TITLE_H) as f64 {
                return point.y >= g.loc.y as f64 && point.x >= g.loc.x as f64 && point.x < (g.loc.x + g.size.w) as f64;
            }
            return SpaceElement::is_in_input_region(&self.0, &(*point - Point::from((0.0, TITLE_H as f64))));
        }
        SpaceElement::is_in_input_region(&self.0, point)
    }

    fn z_index(&self) -> u8 {
        SpaceElement::z_index(&self.0)
    }

    fn set_activate(&self, activated: bool) {
        SpaceElement::set_activate(&self.0, activated);
        self.deco().set_focused(activated);
    }

    fn output_enter(&self, output: &Output, overlap: Rectangle<i32, Logical>) {
        SpaceElement::output_enter(&self.0, output, overlap);
    }

    fn output_leave(&self, output: &Output) {
        SpaceElement::output_leave(&self.0, output);
    }

    fn refresh(&self) {
        SpaceElement::refresh(&self.0);
    }
}

impl AsRenderElements<GlesRenderer> for WindowElement {
    type RenderElement = WindowRenderElement;

    fn render_elements<C: From<Self::RenderElement>>(
        &self,
        renderer: &mut GlesRenderer,
        location: Point<i32, Physical>,
        scale: Scale<f64>,
        alpha: f32,
    ) -> Vec<C> {
        type Plain = WaylandSurfaceRenderElement<GlesRenderer>;
        let has_surface = !SpaceElement::bbox(&self.0).is_empty();
        if !(self.is_ssd() && has_surface) {
            return AsRenderElements::<GlesRenderer>::render_elements::<Plain>(&self.0, renderer, location, scale, alpha)
                .into_iter()
                .map(|e| C::from(WindowRenderElement::Window(e)))
                .collect();
        }

        let mut out: Vec<WindowRenderElement> = Vec::new();
        let inner = SpaceElement::geometry(&self.0);
        // A zoomed (maximized) window fills its space: square corners all round.
        // Only a window that really fills the area is square; a snapped one keeps its rounded corners.
        let zoomed = self.restore_point().is_some() && self.0.toplevel().is_some_and(|t| t.with_pending_state(|s| s.states.contains(xdg_toplevel::State::Maximized) || s.states.contains(xdg_toplevel::State::Fullscreen)));

        // The title bar.
        let width = inner.size.w;
        let bar_at = Point::<f64, Physical>::from((
            location.x as f64 + (inner.loc.x as f64 * scale.x).round(),
            location.y as f64 + (inner.loc.y as f64 * scale.y).round(),
        ));
        {
            let mut deco = self.deco();
            deco.set_square(zoomed);
            let buffer = deco.buffer(width);
            if let Ok(bar) = MemoryRenderBufferRenderElement::from_buffer(renderer, bar_at, buffer, Some(alpha), None, None, Kind::Unspecified) {
                out.push(WindowRenderElement::Decoration(bar));
            }
        }

        // The client's surface, below it, with its bottom corners rounded unless the window is zoomed.
        let below = Point::from((location.x, location.y + (scale.y * TITLE_H as f64).round() as i32));
        let surfaces = AsRenderElements::<GlesRenderer>::render_elements::<Plain>(&self.0, renderer, below, scale, alpha);
        let program = if zoomed { None } else { crate::round::program(renderer) };
        match program {
            Some(program) => {
                let window = Rectangle::<i32, Physical>::new(
                    (bar_at.x.round() as i32, bar_at.y.round() as i32).into(),
                    (((inner.size.w as f64) * scale.x).round() as i32, (((inner.size.h + TITLE_H) as f64) * scale.y).round() as i32).into(),
                );
                let radius = (crate::deco::CORNER * scale.y) as f32;
                out.extend(surfaces.into_iter().map(|e| WindowRenderElement::Rounded(crate::round::RoundedSurface::new(e, program.clone(), window, radius))));
            }
            None => out.extend(surfaces.into_iter().map(WindowRenderElement::Window)),
        }
        out.into_iter().map(C::from).collect()
    }
}
