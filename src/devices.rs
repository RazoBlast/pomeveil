use crate::{load, monitor::Monitor, save, ui::*};
use gtk::{Box as Row, glib, prelude::*};
use std::{cell::RefCell, rc::Rc};

const TYPES: [&str; 3] = ["iPhone", "Mac", "AirPods"];
const INITIAL: &str = "iPhone\tiPhone 15 Plus
AirPods\tAirPods Pro 3
Mac\tMacBook Air
AirPods\tAirPods Pro 3 (2)
iPhone\tiPhone 8 Plus
iPhone\tiPhone 17 Pro Max
iPhone\tiPhone 18 Pro Max
iPhone\tiPhone 6s
iPhone\tiPhone 4s
iPhone\tiPhone 6";

fn profiles(data: &str) -> std::io::Result<Vec<(String, String)>> {
    data.lines()
        .map(|line| {
            line.split_once('\t')
                .filter(|(k, n)| {
                    TYPES.contains(k) && !n.trim().is_empty() && !n.contains(char::is_control)
                })
                .map(|(k, n)| (k.to_owned(), n.to_owned()))
                .ok_or_else(|| std::io::ErrorKind::InvalidData.into())
        })
        .collect()
}

pub struct Devices {
    pub monitor: Rc<Monitor>,
    writable: bool,
    pub cards: Row,
    strip: Row,
    feature: Row,
    pub pods: Row,
    phones: Row,
    win: glib::WeakRef<gtk::ApplicationWindow>,
    entries: RefCell<Vec<(String, String)>>,
}

impl Devices {
    pub fn new(win: &gtk::ApplicationWindow) -> Rc<Self> {
        let entries = load("devices").and_then(|text| profiles(text.as_deref().unwrap_or(INITIAL)));
        let cards = row(16);
        cards.set_homogeneous(true);
        let this = Rc::new(Self {
            cards,
            strip: row(5),
            feature: col(4),
            pods: col(10),
            phones: col(6),
            win: win.downgrade(),
            monitor: Monitor::new(win),
            writable: entries.is_ok(),
            entries: RefCell::new(entries.unwrap_or_default()),
        });
        this.refresh();
        this
    }
    pub fn add(self: &Rc<Self>) -> gtk::Button {
        let b = add_button();
        b.set_sensitive(self.writable);
        let this = self.clone();
        b.connect_clicked(move |_| this.dialog(None));
        b
    }
    pub fn compatibility(&self) -> Row {
        let area = panel();
        area.append(&section("Jailbreak Compatibility"));
        area.append(&copy("Orchard shows the model and iOS version for manual review. Eligibility is not checked automatically."));
        area.append(&label("Connected via USB", "card-title"));
        area.append(&self.monitor.phones);
        if self.writable {
            let saved = gtk::Expander::new(Some("Saved iPhones · versions unavailable offline"));
            saved.set_child(Some(&self.phones));
            area.append(&saved);
        }
        area
    }
    pub fn gallery(&self) -> Row {
        let gallery = col(16);
        gallery.append(&label("My Devices", "gallery-title"));
        let scroll = gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .child(&self.strip)
            .build();
        self.strip
            .bind_property("visible", &scroll, "visible")
            .sync_create()
            .build();
        gallery.append(&scroll);
        self.feature.add_css_class("feature");
        gallery.append(&self.feature);
        gallery
    }

    fn select_profile(self: &Rc<Self>, index: usize) {
        let entries = self.entries.borrow();
        let Some((kind, name)) = entries.get(index) else {
            return;
        };
        let mut next = self.strip.first_child();
        let mut i = 0;
        while let Some(tile) = next {
            if index == i {
                tile.add_css_class("current");
            } else {
                tile.remove_css_class("current");
            }
            next = tile.next_sibling();
            i += 1;
        }
        clear(&self.feature);
        let top = row(10);
        let heading = col(3);
        heading.set_hexpand(true);
        let title = label(name, "feature-name");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_tooltip_text(Some(name));
        heading.append(&title);
        heading.append(&label("Local profile", "feature-note"));
        top.append(&heading);
        let edit = action("Edit Profile", "feature-edit");
        edit.set_valign(gtk::Align::Start);
        self.bind(&edit, index);
        top.append(&edit);
        let add = self.add();
        add.set_valign(gtk::Align::Start);
        top.append(&add);
        self.feature.append(&top);
        let stage = gtk::Overlay::new();
        stage.set_overflow(gtk::Overflow::Hidden);
        stage.add_css_class("stage");
        let word = label(kind, "backdrop");
        word.set_xalign(0.5);
        word.set_ellipsize(gtk::pango::EllipsizeMode::End);
        stage.set_child(Some(&word));
        let shape = model_art(kind, name);
        if shape == "iPhone" && !name.to_lowercase().contains("pro") {
            let bytes = glib::Bytes::from_static(include_bytes!("../assets/profile-phone.svg"));
            let stream = gtk::gio::MemoryInputStream::from_bytes(&bytes);
            if let Ok(pixbuf) =
                gtk::gdk_pixbuf::Pixbuf::from_stream(&stream, gtk::gio::Cancellable::NONE)
            {
                let format = if pixbuf.has_alpha() {
                    gtk::gdk::MemoryFormat::R8g8b8a8
                } else {
                    gtk::gdk::MemoryFormat::R8g8b8
                };
                let texture = gtk::gdk::MemoryTexture::new(
                    pixbuf.width(),
                    pixbuf.height(),
                    format,
                    &pixbuf.read_pixel_bytes(),
                    pixbuf.rowstride() as usize,
                );
                let image = gtk::Picture::for_paintable(&texture);
                image.add_css_class("side-phone");
                stage.add_overlay(&image);
            } else {
                stage.add_overlay(&art(shape, 150));
            }
        } else {
            stage.add_overlay(&art(shape, 150));
        }
        self.feature.append(&stage);
    }

    fn refresh(self: &Rc<Self>) {
        clear(&self.cards);
        self.strip
            .set_visible(self.writable && !self.entries.borrow().is_empty());
        clear(&self.strip);
        clear(&self.feature);
        clear(&self.pods);
        clear(&self.phones);
        if !self.writable {
            for group in [&self.feature, &self.cards, &self.pods] {
                group.append(&copy(
                    "Couldn’t read the device profiles. Editing is disabled to protect your data.",
                ));
            }
            return;
        }
        let entries = self.entries.borrow();
        for (i, (kind, name)) in entries.iter().enumerate() {
            if i < 3 {
                let card = device_card(model_art(kind, name), name, "Local profile", false);
                card.set_tooltip_text(Some(name));
                self.bind(&card, i);
                self.cards.append(&card);
            }
            let tile = col(4);
            tile.append(&art(model_art(kind, name), 60));
            let caption = label(name, "profile-caption");
            caption.set_xalign(0.5);
            caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
            caption.set_max_width_chars(17);
            tile.append(&caption);
            let pick = button("profile-pick", &tile);
            pick.set_tooltip_text(Some(name));
            let weak = Rc::downgrade(self);
            pick.connect_clicked(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.select_profile(i);
                }
            });
            self.strip.append(&pick);
            if kind == "iPhone" {
                self.phones.append(&crate::monitor::phone_row(name, None));
            }
            if kind == "AirPods" {
                self.line(&self.pods, kind, name, i)
            }
        }
        if self.phones.first_child().is_none() {
            self.phones.append(&copy("No saved iPhone profiles."));
        }
        if entries.is_empty() {
            self.cards.append(&copy("Add a device to see it here."));
            self.feature
                .append(&label("No saved devices", "feature-name"));
            self.feature.append(&self.add());
        } else {
            self.select_profile(0);
        }
        if self.pods.first_child().is_none() {
            self.pods.append(&copy("No AirPods profiles saved."))
        }
    }
    fn bind(self: &Rc<Self>, b: &gtk::Button, index: usize) {
        let weak = Rc::downgrade(self);
        b.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.dialog(Some(index))
            }
        });
    }
    fn line(self: &Rc<Self>, parent: &Row, kind: &str, name: &str, i: usize) {
        let r = row(14);
        r.append(&art(model_art(kind, name), 46));
        let title = label(name, "card-title");
        title.set_hexpand(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        r.append(&title);
        r.append(&label("Profile", "muted"));
        r.append(&icon("next", 15));
        let b = button("item", &r);
        self.bind(&b, i);
        parent.append(&b);
    }
    fn dialog(self: &Rc<Self>, index: Option<usize>) {
        let Some(win) = self.win.upgrade() else {
            return;
        };
        let d = gtk::Window::builder()
            .title("Orchard")
            .transient_for(&win)
            .modal(true)
            .resizable(false)
            .destroy_with_parent(true)
            .build();
        if win.has_css_class("dark") {
            d.add_css_class("dark")
        }
        let esc = gtk::EventControllerKey::new();
        let weak = d.downgrade();
        esc.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                if let Some(d) = weak.upgrade() {
                    d.close()
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        d.add_controller(esc);
        d.set_titlebar(Some(&row(0)));
        d.add_css_class("orchard");
        let p = page();
        p.set_margin_top(28);
        p.set_width_request(345);
        let existing = index.map(|i| self.entries.borrow()[i].clone());
        p.append(&label(
            if existing.is_some() {
                "Device Details"
            } else {
                "Add Device"
            },
            "section",
        ));
        p.append(&copy(
            "This profile is a local label. USB and Bluetooth devices appear automatically under Live Connections.",
        ));
        let kind = gtk::DropDown::from_strings(&TYPES);
        let name = gtk::Entry::builder()
            .placeholder_text("Device name")
            .max_length(60)
            .activates_default(true)
            .build();
        if let Some((k, n)) = existing {
            kind.set_selected(TYPES.iter().position(|t| *t == k).unwrap() as u32);
            name.set_text(&n);
        }
        p.append(&kind);
        p.append(&name);
        let error = label("", "error");
        error.set_visible(false);
        p.append(&error);
        let r = row(10);
        let remove = action("Remove", "danger");
        if index.is_some() {
            r.append(&remove)
        }
        let cancel = action("Cancel", "soft");
        let ok = action(if index.is_some() { "Save" } else { "Add" }, "primary");
        r.append(&spacer());
        r.append(&cancel);
        r.append(&ok);
        p.append(&r);
        d.set_child(Some(&p));
        d.set_default_widget(Some(&ok));
        for (b, response) in [
            (remove, gtk::ResponseType::Reject),
            (cancel, gtk::ResponseType::Cancel),
            (ok, gtk::ResponseType::Accept),
        ] {
            let weak = d.downgrade();
            let (this, name, kind, error) =
                (self.clone(), name.clone(), kind.clone(), error.clone());
            b.connect_clicked(move |_| {
                let Some(d) = weak.upgrade() else { return };
                let mut data = this.entries.borrow().clone();
                let report = |s: &str| {
                    error.set_text(s);
                    error.set_visible(true)
                };
                match response {
                    gtk::ResponseType::Accept => {
                        let n = name.text().trim().to_string();
                        if n.is_empty() || n.contains(char::is_control) {
                            return report("Enter a device name.");
                        }
                        if data.iter().enumerate().any(|(i, (_, title))| {
                            Some(i) != index && title.eq_ignore_ascii_case(&n)
                        }) {
                            return report("That device name is already in use.");
                        }
                        let entry = (TYPES[kind.selected() as usize].to_owned(), n);
                        if let Some(i) = index {
                            data[i] = entry
                        } else {
                            data.insert(0, entry)
                        }
                    }
                    gtk::ResponseType::Reject => {
                        if let Some(i) = index {
                            data.remove(i);
                        }
                    }
                    _ => {
                        d.close();
                        return;
                    }
                }
                let text = data
                    .iter()
                    .map(|(k, n)| format!("{k}\t{n}\n"))
                    .collect::<String>();
                if !save("devices", &text) {
                    return report("Couldn’t save your devices.");
                }
                this.entries.replace(data);
                this.refresh();
                if response == gtk::ResponseType::Accept
                    && let Some(i) = index
                {
                    this.select_profile(i);
                }
                d.close()
            });
        }
        d.present();
        name.grab_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_legacy_inventory_and_empty_file() {
        assert_eq!(profiles(INITIAL).unwrap().len(), 10);
        assert_eq!(profiles("").unwrap(), vec![]);
        assert_eq!(
            profiles("Mac\tAir\n").unwrap(),
            [("Mac".into(), "Air".into())]
        );
    }
    #[test]
    fn reject_partial_profile_reads() {
        for broken in [
            "bad",
            "iPhone\t",
            "Mac\tName\tbad",
            "other\tName",
            "Mac\tbad\0",
        ] {
            assert!(profiles(&format!("{INITIAL}\n{broken}")).is_err());
        }
    }
}
