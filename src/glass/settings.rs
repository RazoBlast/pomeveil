use super::{Backdrop, Glass, REGULAR, change, current, numbered};
use crate::ui::*;
use gtk::{Align, gdk, gio, glib, prelude::*};
use std::{cell::RefCell, rc::Rc, time::Duration};

type Part = fn(&mut Glass) -> &mut f32;
const SLIDERS: [(&str, &str, f64, f64, &str, Part); 5] = [
    (
        "Blur",
        "Gaussian blur of whatever is behind",
        60.,
        1.,
        " px",
        |g| &mut g.blur,
    ),
    (
        "Saturation",
        "How much colour comes through",
        300.,
        100.,
        "%",
        |g| &mut g.saturation,
    ),
    (
        "Refraction",
        "How far the edges bend light",
        100.,
        100.,
        "%",
        |g| &mut g.refraction,
    ),
    (
        "Specular",
        "Light caught along the rim",
        100.,
        100.,
        "%",
        |g| &mut g.specular,
    ),
    ("Tint", "Higher is easier to read", 100., 100., "%", |g| {
        &mut g.tint
    }),
];
/// Blur, saturation, refraction, specular, tint.
const PRESETS: [(&str, [f32; 5]); 3] = [
    ("Clear", [9., 1.5, 1., 1., 0.3]),
    (
        "Regular",
        [
            REGULAR.blur,
            REGULAR.saturation,
            REGULAR.refraction,
            REGULAR.specular,
            REGULAR.tint,
        ],
    ),
    ("Frosted", [48., 2., 0.35, 0.6, 0.72]),
];

fn choices<const N: usize>(names: [&str; N]) -> (gtk::Box, [gtk::ToggleButton; N]) {
    let bar = row(2);
    bar.add_css_class("switches");
    bar.set_valign(Align::Center);
    let mut first: Option<gtk::ToggleButton> = None;
    let buttons = names.map(|name| {
        let b = gtk::ToggleButton::with_label(name);
        b.add_css_class("segment");
        b.set_cursor_from_name(Some("pointer"));
        if let Some(first) = &first {
            b.set_group(Some(first));
        } else {
            first = Some(b.clone());
        }
        bar.append(&b);
        b
    });
    (bar, buttons)
}
fn heading(area: &gtk::Box, title: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let line = row(12);
    line.add_css_class("preference-row");
    line.append(&label(title, "card-title"));
    line.append(&spacer());
    line.append(control);
    area.append(&line);
    line
}

pub fn view() -> gtk::Box {
    let group = col(9);
    group.append(&label("Liquid Glass", "group-heading"));
    let area = panel();
    area.add_css_class("preference-list");
    area.set_spacing(0);
    group.append(&area);
    let warning = copy("Couldn’t save the glass settings.");
    warning.set_visible(false);

    // Sliders send many changes. Write once they settle.
    let pending: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let notice = warning.clone();
    let save = Rc::new(move || {
        if let Some(old) = pending.take() {
            old.remove();
        }
        let (slot, notice) = (pending.clone(), notice.clone());
        pending.replace(Some(glib::timeout_add_local_once(
            Duration::from_millis(250),
            move || {
                slot.take();
                notice.set_visible(!crate::save("glass", &current().text()));
            },
        )));
    });

    let (bar, presets) = choices(PRESETS.map(|p| p.0));
    heading(&area, "Style", &bar);
    let start = current();
    let mark = {
        let presets = presets.clone();
        Rc::new(move || {
            let g = current();
            let now = [g.blur, g.saturation, g.refraction, g.specular, g.tint];
            for (b, (_, values)) in presets.iter().zip(PRESETS) {
                b.set_active(now.iter().zip(values).all(|(a, b)| (a - b).abs() < 0.006));
            }
        })
    };
    let mut scales = Vec::new();
    for (title, tip, top, unit, suffix, part) in SLIDERS {
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0., top, 1.);
        scale.set_draw_value(false);
        scale.set_hexpand(true);
        scale.set_size_request(150, -1);
        scale.set_tooltip_text(Some(tip));
        scale.update_property(&[gtk::accessible::Property::Label(title)]);
        scale.set_value(f64::from(*part(&mut start.clone())) * unit);
        let value = label("", "readout");
        value.set_width_chars(6);
        value.set_xalign(1.);
        value.set_text(&format!("{:.0}{suffix}", scale.value()));
        let line = row(14);
        line.add_css_class("preference-row");
        let name = label(title, "card-title");
        name.set_width_chars(10);
        line.append(&name);
        line.append(&scale);
        line.append(&value);
        area.append(&line);
        let (save, mark) = (save.clone(), mark.clone());
        scale.connect_value_changed(move |s| {
            value.set_text(&format!("{:.0}{suffix}", s.value()));
            change(|g| *part(g) = (s.value() / unit) as f32);
            mark();
            save();
        });
        scales.push((scale, unit));
    }
    mark();
    for (b, (_, values)) in presets.iter().zip(PRESETS) {
        let scales = scales.clone();
        b.connect_clicked(move |_| {
            for ((scale, unit), v) in scales.iter().zip(values) {
                scale.set_value(f64::from(v) * unit);
            }
        });
    }

    let (bar, styles) = choices(["Ribbons", "Fluted", "Calm", "Picture…"]);
    let line = heading(&area, "Backdrop", &bar);
    line.set_tooltip_text(Some("What the glass bends"));
    styles[start.backdrop as usize].set_active(true);
    let problem = copy("Couldn’t open that picture.");
    problem.set_visible(false);
    for (b, style) in styles
        .iter()
        .zip([Backdrop::Ribbons, Backdrop::Fluted, Backdrop::Calm])
    {
        let (save, problem) = (save.clone(), problem.clone());
        b.connect_clicked(move |_| {
            problem.set_visible(false);
            change(|g| g.backdrop = style);
            save();
        });
    }
    let (all, save_picture, error) = (styles.clone(), save.clone(), problem.clone());
    styles[3].connect_clicked(move |b| {
        let filter = gtk::FileFilter::new();
        filter.add_mime_type("image/*");
        filter.set_name(Some("Pictures"));
        let dialog = gtk::FileDialog::builder()
            .title("Choose a backdrop")
            .default_filter(&filter)
            .build();
        let win = b.root().and_downcast::<gtk::Window>();
        let (all, save, error) = (all.clone(), save_picture.clone(), error.clone());
        dialog.open(win.as_ref(), gio::Cancellable::NONE, move |result| {
            if let Some(path) = result.ok().and_then(|file| file.path()) {
                let texture = gdk::Texture::from_filename(&path);
                let known = path
                    .to_str()
                    .filter(|path| texture.is_ok() && crate::save("backdrop", path));
                error.set_visible(known.is_none());
                if let (Ok(texture), Some(_)) = (texture, known) {
                    change(|g| {
                        g.backdrop = Backdrop::Picture;
                        g.picture = Some(numbered(texture));
                    });
                    save();
                }
            }
            all[current().backdrop as usize].set_active(true);
        });
    });
    area.append(&problem);

    let reduce = gtk::Switch::new();
    reduce.set_valign(Align::Center);
    reduce.set_active(start.reduce);
    reduce.update_property(&[gtk::accessible::Property::Label("Reduce transparency")]);
    let line = heading(&area, "Reduce transparency", &reduce);
    line.set_tooltip_text(Some("Solid surfaces, and less work for the GPU"));
    reduce.connect_active_notify(move |s| {
        change(|g| g.reduce = s.is_active());
        save();
    });
    area.append(&warning);
    group
}
