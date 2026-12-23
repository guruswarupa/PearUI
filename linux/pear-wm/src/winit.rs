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

smithay::backend::renderer::element::render_elements! {
    /// What is drawn over the windows: the picture a drag carries, and the tinted area that shows where a window will snap.
    pub OverElement<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Glass=smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement<GlesRenderer>,
}

/// Desktop background until wallpapers exist.
const BACKGROUND: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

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
    let mut frames_drawn: u32 = 0;
    let mut boot_pic: Option<((i32, i32), smithay::backend::renderer::element::memory::MemoryRenderBuffer)> = None;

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
                // Efficiency mode: the idle loop naps longer (the bar's and Dock's checks are spaced out the same way).
                std::thread::sleep(Duration::from_millis(if pear_core::efficiency::active() { 30 } else { 8 }));
                backend.window().request_redraw();
                return;
            }
            state.needs_redraw = false;
            last_draw = std::time::Instant::now();

            // Redraw only what changed: track the buffer's age so the damage tracker can reuse
            // the previous frames, and hand cage just the damaged regions (nothing if none).
            // The first frames are drawn whole: a new buffer can hold what an earlier program left in that memory, and trusting its
            // age would leave pieces of it (the Dock, the Trash) on the screen.
            frames_drawn += 1;
            let age = if frames_drawn <= 8 { 0 } else { backend.buffer_age().unwrap_or(0) };
            let damage: Option<Vec<Rectangle<i32, Physical>>> = {
                let (renderer, mut framebuffer) = backend.bind().expect("bind");
                // The picture being dragged (an app's icon), on top of everything, at the pointer.
                if state.dnd_icon.as_ref().is_some_and(|s| !smithay::utils::IsAlive::alive(s)) || !state.seat.get_pointer().is_some_and(|p| p.is_grabbed()) {
                    state.dnd_icon = None;
                }
                let mut drag_icon: Vec<OverElement> = match (&state.dnd_icon, state.seat.get_pointer()) {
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
                        .into_iter()
                        .map(|e: WaylandSurfaceRenderElement<GlesRenderer>| OverElement::from(e))
                        .collect()
                    }
                    _ => Vec::new(),
                };
                // The snap area: a glass pane over the part of the screen the dragged window will fill, gliding out from the window.
                if let Some((r, alpha)) = state.snap_current() {
                    let (w, h) = (r.size.w.max(8), r.size.h.max(8));
                    let buffer = state.snap_glass_buffer(w, h).clone();
                    if let Ok(pane) = smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement::from_buffer(
                        renderer,
                        (r.loc.x as f64, r.loc.y as f64),
                        &buffer,
                        Some(alpha),
                        None,
                        None,
                        smithay::backend::renderer::element::Kind::Unspecified,
                    ) {
                        drag_icon.push(pane.into());
                    }
                }
                if state.snap_animating() {
                    state.needs_redraw = true;
                }
                // Locked but the lock screen is not up yet (just logged in): nothing of the desktop is shown, only black.
                // Locked: only the lock screen is drawn: not the windows, not the bar, the Dock, or anything else in a layer.
                let hide_desktop = state.locked;
                let spaces: Vec<&smithay::desktop::Space<crate::element::WindowElement>> = if hide_desktop { Vec::new() } else { vec![&state.space] };
                if hide_desktop {
                    drag_icon.clear();
                    let lock = {
                        let map = smithay::desktop::layer_map_for_output(&output);
                        map.layers().find(|l| l.namespace() == "pear-lock").map(|l| (l.wl_surface().clone(), map.layer_geometry(l).map(|g| g.loc).unwrap_or_default()))
                    };
                    let els: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = match lock {
                        Some((surface, at)) => smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
                            renderer,
                            &surface,
                            (at.x, at.y),
                            1.0,
                            1.0,
                            smithay::backend::renderer::element::Kind::Unspecified,
                        ),
                        None => Vec::new(),
                    };
                    if els.is_empty() {
                        // The lock screen is not up yet (just logged in): the same pear and full bar the boot animation ended on.
                        state.needs_redraw = true;
                        let size = output.current_mode().map(|m| (m.size.w, m.size.h)).unwrap_or((1366, 768));
                        if boot_pic.as_ref().map(|(s, _)| *s != size).unwrap_or(true) {
                            boot_pic = Some((size, crate::desk::boot_picture(size.0, size.1)));
                        }
                        if let Some((_, buffer)) = &boot_pic {
                            if let Ok(pic) = smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement::from_buffer(
                                renderer,
                                (0.0, 0.0),
                                buffer,
                                None,
                                None,
                                None,
                                smithay::backend::renderer::element::Kind::Unspecified,
                            ) {
                                drag_icon.push(pic.into());
                            }
                        }
                    } else {
                        drag_icon.extend(els.into_iter().map(OverElement::from));
                    }
                }
                let result = smithay::desktop::space::render_output::<_, OverElement, _, _>(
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
            state.publish_desktops();
            let _ = state.display_handle.flush_clients();
            backend.window().request_redraw();
        }
        WinitEvent::CloseRequested => state.loop_signal.stop(),
        _ => {}
    })?;

    Ok(())
}
