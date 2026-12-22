//! pear-terminal: PearUI's terminal. A see-through window with tabs, a `user@pc ~ %` prompt, command
//! history that lasts (search it with Ctrl+Shift+H), a menu of the shells on this PC, copy and paste,
//! zoom, and the `info`, `pm` and `update` commands on every shell's PATH.
//!
//! `pear-terminal --info` prints the system summary and exits (that is what the `info` command runs).

mod commands;

use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use vte4::{prelude::*, Terminal};

const CSS: &str = "
window.pear-terminal, window.pear-terminal.background { border-radius: 0; box-shadow: none; border: none; }
window.pear-terminal notebook > header { background: transparent; border: none; padding: 4px 6px 0 6px; }
window.pear-terminal notebook > header > tabs > tab { background: transparent; border: none; border-radius: 8px; padding: 3px 8px; margin: 0 2px; min-height: 0; color: @pear_secondary; }
window.pear-terminal notebook > header > tabs > tab:checked { background: alpha(@pear_text, 0.12); color: @pear_text; }
window.pear-terminal notebook > header > tabs > tab:hover:not(:checked) { background: alpha(@pear_text, 0.07); }
window.pear-terminal notebook > stack { background: transparent; }
window.pear-terminal vte-terminal, window.pear-terminal notebook > stack > vte-terminal { background-color: transparent; background-image: none; }
window.pear-terminal, window.pear-terminal > box, window.pear-terminal notebook, window.pear-terminal notebook > stack > * { box-shadow: none; }
window.pear-terminal button.term-btn { background: none; border: none; box-shadow: none; padding: 4px 8px; min-height: 0; min-width: 0; border-radius: 8px; color: @pear_text; }
window.pear-terminal button.term-btn:hover { background: alpha(@pear_text, 0.12); }
window.pear-terminal button.term-btn:checked { background: alpha(@pear_text, 0.18); }
window.pear-terminal menubutton.term-btn { background: none; padding: 0; min-height: 0; min-width: 0; }
window.pear-terminal menubutton.term-btn > button { background: none; background-image: none; border: none; box-shadow: none; padding: 4px 8px; min-height: 0; min-width: 0; border-radius: 8px; color: @pear_text; }
window.pear-terminal menubutton.term-btn > button:hover { background: alpha(@pear_text, 0.12); }
window.pear-terminal menubutton.term-btn > button:checked { background: alpha(@pear_text, 0.18); }
window.pear-terminal button.tab-close { background: none; border: none; box-shadow: none; padding: 0 3px; min-height: 0; min-width: 0; border-radius: 6px; opacity: 0.6; }
window.pear-terminal button.tab-close:hover { background: alpha(@pear_text, 0.15); opacity: 1; }
window.pear-terminal .history-panel { background: alpha(@pear_text, 0.06); border-left: 1px solid alpha(@pear_text, 0.12); }
window.pear-terminal .history-title { font-weight: 700; font-size: 13px; padding: 10px 12px 4px 12px; }
window.pear-terminal .history-row { padding: 6px 12px; border-radius: 8px; font-family: monospace; font-size: 12.5px; }
window.pear-terminal list.history-list { background: transparent; }
window.pear-terminal list.history-list row:hover { background: alpha(@pear_text, 0.10); }
window.pear-terminal entry.history-search { margin: 6px 10px; }
";

/// Shells that can be offered for a new tab, found on this PC.
fn shells() -> Vec<(String, PathBuf)> {
    let path = std::env::var("PATH").unwrap_or_default();
    ["bash", "zsh", "fish", "sh", "dash", "nu", "pwsh"]
        .iter()
        .filter_map(|name| {
            path.split(':').map(|d| PathBuf::from(d).join(name)).find(|p| p.is_file()).map(|p| (name.to_string(), p))
        })
        .collect()
}

/// The shell a new tab starts: the one you chose, else your login shell, else bash.
fn default_shell(config: &pear_core::Config) -> (String, PathBuf) {
    let available = shells();
    let wanted = config.terminal_shell.trim();
    if !wanted.is_empty() {
        let name = wanted.rsplit('/').next().unwrap_or(wanted);
        if let Some(found) = available.iter().find(|(n, _)| n == name) {
            return found.clone();
        }
    }
    if let Some(login) = std::env::var("SHELL").ok().map(PathBuf::from).filter(|p| p.is_file()) {
        let name = login.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "sh".into());
        return (name, login);
    }
    available.into_iter().next().unwrap_or(("sh".into(), PathBuf::from("/bin/sh")))
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> gdk::RGBA {
    gdk::RGBA::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a)
}

/// The 16 terminal colours for the current theme.
fn palette(dark: bool) -> Vec<gdk::RGBA> {
    let hex: [&str; 16] = if dark {
        ["#1c1c20", "#e84848", "#3cc85a", "#d6be28", "#5c78f0", "#c85ac8", "#28bec8", "#c8c8c8",
         "#808080", "#ff7878", "#64ff78", "#ffff64", "#82a0ff", "#ff82ff", "#64ffff", "#ffffff"]
    } else {
        ["#1d1d1f", "#c8302b", "#1f9d3a", "#9a7d00", "#2f55d4", "#a13fa1", "#118a96", "#6e6e73",
         "#8e8e93", "#e5473f", "#2fb84a", "#b8960a", "#4a6fe8", "#c05cc0", "#1aa3b0", "#3a3a3c"]
    };
    hex.iter().map(|h| gdk::RGBA::parse(*h).unwrap()).collect()
}

fn apply_look(term: &Terminal, dark: bool) {
    let fg = if dark { rgba(236, 236, 240, 1.0) } else { rgba(28, 28, 30, 1.0) };
    // The window draws the see-through background, so the terminal itself stays clear.
    let bg = rgba(0, 0, 0, 0.0);
    let colours = palette(dark);
    let refs: Vec<&gdk::RGBA> = colours.iter().collect();
    term.set_colors(Some(&fg), Some(&bg), &refs);
    // VTE would otherwise paint an opaque background and hide the window's see-through one.
    term.set_clear_background(false);
}

// ---- history ----------------------------------------------------------------------------------

/// Commands from the history file, newest first, each once.
fn history_entries(text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    text.lines()
        .rev()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| seen.insert(l.to_string()))
        .map(str::to_string)
        .collect()
}

fn filter_history(entries: &[String], query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    entries.iter().filter(|e| q.is_empty() || e.to_lowercase().contains(&q)).take(200).cloned().collect()
}

// ---- window -----------------------------------------------------------------------------------

struct Ui {
    window: gtk::ApplicationWindow,
    notebook: gtk::Notebook,
    config: Rc<RefCell<pear_core::Config>>,
    scale: Cell<f64>,
    rc: PathBuf,
    terminal_exe: PathBuf,
    background: gtk::CssProvider,
    frost: gtk::DrawingArea,
    wallpaper: RefCell<Option<gtk::gdk_pixbuf::Pixbuf>>,
}

impl Ui {
    fn current(&self) -> Option<Terminal> {
        let page = self.notebook.nth_page(self.notebook.current_page())?;
        page.downcast::<Terminal>().ok()
    }

    fn terminals(&self) -> Vec<Terminal> {
        (0..self.notebook.n_pages()).filter_map(|i| self.notebook.nth_page(Some(i))?.downcast::<Terminal>().ok()).collect()
    }

    /// Opens a tab running `shell`. Closing the shell closes the tab; the last tab closes the window.
    fn new_tab(self: &Rc<Self>, shell: Option<(String, PathBuf)>) {
        self.new_tab_running(shell, None);
    }

    /// A tab that runs `command` first (as System Settings asks for), then stays open in the shell.
    fn run_in_new_tab(self: &Rc<Self>, command: &str) {
        self.new_tab_running(None, Some(command.to_string()));
    }

    fn new_tab_running(self: &Rc<Self>, shell: Option<(String, PathBuf)>, command: Option<String>) {
        let config = self.config.borrow().clone();
        let (name, path) = shell.unwrap_or_else(|| default_shell(&config));
        let term = Terminal::new();
        term.set_scrollback_lines(20_000);
        term.set_audible_bell(false);
        term.set_allow_hyperlink(true);
        term.set_scroll_on_output(false);
        term.set_scroll_on_keystroke(true);
        term.set_font(Some(&gtk::pango::FontDescription::from_string("Monospace 11")));
        term.set_font_scale(self.scale.get());
        term.set_hexpand(true);
        term.set_vexpand(true);
        apply_look(&term, pear_ui::is_dark());

        // Tab label: the shell's own title (the folder, usually), and a close button.
        let title = gtk::Label::new(Some("~"));
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_width_chars(10);
        title.set_max_width_chars(22);
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("tab-close");
        close.set_focusable(false);
        let label = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        label.append(&title);
        label.append(&close);
        {
            let title = title.clone();
            let window = self.window.clone();
            term.connect_window_title_changed(move |t| {
                let text = t.window_title().map(|s| s.to_string()).unwrap_or_default();
                let text = if text.is_empty() { "~" } else { &text };
                title.set_text(text);
                window.set_title(Some(text));
            });
        }
        let page = self.notebook.append_page(&term, Some(&label));
        self.notebook.set_tab_reorderable(&term, true);
        self.notebook.set_current_page(Some(page));

        let ui = self.clone();
        {
            let (ui, term) = (ui.clone(), term.clone());
            close.connect_clicked(move |_| ui.close_tab(&term));
        }
        {
            let (ui, term) = (ui.clone(), term.clone());
            term.clone().connect_child_exited(move |_, _| ui.close_tab(&term));
        }

        // The shell. bash gets PearUI's start-up file (prompt, shared history); everything gets the
        // commands on PATH.
        let mut argv: Vec<String> = vec![path.to_string_lossy().into_owned()];
        if let Some(command) = &command {
            // Run it, then keep the tab as a normal shell.
            argv = vec!["sh".into(), "-c".into(), format!("{command}; exec '{}'", path.display())];
        } else if name == "bash" {
            argv.extend(["--rcfile".into(), self.rc.to_string_lossy().into_owned(), "-i".into()]);
        }
        let bin = commands::bin_dir();
        let new_path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let mut env: Vec<String> = std::env::vars().filter(|(k, _)| k != "PATH" && k != "TERM" && k != "COLORTERM").map(|(k, v)| format!("{k}={v}")).collect();
        env.extend([format!("PATH={new_path}"), "TERM=xterm-256color".into(), "COLORTERM=truecolor".into(), "PEAR_TERMINAL=1".into(), format!("PEAR_TERMINAL_EXE={}", self.terminal_exe.display())]);
        let argv_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        let env_refs: Vec<&str> = env.iter().map(String::as_str).collect();
        let home = std::env::var("HOME").ok();
        term.spawn_async(
            vte4::PtyFlags::DEFAULT,
            home.as_deref(),
            &argv_refs,
            &env_refs,
            glib::SpawnFlags::DEFAULT,
            || {},
            -1,
            gio::Cancellable::NONE,
            |result| {
                if let Err(e) = result {
                    eprintln!("pear-terminal: could not start the shell: {e}");
                }
            },
        );
        term.grab_focus();
    }

    fn close_tab(&self, term: &Terminal) {
        if let Some(i) = self.notebook.page_num(term) {
            self.notebook.remove_page(Some(i));
        }
        if self.notebook.n_pages() == 0 {
            self.window.close();
        }
    }

    fn zoom(&self, change: Option<f64>) {
        let scale = match change {
            Some(delta) => (self.scale.get() + delta).clamp(0.5, 3.0),
            None => 1.0,
        };
        self.scale.set(scale);
        for t in self.terminals() {
            t.set_font_scale(scale);
        }
    }

    /// Redraws the frosted background: the wallpaper, blurred, under a tint of the theme's colour. The window
    /// itself is opaque, so other windows behind it never show through.
    fn paint_background(&self) {
        self.background.load_from_string("window.pear-terminal { background: transparent; }");
        let wanted = self.config.borrow().wallpaper.clone().filter(|p| p.is_file());
        // A tiny copy, scaled up smoothly when drawn: that is the blur.
        *self.wallpaper.borrow_mut() = wanted.and_then(|p| gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(p, 40, 40, true).ok());
        self.frost.queue_draw();
        for t in self.terminals() {
            apply_look(&t, pear_ui::is_dark());
        }
    }

    fn draw_frost(&self, cr: &gtk::cairo::Context, w: f64, h: f64) {
        use gtk::cairo;
        let opacity = self.config.borrow().terminal_opacity.clamp(0.5, 1.0);
        match &*self.wallpaper.borrow() {
            Some(pixbuf) => {
                let (pw, ph) = (pixbuf.width() as f64, pixbuf.height() as f64);
                let scale = (w / pw).max(h / ph);
                let _ = cr.save();
                cr.translate((w - pw * scale) / 2.0, (h - ph * scale) / 2.0);
                cr.scale(scale, scale);
                cr.set_source_pixbuf(pixbuf, 0.0, 0.0);
                cr.source().set_filter(cairo::Filter::Bilinear);
                cr.source().set_extend(cairo::Extend::Pad);
                let _ = cr.paint();
                let _ = cr.restore();
            }
            None => {
                // The built-in wallpaper's gradient.
                let g = cairo::LinearGradient::new(0.0, 0.0, w * 0.35, h);
                let stops = [(0.0, (0x1b, 0x2a, 0x4e)), (0.32, (0x2f, 0x4f, 0x86)), (0.62, (0x8a, 0x5a, 0x8c)), (0.85, (0xe0, 0x87, 0x5f)), (1.0, (0xf4, 0xc2, 0x7a))];
                for (at, (r, gr, b)) in stops {
                    g.add_color_stop_rgb(at, r as f64 / 255.0, gr as f64 / 255.0, b as f64 / 255.0);
                }
                let _ = cr.set_source(&g);
                let _ = cr.paint();
            }
        }
        // The theme's colour over it: the more opaque the setting, the less wallpaper shows.
        let (r, g, b) = if pear_ui::is_dark() { (28.0, 28.0, 32.0) } else { (246.0, 246.0, 248.0) };
        cr.set_source_rgba(r / 255.0, g / 255.0, b / 255.0, opacity);
        let _ = cr.paint();
    }

    fn remember_shell(&self, name: &str) {
        let mut config = pear_core::Config::load();
        config.terminal_shell = name.to_string();
        let _ = config.save();
        self.config.borrow_mut().terminal_shell = name.to_string();
    }
}

fn build(app: &gtk::Application) {
    let terminal_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("pear-terminal"));
    let rc = commands::install(&terminal_exe);

    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class("pear-terminal");
    window.set_title(Some("Terminal"));
    window.set_default_size(820, 500);
    // PearUI draws the title bar and the traffic lights, so GTK must not draw its own.
    window.set_decorated(false);

    let notebook = gtk::Notebook::new();
    notebook.set_scrollable(true);
    notebook.set_show_border(false);
    notebook.set_hexpand(true);
    notebook.set_vexpand(true);

    let background = gtk::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &background, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
    }
    let frost = gtk::DrawingArea::new();
    frost.set_hexpand(true);
    frost.set_vexpand(true);
    let ui = Rc::new(Ui {
        window: window.clone(),
        notebook: notebook.clone(),
        config: Rc::new(RefCell::new(pear_core::Config::load())),
        scale: Cell::new(1.0),
        rc,
        terminal_exe,
        background,
        frost: frost.clone(),
        wallpaper: RefCell::new(None),
    });
    {
        let ui = ui.clone();
        frost.set_draw_func(move |_, cr, w, h| ui.draw_frost(cr, w as f64, h as f64));
    }

    // ---- header buttons: history on the left; shell menu and new tab on the right -----------------
    let history_button = gtk::ToggleButton::new();
    history_button.set_icon_name("document-open-recent-symbolic");
    history_button.add_css_class("term-btn");
    history_button.set_tooltip_text(Some("Command history (Ctrl+Shift+H)"));
    history_button.set_focusable(false);
    notebook.set_action_widget(&history_button, gtk::PackType::Start);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let shell_button = gtk::MenuButton::new();
    shell_button.set_icon_name("utilities-terminal-symbolic");
    shell_button.add_css_class("term-btn");
    shell_button.set_tooltip_text(Some("Open a tab with another shell (Ctrl+Shift+N)"));
    shell_button.set_focusable(false);
    let popover = gtk::Popover::new();
    let menu = gtk::Box::new(gtk::Orientation::Vertical, 0);
    menu.set_margin_top(4);
    menu.set_margin_bottom(4);
    for (name, path) in shells() {
        let (ui, popover) = (ui.clone(), popover.clone());
        let label = name.clone();
        let item = pear_ui::menu_item(&label, move || {
            popover.popdown();
            ui.remember_shell(&name);
            ui.new_tab(Some((name.clone(), path.clone())));
        });
        menu.append(&item);
    }
    popover.set_child(Some(&menu));
    shell_button.set_popover(Some(&popover));
    let plus = gtk::Button::from_icon_name("list-add-symbolic");
    plus.add_css_class("term-btn");
    plus.set_tooltip_text(Some("New tab (Ctrl+Shift+T)"));
    plus.set_focusable(false);
    {
        let ui = ui.clone();
        plus.connect_clicked(move |_| ui.new_tab(None));
    }
    actions.append(&shell_button);
    actions.append(&plus);
    notebook.set_action_widget(&actions, gtk::PackType::End);

    // ---- the history panel -------------------------------------------------------------------------
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    panel.add_css_class("history-panel");
    panel.set_width_request(300);
    let heading = gtk::Label::new(Some("History"));
    heading.add_css_class("history-title");
    heading.set_halign(gtk::Align::Start);
    let search = gtk::SearchEntry::new();
    search.add_css_class("history-search");
    search.set_placeholder_text(Some("Search your commands"));
    let list = gtk::ListBox::new();
    list.add_css_class("history-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_vexpand(true);
    scroller.set_child(Some(&list));
    panel.append(&heading);
    panel.append(&search);
    panel.append(&scroller);
    let revealer = gtk::Revealer::new();
    revealer.set_transition_type(gtk::RevealerTransitionType::SlideLeft);
    revealer.set_child(Some(&panel));

    let all: Rc<RefCell<Vec<String>>> = Rc::default();
    let fill: Rc<dyn Fn()> = {
        let (list, search, all, ui, history_button) = (list.clone(), search.clone(), all.clone(), ui.clone(), history_button.clone());
        Rc::new(move || {
            while let Some(row) = list.first_child() {
                list.remove(&row);
            }
            let shown = filter_history(&all.borrow(), &search.text());
            if shown.is_empty() {
                let empty = gtk::Label::new(Some(if all.borrow().is_empty() { "Nothing here yet. Commands you run are saved." } else { "No matching commands." }));
                empty.add_css_class("history-row");
                empty.set_wrap(true);
                empty.set_xalign(0.0);
                list.append(&empty);
            }
            for cmd in shown {
                let label = gtk::Label::new(Some(&cmd));
                label.set_xalign(0.0);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.add_css_class("history-row");
                label.set_tooltip_text(Some(&cmd));
                let click = gtk::GestureClick::new();
                let (ui, history_button, cmd) = (ui.clone(), history_button.clone(), cmd.clone());
                click.connect_released(move |_, _, _, _| {
                    // The command is typed for you, not run: press Enter to run it.
                    if let Some(t) = ui.current() {
                        t.feed_child(cmd.as_bytes());
                        t.grab_focus();
                    }
                    history_button.set_active(false);
                });
                label.add_controller(click);
                list.append(&label);
            }
        })
    };
    {
        let fill = fill.clone();
        search.connect_search_changed(move |_| fill());
    }
    {
        let (revealer, all, fill, ui, search) = (revealer.clone(), all.clone(), fill.clone(), ui.clone(), search.clone());
        history_button.connect_toggled(move |b| {
            revealer.set_reveal_child(b.is_active());
            if b.is_active() {
                let text = std::fs::read_to_string(commands::history_file()).unwrap_or_default();
                *all.borrow_mut() = history_entries(&text);
                search.set_text("");
                fill();
                search.grab_focus();
            } else if let Some(t) = ui.current() {
                t.grab_focus();
            }
        });
    }

    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&notebook);
    body.append(&revealer);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&frost));
    overlay.add_overlay(&body);
    overlay.set_measure_overlay(&body, true);
    window.set_child(Some(&overlay));

    // ---- keys: the same set as the Windows Terminal ---------------------------------------------
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let (ui, history_button, shell_button) = (ui.clone(), history_button.clone(), shell_button.clone());
        keys.connect_key_pressed(move |_, key, _, state| {
            let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
            let alt = state.contains(gdk::ModifierType::ALT_MASK);
            if !ctrl || alt {
                return glib::Propagation::Proceed;
            }
            let lower = key.to_lower();
            let handled = match (shift, lower) {
                (true, gdk::Key::t) => { ui.new_tab(None); true }
                (true, gdk::Key::p) => {
                    ui.new_tab(shells().into_iter().find(|(n, _)| n == "pwsh"));
                    true
                }
                (true, gdk::Key::n) => { shell_button.popup(); true }
                (true, gdk::Key::w) => { if let Some(t) = ui.current() { ui.close_tab(&t); } true }
                (true, gdk::Key::h) => { history_button.set_active(!history_button.is_active()); true }
                (true, gdk::Key::c) => { if let Some(t) = ui.current() { t.copy_clipboard_format(vte4::Format::Text); } true }
                (_, gdk::Key::v) => { if let Some(t) = ui.current() { t.paste_clipboard(); } true }
                (false, gdk::Key::k) => { if let Some(t) = ui.current() { t.feed_child(b"\x0c"); } true }
                (false, gdk::Key::equal) | (true, gdk::Key::plus) | (false, gdk::Key::plus) => { ui.zoom(Some(0.1)); true }
                (false, gdk::Key::minus) | (true, gdk::Key::underscore) => { ui.zoom(Some(-0.1)); true }
                (false, gdk::Key::_0) => { ui.zoom(None); true }
                (false, gdk::Key::Tab) => { ui.notebook.next_page(); true }
                (true, gdk::Key::ISO_Left_Tab) | (true, gdk::Key::Tab) => { ui.notebook.prev_page(); true }
                _ => false,
            };
            if handled { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
    }
    window.add_controller(keys);

    // Theme and see-through level follow the config live.
    {
        let ui = ui.clone();
        pear_ui::watch_config(move |config| {
            *ui.config.borrow_mut() = config;
            ui.paint_background();
        });
    }

    RUNNER.with(|r| *r.borrow_mut() = Some(ui.clone()));
    ui.new_tab(None);
    window.present();
}

/// `pear-terminal --info`: print the system summary.
fn print_info() {
    let config = pear_core::Config::load();
    // The screen size comes from GTK when a display is available; over SSH there is none and the line is left out.
    let display = if gtk::init().is_ok() {
        gdk::Display::default().and_then(|d| {
            let monitors = d.monitors();
            let m = monitors.item(0)?.downcast::<gdk::Monitor>().ok()?;
            let g = m.geometry();
            Some(format!("{}x{}", g.width(), g.height()))
        })
    } else {
        None
    };
    // How wide the terminal is decides how big the pear can be.
    let width = std::process::Command::new("stty")
        .arg("size")
        // stty reads the size from its input, which has to be this terminal (output() would give it none).
        .stdin(std::process::Stdio::inherit())
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().nth(1).and_then(|w| w.parse::<usize>().ok()))
        .or_else(|| std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()))
        .unwrap_or(100);
    print!("{}", pear_core::sysinfo::render(&pear_core::sysinfo::gather(display, config.theme.is_dark(), width)));
}

thread_local! {
    /// The terminal window's state, so a second launch can ask it to open a tab.
    static RUNNER: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

/// A command System Settings left in `$XDG_RUNTIME_DIR/pear/terminal-run`, if any (it is taken, so it runs once).
fn take_requested_command() -> Option<String> {
    let path = std::path::Path::new(&std::env::var_os("XDG_RUNTIME_DIR")?).join("pear").join("terminal-run");
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn main() -> glib::ExitCode {
    if std::env::args().any(|a| a == "--info") {
        print_info();
        return glib::ExitCode::SUCCESS;
    }
    // One terminal for the whole session: starting it again raises the existing window.
    let app = gtk::Application::builder().application_id("org.pearui.terminal").build();
    app.connect_startup(|_| pear_ui::install_css(CSS));
    app.connect_activate(|app| {
        match app.windows().into_iter().next() {
            // Showing and hiding is done by the compositor (Super+T); starting it again just raises it.
            Some(window) => window.present(),
            None => build(app),
        }
        // Settings (Software Update, passwd...) leaves a command to run in a new tab.
        if let Some(command) = take_requested_command() {
            if let Some(ui) = RUNNER.with(|r| r.borrow().clone()) {
                ui.run_in_new_tab(&command);
            }
        }
    });
    app.run_with_args::<&str>(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_newest_first_without_repeats() {
        let text = "ls\ncd /tmp\nls\n\n#1700000000\nmake\n";
        assert_eq!(history_entries(text), vec!["make", "ls", "cd /tmp"]);
    }

    #[test]
    fn searching_history_ignores_case() {
        let all = vec!["git status".to_string(), "Git push".to_string(), "ls".to_string()];
        assert_eq!(filter_history(&all, "GIT"), vec!["git status", "Git push"]);
        assert_eq!(filter_history(&all, "  ").len(), 3);
        assert!(filter_history(&all, "zzz").is_empty());
    }

    #[test]
    fn the_chosen_shell_wins_then_the_login_shell() {
        let mut config = pear_core::Config::default();
        config.terminal_shell = "sh".into();
        // `sh` exists on every machine this runs on.
        assert_eq!(default_shell(&config).0, "sh");
        config.terminal_shell = "no-such-shell".into();
        assert!(!default_shell(&config).0.is_empty());
    }
}
