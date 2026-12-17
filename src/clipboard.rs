use crate::{share::Sharing, ui::*};
use gtk::{Align, Box as Row, gio, prelude::*};

fn text(buffer: &gtk::TextBuffer) -> gtk::glib::GString {
    buffer.text(&buffer.start_iter(), &buffer.end_iter(), false)
}

fn tool(name: &str, caption: &str, style: &str) -> gtk::Button {
    let content = row(7);
    content.set_halign(Align::Center);
    content.append(&icon(name, 17));
    content.append(&label(caption, "button-text"));
    button(style, &content)
}

fn preview(buffer: &gtk::TextBuffer, empty: &str) -> gtk::ToggleButton {
    let summary = col(5);
    let title = label(empty, "card-title");
    let detail = label("Empty", "muted");
    for l in [&title, &detail] {
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        l.set_single_line_mode(true);
        l.set_max_width_chars(18);
        summary.append(l);
    }
    let card = gtk::ToggleButton::builder().child(&summary).build();
    card.add_css_class("clip-preview");
    card.set_cursor_from_name(Some("pointer"));
    let empty = empty.to_owned();
    let update = move |buf: &gtk::TextBuffer| {
        let limit = buf.iter_at_offset(buf.char_count().min(200));
        let sample = buf.text(&buf.start_iter(), &limit, false);
        let mut lines = sample.lines().map(str::trim).filter(|s| !s.is_empty());
        title.set_text(lines.next().unwrap_or(&empty));
        if let Some(line) = lines.next() {
            detail.set_text(line);
        } else {
            detail.set_text(&count(buf.char_count()));
        }
    };
    update(buffer);
    buffer.connect_changed(update);
    card
}

pub fn count(n: i32) -> String {
    match n {
        0 => "Empty".into(),
        1 => "1 character".into(),
        _ => format!("{n} characters"),
    }
}

enum Sheet<'a> {
    Note(bool),
    Draft(&'a Sharing),
    Received,
}

fn paper(buffer: &gtk::TextBuffer, sheet: Sheet<'_>) -> Row {
    let note = matches!(sheet, Sheet::Note(_));
    let editable = matches!(sheet, Sheet::Draft(_) | Sheet::Note(true));
    let (caption, description) = match sheet {
        Sheet::Note(_) => ("On this computer", "Local note"),
        Sheet::Draft(_) => ("Draft", "Clipboard draft"),
        Sheet::Received => ("From Safari", "Text from Safari"),
    };
    let page = col(0);
    let bar = row(6);
    bar.add_css_class("clip-bar");
    let mode = label(caption, "muted");
    bar.append(&mode);
    bar.append(&spacer());

    let msg = label("", "muted");
    msg.set_wrap(true);
    msg.set_hexpand(true);
    let editor = gtk::TextView::builder()
        .buffer(buffer)
        .editable(editable)
        .cursor_visible(editable)
        .wrap_mode(gtk::WrapMode::WordChar)
        .pixels_below_lines(4)
        .pixels_inside_wrap(3)
        .left_margin(30)
        .right_margin(30)
        .top_margin(24)
        .bottom_margin(24)
        .build();
    editor.add_css_class("clip-paper");
    editor.update_property(&[gtk::accessible::Property::Label(description)]);
    if editable {
        let paste = tool("Clipboard", "Paste", "clip-tool");
        let weak = editor.downgrade();
        let notice = msg.clone();
        paste.connect_clicked(move |btn| {
            let weak = weak.clone();
            let notice = notice.clone();
            btn.clipboard()
                .read_text_async(gio::Cancellable::NONE, move |result| {
                    let Some(view) = weak.upgrade() else { return };
                    if let Ok(Some(value)) = result
                        && !value.is_empty()
                    {
                        let buf = view.buffer();
                        buf.begin_user_action();
                        buf.delete_selection(true, true);
                        buf.insert_at_cursor(&value);
                        buf.end_user_action();
                        view.grab_focus();
                        view.scroll_mark_onscreen(&buf.get_insert());
                    } else {
                        notice.set_text("No text available");
                    }
                });
        });
        bar.append(&paste);
    }
    let copy_btn = tool("copy", "Copy", "clip-tool");
    let source = buffer.clone();
    let notice = msg.clone();
    copy_btn.connect_clicked(move |btn| {
        let value = text(&source);
        if !value.is_empty() {
            btn.clipboard().set_text(&value);
            notice.set_text("Copied");
        }
    });
    bar.append(&copy_btn);
    if let Sheet::Note(can_save) = sheet {
        let save = action("Save Note", "primary");
        save.set_sensitive(can_save);
        if !can_save {
            page.append(&copy("Couldn’t load your note. Saving is disabled."));
        }
        let source = buffer.clone();
        let notice = msg.clone();
        save.connect_clicked(move |_| {
            if crate::save("note", &text(&source)) {
                source.set_modified(false);
                notice.set_text("Saved locally");
            } else {
                notice.set_text("Couldn’t save note");
            }
        });
        bar.append(&save);
        let mode = mode.downgrade();
        buffer.connect_modified_changed(move |buf| {
            if let Some(mode) = mode.upgrade() {
                mode.set_text(if buf.is_modified() {
                    "Unsaved changes"
                } else {
                    caption
                });
            }
        });
    }
    let send = if let Sheet::Draft(peer) = sheet {
        let send = tool("send", "Send to Safari", "primary");
        let peer = peer.clone();
        let source = buffer.clone();
        let notice = msg.clone();
        send.connect_clicked(move |_| {
            notice.set_text(
                peer.send_text(text(&source).to_string())
                    .err()
                    .unwrap_or("Shared with Safari"),
            );
        });
        bar.append(&send);
        Some(send)
    } else {
        None
    };
    page.append(&bar);
    let sc = gtk::ScrolledWindow::builder()
        .child(&editor)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(240)
        .vexpand(true)
        .build();
    let surface = gtk::Overlay::new();
    surface.set_child(Some(&sc));
    let hint = col(7);
    hint.add_css_class("clip-hint");
    hint.set_valign(Align::Start);
    hint.set_can_target(false);
    hint.append(&label(
        if note { "New note" } else { "New clip" },
        "clip-prompt",
    ));
    hint.append(&label("Type or paste text here.", "secondary"));
    surface.add_overlay(&hint);
    page.append(&surface);
    let footer = row(12);
    footer.add_css_class("clip-footer");
    let size = label("", "muted");
    footer.append(&msg);
    footer.append(&size);
    page.append(&footer);

    let title = gtk::TextTag::builder()
        .weight(700)
        .scale(1.55)
        .pixels_below_lines(8)
        .build();
    buffer.tag_table().add(&title);
    let send = send.map(|b| b.downgrade());
    let copy_btn = copy_btn.downgrade();
    let update = move |buf: &gtk::TextBuffer| {
        let n = buf.char_count();
        hint.set_visible(editable && n == 0);
        msg.set_text("");
        size.set_text(&if n == 0 { String::new() } else { count(n) });
        if let Some(copy_btn) = copy_btn.upgrade() {
            copy_btn.set_sensitive(n > 0);
        }
        if let Some(send) = send.as_ref().and_then(|b| b.upgrade()) {
            send.set_sensitive(n > 0);
        }
        let start = buf.start_iter();
        buf.remove_tag(&title, &start, &buf.end_iter());
        if !start.ends_line() {
            let mut end = start;
            end.forward_to_line_end();
            buf.apply_tag(&title, &start, &end);
        }
    };
    update(buffer);
    buffer.connect_changed(update);
    page
}

pub fn view(win: &gtk::ApplicationWindow, stack: &gtk::Stack, sharing: &Sharing) -> Row {
    let page = page();
    let book = row(0);
    book.add_css_class("clip-book");
    book.set_vexpand(true);
    let rail = col(10);
    rail.add_css_class("clip-rail");
    let note = gtk::TextBuffer::new(None);
    let saved = crate::load("note");
    let can_save = saved.is_ok();
    if let Ok(Some(value)) = saved {
        note.set_text(&value);
    }
    note.set_modified(false);
    crate::tools::confirm_note_close(win, &note);
    let saved = preview(&note, "New note");
    let draft = gtk::TextBuffer::new(None);
    let inbox = sharing.clipboard();
    let local = preview(&draft, "New clip");
    let remote = preview(inbox, "Received text");
    local.set_group(Some(&saved));
    remote.set_group(Some(&saved));
    let waiting = copy("Text you send from Safari will appear here.");
    waiting.add_css_class("clip-waiting");
    waiting.set_max_width_chars(22);
    for (name, title, card) in [
        ("Notes", "Local Note", &saved),
        ("Clipboard", "Clipboard", &local),
        ("Safari", "From Safari", &remote),
    ] {
        let source = row(7);
        source.add_css_class("clip-source");
        source.append(&icon(name, 16));
        source.append(&label(title, "action-name"));
        rail.append(&source);
        rail.append(card);
    }
    rail.append(&waiting);
    let line = row(7);
    line.append(&icon("history", 16));
    line.append(&label("Clip History", "action-name"));
    let history = gtk::ToggleButton::builder()
        .child(&line)
        .group(&saved)
        .build();
    history.add_css_class("clip-preview");
    history.set_tooltip_text(Some("Clipboard History  ·  Ctrl+Shift+H"));
    rail.append(&history);
    for (id, button) in [("history", &history), ("draft", &local)] {
        let tab = button.downgrade();
        crate::quick::register(win, stack, id, move || {
            if let Some(t) = tab.upgrade() {
                t.set_active(true);
            }
        });
    }
    let gap = col(0);
    gap.set_vexpand(true);
    rail.append(&gap);
    let icloud = action("Open iCloud Notes ↗", "link");
    icloud.connect_clicked(|b| {
        let win = b.root().and_downcast::<gtk::Window>();
        gtk::UriLauncher::new("https://www.icloud.com/notes/").launch(
            win.as_ref(),
            gio::Cancellable::NONE,
            |_| {},
        );
    });
    rail.append(&icloud);
    let privacy = copy("Clipboard history is off.");
    privacy.add_css_class("clip-privacy");
    privacy.set_max_width_chars(22);
    rail.append(&privacy);
    book.append(&rail);
    let pages = gtk::Stack::builder()
        .hexpand(true)
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(140)
        .build();
    pages.add_named(&paper(&note, Sheet::Note(can_save)), Some("note"));
    pages.add_named(&paper(&draft, Sheet::Draft(sharing)), Some("draft"));
    pages.add_named(&paper(inbox, Sheet::Received), Some("received"));
    pages.add_named(
        &crate::history::page(&draft, &local, &privacy),
        Some("history"),
    );
    for (card, name) in [
        (&saved, "note"),
        (&local, "draft"),
        (&remote, "received"),
        (&history, "history"),
    ] {
        let stack = pages.downgrade();
        card.connect_toggled(move |card| {
            if card.is_active()
                && let Some(stack) = stack.upgrade()
            {
                stack.set_visible_child_name(name);
            }
        });
    }
    saved.set_active(true);
    let update = move |buf: &gtk::TextBuffer| {
        let empty = buf.char_count() == 0;
        if empty && remote.is_active() {
            local.set_active(true);
        }
        remote.set_visible(!empty);
        waiting.set_visible(empty);
    };
    update(inbox);
    inbox.connect_changed(update);
    book.append(&pages);
    page.append(&book);
    page
}

#[cfg(test)]
#[test]
#[ignore = "requires a GTK display"]
fn clipboard_ui() {
    gtk::init().unwrap();
    let win = gtk::ApplicationWindow::builder().build();
    let sharing = Sharing::new(&win);
    let page = view(&win, &gtk::Stack::new(), &sharing);
    let book = page.first_child().unwrap();
    let rail = book.first_child().unwrap();
    let pages = book.last_child().unwrap().downcast::<gtk::Stack>().unwrap();
    let cards = rail
        .observe_children()
        .iter::<gtk::glib::Object>()
        .flatten()
        .filter_map(|w| w.downcast::<gtk::ToggleButton>().ok())
        .collect::<Vec<_>>();
    assert_eq!(cards.len(), 4);
    assert_eq!(pages.visible_child_name().unwrap(), "note");
    cards[1].set_active(true);
    let remote = &cards[2];
    let surface = pages
        .child_by_name("draft")
        .unwrap()
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .downcast::<gtk::Overlay>()
        .unwrap();
    let buf = surface
        .child()
        .unwrap()
        .downcast::<gtk::ScrolledWindow>()
        .unwrap()
        .child()
        .unwrap()
        .downcast::<gtk::TextView>()
        .unwrap()
        .buffer();
    assert!(!remote.is_visible());
    let sample =
        "Weekend plans\nPick up coffee on the way to the station.\nMeet at the north entrance.";
    buf.set_text(sample);
    assert_eq!(buf.start_iter().tags().len(), 1);
    assert!(buf.iter_at_line(1).unwrap().tags().is_empty());
    sharing
        .clipboard()
        .set_text("Train tickets\nDeparture at 10 AM");
    assert!(remote.is_visible());
    assert_eq!(pages.visible_child_name().unwrap(), "draft");
    remote.set_active(true);
    assert_eq!(pages.visible_child_name().unwrap(), "received");
    sharing.clipboard().set_text("");
    assert!(!remote.is_visible());
    assert_eq!(pages.visible_child_name().unwrap(), "draft");
    assert_eq!(text(&buf), sample);
    cards[0].set_active(true);
    sharing.clipboard().set_text("Incoming");
    sharing.clipboard().set_text("");
    assert_eq!(pages.visible_child_name().unwrap(), "note");
    assert_eq!(text(&buf), sample);
    buf.insert(&mut buf.start_iter(), "\n");
    assert!(buf.iter_at_line(1).unwrap().tags().is_empty());
    buf.set_text("Plain text");
    assert_eq!(text(&buf), "Plain text");
    assert_eq!(buf.start_iter().tags().len(), 1);
}
