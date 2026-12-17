use crate::ui::*;
use gtk::{Align, prelude::*};
const COLORS: [(&str, &str); 4] = [
    ("graphite", "Graphite"),
    ("purple", "Purple"),
    ("pink", "Pink"),
    ("orange", "Orange"),
];

fn normalize(id: &str) -> &'static str {
    COLORS
        .iter()
        .find(|(key, _)| *key == id)
        .map_or("graphite", |(key, _)| *key)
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
    let id = COLORS
        .into_iter()
        .find(|(key, _)| parent.has_css_class(key))
        .map_or("graphite", |(key, _)| key);
    apply(w, id);
    if parent.has_css_class("dark") {
        w.add_css_class("dark");
    } else {
        w.remove_css_class("dark");
    }
}
pub fn picker(win: &gtk::ApplicationWindow) -> gtk::Box {
    let selected = normalize(crate::read("accent").as_deref().unwrap_or_default());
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
        assert_eq!(normalize("invalid"), "graphite");
        for (id, _) in COLORS {
            assert_eq!(normalize(id), id);
        }
    }
}
