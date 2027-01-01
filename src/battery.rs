use crate::{backend::Device, ui::*};
use gtk::{
    Align, Box as Row,
    cairo::{Context, FontSlant, FontWeight},
    prelude::*,
};
use std::f64::consts::{FRAC_PI_2, PI};

fn shell(c: &Context, inset: f64) {
    let r = 7.5 - inset;
    c.new_sub_path();
    c.arc(34.5, 7.5, r, -FRAC_PI_2, 0.);
    c.arc(34.5, 14.5, r, 0., FRAC_PI_2);
    c.arc(7.5, 14.5, r, FRAC_PI_2, PI);
    c.arc(7.5, 7.5, r, PI, PI + FRAC_PI_2);
    c.close_path();
}

fn draw(c: &Context, level: u8, number: bool, ink: f64) {
    let color = |v, alpha| c.set_source_rgba(v, v, v, alpha);
    color(ink, if number { 1. } else { 0.42 });
    c.move_to(43.5, 7.);
    c.curve_to(47.5, 8., 47.5, 14., 43.5, 15.);
    c.close_path();
    let _ = c.fill();
    let fraction = f64::from(level.min(100)) / 100.;
    if !number {
        shell(c, 0.8);
        c.set_line_width(1.6);
        let _ = c.stroke();
        shell(c, 3.);
        c.clip();
        color(ink, 1.);
        c.rectangle(3., 3., 36. * fraction, 16.);
        let _ = c.fill();
        return;
    }
    shell(c, 0.);
    c.clip();
    color(ink, 0.20);
    let _ = c.paint();
    c.select_font_face(
        if crate::theme::cat() {
            "JetBrains Mono"
        } else {
            "SF Pro Display"
        },
        FontSlant::Normal,
        FontWeight::Bold,
    );
    c.set_font_size(17.);
    let value = level.to_string();
    let Ok(bounds) = c.text_extents(&value) else {
        return;
    };
    let digits = |tone| {
        color(tone, 1.);
        c.move_to(
            (42. - bounds.width()) / 2. - bounds.x_bearing(),
            (22. - bounds.height()) / 2. - bounds.y_bearing(),
        );
        let _ = c.show_text(&value);
    };
    digits(ink);
    c.rectangle(0., 0., 42. * fraction, 22.);
    c.clip();
    color(ink, 1.);
    let _ = c.paint();
    digits(1. - ink);
}

pub fn indicator(device: &Device, number: bool) -> Row {
    let status = row(2);
    status.set_valign(Align::Center);
    let description = device.level();
    status.set_tooltip_text(Some(&description));
    if let Some(level) = device.battery {
        let area = gtk::DrawingArea::builder()
            .content_width(28)
            .content_height(13)
            .valign(Align::Center)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        area.update_property(&[gtk::accessible::Property::Label(&description)]);
        area.set_draw_func(move |area, c, width, height| {
            c.scale(f64::from(width) / 47., f64::from(height) / 22.);
            let ink = if area.color().red() > 0.5 { 1. } else { 0. };
            draw(c, level, number, ink);
        });
        status.append(&area);
    } else {
        status.append(&label(&description, "muted"));
    }
    if device.charging == Some(true) {
        status.append(&icon("bolt", 12));
    }
    status
}
