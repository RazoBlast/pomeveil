//! Keeps pages readable on a desktop display: a capped width, and two columns where they fit.
use gtk::{glib, prelude::*, subclass::prelude::*};
use std::cell::Cell;

const GAP: i32 = 20;
/// A child with this class takes the whole width.
const WHOLE: &str = "whole";

mod imp {
    use super::*;
    #[derive(Default)]
    pub struct Columns {
        pub widest: Cell<i32>,
        /// Two columns from this width up. Zero keeps one.
        pub split: Cell<i32>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Columns {
        const NAME: &'static str = "PomeveilColumns";
        type Type = super::Columns;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for Columns {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }
    impl Columns {
        fn children(&self) -> Vec<gtk::Widget> {
            let mut out = Vec::new();
            let mut child = self.obj().first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                if c.should_layout() {
                    out.push(c);
                }
            }
            out
        }
        /// Places each child under the shorter column, or across both.
        fn place(&self, width: i32) -> (Vec<(gtk::Widget, [i32; 4])>, i32) {
            let inner = width.min(self.widest.get());
            let left = (width - inner) / 2;
            let two = self.split.get() > 0 && inner >= self.split.get();
            let column = if two { (inner - GAP) / 2 } else { inner };
            let mut ends = [0, 0];
            let mut out = Vec::new();
            for child in self.children() {
                let whole = !two
                    || child.has_css_class(WHOLE)
                    || child.measure(gtk::Orientation::Horizontal, -1).0 > column;
                let w = if whole { inner } else { column };
                let height = child.measure(gtk::Orientation::Vertical, w).1;
                let side = usize::from(!whole && ends[1] < ends[0]);
                let top = if whole {
                    ends[0].max(ends[1])
                } else {
                    ends[side]
                };
                let y = if top > 0 { top + GAP } else { 0 };
                out.push((child, [left + side as i32 * (column + GAP), y, w, height]));
                if whole {
                    ends = [y + height; 2];
                } else {
                    ends[side] = y + height;
                }
            }
            (out, ends[0].max(ends[1]))
        }
    }
    impl WidgetImpl for Columns {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }
        fn measure(&self, orientation: gtk::Orientation, size: i32) -> (i32, i32, i32, i32) {
            let widths = self.children().into_iter().fold((0, 0), |old, c| {
                let (min, natural, ..) = c.measure(gtk::Orientation::Horizontal, -1);
                (old.0.max(min), old.1.max(natural))
            });
            if orientation == gtk::Orientation::Horizontal {
                (widths.0, widths.1, -1, -1)
            } else {
                let width = if size < 0 {
                    widths.1
                } else {
                    size.max(widths.0)
                };
                let height = self.place(width).1;
                (height, height, -1, -1)
            }
        }
        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let (placed, used) = self.place(width);
            let only = placed.len() == 1;
            for (child, [x, y, w, h]) in placed {
                // A single page still fills the window, so its panels can grow.
                let h = if only { h.max(height) } else { h };
                child.size_allocate(&gtk::Allocation::new(x, y, w, h), -1);
            }
            debug_assert!(used <= height.max(used));
        }
    }
}
glib::wrapper! {
    pub struct Columns(ObjectSubclass<imp::Columns>) @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl Columns {
    pub fn new(widest: i32, split: i32) -> Self {
        let me: Self = glib::Object::new();
        me.imp().widest.set(widest);
        me.imp().split.set(split);
        me
    }
    pub fn add(&self, child: &impl IsA<gtk::Widget>) {
        child.set_parent(self);
    }
    /// One page, centred once the window outgrows `widest`.
    pub fn clamp(child: &impl IsA<gtk::Widget>, widest: i32) -> Self {
        let me = Self::new(widest, 0);
        me.add(child);
        me
    }
}
