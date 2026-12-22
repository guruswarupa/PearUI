//! Interactive window move / resize, driven by a pointer grab.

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
    /// Bottom-right resize: the window's top-left stays put.
    Resize { initial_size: Size<i32, Logical> },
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
        let delta = event.location - self.start_data.location;

        match self.kind {
            GrabKind::Move { initial_location } => {
                let loc = initial_location.to_f64() + delta;
                data.space.map_element(self.window.clone(), loc.to_i32_round(), true);
            }
            GrabKind::Resize { initial_size } => {
                let w = (initial_size.w + delta.x as i32).max(MIN_SIZE.0);
                let h = (initial_size.h + delta.y as i32).max(MIN_SIZE.1);
                if let Some(top) = self.window.toplevel() {
                    top.with_pending_state(|s| s.size = Some((w, h).into()));
                    top.send_pending_configure();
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

    fn unset(&mut self, _data: &mut PearWm) {}
}
