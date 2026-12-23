//! pear-wm: the PearUI compositor for Linux.
//!
//! Phase 1: runs nested inside another Wayland/X11 session (a window on the host
//! desktop), accepts Wayland clients, shows their windows and forwards input.

mod actions;
mod deco;
mod desk;
mod keys;
mod element;
mod genie;
mod grabs;
mod handlers;
mod input;
mod round;
mod state;
mod winit;

use smithay::reexports::{calloop::EventLoop, wayland_server::Display};
use state::PearWm;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let mut event_loop: EventLoop<PearWm> = EventLoop::try_new()?;
    let display: Display<PearWm> = Display::new()?;
    let mut state = PearWm::new(&mut event_loop, display);

    winit::init(&mut event_loop, &mut state)?;

    // Clients we launch connect to us, not to the host compositor.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", &state.socket_name) };
    tracing::info!("listening on WAYLAND_DISPLAY={}", state.socket_name.to_string_lossy());

    // `pear-wm -c <program>` starts a program inside the session.
    let mut args = std::env::args().skip(1);
    if let (Some("-c" | "--command"), Some(cmd)) = (args.next().as_deref(), args.next()) {
        std::process::Command::new(cmd).spawn()?;
    }

    // Logged in at boot (PearUI's login screen is the lock screen): start locked, the desktop stays hidden until it is up.
    if std::env::var_os("PEARUI_START_LOCKED").is_some_and(|v| !v.is_empty() && v != "0") {
        state.lock_screen();
    }

    event_loop.run(None, &mut state, |_| {})?;
    Ok(())
}
