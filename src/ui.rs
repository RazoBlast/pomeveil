use gtk::{Align, Box as Row, Orientation::*, gdk, glib, prelude::*};

pub fn row(spacing: i32) -> Row {
    Row::new(Horizontal, spacing)
}
pub fn col(spacing: i32) -> Row {
    Row::new(Vertical, spacing)
}
pub fn label(title: &str, style: &str) -> gtk::Label {
    let w = gtk::Label::new(Some(title));
    w.add_css_class(style);
    w.set_xalign(0.);
    w
}
pub fn spacer() -> Row {
    let w = row(0);
    w.set_hexpand(true);
    w
}
pub fn clear(w: &Row) {
    while let Some(child) = w.first_child() {
        w.remove(&child)
    }
}
pub fn button(style: &str, child: &impl IsA<gtk::Widget>) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(child));
    b.add_css_class(style);
    b.set_cursor_from_name(Some("pointer"));
    b
}
pub fn action(text: &str, style: &str) -> gtk::Button {
    button(style, &label(text, "button-text"))
}
pub fn icon(name: &str, size: i32) -> gtk::Image {
    let paths = match name {
        "Notifications" => {
            r#"<path d="M4 17h16l-2-4V9a6 6 0 0 0-12 0v4ZM10 20a2.5 2.5 0 0 0 4 0"/>"#
        }
        "history" => r#"<path d="M3 4v6h6M3 10a9 9 0 1 1 1 7M12 7v5l3 2"/>"#,
        "refresh" => r#"<path d="M20 4v6h-6M20 10a8.5 8.5 0 1 0 .1 5"/>"#,
        "Overview" => {
            r#"<rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/>"#
        }
        "My Devices" => {
            r#"<path d="M10 18H4V5q0-1 1-1h14q1 0 1 1v2M2 18h8"/><rect x="13" y="10" width="9" height="12" rx="2"/><path d="M17 19.5h1"/>"#
        }
        "File Sharing" => {
            r#"<path d="M3 9V6a2 2 0 0 1 2-2h4l2.6 3H19a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V9Zm0 1h18"/>"#
        }
        "Clipboard" => {
            r#"<path d="M8 5H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2"/><rect x="8" y="2" width="8" height="5" rx="2"/><path d="M8 12h8m-8 4h6"/>"#
        }
        "Now Playing" => {
            r#"<path d="M9 17V5l12-2v12M9 9l12-2"/><ellipse cx="5.8" cy="17.8" rx="3.2" ry="2.6" fill="black"/><ellipse cx="17.8" cy="15.8" rx="3.2" ry="2.6" fill="black"/>"#
        }
        "bolt" => r#"<path fill="black" d="M14 2 5 14h6l-1 8 9-12h-6Z"/>"#,
        "play" => r#"<path fill="black" d="M6 4v16l13-8Z"/>"#,
        "pause" => r#"<path fill="black" d="M6 4h4v16H6zm8 0h4v16h-4z"/>"#,
        "skip" => r#"<path fill="black" d="M3 5v14l9-7zm9 0v14l9-7z"/>"#,
        "back" => r#"<path fill="black" d="M21 5v14l-9-7zm-9 0v14l-9-7z"/>"#,
        "Notes" | "Notes & Clipboard" => {
            r#"<rect x="3" y="3" width="18" height="18" rx="3"/><path d="M3 8h18M7 12h10M7 16h7"/>"#
        }
        "tabs" => {
            r#"<rect x="8" y="3" width="13" height="13" rx="3"/><path d="M5 8H4a1 1 0 0 0-1 1v10a2 2 0 0 0 2 2h10a1 1 0 0 0 1-1v-1"/>"#
        }
        "Safari" => {
            r#"<circle cx="12" cy="12" r="9.5"/><path d="M16.8 7.2 14 14l-6.8 2.8L10 10Z M10 10l4 4"/>"#
        }
        "AirPods" => {
            r#"<path d="M6 12a4.5 4.5 0 1 1 4-4.5V19a2 2 0 0 1-4 0Zm12 0a4.5 4.5 0 1 0-4-4.5V19a2 2 0 0 0 4 0ZM5 7h1m12 0h1"/>"#
        }
        "iCloud" => {
            r#"<path d="M7 18.5h11a4.5 4.5 0 0 0 .3-9A6.5 6.5 0 0 0 5.8 9a4.8 4.8 0 0 0 1.2 9.5Z"/>"#
        }
        "Calendar" => {
            r#"<rect x="3" y="5" width="18" height="16" rx="3"/><path d="M7 3v4m10-4v4M3 10h18M7 14h2m3 0h2m-7 3h2"/>"#
        }
        "Contacts" => {
            r#"<rect x="3" y="3" width="17" height="18" rx="3"/><circle cx="11.5" cy="10" r="3"/><path d="M6.5 18a5.5 5.5 0 0 1 10 0M20 8h2m-2 4h2m-2 4h2"/>"#
        }
        "Settings" => {
            r#"<circle cx="12" cy="12" r="3.2"/><path d="M10 2h4l.7 2.7 1.8 1 2.7-.6 2 3.5-2 2V13l2 2-2 3.5-2.7-.5-1.8 1-.7 3h-4l-.7-3-1.8-1-2.7.5-2-3.5 2-2v-2.4l-2-2 2-3.5 2.7.6 1.8-1Z"/>"#
        }
        "cat" => r#"<path d="M3 11 4 3l5 4h6l5-4 1 8q3 10-9 10T3 11Z M8 12v1m8-1v1m-5 3h2"/>"#,
        "moon" => r#"<path d="M20.8 14A9 9 0 0 1 10 3.2 9.1 9.1 0 1 0 20.8 14Z"/>"#,
        "sun" => {
            r#"<circle cx="12" cy="12" r="4.3"/><path d="M12 1.5V4m0 16v2.5M1.5 12H4m16 0h2.5M4.5 4.5l1.8 1.8m11.4 11.4 1.8 1.8m0-15-1.8 1.8M6.3 17.7l-1.8 1.8"/>"#
        }
        "send" => {
            r#"<path d="M12 15V2m-5 5 5-5 5 5M7 10H5a1 1 0 0 0-1 1v8q0 2 2 2h12q2 0 2-2v-8q0-1-1-1h-2"/>"#
        }
        "edit" => {
            r#"<path d="M11 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-6M9 15l1-4L19 2l3 3-9 9Z"/>"#
        }
        "previous" => r#"<path d="m15.5 5-7 7 7 7"/>"#,
        "next" => r#"<path d="m8.5 5 7 7-7 7"/>"#,
        "copy" => {
            r#"<rect x="8" y="8" width="13" height="13" rx="3"/><path d="M15 5V4a2 2 0 0 0-2-2H5a3 3 0 0 0-3 3v8a2 2 0 0 0 2 2h1"/>"#
        }
        "plus" => r#"<path d="M5 12h14M12 5v14"/>"#,
        "close" => r#"<path d="m6 6 12 12M6 18 18 6"/>"#,
        "min" => r#"<path d="M4 12h16"/>"#,
        "max" => r#"<path d="M4 4h12L4 16ZM20 20H8L20 8Z" fill="black" stroke="none"/>"#,
        _ => unreachable!(),
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round" stroke-linecap="round">{paths}</svg>"#
    );
    let img = gtk::Image::from_gicon(&gtk::gio::BytesIcon::new(&glib::Bytes::from_owned(
        svg.into_bytes(),
    )));
    img.set_pixel_size(size);
    img.add_css_class("symbol");
    img
}
pub fn model_art<'a>(kind: &'a str, model: &str) -> &'a str {
    if kind != "iPhone" {
        return kind;
    }
    let lower = model.to_ascii_lowercase();
    let model = lower
        .split_once("iphone")
        .map_or(lower.as_str(), |(_, m)| m)
        .trim();
    let generation = model
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap_or("");
    match generation {
        "4" => "compact",
        "5" | "6" | "7" | "8" => "home",
        "11" | "12" | "13" => "notch",
        "14" if !model.contains("pro") => "notch",
        _ if model.starts_with("se") => "home",
        _ if model.starts_with('x') || model.starts_with("16e") => "notch",
        _ => "iPhone",
    }
}
pub fn product_art(kind: &str, model: &str, size: i32) -> gtk::Image {
    if let Some(photo) = crate::products::key(kind, model).and_then(crate::products::texture) {
        let image = gtk::Image::from_paintable(Some(&photo));
        image.set_pixel_size(size);
        image.add_css_class("art");
        image.add_css_class("apple-photo");
        if matches!(kind, "Mac" | "iPhone") {
            image.add_css_class("accent-screen");
        }
        image
    } else {
        art(model_art(kind, model), size)
    }
}

pub fn art(kind: &str, size: i32) -> gtk::Image {
    let data: &[u8] = match kind {
        "compact" => include_bytes!("../assets/compact.svg"),
        "home" => include_bytes!("../assets/home.svg"),
        "notch" => include_bytes!("../assets/notch.svg"),
        "Mac" => include_bytes!("../assets/mac.svg"),
        "AirPods" => include_bytes!("../assets/pods.svg"),
        "Pomeveil" => include_bytes!("../assets/pomeveil.svg"),
        _ => include_bytes!("../assets/phone.svg"),
    };
    let image = gtk::Image::from_gicon(&gtk::gio::BytesIcon::new(&glib::Bytes::from_static(data)));
    image.set_pixel_size(size);
    image.add_css_class("art");
    if matches!(kind, "Mac" | "iPhone" | "notch" | "home" | "compact") {
        image.add_css_class("accent-screen");
    }
    image
}
pub fn add_button() -> gtk::Button {
    let line = row(6);
    line.append(&icon("plus", 18));
    line.append(&label("Add Device", "button-text"));
    let b = button("primary", &line);
    b.set_halign(Align::Start);
    b
}
pub fn section(title: &str) -> Row {
    let r = row(6);
    r.append(&label(title, "section"));
    r.append(&spacer());
    r
}
pub fn panel() -> Row {
    let p = col(16);
    p.add_css_class("panel");
    p
}
pub fn page() -> Row {
    let p = col(0);
    p.add_css_class("page");
    p
}
pub fn copy(text: &str) -> gtk::Label {
    let l = label(text, "secondary");
    l.set_wrap(true);
    l.set_max_width_chars(55);
    l
}
pub fn scrolled(w: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(w)
        .build()
}
pub fn hero(add: &gtk::Button) -> gtk::Overlay {
    let area = gtk::Overlay::new();
    area.add_css_class("hero");
    area.set_overflow(gtk::Overflow::Hidden);
    let left = col(0);
    left.add_css_class("hero-copy");
    left.set_valign(Align::Center);
    left.append(&label("Welcome to", "headline"));
    let pomeveil = label("Pomeveil.", "headline");

    left.append(&pomeveil);
    let line = label("Your Apple devices, at home on Linux.", "tagline");
    left.append(&line);
    left.append(add);
    let base = row(0);
    base.append(&left);
    base.append(&spacer());
    area.set_child(Some(&base));
    let image: gtk::Widget = crate::products::lineup()
        .map(|stage| stage.upcast())
        .unwrap_or_else(|| {
            let texture = gdk::Texture::from_bytes(&glib::Bytes::from_static(include_bytes!(
                "../assets/devices.png"
            )))
            .unwrap();
            gtk::Picture::for_paintable(&texture).upcast()
        });
    image.add_css_class("product");
    let wrap = row(0);
    let empty = spacer();
    empty.set_size_request(264, -1);
    wrap.append(&empty);
    image.set_hexpand(true);
    wrap.append(&image);
    wrap.set_homogeneous(true);
    area.add_overlay(&wrap);
    wrap.set_can_target(false);
    area
}
pub fn device_card(
    kind: &str,
    model: &str,
    name: &str,
    text: &str,
    battery: Option<Row>,
) -> gtk::Button {
    let content = col(4);
    content.set_halign(Align::Center);
    let image = product_art(kind, model, 84);
    image.add_css_class("device-art");
    content.append(&image);
    let title = label(name, "card-title");
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_max_width_chars(18);
    title.set_xalign(0.5);
    content.append(&title);
    let status = row(6);
    status.set_halign(Align::Center);
    status.append(&label(
        "●",
        if battery.is_some() { "online" } else { "dot" },
    ));
    status.append(&label(text, "muted"));
    if let Some(battery) = battery {
        battery.set_margin_start(6);
        status.append(&battery);
    }
    content.append(&status);
    button("card", &content)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phone_shapes() {
        for (model, expected) in [
            ("iPhone 4s", "compact"),
            ("iPhone 6s", "home"),
            ("iPhone 8 Plus", "home"),
            ("iPhone 14", "notch"),
            ("iPhone 15 Plus", "iPhone"),
            ("iPhone 17 Pro Max", "iPhone"),
        ] {
            assert_eq!(model_art("iPhone", model), expected);
        }
        assert_eq!(model_art("AirPods", "iPhone"), "AirPods");
    }
}
