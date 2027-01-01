//! Cache a dark glass sample on GTK's thread. Layer-shell workers receive
//! only pixels, never GTK objects or the OpenGL context.
use super::{Glass, Look, current, render::Renderer};
use gtk::{cairo, gdk, prelude::*};
use std::{cell::RefCell, sync::Mutex};

pub(super) const W: i32 = 448;
pub(super) const H: i32 = 160;
static SAMPLE: Mutex<Option<Vec<u8>>> = Mutex::new(None);
thread_local! {
    static GPU: RefCell<Option<(gdk::GLContext, Renderer)>> = const {RefCell::new(None)};
    static LAST: RefCell<Option<(Glass, &'static str)>> = const {RefCell::new(None)};
}

fn sample(glass: &Glass, accent: &str) -> Result<Vec<u8>, String> {
    let old = gdk::GLContext::current();
    let result = GPU.with_borrow_mut(|slot| {
        if slot.is_none() {
            let ctx = gdk::Display::default()
                .ok_or("No display")?
                .create_gl_context()
                .map_err(|e| e.to_string())?;
            ctx.realize().map_err(|e| e.to_string())?;
            ctx.make_current();
            let renderer = Renderer::new(&ctx)?;
            *slot = Some((ctx, renderer));
        }
        let (ctx, renderer) = slot.as_mut().unwrap();
        ctx.make_current();
        renderer.overlay_sample(glass, &Look::of(accent, true))
    });
    if let Some(old) = old {
        old.make_current()
    } else {
        gdk::GLContext::clear_current()
    }
    result
}

pub fn refresh() -> bool {
    let glass = current();
    let accent = crate::accent::active();
    if LAST.with_borrow(|last| {
        last.as_ref()
            .is_some_and(|(g, a)| g == &glass && *a == accent)
    }) {
        return false;
    }
    let pixels = if glass.reduce {
        None
    } else {
        sample(&glass, accent)
            .map_err(|err| eprintln!("Overlay glass: {err}"))
            .ok()
    };
    *SAMPLE.lock().unwrap() = pixels;
    LAST.replace(Some((glass, accent)));
    true
}

pub fn fill(c: &cairo::Context, w: f64, h: f64, native: bool) -> Result<(), cairo::Error> {
    let Some(bytes) = SAMPLE.lock().unwrap().clone() else {
        c.set_source_rgb(0.045, 0.045, 0.05);
        return c.fill_preserve();
    };
    let image = cairo::ImageSurface::create_for_data(bytes, cairo::Format::ARgb32, W, H, W * 4)?;
    c.save()?;
    c.clip_preserve();
    c.set_source_rgba(0., 0., 0., if native { 0.48 } else { 0.78 });
    c.paint()?;
    let scale = (w / W as f64).max(h / H as f64);
    c.translate((w - scale * W as f64) * 0.5, (h - scale * H as f64) * 0.5);
    c.scale(scale, scale);
    c.set_source_surface(&image, 0., 0.)?;
    c.source().set_extend(cairo::Extend::Pad);
    c.paint_with_alpha(0.43)?;
    c.restore()
}

#[test]
#[ignore = "requires GTK display and OpenGL"]
fn shader_sample() {
    gtk::init().unwrap();
    let mut glass = super::REGULAR;
    let blurred = sample(&glass, "orange").unwrap();
    *SAMPLE.lock().unwrap() = Some(blurred.clone());
    for (w, h) in [(180, 36), (40, 40), (440, 132)] {
        let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
        let c = cairo::Context::new(&image).unwrap();
        c.rectangle(0., 0., w as f64, h as f64);
        fill(&c, w as f64, h as f64, true).unwrap();
        drop(c);
        let alpha = image.data().unwrap()[((h / 2 * w + w / 2) * 4 + 3) as usize];
        assert!((170..=190).contains(&alpha));
    }
    let mut icon = cairo::ImageSurface::create(cairo::Format::ARgb32, 40, 40).unwrap();
    crate::aria::visual::launcher(&cairo::Context::new(&icon).unwrap(), false, true, true).unwrap();
    let pixels = icon.data().unwrap();
    assert!((170..=190).contains(&pixels[(20 * 40 + 6) * 4 + 3]));
    assert_eq!(&pixels[3280..3284], &[255; 4]);
    glass.blur = 0.;
    let sharp = sample(&glass, "orange").unwrap();
    assert!(blurred.iter().zip(sharp).filter(|(a, b)| **a != *b).count() > 1000);
}
