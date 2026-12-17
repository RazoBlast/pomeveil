use crate::ancs::paint::text;
use gtk::{
    cairo::{Context, LinearGradient, Operator},
    gdk, glib, pango,
    prelude::*,
};
use std::f64::consts::{PI, TAU};
type Result = std::result::Result<(), gtk::cairo::Error>;

fn rounded(c: &Context, w: f64, h: f64, r: f64) {
    c.new_sub_path();
    for (i, (x, y)) in [(w - r, r), (w - r, h - r), (r, h - r), (r, r)]
        .into_iter()
        .enumerate()
    {
        let a = i as f64 * PI / 2.;
        c.arc(x, y, r, a - PI / 2., a);
    }
    c.close_path();
}
fn spectrum(w: f64, h: f64, t: f64, alpha: f64) -> LinearGradient {
    let g = LinearGradient::new(0., 0., w, h);
    for (i, v) in [0.5, 1., 0.65, 0.95, 0.48].into_iter().enumerate() {
        g.add_color_stop_rgba(i as f64 / 4., v, v, v, alpha);
    }
    let mut matrix = gtk::cairo::Matrix::identity();
    matrix.translate(w * 0.16 * t.sin(), 0.);
    g.set_matrix(matrix);
    g
}
fn wave(c: &Context, width: f64, mid: f64, height: f64, time: f64) -> Result {
    c.save()?;
    c.translate(width / 2., mid);
    c.scale(width / 2., height);
    c.set_operator(Operator::Add);
    for (i, v) in [0.48, 0.92, 0.68, 1.].into_iter().enumerate() {
        let phase = time * (1. + i as f64 * 0.14) + i as f64 * 1.9;
        for (stretch, alpha) in [(1.55, 0.08), (1.18, 0.12), (1., 0.58)] {
            c.new_path();
            for dir in [1., -1.] {
                for j in 0..=160 {
                    let x = (j as f64 / 80. - 1.) * dir;
                    let envelope = (-5.5 * x * x).exp();
                    let y = (x * 8. + phase).sin() * 0.40;
                    let k = (x * 6. + phase * 0.7).cos().powi(2);
                    c.line_to(x, envelope * (y + dir * stretch * (0.1 + 0.35 * k)));
                }
            }
            c.close_path();
            c.set_source_rgba(v, v, v, alpha);
            c.fill()?;
        }
    }
    c.restore()
}
pub fn paint(
    c: &Context,
    w: f64,
    h: f64,
    d: &super::Display,
    animate: bool,
    full: bool,
    transparent: bool,
) -> Result {
    let t = if animate {
        glib::monotonic_time() as f64 / 340_000.
    } else {
        0.
    };
    let (width, height) = if full {
        c.set_source_rgba(0.014, 0.014, 0.014, 0.75);
        c.paint()?;
        rounded(c, w, h, 28.);
        for radius in (2..=38).rev() {
            let width = 2. * radius as f64;
            let alpha = if radius == 2 {
                0.8
            } else {
                0.36 * (-0.15 * radius as f64).exp()
            };
            c.set_source(spectrum(w, h, t * 0.2, alpha))?;
            c.set_line_width(width);
            c.stroke_preserve()?;
        }
        c.new_path();
        let width = 480f64.min(w - 64.);
        let height = (d.height() as f64 + 28.).min(h - 64.);
        c.translate(w - width - 32., 32.);
        (width, height)
    } else {
        (w, h)
    };
    rounded(c, width, height, 28.);
    let bg = LinearGradient::new(0., 0., 0., height);
    let a = if transparent { 0.94 } else { 1. };
    bg.add_color_stop_rgba(0., 0.14, 0.14, 0.14, a);
    bg.add_color_stop_rgba(1., 0.026, 0.026, 0.026, a);
    c.set_source(&bg)?;
    c.fill_preserve()?;
    c.set_source(spectrum(width, height, 0., 1.))?;
    c.set_line_width(1.3);
    c.stroke()?;
    c.set_source_rgb(1., 1., 1.);
    text(c, &d.title, (40., 27., width as i32 - 80), 17., true, true);
    text(c, "×", (width - 46., 25., 32), 19., false, true);
    let mid = if d.detail.is_empty() {
        height * 0.60
    } else {
        height - 44.
    };
    if !d.detail.is_empty() {
        let layout = pangocairo::functions::create_layout(c);
        let mut font = pango::FontDescription::from_string("SF Pro Display, Inter, sans-serif");
        font.set_absolute_size(if full { 19. } else { 16. } * pango::SCALE as f64);
        layout.set_font_description(Some(&font));
        layout.set_width((width as i32 - 54) * pango::SCALE);
        layout.set_height(((mid - 82.) as i32) * pango::SCALE);
        layout.set_wrap(pango::WrapMode::WordChar);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        layout.set_alignment(pango::Alignment::Center);
        layout.set_text(&d.detail);
        c.move_to(27., 53.);
        pangocairo::functions::show_layout(c, &layout);
    }
    wave(c, width, mid, if full { 46. } else { 31. }, t)
}

pub fn launcher(c: &Context, hover: bool) -> Result {
    c.arc(20., 20., 19.4, 0., TAU);
    let level = if hover { 0.21 } else { 0.05 };
    c.set_source_rgb(level, level, level);
    c.fill_preserve()?;
    c.set_source_rgba(1., 1., 1., if hover { 0.7 } else { 0.32 });
    c.set_line_width(1.);
    c.stroke()?;
    c.set_line_cap(gtk::cairo::LineCap::Round);
    c.set_line_width(2.4);
    c.set_source_rgb(1., 1., 1.);
    for (i, height) in [4., 11., 18., 9., 4.].into_iter().enumerate() {
        let x = 11. + 4.5 * i as f64;
        c.move_to(x, 20. - height / 2.);
        c.line_to(x, 20. + height / 2.);
    }
    c.stroke()
}
pub fn window() -> gtk::Window {
    let w = gtk::Window::builder()
        .title("Aira")
        .decorated(false)
        .build();
    w.add_css_class("aira-screen");
    let area = gtk::DrawingArea::new();
    area.set_draw_func(|_, c, width, height| {
        if let Some(d) = super::display() {
            let _ = paint(
                c,
                width as f64,
                height as f64,
                &d,
                crate::island::motion(),
                true,
                true,
            );
        }
    });
    let weak = area.downgrade();
    let mut previous = None;
    glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
        let Some(area) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let current = super::display();
        if previous != current
            || crate::island::motion() && current.as_ref().is_some_and(|d| d.busy)
        {
            area.queue_draw();
        }
        previous = current;
        glib::ControlFlow::Continue
    });
    let click = gtk::GestureClick::new();
    click.connect_released(|_, _, _, _| super::stop());
    area.add_controller(click);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, key, _, _| {
        if key == gdk::Key::Escape {
            super::stop();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    w.add_controller(keys);
    w.connect_close_request(|_| {
        super::stop();
        glib::Propagation::Stop
    });
    w.set_child(Some(&area));
    w
}

#[cfg(test)]
#[test]
#[ignore = "renders the local assistant preview"]
fn aira_preview() {
    use gtk::cairo::{Format, ImageSurface};
    gtk::init().unwrap();
    for (name, w, h, detail) in [
        ("button", 40, 40, ""),
        ("listen", 440, 132, ""),
        (
            "answer",
            440,
            190,
            "The capital of France is Paris. It sits along the Seine in the north of the country.",
        ),
        ("glow", 980, 550, "The capital of France is Paris."),
    ] {
        let mut image = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        let c = Context::new(&image).unwrap();
        let d = super::Display {
            title: if detail.is_empty() {
                "Listening…".into()
            } else {
                "Aira".into()
            },
            detail: detail.into(),
            busy: true,
        };
        if name == "button" {
            launcher(&c, false).unwrap();
        } else {
            paint(&c, w as f64, h as f64, &d, false, name == "glow", true).unwrap();
        }
        drop(c);
        let stride = image.stride() as usize;
        let data = glib::Bytes::from_owned(image.data().unwrap().to_vec());
        gdk::MemoryTexture::new(
            w,
            h,
            gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &data,
            stride,
        )
        .save_to_png(format!("target/aira/{name}.png"))
        .unwrap();
    }
}
