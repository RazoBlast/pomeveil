use crate::ui::*;
use gtk::{Align, prelude::*};
const COLORS: [(&str, &str); 6] = [
    ("blue", "Blue"),
    ("graphite", "Graphite"),
    ("purple", "Purple"),
    ("pink", "Pink"),
    ("orange", "Orange"),
    ("razoblast", "RazoBlast"),
];

thread_local! {
    static ACTIVE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("blue") };
}

pub fn active() -> &'static str {
    if crate::theme::cat() {
        "catppuccin"
    } else {
        ACTIVE.get()
    }
}

fn normalize(id: &str) -> &'static str {
    COLORS
        .iter()
        .find(|(key, _)| *key == id)
        .map_or("blue", |(key, _)| *key)
}
/// The accent a window is wearing.
pub fn of(w: &impl IsA<gtk::Widget>) -> &'static str {
    if w.has_css_class("catppuccin") {
        return "catppuccin";
    }
    COLORS
        .into_iter()
        .find(|(key, _)| w.has_css_class(key))
        .map_or("blue", |(key, _)| key)
}
pub fn apply(w: &impl IsA<gtk::Widget>, id: &str) {
    let id = normalize(id);
    for (key, _) in COLORS {
        w.remove_css_class(key);
    }
    w.add_css_class(id);
    if id == "graphite" {
        w.remove_css_class("tinted");
    } else {
        w.add_css_class("tinted");
    }
}
pub fn inherit(w: &impl IsA<gtk::Widget>, parent: &gtk::ApplicationWindow) {
    apply(
        w,
        if parent.has_css_class("catppuccin") {
            ACTIVE.get()
        } else {
            of(parent)
        },
    );
    if parent.has_css_class("catppuccin") {
        w.add_css_class("catppuccin")
    } else {
        w.remove_css_class("catppuccin")
    }
    if parent.has_css_class("dark") {
        w.add_css_class("dark");
    } else {
        w.remove_css_class("dark");
    }
}
pub fn picker(win: &gtk::ApplicationWindow) -> gtk::Box {
    let selected = normalize(crate::read("accent").as_deref().unwrap_or_default());
    ACTIVE.set(selected);
    apply(win, selected);
    let area = col(4);
    area.add_css_class("preference-row");
    let line = row(10);
    line.append(&label("Accent color", "card-title"));
    line.append(&spacer());
    let current = label("", "muted");
    line.append(&current);
    let warning = copy("Couldn’t save the accent color.");
    warning.set_visible(false);
    let mut group = None;
    for (id, caption) in COLORS {
        let swatch = gtk::ToggleButton::new();
        swatch.add_css_class("swatch");
        swatch.add_css_class(&format!("swatch-{id}"));
        swatch.set_valign(Align::Center);
        swatch.set_tooltip_text(Some(caption));
        swatch.update_property(&[gtk::accessible::Property::Label(caption)]);
        swatch.set_cursor_from_name(Some("pointer"));
        if let Some(first) = &group {
            swatch.set_group(Some(first));
        } else {
            group = Some(swatch.clone());
        }
        if id == selected {
            swatch.set_active(true);
            current.set_text(caption);
        }
        let weak = win.downgrade();
        let name = current.clone();
        let error = warning.clone();
        swatch.connect_toggled(move |b| {
            if b.is_active()
                && let Some(w) = weak.upgrade()
            {
                ACTIVE.set(id);
                apply(&w, id);
                name.set_text(caption);
                error.set_visible(!crate::save("accent", id));
            }
        });
        line.append(&swatch);
    }
    area.append(&line);
    area.append(&warning);
    area
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_allowed_colors() {
        assert_eq!(normalize("invalid"), "blue");
        for (id, _) in COLORS {
            assert_eq!(normalize(id), id);
        }
    }
}

#[test]
#[ignore = "requires a GTK display"]
fn accent_preview() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    gtk::Settings::default()
        .unwrap()
        .set_gtk_enable_animations(false);
    let mut devices = [
        std::collections::HashSet::new(),
        std::collections::HashSet::new(),
        std::collections::HashSet::new(),
    ];
    let mut screens = std::collections::HashSet::new();
    for (name, _) in COLORS {
        let win = gtk::ApplicationWindow::builder().build();
        win.add_css_class("pomeveil");
        apply(&win, name);
        let cards = row(0);
        for (kind, model) in [
            ("iPhone", "iPhone 15 Plus"),
            ("AirPods", "AirPods Pro 3"),
            ("Mac", "MacBook Air"),
        ] {
            cards.append(&product_art(kind, model, 84));
        }
        win.set_child(Some(&cards));
        gtk::prelude::WidgetExt::realize(&win);
        gtk::prelude::WidgetExt::map(&cards);
        cards.allocate(252, 84, -1, None);
        let snapshot = gtk::Snapshot::new();
        win.snapshot_child(&cards, &snapshot);
        let image = win.renderer().unwrap().render_texture(
            snapshot.to_node().unwrap(),
            Some(&gtk::graphene::Rect::new(0., 0., 252., 84.)),
        );
        std::fs::create_dir_all("target/accent").unwrap();
        image
            .save_to_png(format!("target/accent/cards-{name}.png"))
            .unwrap();
        let stride = image.width() as usize * 4;
        let mut bytes = vec![0; stride * image.height() as usize];
        image.download(&mut bytes, stride);
        for (i, set) in devices.iter_mut().enumerate() {
            let pixels: Vec<u8> = bytes
                .chunks_exact(stride)
                .flat_map(|line| line[i * stride / 3..(i + 1) * stride / 3].iter().copied())
                .collect();
            // Allow a single channel step of GPU rounding between renders.
            if i == 1 && !set.is_empty() {
                let reference: &Vec<u8> = set.iter().next().unwrap();
                assert!(
                    reference
                        .iter()
                        .zip(&pixels)
                        .all(|(a, b)| a.abs_diff(*b) <= 1)
                );
            } else {
                set.insert(pixels);
            }
        }
        let child = hero(&gtk::Button::new());
        win.set_child(Some(&child));
        gtk::prelude::WidgetExt::realize(&win);
        gtk::prelude::WidgetExt::map(&child);
        std::fs::create_dir_all("target/accent").unwrap();
        child.allocate(1120, 310, -1, None);
        while gtk::glib::MainContext::default().iteration(false) {}
        child.allocate(1120, 310, -1, None);
        let snap = gtk::Snapshot::new();
        win.snapshot_child(&child, &snap);
        let image = win
            .renderer()
            .unwrap()
            .render_texture(snap.to_node().unwrap(), None);
        let stride = image.width() as usize * 4;
        let mut pixels = vec![0; stride * image.height() as usize];
        image.download(&mut pixels, stride);
        let right: Vec<_> = pixels
            .chunks_exact(stride)
            .flat_map(|row| row[stride / 2..].iter().copied())
            .collect();
        assert!(screens.insert(right), "duplicate device image for {name}");
        image
            .save_to_png(format!("target/accent/{name}.png"))
            .unwrap();
    }
    assert_eq!(
        devices.map(|set| set.len()),
        [COLORS.len(), 1, COLORS.len()]
    );
}
