//! pear-clipd: records what you copy, for the clipboard manager in the menu bar.
//!
//! `pear-clipd` (no arguments) runs two `wl-paste --watch` helpers, one for text and one for PNG images,
//! and restarts them if they stop. Each time the clipboard changes, `wl-paste` runs
//! `pear-clipd store text|image` with the new contents on its standard input, which saves them.
//!
//! Nothing is recorded unless "clipboard history" is on in Settings; images only if "keep copied images"
//! is also on. Anything a password manager marks as secret is never kept. History lives only in memory
//! (see `pear_core::clipboard`).

use std::{
    io::Read,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::Duration,
};

use pear_core::{Config, clipboard::{self, Kind, Store}};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("store") => store(args.get(1).map(String::as_str)),
        _ => daemon(),
    }
}

fn watcher(kind: &str) -> std::io::Result<Child> {
    let me = std::env::current_exe()?;
    let mime = if kind == "image" { "image/png" } else { "text" };
    Command::new("wl-paste").args(["--type", mime, "--watch"]).arg(me).args(["store", kind]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

fn daemon() {
    let Some(_lock) = pear_core::single_instance("clipd") else { return };
    let mut children: Vec<(&str, Option<Child>)> = vec![("text", None), ("image", None)];
    loop {
        for (kind, child) in children.iter_mut() {
            let running = child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
            if !running {
                *child = watcher(kind).map_err(|e| eprintln!("pear-clipd: could not start wl-paste ({e}); is wl-clipboard installed?")).ok();
            }
        }
        sleep(Duration::from_secs(3));
    }
}

/// Whether the clipboard's owner says the contents are secret (password managers set this hint).
fn marked_secret() -> bool {
    Command::new("wl-paste")
        .arg("--list-types")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|t| t.trim().eq_ignore_ascii_case("x-kde-passwordManagerHint")))
        .unwrap_or(false)
}

fn store(kind: Option<&str>) {
    let config = Config::load();
    let kind = match kind {
        Some("text") if config.clipboard_history => Kind::Text,
        Some("image") if config.clipboard_history && config.clipboard_images => Kind::Image,
        _ => return,
    };
    if marked_secret() {
        return;
    }
    let limit = if kind == Kind::Text { clipboard::MAX_TEXT } else { clipboard::MAX_IMAGE } as u64;
    let mut bytes = Vec::new();
    if std::io::stdin().take(limit + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > limit {
        return;
    }
    let store = Store::open();
    let result = match kind {
        Kind::Text => store.add_text(&String::from_utf8_lossy(&bytes)),
        Kind::Image => store.add_image(&bytes),
    };
    if let Err(e) = result {
        eprintln!("pear-clipd: could not save the copy: {e}");
    }
}
