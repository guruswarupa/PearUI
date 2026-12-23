//! The full-screen power menu: Sleep, Restart, Shut Down, Log Out and Lock Screen in circles over the dimmed
//! desktop. Opened from the Pear menu, the chosen action counts down (30 seconds for Restart and Shut Down,
//! 10 for the rest) and then happens by itself; click it again to go right away, Cancel (or Esc) to stop.

use std::{cell::RefCell, process::Command, rc::Rc};

use gtk4::{self as gtk, glib, prelude::*};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Sleep,
    Restart,
    ShutDown,
    LogOut,
    Lock,
}

impl Action {
    pub fn parse(name: &str) -> Option<Action> {
        match name {
            "sleep" => Some(Action::Sleep),
            "restart" => Some(Action::Restart),
            "shutdown" => Some(Action::ShutDown),
            "logout" => Some(Action::LogOut),
            "lock" => Some(Action::Lock),
            _ => None,
        }
    }

    pub fn countdown(self) -> u32 {
        match self {
            Action::Restart | Action::ShutDown => 30,
            _ => 10,
        }
    }

    pub fn status(self, seconds: u32) -> String {
        match self {
            Action::Restart => format!("Restarting in {seconds} seconds"),
            Action::ShutDown => format!("Shutting down in {seconds} seconds"),
            Action::LogOut => format!("Logging out in {seconds} seconds"),
            Action::Sleep => format!("Going to sleep in {seconds} seconds"),
            Action::Lock => format!("Locking in {seconds} seconds"),
        }
    }

    fn run(self) {
        let ctl = |args: &[&str]| {
            let _ = Command::new("systemctl").args(args).spawn();
        };
        match self {
            Action::Sleep => ctl(&["suspend"]),
            Action::Restart => ctl(&["reboot"]),
            Action::ShutDown => ctl(&["poweroff"]),
            Action::LogOut => {
                pear_core::spawn_sibling_with("pear-system", &["quit"]);
            }
            Action::Lock => {
                if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
                    let dir = std::path::Path::new(&dir).join("pear");
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(dir.join("cmd"), "lock");
                }
            }
        }
    }
}

const BUTTONS: [(Action, &str, &str); 5] = [
    (Action::Sleep, "Sleep", "weather-clear-night-symbolic"),
    (Action::Restart, "Restart", "system-reboot-symbolic"),
    (Action::ShutDown, "Shut Down", "system-shutdown-symbolic"),
    (Action::LogOut, "Log Out", "system-log-out-symbolic"),
    (Action::Lock, "Lock Screen", "system-lock-screen-symbolic"),
];

struct State {
    pending: Option<Action>,
    left: u32,
    circles: Vec<(Action, gtk::Button)>,
    status: gtk::Label,
}

impl State {
    fn highlight(&self) {
        for (action, circle) in &self.circles {
            if self.pending == Some(*action) {
                circle.add_css_class("pending");
            } else {
                circle.remove_css_class("pending");
            }
        }
    }

    fn show_status(&self) {
        self.status.set_text(&self.pending.map(|a| a.status(self.left)).unwrap_or_default());
    }
}

pub fn show(app: &gtk::Application, preselect: Option<&str>) {
    let window = pear_ui::fullscreen_overlay(app, "pear-power", true);
    let status = gtk::Label::new(None);
    status.add_css_class("sys-status");

    let state = Rc::new(RefCell::new(State { pending: None, left: 0, circles: Vec::new(), status: status.clone() }));
    let timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));

    let run_now = {
        let window = window.clone();
        Rc::new(move |action: Action| {
            window.close();
            action.run();
        })
    };

    let stop = {
        let (state, timer) = (state.clone(), timer.clone());
        Rc::new(move || {
            if let Some(id) = timer.borrow_mut().take() {
                id.remove();
            }
            let mut s = state.borrow_mut();
            s.pending = None;
            s.status.set_text("");
            s.highlight();
        })
    };

    // Starts (or restarts) the countdown for an action.
    let choose: Rc<dyn Fn(Action, bool)> = {
        let (state, timer, run_now) = (state.clone(), timer.clone(), run_now.clone());
        Rc::new(move |action, count_down| {
            let already = state.borrow().pending == Some(action);
            if already || (!count_down && matches!(action, Action::Sleep | Action::Lock)) {
                run_now(action);
                return;
            }
            if let Some(id) = timer.borrow_mut().take() {
                id.remove();
            }
            {
                let mut s = state.borrow_mut();
                s.pending = Some(action);
                s.left = action.countdown();
                s.highlight();
                s.show_status();
            }
            let (state, run_now) = (state.clone(), run_now.clone());
            let id = glib::timeout_add_seconds_local(1, move || {
                let (due, pending) = {
                    let mut s = state.borrow_mut();
                    s.left = s.left.saturating_sub(1);
                    s.show_status();
                    (s.left == 0, s.pending)
                };
                match (due, pending) {
                    (true, Some(action)) => {
                        run_now(action);
                        glib::ControlFlow::Break
                    }
                    (_, None) => glib::ControlFlow::Break,
                    _ => glib::ControlFlow::Continue,
                }
            });
            *timer.borrow_mut() = Some(id);
        })
    };

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 36);
    row.set_halign(gtk::Align::Center);
    for (action, label, icon) in BUTTONS {
        let circle = gtk::Button::new();
        circle.add_css_class("sys-circle");
        circle.set_focusable(false);
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(34);
        circle.set_child(Some(&image));
        let choose = choose.clone();
        circle.connect_clicked(move |_| choose(action, false));
        let name = gtk::Label::new(Some(label));
        name.add_css_class("sys-circle-label");
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.append(&circle);
        column.append(&name);
        row.append(&column);
        state.borrow_mut().circles.push((action, circle));
    }

    let cancel = gtk::Button::with_label("Cancel");
    cancel.add_css_class("sys-cancel");
    cancel.set_focusable(false);
    cancel.set_halign(gtk::Align::Center);
    {
        let (state, stop, window) = (state.clone(), stop.clone(), window.clone());
        cancel.connect_clicked(move |_| {
            if state.borrow().pending.is_some() {
                stop();
            } else {
                window.close();
            }
        });
    }

    let stack = gtk::Box::new(gtk::Orientation::Vertical, 0);
    stack.set_halign(gtk::Align::Center);
    stack.set_valign(gtk::Align::Center);
    stack.set_vexpand(true);
    stack.append(&row);
    stack.append(&status);
    stack.append(&cancel);
    window.set_child(Some(&stack));

    // A click on empty space closes it (or cancels the countdown).
    let click = gtk::GestureClick::new();
    {
        let (window, stack_w) = (window.clone(), stack.clone());
        click.connect_pressed(move |_, _, x, y| {
            let mut w = stack_w.pick(x, y, gtk::PickFlags::DEFAULT);
            while let Some(widget) = w {
                if widget.is::<gtk::Button>() {
                    return;
                }
                w = widget.parent();
            }
            window.close();
        });
    }
    stack.add_controller(click);

    window.present();
    if let Some(action) = preselect.and_then(Action::parse) {
        choose(action, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_named_and_count_down_like_windows() {
        assert_eq!(Action::parse("shutdown"), Some(Action::ShutDown));
        assert_eq!(Action::parse("nonsense"), None);
        assert_eq!(Action::Restart.countdown(), 30);
        assert_eq!(Action::ShutDown.countdown(), 30);
        assert_eq!(Action::LogOut.countdown(), 10);
        assert_eq!(Action::Sleep.status(7), "Going to sleep in 7 seconds");
    }
}
