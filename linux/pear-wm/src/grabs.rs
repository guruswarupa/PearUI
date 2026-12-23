//! Interactive window move / resize, driven by a pointer grab.

const BTN_LEFT: u32 = 0x110;
use smithay::{
    input::pointer::{
        AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
        GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent,
        GestureSwipeUpdateEvent, GrabStartData, MotionEvent, PointerGrab, PointerInnerHandle, RelativeMotionEvent,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Size},
};

use crate::{element::WindowElement, state::PearWm};

const MIN_SIZE: (i32, i32) = (160, 90);

pub enum GrabKind {
    Move { initial_location: Point<i32, Logical> },
    /// Resize from some edges: `edges` is (left, right, top, bottom). The edges not being dragged stay put.
    Resize { initial_size: Size<i32, Logical>, initial_location: Point<i32, Logical>, edges: (bool, bool, bool, bool) },
}

pub struct WindowGrab {
    pub start_data: GrabStartData<PearWm>,
    pub window: WindowElement,
    pub kind: GrabKind,
    /// Linux button code that started the grab; releasing it ends the grab.
    pub button: u32,
}

impl PointerGrab<PearWm> for WindowGrab {
    fn motion(
        &mut self,
        data: &mut PearWm,
        handle: &mut PointerInnerHandle<'_, PearWm>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        handle.motion(data, None, event);
        // The button went up without the grab hearing of it (it was started from a panel's press): end it.
        if self.button == BTN_LEFT && !data.left_down {
            data.set_snap_preview(None, smithay::utils::Rectangle::default());
            handle.unset_grab(self, data, event.serial, event.time, true);
            return;
        }
        let delta = event.location - self.start_data.location;

        match self.kind {
            GrabKind::Move { initial_location } => {
                let loc = initial_location.to_f64() + delta;
                data.space.map_element(self.window.clone(), loc.to_i32_round(), true);
                // Near a screen edge or corner the window will snap there when let go: show where.
                let from = smithay::utils::Rectangle::new(loc.to_i32_round(), smithay::desktop::space::SpaceElement::geometry(&self.window).size);
                let zone = data.snap_zone_at(event.location);
                data.set_snap_preview(zone, from);
            }
            GrabKind::Resize { initial_size, initial_location, edges: (left, right, top, bottom) } => {
                let (dx, dy) = (delta.x as i32, delta.y as i32);
                let w = (initial_size.w + if right { dx } else if left { -dx } else { 0 }).max(MIN_SIZE.0);
                let h = (initial_size.h + if bottom { dy } else if top { -dy } else { 0 }).max(MIN_SIZE.1);
                // Dragging the left or top edge also moves the window, so the opposite edge stays where it was.
                if left || top {
                    let loc = (
                        if left { initial_location.x + (initial_size.w - w) } else { initial_location.x },
                        if top { initial_location.y + (initial_size.h - h) } else { initial_location.y },
                    );
                    data.space.map_element(self.window.clone(), loc, false);
                }
                if let Some(top_level) = self.window.toplevel() {
                    top_level.with_pending_state(|s| s.size = Some((w, h).into()));
                    top_level.send_pending_configure();
                }
            }
        }
    }

    fn relative_motion(
        &mut self,
        data: &mut PearWm,
        handle: &mut PointerInnerHandle<'_, PearWm>,
        focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, focus, event);
    }

    fn button(&mut self, data: &mut PearWm, handle: &mut PointerInnerHandle<'_, PearWm>, event: &ButtonEvent) {
        handle.button(data, event);
        if !handle.current_pressed().contains(&self.button) {
            // Let go while a snap area is showing: the window goes there.
            if matches!(self.kind, GrabKind::Move { .. }) {
                if let Some(rect) = data.snap_preview.take() {
                    data.needs_redraw = true;
                    data.place_rect(&self.window, rect, true);
                }
            }
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn axis(&mut self, data: &mut PearWm, handle: &mut PointerInnerHandle<'_, PearWm>, details: AxisFrame) {
        handle.axis(data, details)
    }

    fn frame(&mut self, data: &mut PearWm, handle: &mut PointerInnerHandle<'_, PearWm>) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(&mut self, d: &mut PearWm, h: &mut PointerInnerHandle<'_, PearWm>, e: &GestureSwipeBeginEvent) {
        h.gesture_swipe_begin(d, e)
    }
    fn gesture_swipe_update(&mut self, d: &mut PearWm, h: &mut PointerInnerHandle<'_, PearWm>, e: &GestureSwipeUpdateEvent) {
        h.gesture_swipe_update(d, e)
    }
    fn gesture_swipe_end(&mut self, d: &mut PearWm, h: &mut PointerInnerHandle<'_, PearWm>, e: &GestureSwipeEndEvent) {
        h.gesture_swipe_end(d, e)
    }
    fn gesture_pinch_begin(&mut self, d: &mut PearWm, h: &mut PointerInnerHandle<'_, PearWm>, e: &GesturePinchBeginEvent) {
        h.gesture_pinch_begin(d, e)
    }
    fn gesture_pinch_update(&mut self, d: &mut PearWm, h: &mut PointerInnerHandle<'_, PearWm>, e: &GesturePinchUpdateEvent) {
        h.gesture_pinch_update(d, e)
    }
    fn gesture_pinch_end(&mut self, d: &mut PearWm, h: &mut PointerInnerHandle<'_, PearWm>, e: &GesturePinchEndEvent) {
        h.gesture_pinch_end(d, e)
    }
    fn gesture_hold_begin(&mut self, d: &mut PearWm, h: &mut PointerInnerHandle<'_, PearWm>, e: &GestureHoldBeginEvent) {
        h.gesture_hold_begin(d, e)
    }
    fn gesture_hold_end(&mut self, d: &mut PearWm, h: &mut PointerInnerHandle<'_, PearWm>, e: &GestureHoldEndEvent) {
        h.gesture_hold_end(d, e)
    }

    fn start_data(&self) -> &GrabStartData<PearWm> {
        &self.start_data
    }

    fn unset(&mut self, data: &mut PearWm) {
        let any = smithay::utils::Rectangle::new((0, 0).into(), (1, 1).into());
        data.set_snap_preview(None, any);
    }
}
