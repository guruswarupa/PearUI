//! The look of PearUI's lock screen and login screen, after macOS: the wallpaper dimmed, the date and a big clock at
//! the top, the person's picture and name, a password field with a round arrow, and Sleep / Restart / Shut Down at
//! the bottom. `pear-lock` (the lock screen, a layer over the whole desktop) and `pear-greeter` (the login screen
//! at boot, for greetd) both show this and differ only in how they check the password.

use std::{cell::{Cell, RefCell}, io::Write, path::PathBuf, process::{Command, Stdio}, rc::Rc, time::Duration};

use gtk4::{self as gtk, gdk_pixbuf::Pixbuf, glib, prelude::*};

pub const CSS: &str = "
window.pear-login { background: black; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; color: white; }
.lg-date { font-size: 22px; font-weight: 600; color: white; text-shadow: 0 1px 6px rgba(0,0,0,0.35); }
.lg-time { font-size: 104px; font-weight: 700; color: white; text-shadow: 0 2px 14px rgba(0,0,0,0.35); }
.lg-name { font-size: 20px; font-weight: 600; color: white; text-shadow: 0 1px 6px rgba(0,0,0,0.45); }
.lg-hint { font-size: 12.5px; color: rgba(255,255,255,0.75); text-shadow: 0 1px 4px rgba(0,0,0,0.5); }
.lg-hint.error { color: #FFB4AE; }
box.lg-field { background: rgba(255,255,255,0.28); border-radius: 999px; padding: 2px 3px 2px 14px; min-height: 30px; }
box.lg-field:focus-within { background: rgba(255,255,255,0.38); }
box.lg-field passwordentry, box.lg-field passwordentry text, box.lg-field entry { background: none; border: none; box-shadow: none; outline: none; color: white; min-height: 26px; padding: 0; caret-color: white; }
box.lg-field passwordentry > text > placeholder { color: rgba(255,255,255,0.7); }
button.lg-go { background: rgba(255,255,255,0.35); color: white; border: none; box-shadow: none; border-radius: 999px; min-width: 26px; min-height: 26px; padding: 0; }
button.lg-go:hover { background: rgba(255,255,255,0.55); }
button.lg-power { background: none; border: none; box-shadow: none; padding: 0; min-height: 0; min-width: 0; color: white; }
.lg-circle { background: rgba(255,255,255,0.22); border-radius: 999px; min-width: 40px; min-height: 40px; }
button.lg-power:hover .lg-circle { background: rgba(255,255,255,0.40); }
.lg-power-label { font-size: 12px; color: rgba(255,255,255,0.85); text-shadow: 0 1px 4px rgba(0,0,0,0.5); }
button.lg-user { background: none; border: none; box-shadow: none; padding: 0; min-height: 0; min-width: 0; }
";

// ---------------------------------------------------------------- people

#[derive(Clone, Debug)]
pub struct User {
    pub name: String,
    pub full: String,
    pub home: PathBuf,
    pub uid: u32,
}

fn users_from_passwd(text: &str) -> Vec<User> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(':').collect();
            if f.len() < 7 {
                return None;
            }
            let uid: u32 = f[2].parse().ok()?;
            let shell = f[6];
            let full = f[4].split(',').next().unwrap_or("").trim();
            Some(User {
                name: f[0].to_string(),
                full: if full.is_empty() { f[0].to_string() } else { full.to_string() },
                home: PathBuf::from(f[5]),
                uid,
            })
            .filter(|_| (1000..60000).contains(&uid) && !shell.ends_with("nologin") && !shell.ends_with("/false"))
        })
        .collect()
}

/// The people who can log in on this computer.
pub fn all_users() -> Vec<User> {
    users_from_passwd(&std::fs::read_to_string("/etc/passwd").unwrap_or_default())
}

/// Whoever is running this program (the lock screen is for them).
pub fn current_user() -> User {
    let name = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default();
    let text = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    users_from_passwd(&text).into_iter().find(|u| u.name == name).unwrap_or_else(|| User {
        full: name.clone(),
        name,
        home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(),
        uid: 1000,
    })
}

fn picture_of(user: &User) -> Option<PathBuf> {
    [user.home.join(".face"), PathBuf::from(format!("/var/lib/AccountsService/icons/{}", user.name))].into_iter().find(|p| p.is_file())
}

/// The wallpaper that person chose in PearUI, if their settings can be read.
pub fn wallpaper_of(user: &User) -> Option<PathBuf> {
    let own = std::fs::read_to_string(user.home.join(".config/pear/config"))
        .ok()
        .and_then(|text| pear_core::Config::parse(&text).wallpaper)
        .filter(|p| std::fs::File::open(p).is_ok());
    // The login screen cannot read a private home folder: pear-wallpaper leaves a copy where it can.
    own.or_else(|| Some(PathBuf::from(format!("/var/lib/pearui/login-wallpaper/{}.jpg", user.name))).filter(|p| p.is_file()))
}

/// Checks a password for the person running this program, with the system's own helper (the one the screen savers use).
/// It waits a moment after a wrong one, so run it off the main thread.
pub fn check_password(user: &str, password: &str) -> bool {
    let helper = ["/usr/bin/unix_chkpwd", "/usr/sbin/unix_chkpwd", "/sbin/unix_chkpwd", "/usr/lib/unix_chkpwd"].into_iter().find(|p| std::path::Path::new(p).exists());
    let Some(helper) = helper else { return false };
    let Ok(mut child) = Command::new(helper).args([user, "nullok"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    if let Some(mut stdin) = child.stdin.take() {
        let mut bytes = password.as_bytes().to_vec();
        bytes.push(0);
        let _ = stdin.write_all(&bytes);
    }
    child.wait().is_ok_and(|s| s.success())
}

// ---------------------------------------------------------------- the picture

fn draw_person(cr: &gtk::cairo::Context, size: f64) {
    // The grey disc with a head and shoulders, as macOS shows for a person with no picture.
    let r = size / 2.0;
    let g = gtk::cairo::LinearGradient::new(0.0, 0.0, 0.0, size);
    g.add_color_stop_rgb(0.0, 0.70, 0.71, 0.74);
    g.add_color_stop_rgb(1.0, 0.50, 0.51, 0.55);
    cr.arc(r, r, r, 0.0, std::f64::consts::TAU);
    let _ = cr.set_source(&g);
    let _ = cr.fill_preserve();
    cr.clip();
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.85);
    cr.arc(r, size * 0.38, size * 0.17, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();
    cr.save().ok();
    cr.translate(r, size * 1.02);
    cr.scale(size * 0.36, size * 0.40);
    cr.arc(0.0, 0.0, 1.0, std::f64::consts::PI, std::f64::consts::TAU);
    cr.restore().ok();
    let _ = cr.fill();
}

fn avatar(user: &User, size: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    let picture = picture_of(user).and_then(|p| Pixbuf::from_file_at_scale(p, size * 2, size * 2, false).ok());
    area.set_draw_func(move |_, cr, w, _| {
        let s = w as f64;
        match &picture {
            Some(pix) => {
                cr.arc(s / 2.0, s / 2.0, s / 2.0, 0.0, std::f64::consts::TAU);
                cr.clip();
                cr.scale(s / pix.width() as f64, s / pix.height() as f64);
                cr.set_source_pixbuf(pix, 0.0, 0.0);
                let _ = cr.paint();
            }
            None => draw_person(cr, s),
        }
    });
    area
}

// ---------------------------------------------------------------- the view

type Submit = Rc<dyn Fn(&User, &str)>;

pub struct Login {
    pub root: gtk::Overlay,
    pub entry: gtk::PasswordEntry,
    hint: gtk::Label,
    name: gtk::Label,
    avatar_slot: gtk::Box,
    field: gtk::Box,
    go: gtk::Button,
    users: Vec<User>,
    selected: Cell<usize>,
    busy: Cell<bool>,
    submit: RefCell<Option<Submit>>,
    wallpaper: RefCell<Option<Pixbuf>>,
    bg: gtk::DrawingArea,
}

fn power_button(icon: &str, text: &str, command: &'static [&'static str]) -> gtk::Button {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let circle = gtk::Box::new(gtk::Orientation::Vertical, 0);
    circle.add_css_class("lg-circle");
    circle.set_halign(gtk::Align::Center);
    let image = gtk::Image::from_icon_name(icon);
    image.set_pixel_size(18);
    image.set_valign(gtk::Align::Center);
    image.set_vexpand(true);
    circle.append(&image);
    let label = gtk::Label::new(Some(text));
    label.add_css_class("lg-power-label");
    column.append(&circle);
    column.append(&label);
    let b = gtk::Button::new();
    b.set_child(Some(&column));
    b.add_css_class("lg-power");
    b.set_focusable(false);
    b.connect_clicked(move |_| {
        let _ = Command::new("systemctl").args(command).spawn();
    });
    b
}

impl Login {
    pub fn new(users: Vec<User>, selected: usize) -> Rc<Login> {
        let root = gtk::Overlay::new();

        let bg = gtk::DrawingArea::new();
        bg.set_hexpand(true);
        bg.set_vexpand(true);
        root.set_child(Some(&bg));

        let date = gtk::Label::new(None);
        date.add_css_class("lg-date");
        let time = gtk::Label::new(None);
        time.add_css_class("lg-time");
        let top = gtk::Box::new(gtk::Orientation::Vertical, 0);
        top.set_halign(gtk::Align::Center);
        top.set_valign(gtk::Align::Start);
        top.set_margin_top(70);
        top.append(&date);
        top.append(&time);

        let avatar_slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        avatar_slot.set_halign(gtk::Align::Center);
        let name = gtk::Label::new(None);
        name.add_css_class("lg-name");

        let entry = gtk::PasswordEntry::new();
        entry.set_show_peek_icon(false);
        entry.set_placeholder_text(Some("Enter Password"));
        entry.set_hexpand(true);
        let go = gtk::Button::from_icon_name("go-next-symbolic");
        go.add_css_class("lg-go");
        go.set_focusable(false);
        let field = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        field.add_css_class("lg-field");
        field.set_size_request(232, -1);
        field.set_halign(gtk::Align::Center);
        field.append(&entry);
        field.append(&go);
        let hint = gtk::Label::new(None);
        hint.add_css_class("lg-hint");

        let center = gtk::Box::new(gtk::Orientation::Vertical, 10);
        center.set_halign(gtk::Align::Center);
        center.set_valign(gtk::Align::Center);
        center.set_margin_top(150);
        center.append(&avatar_slot);
        center.append(&name);
        center.append(&field);
        center.append(&hint);

        let power = gtk::Box::new(gtk::Orientation::Horizontal, 34);
        power.set_halign(gtk::Align::Center);
        power.set_valign(gtk::Align::End);
        power.set_margin_bottom(46);
        power.append(&power_button("weather-clear-night-symbolic", "Sleep", &["suspend"]));
        power.append(&power_button("view-refresh-symbolic", "Restart", &["reboot"]));
        power.append(&power_button("system-shutdown-symbolic", "Shut Down", &["poweroff"]));

        root.add_overlay(&top);
        root.add_overlay(&center);
        root.add_overlay(&power);

        let me = Rc::new(Login {
            root,
            entry,
            hint,
            name,
            avatar_slot,
            field,
            go,
            users,
            selected: Cell::new(selected),
            busy: Cell::new(false),
            submit: RefCell::new(None),
            wallpaper: RefCell::new(None),
            bg,
        });

        // the clock
        let tick = {
            let (date, time) = (date.clone(), time.clone());
            move || {
                if let Ok(now) = glib::DateTime::now_local() {
                    date.set_text(&now.format("%A %-d %B").map(|s| s.to_string()).unwrap_or_default());
                    time.set_text(&now.format("%-H:%M").map(|s| s.to_string()).unwrap_or_default());
                }
            }
        };
        tick();
        glib::timeout_add_local(Duration::from_secs(1), move || {
            tick();
            glib::ControlFlow::Continue
        });

        // the background
        {
            let m = Rc::clone(&me);
            me.bg.set_draw_func(move |_, cr, w, h| {
                let (w, h) = (w as f64, h as f64);
                match m.wallpaper.borrow().as_ref() {
                    Some(pix) => {
                        let (pw, ph) = (pix.width() as f64, pix.height() as f64);
                        let scale = (w / pw).max(h / ph);
                        cr.save().ok();
                        cr.translate((w - pw * scale) / 2.0, (h - ph * scale) / 2.0);
                        cr.scale(scale, scale);
                        cr.set_source_pixbuf(pix, 0.0, 0.0);
                        let _ = cr.paint();
                        cr.restore().ok();
                    }
                    None => pear_ui::paint_blurred_wallpaper(cr, w, h),
                }
                // a little darker at the top and bottom, where the text is
                let g = gtk::cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
                g.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.38);
                g.add_color_stop_rgba(0.45, 0.0, 0.0, 0.0, 0.10);
                g.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.42);
                let _ = cr.set_source(&g);
                let _ = cr.paint();
            });
        }

        // sending the password
        {
            let m = Rc::downgrade(&me);
            let send = move || {
                let Some(m) = m.upgrade() else { return };
                m.send();
            };
            let s1 = send.clone();
            me.entry.connect_activate(move |_| s1());
            me.go.connect_clicked(move |_| send());
        }
        me.select(selected);
        me
    }

    pub fn on_submit(&self, f: impl Fn(&User, &str) + 'static) {
        *self.submit.borrow_mut() = Some(Rc::new(f));
    }

    pub fn user(&self) -> User {
        self.users[self.selected.get().min(self.users.len().saturating_sub(1))].clone()
    }

    fn send(&self) {
        if self.busy.get() {
            return;
        }
        let pw = self.entry.text().to_string();
        if pw.is_empty() {
            return;
        }
        self.set_busy(true);
        self.hint.remove_css_class("error");
        self.hint.set_text("");
        let submit = self.submit.borrow().clone();
        if let Some(f) = submit {
            f(&self.user(), &pw);
        }
    }

    pub fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        self.field.set_sensitive(!busy);
        if !busy {
            self.entry.grab_focus();
        }
    }

    /// A wrong password: the field shakes, as it does on a Mac, and says so.
    pub fn fail(self: &Rc<Self>, message: &str) {
        self.set_busy(false);
        self.entry.set_text("");
        self.hint.add_css_class("error");
        self.hint.set_text(message);
        let step = Rc::new(Cell::new(0usize));
        let offsets: [i32; 9] = [-14, 12, -10, 8, -6, 4, -2, 1, 0];
        let field = self.field.clone();
        glib::timeout_add_local(Duration::from_millis(45), move || {
            let o = offsets[step.get()];
            field.set_margin_start(o.max(0) * 2);
            field.set_margin_end((-o).max(0) * 2);
            step.set(step.get() + 1);
            if step.get() >= offsets.len() { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
        });
    }

    /// Shows a person: their picture, their name, and their wallpaper behind.
    pub fn select(self: &Rc<Self>, index: usize) {
        if self.users.is_empty() {
            return;
        }
        let index = index.min(self.users.len() - 1);
        self.selected.set(index);
        let user = self.users[index].clone();
        while let Some(c) = self.avatar_slot.first_child() {
            self.avatar_slot.remove(&c);
        }
        let others: Vec<(usize, User)> = self.users.iter().cloned().enumerate().filter(|(i, _)| *i != index).collect();
        for (i, u) in others.iter().take(3) {
            let b = gtk::Button::new();
            b.add_css_class("lg-user");
            b.set_child(Some(&avatar(u, 36)));
            b.set_tooltip_text(Some(&u.full));
            b.set_valign(gtk::Align::End);
            b.set_margin_end(18);
            let (me, i) = (Rc::clone(self), *i);
            b.connect_clicked(move |_| me.select(i));
            self.avatar_slot.append(&b);
        }
        let big = avatar(&user, 96);
        self.avatar_slot.append(&big);
        self.name.set_text(&user.full);
        self.entry.set_text("");
        self.hint.set_text("");
        let wall = wallpaper_of(&user).and_then(|p| Pixbuf::from_file_at_scale(p, 2200, 1400, true).ok());
        *self.wallpaper.borrow_mut() = wall;
        self.bg.queue_draw();
        self.entry.grab_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_people_who_can_log_in() {
        let text = "root:x:0:0:root:/root:/bin/bash\nme:x:1000:1000:Me Myself,,,:/home/me:/bin/zsh\nsvc:x:1001:1001::/var/svc:/usr/sbin/nologin\nnobody:x:65534:65534::/:/bin/false\n";
        let users = users_from_passwd(text);
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].name, "me");
        assert_eq!(users[0].full, "Me Myself");
    }
}
