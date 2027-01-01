//! Glass over live widgets, drawn by GTK's own renderer.
use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Shape {
    /// Full strength at the top, gone at the bottom edge.
    #[default]
    Fade,
    /// A floating pane with this corner radius.
    Pane(f32),
}
mod imp {
    use super::*;
    #[derive(Default)]
    pub struct Frost {
        pub behind: RefCell<Vec<(glib::WeakRef<gtk::Widget>, gtk::WidgetPaintable)>>,
        pub shape: Cell<Shape>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Frost {
        const NAME: &'static str = "PomeveilFrost";
        type Type = super::Frost;
        type ParentType = gtk::Widget;
        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
        }
    }
    impl ObjectImpl for Frost {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }
    impl WidgetImpl for Frost {
        fn snapshot(&self, s: &gtk::Snapshot) {
            self.backdrop(s);
            self.parent_snapshot(s);
        }
    }
    impl Frost {
        /// Where `other` starts, seen from this widget. A menu is a surface of its own.
        fn offset(&self, other: &gtk::Widget) -> Option<(f32, f32)> {
            let me = self.obj();
            if let Some(b) = other.compute_bounds(&*me) {
                return Some((b.x(), b.y()));
            }
            let mine = me.native()?;
            let theirs = other.native()?;
            let popup = mine.surface()?.downcast::<gdk::Popup>().ok()?;
            let here = me.compute_point(&mine, &graphene::Point::zero())?;
            let there = other.compute_point(&theirs, &graphene::Point::zero())?;
            let (a, b) = (mine.surface_transform(), theirs.surface_transform());
            Some((
                (there.x() as f64 + b.0 - popup.position_x() as f64 - a.0 - here.x() as f64) as f32,
                (there.y() as f64 + b.1 - popup.position_y() as f64 - a.1 - here.y() as f64) as f32,
            ))
        }
        fn backdrop(&self, s: &gtk::Snapshot) {
            let glass = crate::glass::current();
            let me = self.obj();
            let (w, h) = (me.width() as f32, me.height() as f32);
            if glass.reduce || me.root().is_some_and(|r| r.has_css_class("solid")) || h < 1. {
                return;
            }
            let dark = me.color().red() > 0.5;
            let body = |alpha: f32| {
                if dark {
                    gdk::RGBA::new(0.082, 0.09, 0.114, alpha)
                } else {
                    gdk::RGBA::new(0.984, 0.988, 1., alpha)
                }
            };
            let area = graphene::Rect::new(0., 0., w, h);
            let shape = self.shape.get();
            match shape {
                Shape::Fade => {
                    s.push_mask(gsk::MaskMode::Alpha);
                    let stop =
                        |at, alpha| gsk::ColorStop::new(at, gdk::RGBA::new(0., 0., 0., alpha));
                    s.append_linear_gradient(
                        &area,
                        &graphene::Point::new(0., 0.),
                        &graphene::Point::new(0., h),
                        &[stop(0., 1.), stop(0.62, 1.), stop(0.82, 0.55), stop(1., 0.)],
                    );
                    s.pop();
                }
                Shape::Pane(radius) => {
                    s.push_rounded_clip(&gsk::RoundedRect::from_rect(area, radius))
                }
            }
            s.push_clip(&area);
            let (blur, sat) = (glass.blur * 0.7, glass.saturation);
            // Rows of the usual saturation matrix, laid out as graphene wants it.
            let l = [0.2126, 0.7152, 0.0722];
            let m: [f32; 16] = std::array::from_fn(|i| match (i / 4, i % 4) {
                (3, 3) => 1.,
                (3, _) | (_, 3) => 0.,
                (from, to) => l[from] * (1. - sat) + if from == to { sat } else { 0. },
            });
            s.push_color_matrix(&graphene::Matrix::from_float(m), &graphene::Vec4::zero());
            s.push_blur(f64::from(blur) * 2.);
            let reach = blur * 3.;
            s.push_clip(&graphene::Rect::new(
                -reach,
                -reach,
                w + 2. * reach,
                h + 2. * reach,
            ));
            for (widget, paintable) in &*self.behind.borrow() {
                if let Some(widget) = widget.upgrade()
                    && widget.is_mapped()
                    && let Some((x, y)) = self.offset(&widget)
                {
                    s.save();
                    s.translate(&graphene::Point::new(x, y));
                    paintable.snapshot(s, widget.width() as f64, widget.height() as f64);
                    s.restore();
                }
            }
            s.pop();
            s.pop();
            s.pop();
            let tint = match shape {
                Shape::Fade => glass.tint * 0.45,
                // A menu sits over anything at all, so its text needs more body.
                Shape::Pane(_) => (glass.tint * 1.15).max(0.5),
            };
            s.append_color(&body(tint.min(1.)), &area);
            s.pop();
            s.pop();
            if let Shape::Pane(radius) = shape {
                self.rim(s, area, radius, glass.specular, dark);
            }
        }
        fn rim(&self, s: &gtk::Snapshot, area: graphene::Rect, radius: f32, k: f32, dark: bool) {
            let k = if dark { k * 0.5 } else { k };
            let white = |at, a| gsk::ColorStop::new(at, gdk::RGBA::new(1., 1., 1., a * k));
            s.push_mask(gsk::MaskMode::Alpha);
            s.append_border(
                &gsk::RoundedRect::from_rect(area, radius),
                &[1.2; 4],
                &[gdk::RGBA::BLACK; 4],
            );
            s.pop();
            s.append_linear_gradient(
                &area,
                &graphene::Point::new(0., 0.),
                &graphene::Point::new(area.width() * 0.6, area.height()),
                &[
                    white(0., 1.),
                    white(0.4, 0.25),
                    white(0.7, 0.2),
                    white(1., 0.7),
                ],
            );
            s.pop();
        }
    }
}
glib::wrapper! {
    pub struct Frost(ObjectSubclass<imp::Frost>) @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl Frost {
    fn new(child: &impl IsA<gtk::Widget>, shape: Shape) -> Self {
        let me: Self = glib::Object::new();
        me.imp().shape.set(shape);
        child.set_parent(&me);
        me
    }
    pub fn fade(child: &impl IsA<gtk::Widget>) -> Self {
        Self::new(child, Shape::Fade)
    }
    pub fn pane(child: &impl IsA<gtk::Widget>, radius: f32) -> Self {
        Self::new(child, Shape::Pane(radius))
    }
    /// What shows through, back to front. Must not contain this widget.
    pub fn look_through(&self, widgets: &[&gtk::Widget]) {
        let behind = widgets
            .iter()
            .map(|w| {
                let paintable = gtk::WidgetPaintable::new(Some(*w));
                let me = self.downgrade();
                paintable.connect_invalidate_contents(move |_| {
                    if let Some(me) = me.upgrade()
                        && me.is_mapped()
                    {
                        me.queue_draw();
                    }
                });
                (w.downgrade(), paintable)
            })
            .collect();
        self.imp().behind.replace(behind);
    }
}
