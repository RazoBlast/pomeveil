use crate::share::{Sharing, link_qr, web_address};
use crate::ui::*;
use gtk::{Align, Box as Row, gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

pub fn airpods(devices: &std::rc::Rc<crate::devices::Devices>) -> Row {
    let p = page();
    p.append(&devices.monitor.airpods);
    let info = panel();
    info.append(&copy("Bluetooth reports a single battery level when available. Separate earbud and case readings and listening controls need additional support."));
    info.append(&label("Listening Mode", "card-title"));
    let modes = row(8);
    modes.set_homogeneous(true);
    for name in ["Transparency", "Adaptive", "Noise Cancellation"] {
        let b = action(name, "soft");
        b.set_sensitive(false);
        modes.append(&b);
    }
    info.append(&modes);
    p.append(&info);
    p.append(&section("Saved AirPods"));
    p.append(&devices.pods);
    p
}
fn local_file_path(file: &gio::File) -> Option<PathBuf> {
    if !file.is_native() {
        return None;
    }
    let path = file.path()?;
    (path.file_name().is_some() && path.is_file()).then_some(path)
}
pub fn files(win: &gtk::ApplicationWindow, stack: &gtk::Stack, sharing: &Sharing) -> Row {
    let p = page();
    let area = panel();
    let title = label("Drop files here", "section");
    title.set_halign(Align::Center);
    let hint = copy(
        "Connect to Safari, then select up to 20 files (256 MiB total). Sending a new batch replaces the previous downloads.",
    );
    hint.set_halign(Align::Center);
    let choose = action("Choose Files", "primary");
    choose.set_halign(Align::Center);
    let picker = choose.downgrade();
    crate::quick::register(win, stack, "choose", move || {
        if let Some(b) = picker.upgrade() {
            b.emit_clicked();
        }
    });
    area.append(&icon("File Sharing", 44));
    area.append(&title);
    area.append(&hint);
    area.append(&choose);
    let status = copy("");
    status.set_halign(Align::Center);
    status.set_visible(false);
    area.append(&status);
    let list = col(10);
    let head = section("Selected Files");
    let reset = action("Clear", "link");
    head.append(&reset);
    let group = col(12);
    group.append(&head);
    group.append(&list);
    group.set_visible(false);
    p.append(sharing.files());
    p.append(&area);
    p.append(&group);
    let items = list.clone();
    let selection = group.downgrade();
    let staged = Rc::new(RefCell::new(Vec::new()));
    let files = staged.clone();
    let send = action("Send Files", "primary");
    let sending = copy("");
    sending.set_visible(false);
    head.append(&send);
    group.insert_child_after(&sending, Some(&head));
    let peer = sharing.clone();
    let selection_files = staged.clone();
    let notice = sending.clone();
    send.connect_clicked(move |b| {
        let paths = selection_files
            .borrow()
            .iter()
            .filter_map(|f: &gio::File| f.path())
            .collect();
        notice.set_visible(true);
        peer.send_files(paths, b, &notice);
    });
    let clear_msg = sending.clone();
    send.bind_property("sensitive", &reset, "sensitive")
        .sync_create()
        .build();
    reset.set_tooltip_text(Some(
        "Clear the selection and remove available downloads in Safari",
    ));
    let downloads = sharing.clone();
    let result = status.clone();
    let add = move |incoming: Vec<gio::File>| {
        let mut files = files.borrow_mut();
        sending.set_visible(false);
        let previous = files.len();
        let offered = incoming.len();
        for file in incoming {
            let Some(path) = local_file_path(&file) else {
                continue;
            };
            let r = row(8);
            r.add_css_class("item");
            let title = label(
                &path.file_name().unwrap_or_default().to_string_lossy(),
                "card-title",
            );
            title.set_hexpand(true);
            title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            r.set_tooltip_text(Some(&path.to_string_lossy()));
            r.append(&title);
            r.append(&label("Local", "muted"));
            list.append(&r);
            files.push(file);
        }
        let added = files.len() - previous;
        group.set_visible(!files.is_empty());
        result.set_text(if added == 0 {
            "No files selected. Choose existing local files."
        } else {
            "Some items were skipped. Only local files can be selected."
        });
        result.set_visible(added == 0 || added < offered);
        added > 0
    };
    let select = add.clone();
    let parent = win.downgrade();
    let notice = status.clone();
    choose.connect_clicked(move |_| {
        let Some(parent) = parent.upgrade() else {
            return;
        };
        let select = select.clone();
        let notice = notice.clone();
        gtk::FileDialog::new().open_multiple(Some(&parent), gio::Cancellable::NONE, move |result| {
            match result {
                Ok(files) => {
                    select(files.iter::<gio::File>().flatten().collect());
                }
                Err(e)
                    if e.matches(gtk::DialogError::Dismissed)
                        || e.matches(gtk::DialogError::Cancelled) => {}
                Err(_) => {
                    notice.set_text("Couldn’t open the file chooser.");
                    notice.set_visible(true);
                }
            }
        })
    });
    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    drop.connect_drop(move |_, value, _, _| {
        if let Ok(files) = value.get::<gdk::FileList>() {
            add(files.files())
        } else {
            false
        }
    });
    area.add_controller(drop);
    reset.connect_clicked(move |_| {
        downloads.revoke_files();
        clear_msg.set_visible(false);
        clear(&items);
        staged.borrow_mut().clear();
        status.set_visible(false);
        if let Some(selection) = selection.upgrade() {
            selection.set_visible(false);
        }
    });
    p
}
pub(crate) fn confirm_note_close(win: &gtk::ApplicationWindow, buf: &gtk::TextBuffer) {
    let buf = buf.downgrade();
    let pending = Rc::new(Cell::new(false));
    let quit = gio::SimpleAction::new("quit", None);
    let window = win.downgrade();
    quit.connect_activate(move |_, _| {
        let Some(win) = window.upgrade() else { return };
        if !buf.upgrade().is_some_and(|buf| buf.is_modified()) {
            win.destroy();
            return;
        }
        if pending.replace(true) {
            return;
        }
        win.present();
        let dialog = gtk::AlertDialog::builder()
            .message("Discard unsaved note changes?")
            .detail("Any changes since the last save will be lost.")
            .modal(true)
            .build();
        dialog.set_buttons(&["Keep Editing", "Discard Changes"]);
        dialog.set_cancel_button(0);
        dialog.set_default_button(0);
        let parent = win.downgrade();
        let pending = pending.clone();
        dialog.choose(Some(&win), gio::Cancellable::NONE, move |result| {
            pending.set(false);
            if matches!(result, Ok(1))
                && let Some(win) = parent.upgrade()
            {
                win.destroy();
            }
        });
    });
    win.add_action(&quit);
    win.connect_close_request(move |win| {
        if win.hides_on_close() {
            glib::Propagation::Proceed
        } else {
            quit.activate(None);
            glib::Propagation::Stop
        }
    });
}
pub fn browser(win: &gtk::ApplicationWindow, stack: &gtk::Stack, sharing: &Sharing) -> Row {
    let p = page();
    p.add_css_class("safari");
    let group = col(9);
    group.append(&label("Open a Link", "group-heading"));
    let area = panel();
    let field = gtk::Entry::builder()
        .placeholder_text("Enter a website address")
        .input_purpose(gtk::InputPurpose::Url)
        .hexpand(true)
        .build();
    field.update_property(&[gtk::accessible::Property::Label("Website address")]);
    let entry = field.downgrade();
    crate::quick::register(win, stack, "link", move || {
        if let Some(e) = entry.upgrade() {
            e.grab_focus();
            e.select_region(0, -1);
        }
    });
    let address = row(10);
    address.add_css_class("address");
    address.append(&icon("Safari", 19));
    address.append(&field);
    area.append(&address);
    let actions = row(9);
    let local = action("Open on Linux", "soft");
    let qr = action("Show QR Code", "soft");
    let send = action("Send to Safari", "primary");
    actions.append(&local);
    actions.append(&spacer());
    actions.append(&qr);
    actions.append(&send);
    area.append(&actions);
    let msg = copy("");
    msg.set_visible(false);
    let preview = col(8);
    preview.set_visible(false);
    area.append(&msg);
    area.append(&preview);
    group.append(&area);
    group.append(&copy(
        "Use Connect to send links to Safari, or scan a QR code with your iPhone.",
    ));
    p.append(&group);
    let tabs = col(9);
    tabs.append(&label("Tabs from Safari", "group-heading"));
    let inbox = panel();
    inbox.add_css_class("tab-inbox");
    let empty = col(9);
    empty.add_css_class("empty-tabs");
    empty.set_halign(Align::Center);
    empty.append(&icon("tabs", 32));
    empty.append(&label("No shared tabs", "card-title"));
    sharing
        .tabs()
        .bind_property("visible", &empty, "visible")
        .invert_boolean()
        .sync_create()
        .build();
    inbox.append(&empty);
    inbox.append(sharing.tabs());
    tabs.append(&inbox);
    tabs.append(&copy("In Safari, choose Copy Links for a tab group. Paste the links into Pomeveil on your iPhone and tap Send Tabs."));
    p.append(&tabs);
    let btn = send.downgrade();
    field.connect_activate(move |_| {
        if let Some(b) = btn.upgrade() {
            b.emit_clicked()
        }
    });
    let code = preview.clone();
    let status = msg.clone();
    field.connect_changed(move |_| {
        code.set_visible(false);
        status.set_visible(false)
    });
    for (idx, b) in [local, qr, send].into_iter().enumerate() {
        let (input, peer, notice, code) =
            (field.clone(), sharing.clone(), msg.clone(), preview.clone());
        b.connect_clicked(move |b| {
            let text = input.text();
            let link = text.trim();
            notice.set_visible(true);
            code.set_visible(false);
            if !web_address(link) {
                notice.set_text("Enter an HTTP or HTTPS address.");
                return;
            }
            match idx {
                0 => {
                    notice.set_visible(false);
                    let win = b.root().and_downcast::<gtk::Window>();
                    let msg = notice.clone();
                    gtk::UriLauncher::new(link).launch(
                        win.as_ref(),
                        gio::Cancellable::NONE,
                        move |r| {
                            if r.is_err() {
                                msg.set_text("Couldn’t open the browser.");
                                msg.set_visible(true)
                            }
                        },
                    );
                }
                1 => {
                    if link_qr(link, &code) {
                        notice.set_visible(false);
                        code.set_visible(true)
                    } else {
                        notice.set_text("Link too long for a QR code.")
                    }
                }
                _ => notice.set_text(
                    peer.send_link(link)
                        .err()
                        .unwrap_or("Shared. Tap the link in Safari to open a new tab."),
                ),
            }
        });
    }
    p
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staging_accepts_only_local_files() {
        let regular_file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert_eq!(
            local_file_path(&gio::File::for_path(&regular_file)),
            Some(regular_file.clone())
        );
        assert!(local_file_path(&gio::File::for_path(regular_file.parent().unwrap())).is_none());
        assert!(local_file_path(&gio::File::for_path(regular_file.join("missing"))).is_none());
        assert!(local_file_path(&gio::File::for_uri("sftp://example.org/a.txt")).is_none());
    }
    #[test]
    fn link_validation() {
        assert!(web_address("https://example.org/notes?a=1"));
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https://name@example.org",
            "",
        ] {
            assert!(!web_address(url));
        }
    }
}
