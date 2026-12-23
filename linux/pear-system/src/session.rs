//! Things that act on the whole PearUI session: restart the shell programs, end the session.

use std::process::Command;

use gtk4::glib;

/// "Restart PearUI": stops the bar, Dock, wallpaper and clipboard recorder and starts them again.
pub fn restart_ui() -> glib::ExitCode {
    for name in ["pear-bar", "pear-dock", "pear-wallpaper", "pear-clipd", "pear-notify", "pear-stage", "pear-genie", "pear-snap", "pear-shelf", "pear-widgets"] {
        let _ = Command::new("pkill").args(["-x", name]).status();
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    for name in ["pear-wallpaper", "pear-bar", "pear-dock", "pear-clipd", "pear-notify", "pear-stage", "pear-genie", "pear-snap", "pear-shelf", "pear-widgets"] {
        pear_core::spawn_sibling(name);
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    glib::ExitCode::SUCCESS
}

/// "Quit PearUI": asks the compositor to end the session.
pub fn quit() -> glib::ExitCode {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = std::path::Path::new(&dir).join("pear");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("cmd"), "quit");
    }
    glib::ExitCode::SUCCESS
}
