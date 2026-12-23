//! pear-wallpaper: draws the desktop background on the layer-shell background layer.
//! Uses the image from `wallpaper = ...` in the config, or a built-in gradient.

use gtk4::{self as gtk, gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, Layer, LayerShell};

const CSS: &str = "
window.pear-wallpaper.fallback {
    background-image: linear-gradient(165deg, #1b2a4e 0%, #2f4f86 32%, #8a5a8c 62%, #e0875f 85%, #f4c27a 100%);
}
window.pear-wallpaper { background-color: #1b2a4e; }
";

/// The login screen runs as another user and cannot read your home folder, so the wallpaper is also left, scaled down,
/// where it can (`pearui-boot-setup` makes the folder). Without the folder this does nothing.
fn publish_for_login(path: Option<std::path::PathBuf>) {
    let Some(name) = std::env::var("USER").ok().filter(|n| !n.is_empty()) else { return };
    let dir = std::path::Path::new("/var/lib/pearui/login-wallpaper");
    if !dir.is_dir() {
        return;
    }
    let target = dir.join(format!("{name}.jpg"));
    std::thread::spawn(move || match path {
        Some(p) => {
            if let Ok(pix) = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(p, 1920, 1200, true) {
                let tmp = target.with_extension("tmp");
                if pix.savev(&tmp, "jpeg", &[("quality", "88")]).is_ok() {
                    let _ = std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o644));
                    let _ = std::fs::rename(&tmp, &target);
                }
            }
        }
        None => {
            let _ = std::fs::remove_file(&target);
        }
    });
}

fn build(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class("pear-wallpaper");

    window.init_layer_shell();
    window.set_namespace(Some("pear-wallpaper"));
    window.set_layer(Layer::Background);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }
    // -1: extend under the bar and Dock instead of being pushed out by them.
    window.set_exclusive_zone(-1);

    // Follow the wallpaper choice in Settings live.
    {
        let window = window.clone();
        let shown: std::cell::RefCell<Option<std::path::PathBuf>> = std::cell::RefCell::new(None);
        pear_ui::watch_config(move |config| {
            let wanted = config.wallpaper.filter(|p| p.is_file());
            if *shown.borrow() == wanted && window.child().is_some() | window.has_css_class("fallback") {
                return;
            }
            match &wanted {
                Some(path) => {
                    window.remove_css_class("fallback");
                    let picture = gtk::Picture::for_filename(path);
                    picture.set_content_fit(gtk::ContentFit::Cover);
                    window.set_child(Some(&picture));
                }
                None => {
                    window.set_child(None::<&gtk::Widget>);
                    window.add_css_class("fallback");
                }
            }
            publish_for_login(wanted.clone());
            *shown.borrow_mut() = wanted;
        });
    }
    window.present();
}

fn main() -> glib::ExitCode {
    let Some(_lock) = pear_core::single_instance("wallpaper") else {
        eprintln!("pear-wallpaper is already running");
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.pearui.wallpaper").build();
    app.connect_startup(|_| {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CSS);
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    });
    app.connect_activate(build);
    app.run()
}
