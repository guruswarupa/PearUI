//! Nested backend: the compositor itself is a window on the host desktop.

use std::time::Duration;

use smithay::{
    backend::{
        renderer::{damage::OutputDamageTracker, element::surface::WaylandSurfaceRenderElement, gles::GlesRenderer},
        winit::{self, WinitEvent},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::EventLoop,
    utils::{Physical, Rectangle, Transform},
};

use crate::state::PearWm;

/// Desktop background until wallpapers exist.
const BACKGROUND: [f32; 4] = [0.20, 0.42, 0.36, 1.0];

pub fn init(event_loop: &mut EventLoop<PearWm>, state: &mut PearWm) -> Result<(), Box<dyn std::error::Error>> {
    // Inside `cage` (a kiosk compositor) the window must fill the screen with no frame.
    // Elsewhere (nested in a desktop) it is a normal 1280x800 window.
    use smithay::reexports::winit::{dpi::LogicalSize, monitor::Fullscreen, window::WindowAttributes};
    let attributes = if std::env::var_os("PEAR_FULLSCREEN").is_some() {
        WindowAttributes::default()
            .with_title("pear-wm")
            .with_decorations(false)
            .with_fullscreen(Some(Fullscreen::Borderless(None)))
    } else {
        WindowAttributes::default().with_title("pear-wm").with_surface_size(LogicalSize::new(1280.0, 800.0))
    };
    let (mut backend, winit) = winit::init_from_attributes(attributes)?;

    let mode = Mode { size: backend.window_size(), refresh: 60_000 };
    let output = Output::new(
        "pear-nested".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "PearUI".into(),
            model: "Nested".into(),
            serial_number: "0".into(),
        },
    );
    let _global = output.create_global::<PearWm>(&state.display_handle);
    output.change_current_state(Some(mode), Some(Transform::Flipped180), None, Some((0, 0).into()));
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));

    let mut damage_tracker = OutputDamageTracker::from_output(&output);
    // Even with no event, redraw this often in case a change did not mark the screen dirty.
    let mut last_draw = std::time::Instant::now();

    event_loop.handle().insert_source(winit, move |event, _, state| match event {
        WinitEvent::Resized { size, .. } => {
            output.change_current_state(Some(Mode { size, refresh: 60_000 }), None, None, None);
            state.needs_redraw = true;
        }
        WinitEvent::Input(event) => state.process_input_event(event),
        WinitEvent::Redraw => {
            state.refresh_theme();
            state.hot_corner_tick();
            state.genie_tick();
            // Idle: nothing changed, so draw nothing, but keep the loop alive at a gentle pace.
            if !state.needs_redraw && last_draw.elapsed() < Duration::from_millis(250) {
                std::thread::sleep(Duration::from_millis(8));
                backend.window().request_redraw();
                return;
            }
            state.needs_redraw = false;
            last_draw = std::time::Instant::now();

            // Redraw only what changed: track the buffer's age so the damage tracker can reuse
            // the previous frames, and hand cage just the damaged regions (nothing if none).
            let age = backend.buffer_age().unwrap_or(0);
            let damage: Option<Vec<Rectangle<i32, Physical>>> = {
                let (renderer, mut framebuffer) = backend.bind().expect("bind");
                // The picture being dragged (an app's icon), on top of everything, at the pointer.
                if state.dnd_icon.as_ref().is_some_and(|s| !smithay::utils::IsAlive::alive(s)) || !state.seat.get_pointer().is_some_and(|p| p.is_grabbed()) {
                    state.dnd_icon = None;
                }
                let drag_icon: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = match (&state.dnd_icon, state.seat.get_pointer()) {
                    (Some(icon), Some(pointer)) => {
                        let at = pointer.current_location() + state.dnd_offset.to_f64();
                        smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
                            renderer,
                            icon,
                            (at.x.round() as i32, at.y.round() as i32),
                            1.0,
                            1.0,
                            smithay::backend::renderer::element::Kind::Unspecified,
                        )
                    }
                    _ => Vec::new(),
                };
                let result = smithay::desktop::space::render_output::<_, WaylandSurfaceRenderElement<GlesRenderer>, _, _>(
                    &output,
                    renderer,
                    &mut framebuffer,
                    1.0,
                    age,
                    [&state.space],
                    &drag_icon,
                    &mut damage_tracker,
                    BACKGROUND,
                )
                .expect("render");
                result.damage.cloned()
            };
            match damage.filter(|d| !d.is_empty()) {
                Some(damage) => backend.submit(Some(&damage)).expect("submit"),
                // Nothing changed: no frame to present, so pace the loop instead of spinning.
                None => std::thread::sleep(Duration::from_millis(8)),
            }

            state.space.elements().for_each(|w| {
                w.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| Some(output.clone()))
            });
            // Layer surfaces (bar, Dock, wallpaper) need frame callbacks too, or they stall.
            for layer in smithay::desktop::layer_map_for_output(&output).layers() {
                layer.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| Some(output.clone()));
            }
            state.space.refresh();
            if std::mem::take(&mut state.focus_dirty) {
                state.refresh_pointer_focus();
            }
            state.popups.cleanup();
            state.run_commands();
            state.publish_focus();
            state.publish_windows();
            let _ = state.display_handle.flush_clients();
            backend.window().request_redraw();
        }
        WinitEvent::CloseRequested => state.loop_signal.stop(),
        _ => {}
    })?;

    Ok(())
}
