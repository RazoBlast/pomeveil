use super::protocol::{Banner, CALL};
use crate::ui::*;
use gtk::{gio, glib, prelude::*};
use std::{
    cell::RefCell,
    collections::{BTreeSet, VecDeque},
    time::{Duration, Instant},
};

struct Entry {
    session: u64,
    at: Instant,
    stamp: String,
    item: Banner,
}
#[derive(Default)]
struct Center {
    session: u64,
    revision: u64,
    enabled: bool,
    private: bool,
    capture: bool,
    auto: bool,
    muted: BTreeSet<String>,
    unsaved_mutes: bool,
    entries: VecDeque<Entry>,
    dirty: bool,
}
impl Center {
    fn hidden(&self) -> bool {
        self.private || (self.auto && self.capture)
    }
    fn remember(&mut self, b: &Banner) {
        if !self.enabled || self.hidden() {
            return;
        }
        self.entries
            .retain(|e| e.session != self.session || e.item.event.uid != b.event.uid);
        let stamp = glib::DateTime::now_local()
            .unwrap()
            .format("%H:%M")
            .unwrap()
            .to_string();
        self.entries.push_front(Entry {
            session: self.session,
            at: Instant::now(),
            stamp,
            item: b.clone(),
        });
        self.entries.truncate(100);
        self.dirty = true;
    }
    fn expire(&mut self) {
        let before = self.entries.len();
        self.entries
            .retain(|e| e.at.elapsed() < Duration::from_secs(86400));
        self.dirty |= before != self.entries.len();
    }
}
thread_local! { static CENTER:RefCell<Center>=RefCell::new(Center::default()); }
pub fn revision() -> u64 {
    CENTER.with_borrow(|c| c.revision)
}
fn invalidate() {
    CENTER.with_borrow_mut(|c| c.revision += 1);
    crate::island::notification(None);
}
pub fn begin() {
    CENTER.with_borrow_mut(|c| c.session += 1)
}
pub fn remember(b: &Banner) {
    CENTER.with_borrow_mut(|c| c.remember(b))
}
pub fn visible(mut b: Banner) -> Option<Banner> {
    CENTER.with_borrow(|c| {
        if c.muted.contains(&b.app) {
            return None;
        }
        if c.hidden() {
            b.title = if b.event.category == CALL {
                "Incoming call"
            } else {
                "New notification"
            }
            .into();
            b.app = "iPhone".into();
            b.detail = "Preview hidden".into();
            b.accept = "Accept".into();
            b.decline = "Decline".into();
        }
        Some(b)
    })
}
fn modify(f: impl FnOnce(&mut Center)) {
    CENTER.with_borrow_mut(|c| {
        f(c);
        c.dirty = true;
    });
}
fn muted_button(app: &str, muted: bool) -> gtk::Button {
    let b = action(if muted { "Unmute" } else { "Mute" }, "soft");
    let name = app.to_string();
    b.connect_clicked(move |_| {
        modify(|c| {
            if muted {
                c.muted.remove(&name);
            } else {
                c.muted.insert(name.clone());
            }
            c.unsaved_mutes = !crate::verified_save(
                "notification-mutes",
                &serde_json::to_string(&c.muted).unwrap(),
            );
        });
        invalidate();
    });
    b
}
fn render(list: &gtk::Box, query: &str, c: &Center) {
    clear(list);
    if c.unsaved_mutes {
        let retry = action("Mute changes are temporary · Retry saving", "soft");
        retry.connect_clicked(|_| {
            modify(|c| {
                c.unsaved_mutes = !crate::verified_save(
                    "notification-mutes",
                    &serde_json::to_string(&c.muted).unwrap(),
                );
            })
        });
        list.append(&retry);
    }
    if c.hidden() {
        list.append(&copy("Previews and history are paused for privacy."));
        return;
    }
    if !c.muted.is_empty() {
        let p = panel();
        p.append(&label("Muted banners", "section"));
        for app in &c.muted {
            let r = section(app);
            r.append(&muted_button(app, true));
            p.append(&r);
        }
        list.append(&p);
    }
    if !c.enabled || c.entries.is_empty() {
        list.append(&copy(if c.enabled {
            "New iPhone alerts will appear here."
        } else {
            "Turn on history to keep incoming alerts during this session."
        }));
        return;
    }
    let mut seen = BTreeSet::new();
    let q = query.trim().to_lowercase();
    let matches = |b: &Banner| {
        [&b.app, &b.title, &b.detail]
            .iter()
            .any(|v| v.to_lowercase().contains(&q))
    };
    for e in &c.entries {
        let app = &e.item.app;
        if !matches(&e.item) || !seen.insert(app) {
            continue;
        }
        let group = panel();
        let top = section(app);
        top.append(&muted_button(app, c.muted.contains(app)));
        group.append(&top);
        for entry in c
            .entries
            .iter()
            .filter(|e| e.item.app == *app && matches(&e.item))
        {
            let b = &entry.item;
            let r = row(10);
            let content = col(4);
            content.set_hexpand(true);
            let title = label(&b.title, "button-text");
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            title.set_max_width_chars(42);
            content.append(&title);
            let detail = copy(&b.detail);
            detail.set_selectable(true);
            detail.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            content.append(&detail);
            r.append(&content);
            r.append(&label(&entry.stamp, "muted"));
            let remove = action("×", "soft");
            remove.set_tooltip_text(Some("Remove from history"));
            let key = (entry.session, b.event.uid);
            remove.connect_clicked(move |_| {
                modify(|c| c.entries.retain(|e| (e.session, e.item.event.uid) != key))
            });
            r.append(&remove);
            group.append(&r);
        }
        list.append(&group);
    }
    if seen.is_empty() {
        list.append(&copy("No matching notifications."));
    }
}
fn capture_active() -> bool {
    let Ok(out) = std::process::Command::new("timeout")
        .args(["-k", "0.3", "2", "pw-dump", "-N"])
        .output()
    else {
        return true;
    };
    if !out.status.success() {
        return true;
    }
    let Ok(nodes) = serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout) else {
        return true;
    };
    nodes.iter().any(|n| {
        let info = &n["info"];
        let props = &info["props"];
        info["state"] == "running"
            && (props["media.class"] == "Stream/Input/Video" || props["media.role"] == "Screen")
    })
}
pub fn page_content() -> gtk::Box {
    let view = page();
    let controls = panel();
    let header = section("Recent alerts");
    let clear_all = action("Clear all", "soft");
    clear_all.connect_clicked(|_| modify(|c| c.entries.clear()));
    header.append(&clear_all);
    controls.append(&header);
    modify(|c| {
        c.muted = crate::read("notification-mutes")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    });
    for (key, title) in [
        ("remember-alerts", "Keep history in memory"),
        ("private-alerts", "Hide previews"),
        ("capture-alerts", "Hide during PipeWire video capture"),
    ] {
        let line = section(title);
        let toggle = gtk::Switch::new();
        let set = move |on: bool| {
            modify(|c| match key {
                "remember-alerts" => {
                    c.enabled = on;
                    if !on {
                        c.entries.clear();
                    }
                }
                "private-alerts" => c.private = on,
                _ => {
                    c.auto = on;
                    c.capture = on;
                }
            })
        };
        line.append(&toggle);
        controls.append(&line);
        crate::privacy_switch(
            &controls,
            &toggle,
            key,
            false,
            key != "remember-alerts",
            move |active| {
                set(active);
                if key != "remember-alerts" {
                    invalidate();
                }
            },
        );
    }
    controls.append(&copy("Up to 100 alerts for 24 hours or until quit. Muting stops banners only. Capture detection is best effort and may include cameras. Use Hide previews before sharing sensitive work."));
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search apps and messages")
        .build();
    search.connect_search_changed(|_| modify(|_| {}));
    controls.append(&search);
    view.append(&controls);
    let list = col(12);
    view.append(&list);
    CENTER.with_borrow(|c| {
        render(&list, "", c);
        search.set_visible(c.enabled && !c.hidden());
        clear_all.set_sensitive(!c.entries.is_empty());
    });
    let weak = list.downgrade();
    glib::timeout_add_local(Duration::from_millis(350), move || {
        let Some(list) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        CENTER.with_borrow_mut(|c| {
            c.expire();
            if c.dirty {
                search.set_visible(c.enabled && !c.hidden());
                clear_all.set_sensitive(!c.entries.is_empty());
                render(&list, &search.text(), c);
                c.dirty = false;
            }
        });
        glib::ControlFlow::Continue
    });
    glib::spawn_future_local(async {
        loop {
            if CENTER.with_borrow(|c| c.auto) {
                let active = gio::spawn_blocking(capture_active).await.unwrap_or(true);
                if CENTER.with_borrow(|c| c.auto && active != c.capture) {
                    modify(|c| c.capture = active);
                    if active {
                        invalidate();
                    }
                }
            }
            glib::timeout_future(Duration::from_secs(2)).await;
        }
    });
    view
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limited_private_session_history() {
        let mut c = Center::default();
        let mut b = Banner {
            event: super::super::protocol::Event {
                uid: 0,
                category: 0,
                flags: 0,
            },
            app: "Test".into(),
            title: String::new(),
            detail: String::new(),
            accept: String::new(),
            decline: String::new(),
        };
        c.remember(&b);
        assert!(c.entries.is_empty());
        modify(|s| s.private = true);
        let hidden = visible(b.clone()).unwrap();
        assert_eq!(hidden.detail, "Preview hidden");
        modify(|s| {
            s.muted.insert(b.app.clone());
        });
        assert!(visible(b.clone()).is_none());
        modify(|s| *s = Center::default());
        c.enabled = true;
        c.remember(&b);
        c.remember(&b);
        assert_eq!(c.entries.len(), 1);
        c.session += 1;
        c.remember(&b);
        assert_eq!(c.entries.len(), 2);
        c.private = true;
        b.event.uid = 3;
        c.remember(&b);
        assert_eq!(c.entries.len(), 2);
        c.private = false;
        for i in 1..120 {
            b.event.uid = i;
            c.remember(&b);
        }
        assert_eq!(c.entries.len(), 100);
        c.entries.back_mut().unwrap().at -= Duration::from_secs(86401);
        c.expire();
        assert_eq!(c.entries.len(), 99);
    }
}
