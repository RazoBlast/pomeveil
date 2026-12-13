use gtk::{gdk, glib, prelude::*};
use std::{cell::RefCell, collections::HashMap};

const CATALOG: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/products.rs"));

thread_local! {
    static TEXTURES: RefCell<HashMap<&'static str, Option<gdk::Texture>>> = RefCell::new(HashMap::new());
}

pub fn key(kind: &str, model: &str) -> Option<&'static str> {
    let name = model.to_ascii_lowercase().replace(' ', "");
    let id = match (kind, name.as_str()) {
        ("iPhone", id) if id.starts_with("iphone") => id,
        ("AirPods", "airpodspro3" | "airpodspro3(2)" | "airpodspro3rdgen") => "airpodspro3",
        ("Mac", "macbookair" | "macbookairm1" | "m1macbookair" | "macbookair(m1,2020)") => {
            "macbookair"
        }
        _ => return None,
    };
    CATALOG
        .iter()
        .find_map(|&(key, _)| (key == id).then_some(key))
}

pub fn texture(id: &str) -> Option<gdk::Texture> {
    let &(key, bytes) = CATALOG.iter().find(|&&(key, _)| key == id)?;
    TEXTURES.with_borrow_mut(|map| map.entry(key).or_insert_with(|| decode(bytes)).clone())
}

fn decode(bytes: &'static [u8]) -> Option<gdk::Texture> {
    let original = gdk::Texture::from_bytes(&glib::Bytes::from_static(bytes)).ok()?;
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Some(original);
    }
    let (w, h) = (original.width() as usize, original.height() as usize);
    let mut pixels = vec![0u8; 4 * w * h];
    original.download(&mut pixels, 4 * w);
    // Only mask the white JPEG matte connected to the perimeter.
    let mut edge: Vec<_> = (0..w).chain(w * (h - 1)..w * h).collect();
    for y in 0..h {
        edge.extend([y * w, y * w + w - 1]);
    }
    while let Some(i) = edge.pop() {
        let pixel = &mut pixels[4 * i..4 * i + 4];
        if pixel.iter().any(|&c| c < 234) {
            continue;
        }
        pixel.fill(0);
        if i >= w {
            edge.push(i - w);
        }
        if i + w < w * h {
            edge.push(i + w);
        }
        if i % w != 0 {
            edge.push(i - 1);
        }
        if i % w != w - 1 {
            edge.push(i + 1);
        }
    }
    let mut bounds = (w, h, 0, 0);
    for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] != 0 {
            bounds.0 = bounds.0.min(i % w);
            bounds.1 = bounds.1.min(i / w);
            bounds.2 = bounds.2.max(i % w + 1);
            bounds.3 = bounds.3.max(i / w + 1);
        }
    }
    let (x, y, right, bottom) = bounds;
    if x >= right || y >= bottom {
        return None;
    }
    let mut data = Vec::with_capacity((right - x) * (bottom - y) * 4);
    for row in y..bottom {
        data.extend_from_slice(&pixels[4 * (row * w + x)..4 * (row * w + right)]);
    }
    Some(
        gdk::MemoryTexture::new(
            (right - x) as i32,
            (bottom - y) as i32,
            gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &glib::Bytes::from_owned(data),
            (right - x) * 4,
        )
        .upcast(),
    )
}

pub fn lineup() -> Option<gtk::Overlay> {
    let mac = texture("macbookair")?;
    let phone = texture("iphone15plus")?;
    let pods = texture("airpodspro3")?;
    let stage = gtk::Overlay::new();
    stage.set_child(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
    for (name, texture) in [("mac", &mac), ("phone", &phone), ("pods", &pods)] {
        let picture = gtk::Picture::for_paintable(texture);
        picture.add_css_class(name);
        picture.set_can_shrink(true);
        stage.add_overlay(&picture);
    }
    stage.connect_get_child_position(|stage, child| {
        let w = stage.width() as f64;
        let h = stage.height() as f64;
        let width = w.min(h * 1.92);
        let left = (w - width) * 0.5;
        let top = (h - width * 0.52) * 0.5;
        let (x, y, pw, ph) = if child.has_css_class("mac") {
            (0.075, 0., 0.834, 0.48)
        } else if child.has_css_class("phone") {
            (0.015, 0.164, 0.266, 0.355)
        } else {
            (0.771, 0.327, 0.221, 0.192)
        };
        Some(gdk::Rectangle::new(
            (left + x * width) as i32,
            (top + y * width) as i32,
            (pw * width) as i32,
            (ph * width) as i32,
        ))
    });
    Some(stage)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_models_only() {
        assert_eq!(key("iPhone", "iPhone 15 Plus (work)"), None);
        assert_eq!(key("Mac", "iPhone 15 Plus"), None);
        assert_eq!(key("iPhone", "iPhone"), None);
        for &(id, _) in CATALOG {
            assert!(texture(id).is_some(), "{id}");
        }
        if texture("iphone15plus").is_some() {
            assert_eq!(key("iPhone", "iPhone 15 Plus"), Some("iphone15plus"));
        }
    }
}
