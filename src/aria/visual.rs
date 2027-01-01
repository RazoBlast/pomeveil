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
use super::live::{Choice, Review};
impl Review {
    fn buttons(self, width: f64, height: f64) -> Vec<(Choice, &'static str, f64, f64, f64)> {
        let end = if self.more {
            (Choice::Next, "Next")
        } else {
            (Choice::Approve, "Approve")
        };
        let mut items = vec![(Choice::Cancel, "Cancel"), end];
        if self.app && !self.more {
            items.insert(1, (Choice::Always, "Permanently allow"));
        }
        let gap = 9.;
        let space = width - 44. - gap * (items.len() - 1) as f64;
        let mut x = 22.;
        let triple = items.len() == 3;
        items
            .into_iter()
            .map(|(choice, label)| {
                let w = space
                    * if !triple {
                        0.5
                    } else if choice == Choice::Always {
                        0.46
                    } else {
                        0.27
                    };
                let button = (choice, label, x, height - 58., w);
                x += w + gap;
                button
            })
            .collect()
    }
    pub(crate) fn hit(self, w: f64, h: f64, x: f64, y: f64) -> Option<Choice> {
        self.buttons(w, h)
            .into_iter()
            .find(|(_, _, left, top, width)| {
                x >= *left && x <= left + width && y >= *top && y <= top + 38.
            })
            .map(|b| b.0)
    }
    fn draw(self, c: &Context, width: f64, height: f64) -> Result {
        for (choice, label, x, y, w) in self.buttons(width, height) {
            c.save()?;
            c.translate(x, y);
            rounded(c, w, 38., 19.);
            let primary = matches!(choice, Choice::Approve | Choice::Next);
            c.set_source_rgba(1., 1., 1., if primary { 0.95 } else { 0.12 });
            c.fill_preserve()?;
            c.set_source_rgba(1., 1., 1., 0.25);
            c.set_line_width(1.);
            c.stroke()?;
            let ink = if primary { 0.08 } else { 1. };
            c.set_source_rgb(ink, ink, ink);
            text(c, label, (3., 19., w as i32 - 6), 14., true, true);
            c.restore()?;
        }
        Ok(())
    }
}

pub fn paint(
    c: &Context,
    (w, h): (f64, f64),
    d: &super::Display,
    animate: bool,
    full: bool,
    glass: bool,
    native: bool,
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
    if glass {
        crate::glass::overlay::fill(c, width, height, native)?;
    } else {
        let bg = LinearGradient::new(0., 0., 0., height);
        bg.add_color_stop_rgb(0., 0.14, 0.14, 0.14);
        bg.add_color_stop_rgb(1., 0.026, 0.026, 0.026);
        c.set_source(&bg)?;
        c.fill_preserve()?;
    }
    c.set_source(spectrum(width, height, 0., 1.))?;
    c.set_line_width(1.3);
    c.stroke()?;
    c.set_source_rgb(1., 1., 1.);
    text(c, &d.title, (40., 27., width as i32 - 80), 17., true, true);
    text(c, "×", (width - 46., 25., 32), 19., false, true);
    let mid = if d.review.is_some() {
        height - 90.
    } else if d.detail.is_empty() {
        height * 0.60
    } else {
        height - 44.
    };
    if !d.detail.is_empty() {
        let layout = pangocairo::functions::create_layout(c);
        let mut font = pango::FontDescription::from_string(crate::theme::font());
        font.set_absolute_size(if full { 19. } else { 16. } * pango::SCALE as f64);
        layout.set_font_description(Some(&font));
        layout.set_width((width as i32 - 54) * pango::SCALE);
        layout.set_height(((mid - 82.) as i32) * pango::SCALE);
        layout.set_wrap(if d.review.is_some() {
            pango::WrapMode::Char
        } else {
            pango::WrapMode::WordChar
        });
        layout.set_ellipsize(pango::EllipsizeMode::End);
        layout.set_alignment(pango::Alignment::Center);
        if d.review.is_some() {
            layout.set_text(&d.detail);
        } else {
            layout.set_markup(&super::format::markup(&d.detail));
        }
        c.move_to(27., 53.);
        pangocairo::functions::show_layout(c, &layout);
    }
    if let Some(review) = d.review {
        review.draw(c, width, height)?;
    }
    let amplitude = match &d.meter {
        Some(meter) if animate => 0.22 + 0.88 * meter.amplitude(),
        _ => 1.,
    };
    wave(
        c,
        width,
        mid,
        amplitude
            * if full {
                46.
            } else if d.review.is_some() {
                20.
            } else {
                31.
            },
        t,
    )
}

pub fn launcher(c: &Context, hover: bool, glass: bool, native: bool) -> Result {
    c.arc(20., 20., 19.35, 0., TAU);
    crate::ancs::paint::island_surface(c, 40., 40., glass, native)?;
    if hover {
        c.arc(20., 20., 18.7, 0., TAU);
        c.set_source_rgba(1., 1., 1., 0.13);
        c.fill()?;
    }
    waveform(c)
}
pub(super) fn waveform(c: &Context) -> Result {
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
#[test]
fn launcher_keeps_white_waveform() {
    use gtk::cairo::{Format, ImageSurface};
    for hover in [false, true] {
        let mut image = ImageSurface::create(Format::ARgb32, 40, 40).unwrap();
        launcher(&Context::new(&image).unwrap(), hover, true, true).unwrap();
        let data = image.data().unwrap();
        assert_eq!(&data[3280..3284], &[255; 4]);
        assert_eq!(&data[..4], &[0; 4]);
    }
}

pub fn window() -> gtk::Window {
    let w = gtk::Window::builder()
        .title("Aria")
        .decorated(false)
        .build();
    w.add_css_class("aria-screen");
    let area = gtk::DrawingArea::new();
    area.set_draw_func(|_, c, width, height| {
        if let Some(d) = super::display() {
            let _ = paint(
                c,
                (width as f64, height as f64),
                &d,
                crate::island::motion(),
                true,
                true,
                false,
            );
        }
    });
    let previous = std::cell::RefCell::new(None);
    area.add_tick_callback(move |area, _| {
        let current = super::display();
        if *previous.borrow() != current
            || crate::island::motion() && current.as_ref().is_some_and(|d| d.busy)
        {
            area.queue_draw();
        }
        *previous.borrow_mut() = current;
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
fn aria_preview() {
    use gtk::cairo::{Format, ImageSurface};
    gtk::init().unwrap();
    for (name, w, h, detail) in [
        (
            "math",
            440,
            253,
            r"**Euler’s identity**  $e^{i\pi}+1=0$
**Golden ratio**  $\varphi=\frac{1+\sqrt{5}}{2}\approx 1.618$
$\sin^2(\theta)+\cos^2(\theta)=1$
$\tan(\theta)=\sin(\theta)/\cos(\theta)$",
        ),
        ("button", 40, 40, ""),
        ("listen", 440, 132, ""),
        ("review", 440, 192, "Open YouTube in Firefox"),
        ("allow", 440, 192, "Open Firefox"),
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
            title: if matches!(name, "review" | "allow") {
                "Review action".into()
            } else if detail.is_empty() {
                "Listening…".into()
            } else {
                "Aria".into()
            },
            detail: detail.into(),
            busy: true,
            review: matches!(name, "review" | "allow").then_some(Review {
                stamp: std::time::Instant::now(),
                page: 0,
                more: false,
                app: name == "allow",
            }),
            meter: None,
        };
        if name == "button" {
            launcher(&c, false, true, false).unwrap();
        } else {
            paint(
                &c,
                (w as f64, h as f64),
                &d,
                false,
                name == "glow",
                true,
                false,
            )
            .unwrap();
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
        .save_to_png(format!("target/aria/{name}.png"))
        .unwrap();
    }
}
