//! pear-greeter: the login screen at boot, for greetd (`command = "cage -s -- pear-greeter"`). It looks like the lock
//! screen; it logs in through greetd's socket and starts the PearUI session. Without a greetd socket (run it by hand to
//! look at it) it only checks the password and says so.

use std::{io::{Read, Write}, os::unix::net::UnixStream, rc::Rc};

use gtk4::{self as gtk, gio, glib, prelude::*};
use pear_login::{CSS, Login, all_users, check_password, current_user};
use serde_json::{Value, json};

fn request(stream: &mut UnixStream, value: &Value) -> Result<Value, String> {
    let body = value.to_string().into_bytes();
    stream.write_all(&(body.len() as u32).to_ne_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(&body).map_err(|e| e.to_string())?;
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; u32::from_ne_bytes(len) as usize];
    stream.read_exact(&mut buf).map_err(|e| e.to_string())?;
    serde_json::from_slice(&buf).map_err(|e| e.to_string())
}

/// Logs `user` in through greetd and starts the session. The error is what to tell the person.
fn greetd_login(user: &str, password: &str) -> Result<(), String> {
    let sock = std::env::var("GREETD_SOCK").map_err(|_| "no greetd".to_string())?;
    let mut s = UnixStream::connect(sock).map_err(|e| e.to_string())?;
    let mut reply = request(&mut s, &json!({"type": "create_session", "username": user}))?;
    loop {
        match reply["type"].as_str() {
            Some("auth_message") => {
                let kind = reply["auth_message_type"].as_str().unwrap_or("");
                let answer = if kind == "secret" || kind == "visible" { Some(password) } else { None };
                reply = request(&mut s, &json!({"type": "post_auth_message_response", "response": answer}))?;
            }
            Some("success") => break,
            _ => {
                let _ = request(&mut s, &json!({"type": "cancel_session"}));
                return Err("Incorrect password".into());
            }
        }
    }
    let reply = request(&mut s, &json!({"type": "start_session", "cmd": ["pearui-session"], "env": []}))?;
    if reply["type"] == "success" { Ok(()) } else { Err(reply["description"].as_str().unwrap_or("Could not start the session").to_string()) }
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id("org.pearui.greeter").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| pear_ui::install_css(CSS));
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("pear-login");
        window.set_title(Some("PearUI"));
        window.set_decorated(false);

        let mut users = all_users();
        if users.is_empty() {
            users.push(current_user());
        }
        let login = Login::new(users, 0);
        {
            let (l, app) = (Rc::clone(&login), app.clone());
            login.on_submit(move |user, password| {
                let (name, password) = (user.name.clone(), password.to_string());
                let (l, app) = (Rc::clone(&l), app.clone());
                glib::spawn_future_local(async move {
                    let result = gio::spawn_blocking(move || {
                        if std::env::var_os("GREETD_SOCK").is_some() {
                            greetd_login(&name, &password)
                        } else if check_password(&name, &password) {
                            println!("pear-greeter: password accepted (no greetd here, so no session is started)");
                            Ok(())
                        } else {
                            Err("Incorrect password".to_string())
                        }
                    })
                    .await
                    .unwrap_or_else(|_| Err("Could not log in".into()));
                    match result {
                        Ok(()) => app.quit(),
                        Err(e) => l.fail(&e),
                    }
                });
            });
        }
        window.set_child(Some(&login.root));
        window.fullscreen();
        window.present();
        login.entry.grab_focus();
    });
    app.run_with_args::<&str>(&[])
}
