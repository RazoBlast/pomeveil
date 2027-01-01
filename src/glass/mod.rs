//! Glass: a painted backdrop, and panels that blur, saturate and bend it.
//!
//! `stage` puts an OpenGL layer behind a widget tree. Whatever carries one of
//! the classes in `kind` becomes a slab of glass there. `Frost` covers the case
//! that layer can't: glass above live content, such as the toolbar and menus.
mod frost;
mod layout;
pub mod overlay;
mod render;
pub mod settings;

pub use frost::Frost;
pub use layout::Columns;

use gtk::{gdk, glib, graphene, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Backdrop {
    Ribbons,
    Fluted,
    Calm,
    Picture,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Glass {
    /// Standard deviation of the Gaussian, in logical pixels.
    pub blur: f32,
    pub saturation: f32,
    pub refraction: f32,
    pub specular: f32,
    pub tint: f32,
    /// Solid surfaces instead of glass.
    pub reduce: bool,
    pub backdrop: Backdrop,
    pub picture: Option<(u64, gdk::Texture)>,
}
pub const REGULAR: Glass = Glass {
    blur: 26.,
    saturation: 1.8,
    refraction: 0.6,
    specular: 0.8,
    tint: 0.56,
    reduce: false,
    backdrop: Backdrop::Ribbons,
    picture: None,
};
impl Glass {
    fn parse(text: &str) -> Self {
        let mut g = REGULAR;
        for line in text.lines() {
            let Some((key, value)) = line.split_once(' ') else {
                continue;
            };
            let number = |low: f32, high: f32, old: f32| {
                value
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .map_or(old, |v| v.clamp(low, high))
            };
            match key {
                "blur" => g.blur = number(0., 60., g.blur),
                "saturation" => g.saturation = number(0., 3., g.saturation),
                "refraction" => g.refraction = number(0., 1., g.refraction),
                "specular" => g.specular = number(0., 1., g.specular),
                "tint" => g.tint = number(0., 1., g.tint),
                "reduce" => g.reduce = value == "on",
                "backdrop" => {
                    g.backdrop = match value {
                        "fluted" => Backdrop::Fluted,
                        "calm" => Backdrop::Calm,
                        "picture" => Backdrop::Picture,
                        _ => Backdrop::Ribbons,
                    }
                }
                _ => {}
            }
        }
        g
    }
    fn text(&self) -> String {
        format!(
            "blur {}\nsaturation {}\nrefraction {}\nspecular {}\ntint {}\nreduce {}\nbackdrop {}\n",
            self.blur,
            self.saturation,
            self.refraction,
            self.specular,
            self.tint,
            if self.reduce { "on" } else { "off" },
            match self.backdrop {
                Backdrop::Ribbons => "ribbons",
                Backdrop::Fluted => "fluted",
                Backdrop::Calm => "calm",
                Backdrop::Picture => "picture",
            }
        )
    }
}

/// Sky, vivid and deep for surfaces painted on other threads, always the dark set.
static TONES: std::sync::Mutex<[Rgb; 3]> =
    std::sync::Mutex::new([hex(0x4f93ff), hex(0x0f52e0), hex(0x030c38)]);
pub fn tones() -> [Rgb; 3] {
    *TONES.lock().unwrap()
}
thread_local! {
    static GLASS: RefCell<Glass> = RefCell::new(load());
    static STAGES: RefCell<Vec<Weak<Stage>>> = const { RefCell::new(Vec::new()) };
}
fn load() -> Glass {
    let mut g = Glass::parse(&crate::read("glass").unwrap_or_default());
    if g.backdrop == Backdrop::Picture {
        g.picture = crate::read("backdrop")
            .and_then(|path| gdk::Texture::from_filename(path.trim_end_matches('\n')).ok())
            .map(numbered);
    }
    g
}
fn numbered(texture: gdk::Texture) -> (u64, gdk::Texture) {
    thread_local!(static NEXT: Cell<u64> = const { Cell::new(1) });
    (NEXT.replace(NEXT.get() + 1), texture)
}
pub fn current() -> Glass {
    GLASS.with_borrow(Clone::clone)
}
/// Changes the glass everywhere at once. The caller saves it.
fn change(edit: impl FnOnce(&mut Glass)) {
    GLASS.with_borrow_mut(edit);
    for stage in stages() {
        stage.solid();
        stage.area.queue_render();
        if let Some(root) = stage.content.root() {
            root.queue_draw();
        }
    }
}
fn stages() -> Vec<Rc<Stage>> {
    STAGES.with_borrow_mut(|all| {
        all.retain(|s| s.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    })
}

type Rgb = [f32; 3];
/// The colours in play. Changing accent or mode blends from one to the next.
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    /// Warm, sky, vivid, deep: see `scene.frag`.
    palette: [Rgb; 4],
    body: Rgb,
    dark: f32,
}
const fn hex(v: u32) -> Rgb {
    [
        ((v >> 16) & 255) as f32 / 255.,
        ((v >> 8) & 255) as f32 / 255.,
        (v & 255) as f32 / 255.,
    ]
}
impl Look {
    fn of(accent: &str, dark: bool) -> Self {
        const MOCHA: [u32; 4] = [0x313244, 0xcba6f7, 0x585b70, 0x11111b];
        let palette = match (accent, dark) {
            ("catppuccin", _) => MOCHA,
            ("razoblast", false) => [0xffe5fa, 0xe1c2ff, 0xcf58d8, 0x56218a],
            ("razoblast", true) => [0x503466, 0xef9bff, 0xac28b2, 0x150c23],
            ("graphite", false) => [0xf3efe9, 0xd9dee6, 0xa9b2c0, 0x7d889a],
            ("graphite", true) => [0x3a3f49, 0x59616f, 0x343a45, 0x0d0f13],
            ("purple", false) => [0xffdcc9, 0xd9c2ff, 0x9a66ff, 0x5a27d6],
            ("purple", true) => [0x7a3d6c, 0x8f63ff, 0x5b22d6, 0x120433],
            ("pink", false) => [0xffe6bd, 0xffc0d8, 0xff5f9c, 0xd01f78],
            ("pink", true) => [0x5b2a9c, 0xff5f9c, 0xc01560, 0x2b0420],
            ("orange", false) => [0xfff0c4, 0xffcf8f, 0xff8b3d, 0xe04c12],
            ("orange", true) => [0x8a2646, 0xff9a4a, 0xc84a0a, 0x2a0a06],
            (_, false) => [0xfbe6bb, 0x9fdcff, 0x1f86ff, 0x0a3fe0],
            (_, true) => [0x3b2fa0, 0x4f93ff, 0x0f52e0, 0x030c38],
        };
        let palette = palette.map(hex);
        let base = if accent == "catppuccin" {
            hex(0x1e1e2e)
        } else if dark {
            hex(0x15171d)
        } else {
            hex(0xfbfcff)
        };
        let tint = if dark { 0.19 } else { 0.13 };
        Self {
            palette,
            body: std::array::from_fn(|i| base[i] + (palette[2][i] - base[i]) * tint),
            dark: f32::from(u8::from(dark)),
        }
    }
    fn blend(&self, to: &Self, t: f32) -> Self {
        let mix = |a: Rgb, b: Rgb| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
        Self {
            palette: std::array::from_fn(|i| mix(self.palette[i], to.palette[i])),
            body: mix(self.body, to.body),
            dark: self.dark + (to.dark - self.dark) * t,
        }
    }
}

/// One slab: logical pixels from the top left of the stage.
#[derive(Clone, PartialEq, Debug)]
pub struct Shape {
    rect: [f32; 4],
    clip: [f32; 4],
    radius: f32,
    weight: f32,
    shadow: f32,
    lit: bool,
}
/// Corner radius, tint relative to the setting, shadow, and whether it lights on hover.
fn kind(class: &str) -> Option<(f32, f32, f32, bool)> {
    Some(match class {
        "sidebar" => (18., 1.05, 1., false),
        "hero" | "feature" => (28., 0.42, 1., false),
        "panel" | "clip-book" => (22., 1.12, 0.8, false),
        "card" => (22., 0.86, 0.8, true),
        "quick" => (20., 0.94, 0.7, true),
        "item" => (18., 1.05, 0.6, true),
        "sheet" => (0., 1.3, 0., false),
        _ => return None,
    })
}

struct Stage {
    area: gtk::GLArea,
    content: gtk::Widget,
    renderer: RefCell<Option<render::Renderer>>,
    shapes: RefCell<Vec<Shape>>,
    look: RefCell<Option<Look>>,
    from: RefCell<Option<(Look, Instant)>>,
    failed: Cell<bool>,
    layout: RefCell<Option<(gdk::FrameClock, glib::SignalHandlerId)>>,
}
const BLEND: Duration = Duration::from_millis(420);

impl Stage {
    fn wanted(&self) -> Look {
        let Some(root) = self.content.root() else {
            return Look::of("blue", false);
        };
        let accent = crate::accent::of(&root);
        Look::of(accent, root.has_css_class("dark"))
    }
    fn solid(&self) {
        let Some(root) = self.content.root() else {
            return;
        };
        let solid = self.failed.get() || GLASS.with_borrow(|g| g.reduce);
        if solid {
            root.add_css_class("solid");
        } else {
            root.remove_css_class("solid");
        }
        // Hidden, the area costs nothing: no context, no frames.
        self.area.set_visible(!solid);
    }
    fn gather(&self) -> Vec<Shape> {
        fn visit(w: &gtk::Widget, area: &gtk::GLArea, clip: graphene::Rect, out: &mut Vec<Shape>) {
            if !w.is_mapped() || w.opacity() == 0. {
                return;
            }
            if let Some((radius, weight, shadow, hover)) =
                w.css_classes().iter().find_map(|c| kind(c))
            {
                if let Some(b) = w.compute_bounds(area)
                    && b.intersection(&clip).is_some()
                {
                    out.push(Shape {
                        rect: [b.x(), b.y(), b.width(), b.height()],
                        clip: [clip.x(), clip.y(), clip.width(), clip.height()],
                        radius,
                        weight,
                        shadow,
                        lit: hover
                            && w.is::<gtk::Button>()
                            && w.state_flags().contains(gtk::StateFlags::PRELIGHT),
                    });
                }
                return;
            }
            // Pages cross-fade. Their glass changes hands at once.
            if let Some(stack) = w.downcast_ref::<gtk::Stack>() {
                if let Some(page) = stack.visible_child() {
                    visit(&page, area, clip, out);
                }
                return;
            }
            let clip = if w.is::<gtk::ScrolledWindow>() {
                match w.compute_bounds(area).and_then(|b| b.intersection(&clip)) {
                    Some(clip) => clip,
                    None => return,
                }
            } else {
                clip
            };
            let mut child = w.first_child();
            while let Some(c) = child {
                visit(&c, area, clip, out);
                child = c.next_sibling();
            }
        }
        let mut out = Vec::new();
        let all = graphene::Rect::new(0., 0., self.area.width() as f32, self.area.height() as f32);
        visit(&self.content, &self.area, all, &mut out);
        out
    }
    /// Runs after GTK has laid out a frame and before it paints it, so the
    /// glass never trails the widgets it sits under.
    fn update(&self) {
        let shapes = self.gather();
        if *self.shapes.borrow() != shapes {
            self.shapes.replace(shapes);
            self.area.queue_render();
        }
        let want = self.wanted();
        let old = self.look.borrow().clone();
        if old.as_ref() != Some(&want) {
            let animate = gtk::Settings::default().is_some_and(|s| s.is_gtk_enable_animations());
            let start = self.shown();
            self.from
                .replace(start.filter(|_| animate).map(|look| (look, Instant::now())));
            self.look.replace(Some(want));
            if let Some(root) = self.content.root() {
                let [_, sky, vivid, deep] = Look::of(crate::accent::of(&root), true).palette;
                *TONES.lock().unwrap() = [sky, vivid, deep];
            }
            self.area.queue_render();
        }
    }
    fn shown(&self) -> Option<Look> {
        let to = self.look.borrow().clone()?;
        Some(match &*self.from.borrow() {
            Some((from, began)) => {
                let t = (began.elapsed().as_secs_f32() / BLEND.as_secs_f32()).min(1.);
                from.blend(&to, t * t * (3. - 2. * t))
            }
            None => to,
        })
    }
    fn draw(&self) -> Result<(), String> {
        let mut slot = self.renderer.borrow_mut();
        if slot.is_none() {
            let context = self.area.context().ok_or("no OpenGL context")?;
            *slot = Some(render::Renderer::new(&context)?);
        }
        if self.look.borrow().is_none() {
            self.look.replace(Some(self.wanted()));
        }
        let look = self.shown().unwrap();
        if self
            .from
            .borrow()
            .as_ref()
            .is_some_and(|(_, began)| began.elapsed() >= BLEND)
        {
            self.from.replace(None);
        }
        let scale = self
            .area
            .native()
            .and_then(|n| n.surface())
            .map_or(1., |_| self.area.scale_factor() as f32);
        let glass = current();
        let shapes = self.shapes.borrow();
        slot.as_mut().unwrap().draw(
            (self.area.width(), self.area.height(), scale),
            &look,
            &glass,
            if glass.reduce { &[] } else { &shapes },
            || self.area.attach_buffers(),
        )
    }
    fn fail(&self, reason: &str) {
        if !self.failed.replace(true) {
            eprintln!("Pomeveil glass unavailable, using solid surfaces: {reason}");
        }
        self.solid();
    }
}

/// Puts a backdrop and its glass behind `content`.
pub fn stage(content: &impl IsA<gtk::Widget>) -> gtk::Overlay {
    let area = gtk::GLArea::new();
    area.set_auto_render(false);
    area.set_can_target(false);
    area.set_accessible_role(gtk::AccessibleRole::Presentation);
    let overlay = gtk::Overlay::new();
    overlay.add_css_class("base");
    overlay.set_child(Some(&area));
    overlay.add_overlay(content);
    overlay.set_measure_overlay(content, true);
    let stage = Rc::new(Stage {
        area: area.clone(),
        content: content.clone().upcast(),
        renderer: RefCell::default(),
        shapes: RefCell::default(),
        look: RefCell::default(),
        from: RefCell::default(),
        failed: Cell::new(false),
        layout: RefCell::default(),
    });
    STAGES.with_borrow_mut(|all| all.push(Rc::downgrade(&stage)));

    // The overlay owns the stage. Its GLArea must not own its own render state.
    let s = Rc::downgrade(&stage);
    let owner = stage.clone();
    overlay.connect_map(move |_| owner.solid());
    area.connect_render(move |area, _| {
        let Some(s) = s.upgrade() else {
            return glib::Propagation::Stop;
        };
        if let Err(e) = s.draw() {
            let (s, area) = (s.clone(), area.clone());
            glib::idle_add_local_once(move || {
                if area.is_realized() {
                    s.fail(&e);
                }
            });
        } else if s.from.borrow().is_some() {
            let weak = area.downgrade();
            area.add_tick_callback(move |_, _| {
                if let Some(area) = weak.upgrade() {
                    area.queue_render();
                }
                glib::ControlFlow::Break
            });
        }
        glib::Propagation::Stop
    });
    let s = Rc::downgrade(&stage);
    content.connect_realize(move |_| {
        if let Some(s) = s.upgrade() {
            s.solid();
        }
    });
    let s = Rc::downgrade(&stage);
    area.connect_realize(move |area| {
        let Some(s) = s.upgrade() else { return };
        if let Some(e) = area.error() {
            let s = s.clone();
            glib::idle_add_local_once(move || s.fail(&e.to_string()));
            return;
        }
        if let Some(clock) = area.frame_clock() {
            let weak = Rc::downgrade(&s);
            let id = clock.connect_layout(move |_| {
                if let Some(s) = weak.upgrade()
                    && s.area.is_mapped()
                {
                    s.update();
                }
            });
            s.layout.replace(Some((clock, id)));
        }
    });
    let s = Rc::downgrade(&stage);
    area.connect_unrealize(move |area| {
        let Some(s) = s.upgrade() else { return };
        if let Some((clock, id)) = s.layout.take() {
            clock.disconnect(id);
        }
        if let Some(renderer) = s.renderer.take() {
            area.make_current();
            renderer.release();
        }
    });
    overlay
}
// Offscreen snapshots allocate manually, outside the frame clock's layout phase.
#[cfg(test)]
pub fn layout_snapshot() {
    for stage in stages() {
        if stage.area.is_mapped() {
            stage.update();
        }
    }
}

/// The layer behind the content that Frost looks through.
pub fn backdrop(stage: &gtk::Overlay) -> gtk::Widget {
    stage.child().unwrap()
}
/// A dialog whose whole face is one pane of glass.
pub fn sheet(content: &impl IsA<gtk::Widget>) -> gtk::Overlay {
    content.add_css_class("sheet");
    stage(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_survive_a_round_trip_and_bad_input() {
        let g = Glass {
            blur: 41.5,
            backdrop: Backdrop::Fluted,
            reduce: true,
            ..REGULAR
        };
        assert_eq!(Glass::parse(&g.text()), g);
        assert_eq!(Glass::parse(""), REGULAR);
        assert_eq!(Glass::parse("blur NaN\ntint\nnope 3\n"), REGULAR);
        assert_eq!(Glass::parse("blur 9000\ntint -4").blur, 60.);
        assert_eq!(Glass::parse("blur 9000\ntint -4").tint, 0.);
    }
    #[test]
    fn looks_blend_end_to_end() {
        let (a, b) = (Look::of("blue", false), Look::of("pink", true));
        assert_eq!(a.blend(&b, 0.), a);
        assert!((a.blend(&b, 0.5).dark - 0.5).abs() < 1e-6);
    }
}

#[test]
#[ignore = "requires GTK display, run separately"]
fn audit_dropped_stage() {
    gtk::init().unwrap();
    let baseline = stages().len();
    for _ in 0..5 {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        drop(stage(&content));
    }
    while glib::MainContext::default().iteration(false) {}
    assert_eq!(stages().len(), baseline);
}
