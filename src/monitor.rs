use crate::{
    backend::{Device, Kind, Scan, Source},
    ui::*,
};
use gtk::{Align, Box as Row, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
struct Feed {
    busy: Cell<bool>,
    last: RefCell<Option<Scan>>,
}

pub struct Monitor {
    usb: Feed,
    bluetooth: Feed,
    pub percentage: gtk::Switch,
    pub summary: gtk::Label,
    pub cards: Row,
    pub devices: Row,
    pub airpods: Row,
    pub phones: Row,
    refresh: gtk::Button,
    reconnect: gtk::Button,
    reconnect_status: gtk::Label,
    requesting: Cell<bool>,
    window: glib::WeakRef<gtk::ApplicationWindow>,
}

impl Monitor {
    pub fn new(window: &gtk::ApplicationWindow) -> Rc<Self> {
        let monitor = Rc::new(Self {
            usb: Feed::default(),
            bluetooth: Feed::default(),
            percentage: gtk::Switch::new(),
            summary: label("Checking…", "muted"),
            cards: row(16),
            devices: col(12),
            airpods: col(12),
            phones: col(8),
            refresh: action("Refresh", "link"),
            reconnect: action("Reconnect battery", "link"),
            reconnect_status: copy(""),
            requesting: Cell::new(false),
            window: window.downgrade(),
        });
        monitor
            .percentage
            .set_active(crate::read("percentage").as_deref() != Some("off"));
        let weak = Rc::downgrade(&monitor);
        monitor.percentage.connect_active_notify(move |s| {
            let saved = crate::save("percentage", if s.is_active() { "on" } else { "off" });
            s.set_tooltip_text((!saved).then_some("Couldn’t save this preference."));
            if let Some(m) = weak.upgrade() {
                m.render();
            }
        });
        monitor.reconnect.set_tooltip_text(Some("Request a Bluetooth Low Energy connection for up to 60 seconds. Your laptop name may be visible nearby."));
        monitor.reconnect_status.set_visible(false);
        let weak = Rc::downgrade(&monitor);
        monitor.reconnect.connect_clicked(move |_|{
            let Some(m)=weak.upgrade() else{return};
            if m.requesting.replace(true){return;}
            m.reconnect.set_sensitive(false);
            m.reconnect_status.set_text("Requesting Low Energy for up to 60 seconds. Open Settings → Bluetooth on your iPhone.");
            m.reconnect_status.set_visible(true);
            glib::spawn_future_local(async move{
                let status=crate::bluetooth::reconnect::request().await;
                m.requesting.set(false);
                m.reconnect.set_sensitive(true);
                m.reconnect_status.set_text(status);
                m.render();
                m.poll();
            });
        });
        monitor.cards.set_homogeneous(true);
        monitor.cards.set_visible(false);
        let weak = Rc::downgrade(&monitor);
        monitor.refresh.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.poll()
            }
        });
        let weak = Rc::downgrade(&monitor);
        window.connect_map(move |_| {
            if let Some(m) = weak.upgrade() {
                m.poll()
            }
        });
        let weak = Rc::downgrade(&monitor);
        glib::timeout_add_seconds_local(8, move || {
            let Some(m) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if crate::island::enabled()
                || crate::island::battery_rules().enabled
                || m.window.upgrade().is_some_and(|w| w.is_mapped())
            {
                m.poll()
            }
            glib::ControlFlow::Continue
        });
        monitor.render();
        monitor
    }

    pub fn header(&self) -> Row {
        let title = section("Live Connections");
        title.append(&self.reconnect);
        title.append(&self.refresh);
        let header = col(6);
        header.append(&title);
        header.append(&self.reconnect_status);
        header
    }

    fn feed(&self, source: Source) -> &Feed {
        match source {
            Source::Usb => &self.usb,
            Source::Bluetooth => &self.bluetooth,
        }
    }

    pub fn poll(self: &Rc<Self>) {
        self.refresh.set_sensitive(false);
        for source in Source::ALL {
            if self.feed(source).busy.replace(true) {
                continue;
            }
            let weak = Rc::downgrade(self);
            glib::spawn_future_local(async move {
                let result = gio::spawn_blocking(move || source.scan())
                    .await
                    .unwrap_or_else(|_| Err("Discovery stopped unexpectedly. Try Refresh.".into()));
                let Some(m) = weak.upgrade() else { return };
                crate::island::devices(source, &result);
                let feed = m.feed(source);
                feed.busy.set(false);
                if feed.last.borrow().as_ref() != Some(&result) {
                    feed.last.replace(Some(result));
                    m.render();
                }
                m.refresh
                    .set_sensitive(!m.usb.busy.get() && !m.bluetooth.busy.get());
            });
        }
    }

    fn render(&self) {
        clear(&self.cards);
        clear(&self.devices);
        clear(&self.airpods);
        clear(&self.phones);
        let percentage = self.percentage.is_active();
        let mut count = 0;
        let mut notices = Vec::new();
        let mut missing = 0;
        for source in Source::ALL {
            let result = self.feed(source).last.borrow();
            let note = match result.as_ref() {
                None => "Checking connection…",
                Some(Err(problem)) => problem.as_str(),
                Some(Ok(found)) if found.is_empty() => source.idle(),
                Some(Ok(found)) => {
                    for device in found {
                        if source == Source::Bluetooth
                            && device.kind == Kind::IPhone
                            && device.battery.is_none()
                        {
                            missing += 1;
                        }
                        self.devices.append(&line(source, device, percentage));
                        if device.kind == Kind::AirPods {
                            self.airpods.append(&line(source, device, percentage));
                        } else if source == Source::Usb {
                            self.phones
                                .append(&phone_row(&device.model, device.os.as_deref()));
                        }
                        if count < 3 {
                            self.cards.append(&live_card(source, device, percentage))
                        }
                        count += 1;
                    }
                    continue;
                }
            };
            if source == Source::Usb {
                self.phones.append(&copy(note));
            }
            let status = row(14);
            status.add_css_class("item");
            match source {
                Source::Usb => status.append(&art("iPhone", 54)),
                Source::Bluetooth => {
                    let symbol = icon("My Devices", 28);
                    symbol.set_size_request(54, 54);
                    status.append(&symbol);
                }
            }
            let detail = col(4);
            detail.set_valign(Align::Center);
            detail.append(&label(source.label(), "card-title"));
            let message = copy(note);
            message.add_css_class("connection-note");
            detail.append(&message);
            status.append(&detail);
            notices.push(status);
        }
        self.reconnect
            .set_visible(missing == 1 || self.requesting.get());
        if missing != 1 && !self.requesting.get() {
            self.reconnect_status.set_visible(false);
        }
        for status in notices {
            self.devices.append(&status);
        }
        if self.airpods.first_child().is_none() {
            let result = self.bluetooth.last.borrow();
            let note = match result.as_ref() {
                None => "Checking connection…",
                Some(Err(problem)) => problem.as_str(),
                Some(Ok(_)) => "No AirPods connected.",
            };
            let intro = panel();
            intro.append(&product_art("AirPods", "AirPods Pro 3", 105));
            let l = copy(note);
            l.set_halign(Align::Center);
            intro.append(&l);
            self.airpods.append(&intro);
        }
        let status = if count > 0 {
            format!("{count} connected")
        } else if self.usb.last.borrow().is_none() || self.bluetooth.last.borrow().is_none() {
            "Checking…".into()
        } else if self.usb.last.borrow().as_ref().is_some_and(Result::is_err)
            || self
                .bluetooth
                .last
                .borrow()
                .as_ref()
                .is_some_and(Result::is_err)
        {
            "Discovery limited".into()
        } else {
            "None connected".into()
        };
        self.summary.set_text(&status);
        self.cards.set_visible(count != 0);
    }
}

fn artwork_name(device: &Device) -> &str {
    if device.model == device.kind.label()
        && crate::products::key(device.kind.label(), &device.name).is_some()
    {
        &device.name
    } else {
        &device.model
    }
}

fn line(source: Source, device: &Device, percentage: bool) -> Row {
    let item = row(14);
    item.add_css_class("item");
    item.append(&product_art(device.kind.label(), artwork_name(device), 54));
    let detail = col(4);
    detail.set_valign(Align::Center);
    detail.set_hexpand(true);
    let title = label(&device.name, "card-title");
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_tooltip_text(Some(&device.name));
    detail.append(&title);
    let meta = device.detail();
    let text = if meta.is_empty() {
        source.label().to_owned()
    } else {
        format!("{} · {meta}", source.label())
    };
    let subtitle = label(&text, "muted");
    subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
    subtitle.set_tooltip_text(Some(&text));
    detail.append(&subtitle);
    item.append(&detail);
    item.append(&crate::battery::indicator(device, percentage));
    item
}

fn live_card(source: Source, device: &Device, percentage: bool) -> gtk::Button {
    let card = device_card(
        device.kind.label(),
        artwork_name(device),
        &device.name,
        source.label(),
        Some(crate::battery::indicator(device, percentage)),
    );
    card.set_tooltip_text(Some(&format!("{} · {}", device.name, device.level())));
    let destination = match device.kind {
        Kind::IPhone => "My Devices",
        Kind::AirPods => "AirPods",
    };
    card.connect_clicked(move |b| {
        if let Some(stack) = b
            .ancestor(gtk::Stack::static_type())
            .and_downcast::<gtk::Stack>()
        {
            stack.set_visible_child_name(destination);
        }
    });
    card
}

pub fn phone_row(model: &str, version: Option<&str>) -> Row {
    let line = row(12);
    line.append(&product_art("iPhone", model, 40));
    let name = label(model, "card-title");
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_tooltip_text(Some(model));
    line.append(&name);
    line.append(&label(version.unwrap_or("iOS unknown"), "secondary"));
    line
}
