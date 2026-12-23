//! Draws the white pear for the boot animation (packaging/plymouth/pearui/logo.png): `cargo run -p pear-lock --example logo -- out.png`.
use gtk4::cairo;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    // the progress bar's track and fill: a rounded line, 200 x 8
    for (name, alpha) in [("bar-track.png", 0.28), ("bar-fill.png", 1.0)] {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 200, 8).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        cr.set_source_rgba(1.0, 1.0, 1.0, alpha);
        cr.arc(4.0, 4.0, 4.0, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
        cr.arc(196.0, 4.0, 4.0, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        cr.close_path();
        cr.fill().unwrap();
        drop(cr);
        surface.write_to_png(&mut std::fs::File::create(dir.join(name)).unwrap()).unwrap();
    }
    let out = dir.join("logo.png");
    let size = 256;
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size).unwrap();
    let cr = cairo::Context::new(&surface).unwrap();
    let s = size as f64 / 16.0;
    cr.scale(s, s);
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.move_to(8.0, 3.0);
    cr.curve_to(9.3, 3.0, 10.0, 4.2, 10.3, 5.6);
    cr.curve_to(10.6, 7.0, 13.2, 8.6, 13.2, 11.4);
    cr.curve_to(13.2, 14.2, 10.9, 15.6, 8.0, 15.6);
    cr.curve_to(5.1, 15.6, 2.8, 14.2, 2.8, 11.4);
    cr.curve_to(2.8, 8.6, 5.4, 7.0, 5.7, 5.6);
    cr.curve_to(6.0, 4.2, 6.7, 3.0, 8.0, 3.0);
    cr.close_path();
    cr.fill().unwrap();
    cr.save().unwrap();
    cr.set_operator(cairo::Operator::Clear);
    cr.arc(13.7, 9.8, 2.3, 0.0, std::f64::consts::TAU);
    cr.fill().unwrap();
    cr.restore().unwrap();
    cr.move_to(7.75, 3.3);
    cr.line_to(8.05, 1.1);
    cr.line_to(8.55, 1.15);
    cr.line_to(8.3, 3.3);
    cr.close_path();
    cr.fill().unwrap();
    cr.move_to(8.5, 2.6);
    cr.curve_to(8.9, 1.2, 10.5, 0.5, 11.8, 0.8);
    cr.curve_to(11.4, 2.2, 9.9, 2.9, 8.5, 2.6);
    cr.close_path();
    cr.fill().unwrap();
    drop(cr);
    let mut f = std::fs::File::create(out).unwrap();
    surface.write_to_png(&mut f).unwrap();
}
