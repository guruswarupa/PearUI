//! pear-notify: the notification service. It takes the place of the desktop's own (`org.freedesktop.Notifications`),
//! shows a frosted banner in the top right corner for each notification, keeps a history for the bell in the
//! menu bar, and stays quiet while Focus is on.
//!
//! Files in `$XDG_RUNTIME_DIR/pear/`:
//!   `notifications`   the history, one line per notification: id, app, time, summary, body, icon (tab separated)
//!   `notify-cmd`      what the bell asks for: `clear`, or `dismiss <id>`

use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc, time::Duration};

use gtk4::{self as gtk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const XML: &str = r#"<node><interface name='org.freedesktop.Notifications'>
<method name='GetCapabilities'><arg type='as' direction='out'/></method>
<method name='Notify'>
  <arg type='s' name='app_name' direction='in'/><arg type='u' name='replaces_id' direction='in'/><arg type='s' name='app_icon' direction='in'/>
  <arg type='s' name='summary' direction='in'/><arg type='s' name='body' direction='in'/><arg type='as' name='actions' direction='in'/>
  <arg type='a{sv}' name='hints' direction='in'/><arg type='i' name='expire_timeout' direction='in'/><arg type='u' direction='out'/>
</method>
<method name='CloseNotification'><arg type='u' direction='in'/></method>
<method name='GetServerInformation'><arg type='s' direction='out'/><arg type='s' direction='out'/><arg type='s' direction='out'/><arg type='s' direction='out'/></method>
<signal name='NotificationClosed'><arg type='u'/><arg type='u'/></signal>
<signal name='ActionInvoked'><arg type='u'/><arg type='s'/></signal>
</interface></node>"#;

const CSS: &str = "
window.pear-notify { background: transparent; }
.note { color: @pear_text; padding: 11px 12px; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; }
.note-app { font-size: 11px; opacity: 0.6; }
.note-summary { font-size: 13px; font-weight: 600; }
.note-body { font-size: 12.5px; opacity: 0.85; }
button.note-close { background: none; border: none; box-shadow: none; padding: 2px 5px; min-height: 0; min-width: 0; border-radius: 10px; color: @pear_secondary; opacity: 0; }
.note:hover button.note-close { opacity: 1; }
button.note-close:hover { background: alpha(@pear_text, 0.14); color: @pear_text; }
";

#[derive(Clone)]
struct Note {
    id: u32,
    app: String,
    time: i64,
    summary: String,
    body: String,
    icon: String,
}

struct Service {
    conn: RefCell<Option<gio::DBusConnection>>,
    window: gtk::ApplicationWindow,
    list: gtk::Box,
    banners: RefCell<Vec<(u32, gtk::Widget)>>,
    history: RefCell<Vec<Note>>,
    next_id: RefCell<u32>,
    focus: RefCell<bool>,
    banners_on: RefCell<bool>,
}

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("pear"))
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

impl Service {
    fn save_history(&self) {
        let Some(dir) = run_dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        let text: Vec<String> = self.history.borrow().iter().map(|n| format!("{}\t{}\t{}\t{}\t{}\t{}", n.id, escape(&n.app), n.time, escape(&n.summary), escape(&n.body), escape(&n.icon))).collect();
        let tmp = dir.join("notifications.tmp");
        if std::fs::write(&tmp, text.join("\n")).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("notifications"));
        }
    }

    fn emit(&self, signal: &str, params: glib::Variant) {
        if let Some(conn) = self.conn.borrow().as_ref() {
            let _ = conn.emit_signal(None, "/org/freedesktop/Notifications", "org.freedesktop.Notifications", signal, Some(&params));
        }
    }

    fn close(self: &Rc<Self>, id: u32, reason: u32) {
        let mut b = self.banners.borrow_mut();
        if let Some(i) = b.iter().position(|(n, _)| *n == id) {
            let (_, w) = b.remove(i);
            self.list.remove(&w);
            self.emit("NotificationClosed", (id, reason).to_variant());
        }
        if b.is_empty() {
            self.window.set_visible(false);
        }
    }

    fn show_banner(self: &Rc<Self>, note: &Note, actions: &[String], timeout: i32, critical: bool) {
        // A replaced notification takes the old one's place.
        let old = self.banners.borrow().iter().position(|(n, _)| *n == note.id);
        if let Some(i) = old {
            let (_, w) = self.banners.borrow_mut().remove(i);
            self.list.remove(&w);
        }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("note");
        let icon = if note.icon.starts_with('/') {
            gtk::Image::from_file(&note.icon)
        } else if !note.icon.is_empty() {
            gtk::Image::from_icon_name(&note.icon)
        } else {
            gtk::Image::from_icon_name("dialog-information")
        };
        icon.set_pixel_size(36);
        icon.set_valign(gtk::Align::Start);
        let text = gtk::Box::new(gtk::Orientation::Vertical, 1);
        text.set_hexpand(true);
        let mk = |s: &str, class: &str, lines: i32| {
            let l = gtk::Label::new(Some(s));
            l.add_css_class(class);
            l.set_xalign(0.0);
            l.set_wrap(true);
            l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            l.set_lines(lines);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            l.set_max_width_chars(34);
            l
        };
        text.append(&mk(&note.app.to_uppercase(), "note-app", 1));
        text.append(&mk(&note.summary, "note-summary", 2));
        if !note.body.is_empty() {
            // Bodies may carry a little markup; show it as plain text.
            let plain = note.body.replace("<b>", "").replace("</b>", "").replace("<i>", "").replace("</i>", "").replace("<u>", "").replace("</u>", "");
            text.append(&mk(&plain, "note-body", 3));
        }
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("note-close");
        close.set_valign(gtk::Align::Start);
        close.set_focusable(false);
        row.append(&icon);
        row.append(&text);
        row.append(&close);

        let holder = gtk::Overlay::new();
        holder.set_child(Some(&pear_ui::frost_top_right(14.0)));
        holder.add_overlay(&row);
        holder.set_measure_overlay(&row, true);
        holder.set_width_request(340);
        holder.set_margin_bottom(8);

        let id = note.id;
        {
            let me = self.clone();
            close.connect_clicked(move |_| me.close(id, 2));
        }
        let click = gtk::GestureClick::new();
        {
            let (me, has_default) = (self.clone(), actions.iter().any(|a| a == "default"));
            click.connect_released(move |_, _, _, _| {
                if has_default {
                    me.emit("ActionInvoked", (id, "default").to_variant());
                }
                me.close(id, 2);
            });
        }
        row.add_controller(click);

        self.list.prepend(&holder);
        self.banners.borrow_mut().push((id, holder.clone().upcast()));
        self.window.set_visible(true);
        self.window.present();

        // They go by themselves (critical ones and ones that ask for no timeout stay).
        let ms = match timeout {
            0 => 0,
            t if t > 0 => t as u32,
            _ => 5000,
        };
        if ms > 0 && !critical {
            let me = self.clone();
            glib::timeout_add_local_once(Duration::from_millis(ms as u64), move || me.close(id, 1));
        }
    }

    fn notify(self: &Rc<Self>, params: glib::Variant) -> u32 {
        let Some((app, replaces, icon, summary, body, actions, hints, timeout)) =
            params.get::<(String, u32, String, String, String, Vec<String>, HashMap<String, glib::Variant>, i32)>()
        else {
            return 0;
        };
        let id = if replaces != 0 {
            replaces
        } else {
            let mut n = self.next_id.borrow_mut();
            *n += 1;
            *n
        };
        let urgency = hints.get("urgency").and_then(|v| v.get::<u8>()).unwrap_or(1);
        let icon = hints.get("image-path").and_then(|v| v.get::<String>()).unwrap_or(icon);
        let app = if app.is_empty() { "Notification".to_string() } else { app };
        let now = glib::real_time() / 1_000_000;
        let note = Note { id, app, time: now, summary, body, icon };
        {
            let mut h = self.history.borrow_mut();
            h.retain(|n| n.id != id);
            h.push(note.clone());
            let extra = h.len().saturating_sub(60);
            h.drain(..extra);
        }
        self.save_history();
        // Transient ones (a volume bar, say) are not kept in the history but are still shown.
        let quiet = *self.focus.borrow() && urgency < 2;
        if *self.banners_on.borrow() && !quiet {
            self.show_banner(&note, &actions, timeout, urgency >= 2);
        }
        id
    }

    /// What the bell asked for.
    fn poll_commands(self: &Rc<Self>) {
        let Some(dir) = run_dir() else { return };
        let file = dir.join("notify-cmd");
        let Ok(text) = std::fs::read_to_string(&file) else { return };
        let _ = std::fs::remove_file(&file);
        for line in text.lines() {
            if line.trim() == "clear" {
                let ids: Vec<u32> = self.history.borrow().iter().map(|n| n.id).collect();
                self.history.borrow_mut().clear();
                for id in ids {
                    self.close(id, 2);
                }
            } else if let Some(id) = line.strip_prefix("dismiss ").and_then(|n| n.trim().parse::<u32>().ok()) {
                self.history.borrow_mut().retain(|n| n.id != id);
                self.close(id, 2);
            }
        }
        self.save_history();
    }
}

fn main() -> glib::ExitCode {
    let Some(_lock) = pear_core::single_instance("notify") else {
        eprintln!("pear-notify is already running");
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.pearui.notify").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| pear_ui::install_css(CSS));
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("pear-notify");
        window.init_layer_shell();
        window.set_namespace(Some("pear-notify"));
        window.set_layer(Layer::Overlay);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Right, true);
        window.set_margin(Edge::Top, 38);
        window.set_margin(Edge::Right, 10);
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::None);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        window.set_child(Some(&list));
        // A window with nothing in it is never shown; the first banner brings it up.
        let service = Rc::new(Service {
            conn: RefCell::new(None),
            window: window.clone(),
            list,
            banners: RefCell::new(Vec::new()),
            history: RefCell::new(Vec::new()),
            next_id: RefCell::new(0),
            focus: RefCell::new(false),
            banners_on: RefCell::new(true),
        });
        std::mem::forget(window);

        {
            let service = service.clone();
            pear_ui::watch_config(move |c| {
                *service.focus.borrow_mut() = c.focus_active();
                *service.banners_on.borrow_mut() = c.notification_banners;
            });
        }
        {
            // Focus can end by itself at a set time.
            let for_focus = service.clone();
            glib::timeout_add_local(Duration::from_secs(5), move || {
                *for_focus.focus.borrow_mut() = pear_core::Config::load().focus_active();
                glib::ControlFlow::Continue
            });
            let for_cmds = service.clone();
            let slow = std::cell::Cell::new(0u32);
            glib::timeout_add_local(Duration::from_millis(200), move || {
                if pear_core::efficiency::skip(&slow) {
                    return glib::ControlFlow::Continue;
                }
                for_cmds.poll_commands();
                glib::ControlFlow::Continue
            });
        }
        service.save_history();

        let info = gio::DBusNodeInfo::for_xml(XML).expect("interface xml");
        let iface = info.lookup_interface("org.freedesktop.Notifications").expect("interface");
        let on_bus = service.clone();
        let owner = gio::bus_own_name(
            gio::BusType::Session,
            "org.freedesktop.Notifications",
            gio::BusNameOwnerFlags::REPLACE | gio::BusNameOwnerFlags::ALLOW_REPLACEMENT,
            move |conn, _| {
                *on_bus.conn.borrow_mut() = Some(conn.clone());
                let service = on_bus.clone();
                let result = conn
                    .register_object("/org/freedesktop/Notifications", &iface)
                    .method_call(move |_, _, _, _, method, params, invocation| match method {
                        "Notify" => {
                            let id = service.notify(params);
                            invocation.return_value(Some(&(id,).to_variant()));
                        }
                        "CloseNotification" => {
                            if let Some((id,)) = params.get::<(u32,)>() {
                                service.close(id, 3);
                                service.history.borrow_mut().retain(|n| n.id != id);
                                service.save_history();
                            }
                            invocation.return_value(None);
                        }
                        "GetCapabilities" => {
                            invocation.return_value(Some(&(vec!["body", "body-markup", "actions", "icon-static", "persistence"],).to_variant()));
                        }
                        "GetServerInformation" => {
                            invocation.return_value(Some(&("PearUI", "PearUI", env!("CARGO_PKG_VERSION"), "1.2").to_variant()));
                        }
                        other => invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", &format!("no method {other}")),
                    })
                    .build();
                if let Err(e) = result {
                    eprintln!("pear-notify: could not register: {e}");
                }
            },
            |_, _| {},
            |_, name| eprintln!("pear-notify: could not own {name} (is another notification service running?)"),
        );
        std::mem::forget(owner);
    });
    app.run_with_args::<&str>(&[])
}
