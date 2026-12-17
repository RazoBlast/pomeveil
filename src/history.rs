use crate::ui::*;
use gtk::{gdk, gio, glib, prelude::*};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

const LIMIT: usize = 20;
const MAX_BYTES: usize = 65536;
const SECRET: &str = "x-kde-passwordManagerHint";
const FORMATS: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

pub fn copy_secret(clipboard: &gdk::Clipboard, value: &str) -> bool {
    let provider = gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_value(&value.to_value()),
        gdk::ContentProvider::for_bytes(SECRET, &glib::Bytes::from_static(b"secret")),
    ]);
    clipboard.set_content(Some(&provider)).is_ok()
}
#[derive(Default)]
struct Clips {
    items: VecDeque<String>,
    pending: Option<gio::Cancellable>,
}
impl Clips {
    fn cancel(&mut self) {
        if let Some(token) = self.pending.take() {
            token.cancel();
        }
    }
    fn clear(&mut self) {
        self.cancel();
        self.items.clear();
    }
    fn push(&mut self, text: String) -> bool {
        if text.len() > MAX_BYTES || text.trim().is_empty() || text.contains('\0') {
            return false;
        }
        self.items.retain(|s| s != &text);
        self.items.push_front(text);
        self.items.truncate(LIMIT);
        true
    }
}
struct History {
    clips: RefCell<Clips>,
    rows: gtk::Box,
    search: gtk::SearchEntry,
    status: gtk::Label,
    enabled: gtk::Switch,
    clear: gtk::Button,
    draft: gtk::TextBuffer,
    draft_tab: glib::WeakRef<gtk::ToggleButton>,
}
impl History {
    fn render(self: &Rc<Self>) {
        clear(&self.rows);
        let clips = self.clips.borrow();
        let count = clips.items.len();
        let query = self.search.text().trim().to_lowercase();
        self.clear.set_sensitive(count > 0);
        self.status.set_text(&if self.enabled.is_active() {
            format!("{count} of {LIMIT} clips")
        } else {
            "Plain text only · Up to 64 KiB per clip".into()
        });
        for (index, text) in clips.items.iter().enumerate() {
            if !query.is_empty() && !text.to_lowercase().contains(&query) {
                continue;
            }
            let line = row(7);
            line.add_css_class("history-line");
            let preview = col(3);
            preview.set_hexpand(true);
            let title = label(
                &text
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(140)
                    .collect::<String>(),
                "card-title",
            );
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            title.set_max_width_chars(25);
            preview.append(&title);
            preview.append(&label(
                &super::clipboard::count(text.chars().count() as i32),
                "muted",
            ));
            let expanded = gtk::Expander::builder()
                .label_widget(&preview)
                .hexpand(true)
                .build();
            expanded.set_tooltip_text(Some("Preview clip"));
            expanded.connect_expanded_notify({
                let weak = Rc::downgrade(self);
                move |exp| {
                    if !exp.is_expanded() {
                        exp.set_child(gtk::Widget::NONE);
                        return;
                    }
                    let Some(h) = weak.upgrade() else { return };
                    let clips = h.clips.borrow();
                    let Some(text) = clips.items.get(index) else {
                        return;
                    };
                    let detail = gtk::TextView::builder()
                        .editable(false)
                        .cursor_visible(false)
                        .wrap_mode(gtk::WrapMode::WordChar)
                        .build();
                    detail.buffer().set_enable_undo(false);
                    detail.buffer().set_text(text);
                    let scroll = gtk::ScrolledWindow::builder()
                        .child(&detail)
                        .hscrollbar_policy(gtk::PolicyType::Never)
                        .min_content_height(85)
                        .max_content_height(155)
                        .propagate_natural_height(true)
                        .build();
                    scroll.set_margin_top(8);
                    exp.set_child(Some(&scroll));
                }
            });
            line.append(&expanded);
            for (symbol, tip) in [
                ("copy", "Copy again"),
                ("plus", "Insert in draft"),
                ("close", "Remove clip"),
            ] {
                let btn = button("clip-tool", &icon(symbol, 15));
                btn.set_valign(gtk::Align::Start);
                btn.set_tooltip_text(Some(tip));
                btn.update_property(&[gtk::accessible::Property::Label(tip)]);
                let weak = Rc::downgrade(self);
                btn.connect_clicked(move |btn| {
                    let Some(h) = weak.upgrade() else { return };
                    let Some(text) = h.clips.borrow().items.get(index).cloned() else {
                        return;
                    };
                    match symbol {
                        "copy" => {
                            btn.clipboard().set_text(&text);
                            h.status.set_text("Copied");
                        }
                        "plus" => {
                            h.draft.begin_user_action();
                            h.draft.insert_at_cursor(&text);
                            h.draft.end_user_action();
                            if let Some(tab) = h.draft_tab.upgrade() {
                                tab.set_active(true);
                            }
                        }
                        _ => {
                            h.clips.borrow_mut().items.remove(index);
                            h.render();
                        }
                    }
                });
                line.append(&btn);
            }
            self.rows.append(&line);
        }
        if self.rows.first_child().is_none() {
            let empty = col(8);
            empty.set_halign(gtk::Align::Center);
            empty.set_margin_top(35);
            empty.append(&icon("history", 30));
            let title = if !self.enabled.is_active() {
                "Clipboard history is off"
            } else if count == 0 {
                "Copy some text to begin"
            } else {
                "No matching clips"
            };
            empty.append(&label(title, "card-title"));
            if !self.enabled.is_active() {
                let enable = action("Turn On for This Session", "primary");
                enable.set_halign(gtk::Align::Center);
                let toggle = self.enabled.downgrade();
                enable.connect_clicked(move |_| {
                    if let Some(s) = toggle.upgrade() {
                        s.set_active(true);
                    }
                });
                empty.append(&enable);
            }
            self.rows.append(&empty);
        }
    }
    fn capture(self: &Rc<Self>, clipboard: &gdk::Clipboard) {
        self.clips.borrow_mut().cancel();
        if !self.enabled.is_active() {
            return;
        }
        let formats = clipboard.formats();
        if formats.mime_types().iter().any(|m| {
            m.eq_ignore_ascii_case(SECRET) || m.eq_ignore_ascii_case("application/x-keepassxc")
        }) || !FORMATS.iter().any(|f| formats.contain_mime_type(f))
            && !formats.contains_type(String::static_type())
        {
            return;
        }
        let token = gio::Cancellable::new();
        self.clips.borrow_mut().pending = Some(token.clone());
        let weak = Rc::downgrade(self);
        let guard = token.clone();
        clipboard.read_async(
            &FORMATS,
            glib::Priority::DEFAULT,
            Some(&token),
            move |result| {
                let Ok((stream, _)) = result else {
                    return;
                };
                if guard.is_cancelled() {
                    return;
                }
                let valid = guard.clone();
                stream.read_all_async(
                    vec![0; MAX_BYTES + 1],
                    glib::Priority::DEFAULT,
                    Some(&guard),
                    move |result| {
                        let Some(h) = weak.upgrade() else { return };
                        if valid.is_cancelled() || !h.enabled.is_active() {
                            return;
                        }
                        if let Ok((mut bytes, n, None)) = result {
                            bytes.truncate(n);
                            let saved = String::from_utf8(bytes)
                                .is_ok_and(|value| h.clips.borrow_mut().push(value));
                            if saved {
                                h.render();
                            }
                        }
                    },
                );
            },
        );
    }
}

pub fn page(draft: &gtk::TextBuffer, tab: &gtk::ToggleButton, privacy: &gtk::Label) -> gtk::Box {
    let page = col(12);
    page.add_css_class("history-page");
    let line = section("Clipboard History");
    let enabled = gtk::Switch::new();
    enabled.update_property(&[gtk::accessible::Property::Label(
        "Remember copied text this session",
    )]);
    line.append(&enabled);
    page.append(&line);
    page.append(&copy("Remember the last 20 text clips in memory until you turn this off or quit. Copied text can include passwords. Nothing is sent automatically."));
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search clips")
        .hexpand(true)
        .build();
    search.set_width_chars(8);
    let tools = row(8);
    tools.append(&search);
    let clear = action("Clear All", "soft");
    tools.append(&clear);
    page.append(&tools);
    let rows = col(0);
    let scroll = scrolled(&rows);
    scroll.set_min_content_height(155);
    page.append(&scroll);
    let status = label("", "muted");
    page.append(&status);
    let h = Rc::new(History {
        clips: RefCell::default(),
        enabled: enabled.clone(),
        rows,
        search: search.clone(),
        clear: clear.clone(),
        status,
        draft: draft.clone(),
        draft_tab: tab.downgrade(),
    });
    let weak = Rc::downgrade(&h);
    let hint = privacy.downgrade();
    enabled.connect_active_notify(move |s| {
        if let Some(h) = weak.upgrade() {
            if !s.is_active() {
                h.clips.borrow_mut().clear();
                h.search.set_text("");
            }
            h.search.set_sensitive(s.is_active());
            if let Some(l) = hint.upgrade() {
                l.set_text(if s.is_active() {
                    "History is on for this session."
                } else {
                    "Clipboard history is off."
                });
            }
            h.render();
        }
    });
    search.set_sensitive(false);
    let weak = Rc::downgrade(&h);
    search.connect_changed(move |_| {
        if let Some(h) = weak.upgrade() {
            h.render()
        }
    });
    let weak = Rc::downgrade(&h);
    clear.connect_clicked(move |_| {
        if let Some(h) = weak.upgrade() {
            h.clips.borrow_mut().clear();
            h.search.set_text("");
            h.render()
        }
    });
    let weak = Rc::downgrade(&h);
    let clipboard = page.clipboard();
    let id = clipboard.connect_changed(move |c| {
        if let Some(h) = weak.upgrade() {
            h.capture(c);
        }
    });
    h.render();
    let mut_id = RefCell::new(Some(id));
    page.connect_destroy(move |_| {
        if let Some(id) = mut_id.take() {
            clipboard.disconnect(id);
        }
        h.clips.borrow_mut().clear();
    });
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_bounded_history() {
        let mut c = Clips::default();
        for s in [" \n", "invalid\0data", &"x".repeat(MAX_BYTES + 1)] {
            assert!(!c.push(s.into()));
        }
        for i in 0..25 {
            assert!(c.push(i.to_string()));
        }
        assert_eq!(c.items.len(), 20);
        assert_eq!(c.items.back().unwrap(), "5");
        assert!(c.push("5".into()));
        assert_eq!(c.items.len(), 20);
        assert_eq!(c.items.front().unwrap(), "5");
        let token = gio::Cancellable::new();
        c.pending = Some(token.clone());
        c.clear();
        assert!(token.is_cancelled());
        assert!(c.items.is_empty());
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires a dedicated isolated GTK Broadway display"]
fn isolated_clipboard() {
    gtk::init().unwrap();
    let display = gdk::Display::default().unwrap();
    assert!(display.type_().name().contains("Broadway"));
    let clipboard = display.clipboard();
    let draft = gtk::TextBuffer::new(None);
    draft.set_text("Draft");
    let tab = gtk::ToggleButton::new();
    let page = page(&draft, &tab, &label("", "muted"));
    let enabled = page
        .first_child()
        .unwrap()
        .last_child()
        .and_downcast::<gtk::Switch>()
        .unwrap();
    let status = page.last_child().and_downcast::<gtk::Label>().unwrap();
    let process = || {
        for _ in 0..40 {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    clipboard.set_text("Before opt in");
    process();
    enabled.set_active(true);
    assert_eq!(status.text(), "0 of 20 clips");
    clipboard.set_text("A local sample");
    process();
    assert_eq!(status.text(), "1 of 20 clips");
    assert!(copy_secret(&clipboard, "Test password"));
    process();
    assert_eq!(status.text(), "1 of 20 clips");
    clipboard.set_text("Second sample");
    process();
    assert_eq!(status.text(), "2 of 20 clips");
    let tools = page
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .next_sibling()
        .unwrap();
    let search = tools
        .first_child()
        .and_downcast::<gtk::SearchEntry>()
        .unwrap();
    search.set_text("local");
    let rows = tools
        .next_sibling()
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap()
        .child()
        .unwrap()
        .first_child()
        .unwrap();
    assert!(rows.first_child().unwrap().next_sibling().is_none());
    let first = rows.first_child().unwrap();
    let preview = first.first_child().and_downcast::<gtk::Expander>().unwrap();
    preview.set_expanded(true);
    assert!(preview.child().is_some());
    preview.set_expanded(false);
    assert!(preview.child().is_none());
    let last = first.last_child().unwrap();
    last.prev_sibling()
        .and_downcast::<gtk::Button>()
        .unwrap()
        .emit_clicked();
    assert!(tab.is_active());
    assert_eq!(
        draft.text(&draft.start_iter(), &draft.end_iter(), false),
        "DraftA local sample"
    );
    last.downcast::<gtk::Button>().unwrap().emit_clicked();
    assert_eq!(status.text(), "1 of 20 clips");
    clipboard.set_text("Cancelled");
    tools
        .last_child()
        .and_downcast::<gtk::Button>()
        .unwrap()
        .emit_clicked();
    process();
    assert_eq!(status.text(), "0 of 20 clips");
    enabled.set_active(false);
    clipboard.set_text("After opt out");
    process();
    enabled.set_active(true);
    assert_eq!(status.text(), "0 of 20 clips");
}
