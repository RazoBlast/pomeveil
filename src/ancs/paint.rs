use super::protocol::{Banner, CALL, Choice};
use gtk::{
    cairo::{Context, Format, ImageSurface, LinearGradient, RadialGradient},
    pango::{self, FontDescription},
};
use pangocairo::functions::{create_layout, show_layout};
use std::f64::consts::PI;

pub const WIDTH: i32 = 424;
pub const HEIGHT: i32 = 82;
pub const SPLIT: f64 = 312.;
pub const SCALE: i32 = 2;

pub(crate) fn text(
    c: &Context,
    value: &str,
    rect: (f64, f64, i32),
    size: f64,
    bold: bool,
    center: bool,
) {
    let (x, y, w) = rect;
    let layout = create_layout(c);
    let mut font = FontDescription::from_string(crate::theme::font());
    font.set_absolute_size(size * pango::SCALE as f64);
    font.set_weight(if bold {
        pango::Weight::Semibold
    } else {
        pango::Weight::Normal
    });
    layout.set_font_description(Some(&font));
    layout.set_single_paragraph_mode(true);
    layout.set_ellipsize(pango::EllipsizeMode::End);
    layout.set_width(w * pango::SCALE);
    layout.set_auto_dir(false);
    if center {
        layout.set_alignment(pango::Alignment::Center);
    }
    layout.set_text(value);
    c.move_to(x, y - layout.pixel_size().1 as f64 / 2.);
    show_layout(c, &layout);
}

fn initials(s: &str) -> String {
    let words = s
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .filter(|c| c.is_alphabetic());
    let value: String = words.take(2).flat_map(char::to_uppercase).take(2).collect();
    if value.is_empty() {
        "☎".into()
    } else {
        value
    }
}

/// Fills the current path with glass over the app's own backdrop colours.
///
/// Opaque on purpose: Wayland gives a client no view of the desktop behind it,
/// so real transparency would need the compositor to do the blurring.
pub(crate) fn glass(c: &Context, w: f64, h: f64) -> Result<(), gtk::cairo::Error> {
    let [sky, vivid, deep] = crate::glass::tones();
    // Bright colours stay low enough for white text.
    let dim = |v: [f32; 3], k: f64| v.map(|x| f64::from(x) * k);
    let base = LinearGradient::new(0., 0., w * 0.5, h);
    for (at, v) in [(0., dim(vivid, 0.34)), (1., dim(deep, 0.55))] {
        base.add_color_stop_rgb(at, v[0] + 0.05, v[1] + 0.05, v[2] + 0.06);
    }
    c.set_source(&base)?;
    c.fill_preserve()?;
    let reach = w.max(h);
    for (x, y, r, v, alpha) in [
        (w * 0.86, h * 1.15, reach * 0.55, vivid, 0.50),
        (w * 0.62, -h * 0.35, reach * 0.42, sky, 0.24),
    ] {
        let glow = RadialGradient::new(x, y, 0., x, y, r);
        let v = dim(v, 0.72);
        for (at, k) in [(0., 1.), (0.35, 0.62), (0.7, 0.18), (1., 0.)] {
            glow.add_color_stop_rgba(at, v[0], v[1], v[2], alpha * k);
        }
        c.set_source(&glow)?;
        c.fill_preserve()?;
    }
    Ok(())
}

/// Shared finish for the island and its circular Aria button.
pub(crate) fn island_surface(
    c: &Context,
    width: f64,
    height: f64,
    glass: bool,
    native: bool,
) -> Result<(), gtk::cairo::Error> {
    if glass {
        crate::glass::overlay::fill(c, width, height, native)?;
    } else {
        let bg = LinearGradient::new(0., 0., 0., height);
        bg.add_color_stop_rgb(0., 0.085, 0.085, 0.095);
        bg.add_color_stop_rgb(1., 0., 0., 0.);
        c.set_source(&bg)?;
        c.fill_preserve()?;
    }
    rim(c, width, height)
}

/// Strokes the current path as a lit glass edge: bright above, faint at the sides.
pub(crate) fn rim(c: &Context, w: f64, h: f64) -> Result<(), gtk::cairo::Error> {
    let light = LinearGradient::new(0., 0., w * 0.35, h);
    for (at, alpha) in [(0., 0.62), (0.35, 0.16), (0.7, 0.12), (1., 0.40)] {
        light.add_color_stop_rgba(at, 1., 1., 1., alpha);
    }
    c.set_source(&light)?;
    c.set_line_width(1.3);
    c.stroke()
}

pub fn render(b: &Banner, hover: Option<Choice>) -> Result<ImageSurface, gtk::cairo::Error> {
    let image = ImageSurface::create(Format::ARgb32, WIDTH * SCALE, HEIGHT * SCALE)?;
    let c = Context::new(&image)?;
    c.scale(SCALE as f64, SCALE as f64);
    for (i, (x, y)) in [(407.5, 16.5), (407.5, 65.5), (16.5, 65.5), (16.5, 16.5)]
        .into_iter()
        .enumerate()
    {
        let end = i as f64 * PI / 2.;
        c.arc(x, y, 16., end - PI / 2., end);
    }
    c.close_path();
    glass(&c, 424., 82.)?;
    rim(&c, 424., 82.)?;
    c.new_path();
    contents(&c, b, hover)?;
    Ok(image)
}

pub(crate) fn contents(
    c: &Context,
    b: &Banner,
    hover: Option<Choice>,
) -> Result<(), gtk::cairo::Error> {
    let call = b.event.category == CALL;
    let gradient = LinearGradient::new(12., 20., 50., 60.);
    gradient.add_color_stop_rgb(0., 0.63, 0.64, 0.69);
    gradient.add_color_stop_rgb(1., 0.27, 0.28, 0.33);
    c.set_source(&gradient)?;
    c.arc(34., 41., 21., 0., 2. * PI);
    c.fill()?;
    c.set_source_rgb(1., 1., 1.);
    text(
        c,
        &initials(if call { &b.title } else { &b.app }),
        (14., 41., 40),
        16.,
        true,
        true,
    );
    if call {
        text(c, &b.title, (68., 30., 229), 16., true, false);
        c.set_source_rgba(1., 1., 1., 0.82);
        text(c, &b.detail, (68., 52., 229), 14., false, false);
        let mut actions = vec![];
        if b.event.allows(Choice::Accept) {
            actions.push((Choice::Accept, &b.accept[..]));
        }
        if b.event.allows(Choice::Decline) {
            actions.push((Choice::Decline, &b.decline[..]));
        }
        if actions.len() < 2 {
            actions.push((Choice::Hide, "Hide"));
        }
        c.set_source_rgba(1., 1., 1., 0.18);
        c.rectangle(SPLIT, 0., 1., 82.);
        if actions.len() == 2 {
            c.rectangle(SPLIT, 40.5, 112., 1.);
        }
        c.fill()?;
        let h = 82. / actions.len() as f64;
        for (i, (choice, caption)) in actions.into_iter().enumerate() {
            let y = h * i as f64;
            if hover == Some(choice) {
                c.set_source_rgba(1., 1., 1., 0.11);
                c.rectangle(SPLIT, y, 112., h);
                c.fill()?;
            }
            match choice {
                Choice::Accept => c.set_source_rgb(0.58, 1., 0.86),
                Choice::Decline => c.set_source_rgb(1., 0.53, 0.57),
                Choice::Hide => c.set_source_rgb(0.9, 0.9, 0.9),
            }
            text(c, caption, (319., y + h / 2., 98), 14., true, true);
        }
    } else {
        c.set_source_rgba(1., 1., 1., 0.7);
        text(c, &b.app, (68., 17., 311), 12., false, false);
        c.set_source_rgb(1., 1., 1.);
        text(c, &b.title, (68., 39., 311), 15., true, false);
        c.set_source_rgba(1., 1., 1., 0.85);
        text(c, &b.detail, (68., 61., 335), 14., false, false);
        if hover.is_some() {
            c.arc(401., 19., 12., 0., PI * 2.);
            c.set_source_rgba(1., 1., 1., 0.18);
            c.fill()?;
        }
        c.set_source_rgb(1., 1., 1.);
        text(c, "×", (387., 18., 28), 18., false, true);
    }
    Ok(())
}
