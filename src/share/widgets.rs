use super::*;
use crate::ui::*;
use gtk::{Align, Box as Row, gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    net::{IpAddr, Ipv4Addr},
    rc::Rc,
};

#[derive(Clone)]
pub struct Sharing(Rc<Desk>);
struct Desk {
    session: RefCell<Option<Session>>,
    parent: glib::WeakRef<gtk::ApplicationWindow>,
    connect: gtk::Button,
    popup: gtk::Window,
    content: Row,
    phase: Cell<Phase>,
    revision: Cell<u64>,
    pub tabs: Row,
    pub clip: Row,
    pub files: Row,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Invite,
    Pending,
    Ready,
}
impl Sharing {
    pub fn new(parent: &gtk::ApplicationWindow) -> Self {
        let popup = gtk::Window::builder()
            .title("Connect to Orchard")
            .transient_for(parent)
            .destroy_with_parent(true)
            .modal(true)
            .hide_on_close(true)
            .resizable(false)
            .build();
        popup.add_css_class("orchard");
        let content = col(12);
        content.add_css_class("connect-box");
        let header = row(8);
        header.add_css_class("dialog-bar");
        header.append(&label("Orchard", "card-title"));
        header.append(&spacer());
        let close = button("dismiss", &icon("close", 16));
        close.set_tooltip_text(Some("Close"));
        close.update_property(&[gtk::accessible::Property::Label("Close")]);
        let weak = popup.downgrade();
        close.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                window.close();
            }
        });
        header.append(&close);
        popup.set_titlebar(Some(&crate::handle(&header)));
        let keys = gtk::EventControllerKey::new();
        let weak = popup.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape
                && let Some(window) = weak.upgrade()
            {
                window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        popup.add_controller(keys);
        popup.set_child(Some(&content));
        let share = Self(Rc::new(Desk {
            session: RefCell::new(None),
            parent: parent.downgrade(),
            popup,
            content,
            connect: action("Connect", "soft"),
            phase: Cell::new(Phase::Idle),
            revision: Cell::new(0),
            tabs: col(10),
            clip: col(10),
            files: col(10),
        }));
        for list in [&share.0.files, &share.0.clip, &share.0.tabs] {
            list.set_visible(false)
        }
        let weak = Rc::downgrade(&share.0);
        if let Some(app) = parent.application() {
            app.connect_shutdown(move |_| {
                if let Some(d) = weak.upgrade() {
                    d.session.take();
                }
            });
        }
        let weak = Rc::downgrade(&share.0);
        share.0.connect.connect_clicked(move |_| {
            if let Some(d) = weak.upgrade() {
                let s = Self(d);
                s.panel();
                s.0.popup.present()
            }
        });
        let weak = Rc::downgrade(&share.0);
        glib::timeout_add_local(Duration::from_millis(600), move || {
            let Some(d) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            Self(d).tick();
            glib::ControlFlow::Continue
        });
        share
    }

    pub fn connect_button(&self) -> &gtk::Button {
        &self.0.connect
    }
    pub fn tabs(&self) -> &Row {
        &self.0.tabs
    }
    pub fn clipboard(&self) -> &Row {
        &self.0.clip
    }
    pub fn files(&self) -> &Row {
        &self.0.files
    }

    fn tick(&self) {
        let d = &self.0;
        let mut phase = Phase::Idle;
        let mut incoming = None;
        if let Some(session) = d.session.borrow().as_ref()
            && session.expires > Instant::now()
            && session.shutdown.as_ref().is_some_and(|tx| !tx.is_closed())
        {
            let b = session.board.lock().unwrap();
            phase = if b.approved {
                Phase::Ready
            } else if b.claimed {
                Phase::Pending
            } else {
                Phase::Invite
            };
            if b.revision != d.revision.replace(b.revision) {
                incoming = Some(b.incoming.clone());
            }
        }
        if let Some(items) = incoming {
            self.inbox(items)
        }
        if d.phase.replace(phase) == phase {
            return;
        }
        if phase == Phase::Idle {
            d.session.take();
            d.revision.set(0);
            self.inbox(Items::default());
        }
        d.connect.set_label(match phase {
            Phase::Idle => "Connect",
            Phase::Invite => "Show QR",
            Phase::Pending => "Review request",
            Phase::Ready => "Sharing on",
        });
        if d.popup.is_visible() {
            self.panel()
        }
    }

    fn panel(&self) {
        let d = &self.0;
        if d.parent.upgrade().is_some_and(|p| p.has_css_class("dark")) {
            d.popup.add_css_class("dark")
        } else {
            d.popup.remove_css_class("dark")
        }
        let area = &d.content;
        gtk::prelude::GtkWindowExt::set_focus(&d.popup, None::<&gtk::Widget>);
        clear(area);
        let weak = Rc::downgrade(d);
        let Some(ref session) = *d.session.borrow() else {
            area.append(&label("Connect your iPhone", "section"));
            area.append(&copy("Use the same trusted Wi-Fi network. Start a private 15-minute session, then scan the QR code in Safari."));
            let addresses = interfaces();
            if addresses.is_empty() {
                area.append(&copy(
                    "No private IPv4 address found. Join Wi-Fi and reopen Connect.",
                ));
                return;
            }
            let labels: Vec<_> = addresses
                .iter()
                .map(|(name, ip)| format!("{name}  ·  {ip}"))
                .collect();
            let picker =
                gtk::DropDown::from_strings(&labels.iter().map(String::as_str).collect::<Vec<_>>());
            area.append(&picker);
            let start = action("Start Sharing", "primary");
            let info = copy(
                "Only items you explicitly send are shared. Stop the session to clear the inbox and unsaved files.",
            );
            area.append(&info);
            start.connect_clicked(move |_| {
                let Some(d) = weak.upgrade() else { return };
                let Some((_, ip)) = addresses.get(picker.selected() as usize) else {
                    return;
                };
                match server::start(*ip) {
                    Ok(session) => {
                        d.session.replace(Some(session));
                        glib::idle_add_local_once(move || Self(d).tick());
                    }
                    Err(_) => {
                        info.set_text("Couldn’t start sharing on that address. Check your network.")
                    }
                }
            });
            area.append(&start);
            return;
        };
        match d.phase.get() {
            Phase::Invite => {
                area.append(&label("Scan with your iPhone", "section"));
                if let Some(q) = qr(&session.url, 212) {
                    area.append(&q)
                }
                area.append(&copy("Open in Safari. If a certificate warning appears, verify the address and SHA-256 fingerprint first. Stop if they differ or you can’t verify them."));
                let address = label(session.url.split('#').next().unwrap(), "card-title");
                address.set_selectable(true);
                area.append(&address);
                let fingerprint = label(
                    &format!(
                        "{}\n{}",
                        &session.fingerprint[..32],
                        &session.fingerprint[32..]
                    ),
                    "fingerprint",
                );
                fingerprint.set_selectable(true);
                area.append(&fingerprint);
            }
            Phase::Pending => {
                area.append(&label("Check the code", "section"));
                area.append(&label(&session.code, "headline"));
                area.append(&copy(
                    "Only approve if this matches the code in Safari on your own device.",
                ));
                let approve = action("Approve Connection", "primary");
                let popup = d.popup.downgrade();
                let board = Arc::downgrade(&session.board);
                approve.connect_clicked(move |_| {
                    if let Some(b) = board.upgrade() {
                        b.lock().unwrap().approved = true;
                    }
                    if let Some(p) = popup.upgrade() {
                        p.set_visible(false)
                    }
                });
                area.append(&approve)
            }
            Phase::Ready => {
                area.append(&label("Sharing with Safari", "section"));
                let mins = session
                    .expires
                    .saturating_duration_since(Instant::now())
                    .as_secs()
                    .div_ceil(60);
                area.append(&copy(&format!("About {mins} min left. Open Safari, Clipboard or File Sharing in Orchard. Save received files before you stop.")));
                let done = action("Continue Sharing", "primary");
                let popup = d.popup.downgrade();
                done.connect_clicked(move |_| {
                    if let Some(p) = popup.upgrade() {
                        p.set_visible(false)
                    }
                });
                area.append(&done)
            }
            Phase::Idle => {}
        }
        let stop = action("Stop Sharing", "danger");
        stop.connect_clicked(move |_| {
            if let Some(d) = weak.upgrade() {
                d.session.take();
                glib::idle_add_local_once(move || Self(d).tick());
            }
        });
        area.append(&stop)
    }

    fn ready(&self) -> Result<Shared, &'static str> {
        self.0
            .session
            .borrow()
            .as_ref()
            .filter(|s| s.expires > Instant::now() && s.board.lock().unwrap().approved)
            .map(|s| s.board.clone())
            .ok_or("Use Connect to pair Safari first.")
    }
    pub fn send_text(&self, text: String) -> Result<(), &'static str> {
        if text.is_empty() || text.len() > MAX_TEXT {
            return Err("Send 1–65,536 bytes of text.");
        }
        self.ready()?.lock().unwrap().outgoing.text = text;
        Ok(())
    }
    pub fn send_link(&self, link: &str) -> Result<(), &'static str> {
        if !web_address(link) {
            return Err("Enter an HTTP or HTTPS address.");
        }
        self.ready()?
            .lock()
            .unwrap()
            .outgoing
            .add_tabs(vec![link.to_owned()]);
        Ok(())
    }
    pub fn revoke_files(&self) {
        if let Ok(board) = self.ready() {
            board.lock().unwrap().outgoing.files.clear();
        }
    }
    pub fn send_files(&self, paths: Vec<PathBuf>, b: &gtk::Button, msg: &gtk::Label) {
        let board = match self.ready() {
            Ok(board) => Arc::downgrade(&board),
            Err(e) => {
                msg.set_text(e);
                return;
            }
        };
        b.set_sensitive(false);
        msg.set_text("Preparing files…");
        let button = b.downgrade();
        let msg = msg.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || prepare(paths)).await;
            if let Some(button) = button.upgrade() {
                button.set_sensitive(true)
            }
            match (result, board.upgrade()) {
                (_, None) => msg.set_text("Session ended."),
                (Ok(Ok(files)), Some(board)) => {
                    board.lock().unwrap().outgoing.files = files;
                    msg.set_text("Ready to download in Safari.");
                }
                (Ok(Err(e)), _) => msg.set_text(&e),
                _ => msg.set_text("Couldn’t prepare files."),
            }
        });
    }
    fn inbox(&self, items: Items) {
        let d = &self.0;
        for dest in [&d.tabs, &d.clip, &d.files] {
            clear(dest)
        }
        d.clip.set_visible(!items.text.is_empty());
        d.tabs.set_visible(!items.tabs.is_empty());
        d.files.set_visible(!items.files.is_empty());
        if !items.text.is_empty() {
            let area = panel();
            let head = section("From Safari");
            let btn = action("Copy", "soft");
            let received = copy(&items.text);
            received.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            received.set_lines(4);
            received.set_ellipsize(gtk::pango::EllipsizeMode::End);
            btn.connect_clicked(move |b| {
                b.clipboard().set_text(&items.text);
                b.set_label("Copied")
            });
            head.append(&btn);
            area.append(&head);
            area.append(&received);
            d.clip.append(&area);
        }
        if !items.tabs.is_empty() {
            d.tabs.append(&section("Tabs from Safari"))
        }
        for link in items.tabs.into_iter().rev() {
            let line = entry(&link);
            let open = action("Open", "soft");
            open.connect_clicked(move |b| {
                let win = b.root().and_downcast::<gtk::Window>();
                let weak = b.downgrade();
                gtk::UriLauncher::new(&link).launch(
                    win.as_ref(),
                    gio::Cancellable::NONE,
                    move |r| {
                        if r.is_err()
                            && let Some(b) = weak.upgrade()
                        {
                            b.set_label("Retry")
                        }
                    },
                );
            });
            line.append(&open);
            d.tabs.append(&line);
        }
        if !items.files.is_empty() {
            d.files.append(&section("Files from Safari"))
        }
        for f in items.files.into_iter().rev() {
            let line = entry(&f.name);
            line.append(&label(&glib::format_size(f.size), "muted"));
            let save = action("Save As…", "soft");
            save.connect_clicked(move |b| {
                let win = b.root().and_downcast::<gtk::Window>();
                let temp = f.data.clone();
                let b = b.clone();
                gtk::FileDialog::builder()
                    .initial_name(&f.name)
                    .build()
                    .save(win.as_ref(), gio::Cancellable::NONE, move |result| {
                        let Ok(dest) = result else { return };
                        b.set_sensitive(false);
                        gio::File::for_path(temp.path()).copy_async(
                            &dest,
                            gio::FileCopyFlags::NONE,
                            glib::Priority::DEFAULT,
                            gio::Cancellable::NONE,
                            None,
                            move |r| {
                                drop(temp);
                                b.set_sensitive(true);
                                b.set_label(if r.is_ok() {
                                    "Saved"
                                } else {
                                    "Retry with new name"
                                });
                            },
                        );
                    });
            });
            line.append(&save);
            d.files.append(&line);
        }
    }
}
fn entry(name: &str) -> Row {
    let line = row(10);
    line.add_css_class("item");
    let title = label(name, "card-title");
    title.set_tooltip_text(Some(name));
    title.set_selectable(true);
    title.set_hexpand(true);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    line.append(&title);
    line
}
fn interfaces() -> Vec<(String, Ipv4Addr)> {
    let mut list: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|iface| {
            if let IpAddr::V4(ip) = iface.ip()
                && ip.is_private()
                && iface.is_oper_up()
            {
                Some((iface.name, ip))
            } else {
                None
            }
        })
        .collect();
    list.sort_by_key(|(name, _)| !name.starts_with("wl"));
    list
}

fn qr(text: &str, target: usize) -> Option<gtk::Picture> {
    let code = qrcode::QrCode::new(text).ok()?;
    let side = code.width() + 8;
    let scale = (target / side).max(1);
    let size = scale * side;
    let mut rgb = vec![255; size * size * 3];
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == qrcode::Color::Dark {
                for j in 0..scale {
                    let pos = (((y + 4) * scale + j) * size + (x + 4) * scale) * 3;
                    rgb[pos..pos + scale * 3].fill(0);
                }
            }
        }
    }
    let tex = gdk::MemoryTexture::new(
        size as i32,
        size as i32,
        gdk::MemoryFormat::R8g8b8,
        &glib::Bytes::from_owned(rgb),
        size * 3,
    );
    let pic = gtk::Picture::for_paintable(&tex);
    pic.set_halign(Align::Center);
    pic.set_can_shrink(false);
    Some(pic)
}
pub fn link_qr(link: &str, area: &Row) -> bool {
    clear(area);
    if !web_address(link) {
        return false;
    }
    let Some(q) = qr(link, 245) else { return false };
    area.append(&q);
    let l = copy("Scan with your iPhone to open this link in its default browser.");
    l.set_halign(Align::Center);
    area.append(&l);
    true
}
