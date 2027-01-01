pub(crate) mod center;
pub(crate) mod overlay;
pub(crate) mod paint;
pub(crate) mod protocol;

use crate::gatt::{Input, Link, NOTIFICATIONS};
use crate::island;
use crate::{load, save, ui::*};
use gtk::{glib, prelude::*};
use protocol::{Banner, CALL, Event, Feed};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const ACTIVE: &str = "Listening for new iPhone notifications and calls.";
const LOST: &str = "Bluetooth connection changed. Reconnecting…";
const DISPLAY_ERROR: &str = "Banners require a Wayland session with layer shell.";

fn status(label: &gtk::Label, message: &str) {
    if label.text() != message {
        label.set_text(message);
        eprintln!("Pomeveil ANCS · {message}");
    }
}

pub fn settings() -> gtk::Box {
    let section = panel();
    let line = row(8);
    let title = "iPhone notifications";
    line.append(&label(title, "section"));
    line.append(&spacer());
    let toggle = gtk::Switch::new();
    toggle.update_property(&[gtk::accessible::Property::Label(title)]);
    toggle.set_active(load("notifications").is_ok_and(|s| s.is_none_or(|v| v == "on")));
    line.append(&toggle);
    section.append(&line);
    let state = copy("Checking Bluetooth…");
    section.append(&state);
    let warning = copy("Couldn’t save the notification preference.");
    warning.set_visible(false);
    section.append(&warning);
    toggle.connect_active_notify(move |s| {
        warning.set_visible(!save(
            "notifications",
            if s.is_active() { "on" } else { "off" },
        ))
    });
    glib::spawn_future_local(async move {
        loop {
            if !toggle.is_active() {
                status(&state, "Off. Notifications stay on your iPhone.");
                glib::timeout_future(Duration::from_millis(400)).await;
                continue;
            }
            match Link::open(NOTIFICATIONS).await {
                Err(e) => status(&state, e),
                Ok(link) => {
                    let message = listen(&link, &toggle, &state).await;
                    island::notification(None);
                    status(&state, message);
                    link.stop().await;
                }
            }
            if toggle.is_active() {
                glib::timeout_future(Duration::from_secs(4)).await;
            }
        }
    });
    section
}

async fn listen(link: &Link, toggle: &gtk::Switch, state: &gtk::Label) -> &'static str {
    center::begin();
    let mut feed = Feed::default();
    let mut pending = VecDeque::<Banner>::new();
    let mut showing: Option<(Event, Instant)> = None;
    let mut revision = center::revision();
    let mut checked = Instant::now();
    status(state, ACTIVE);
    while toggle.is_active() {
        if revision != center::revision() {
            revision = center::revision();
            showing = None;
            pending.retain_mut(|item| {
                if let Some(next) = center::visible(item.clone()) {
                    *item = next;
                    true
                } else {
                    false
                }
            });
        }
        if checked.elapsed() > Duration::from_secs(8) {
            if !link.current().await {
                return LOST;
            }
            checked = Instant::now();
            continue;
        }
        for input in link.input.try_iter() {
            match input {
                Input::Lost => return LOST,
                Input::Source(bytes) => {
                    if let Some(uid) = feed.source(&bytes) {
                        pending.retain(|b| b.event.uid != uid);
                        if showing.is_some_and(|(e, _)| e.uid == uid) {
                            showing = None;
                            island::notification(None);
                        }
                    }
                }
                Input::Data(bytes) => match feed.data(&bytes) {
                    Ok(Some(b)) => {
                        status(state, ACTIVE);
                        center::remember(&b);
                        pending.retain(|old| old.event.uid != b.event.uid);
                        let Some(b) = center::visible(b) else {
                            continue;
                        };
                        if pending.len() >= 12 {
                            pending.pop_back();
                        }
                        if b.event.category == CALL {
                            if showing.is_some_and(|(e, _)| e.category != CALL) {
                                showing = None;
                            }
                            pending.push_front(b);
                        } else {
                            pending.push_back(b);
                        }
                    }
                    Ok(None) => {}
                    Err(()) => return "Unexpected iPhone response. Reconnecting…",
                },
            }
        }
        if feed.expired() {
            return "iPhone notification request timed out. Reconnecting…";
        }
        if showing.is_some_and(|(_, until)| Instant::now() >= until) {
            showing = None;
            island::notification(None);
        }
        match island::response() {
            Err(()) => return DISPLAY_ERROR,
            Ok(Some((event, choice))) if showing.is_some_and(|(e, _)| e == event) => {
                if let Some(action) = event.action(choice)
                    && !link.write(action).await
                {
                    status(
                        state,
                        "The iPhone did not confirm the action. Check your phone.",
                    );
                } else {
                    showing = None;
                    island::notification(None);
                }
                continue;
            }
            _ => {}
        }
        if showing.is_none()
            && let Some(b) = pending.pop_front()
        {
            let Some(b) = center::visible(b) else {
                continue;
            };
            let ttl = if b.event.category == CALL {
                90
            } else {
                island::duration()
            };
            showing = Some((b.event, Instant::now() + Duration::from_secs(ttl)));
            island::notification(Some(b));
        }
        if let Some(request) = feed.next()
            && !link.write(request).await
        {
            feed.failed();
            status(
                state,
                "Couldn’t read a notification. Check sharing permissions on the iPhone.",
            );
        }
        glib::timeout_future(Duration::from_millis(80)).await;
    }
    "Stopping notification sharing…"
}
