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
