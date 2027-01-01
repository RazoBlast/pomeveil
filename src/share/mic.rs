//! Aria-only input selection. No virtual system microphone or audio archive.
use super::*;
use crate::ui::*;
use gtk::{gio, glib, prelude::*};
use std::{
    cell::RefCell,
    io::{PipeWriter, Write},
    process::Command,
    rc::Rc,
};

// 40 ms of mono, signed little-endian PCM at 16 kHz.
pub(super) const FRAME: usize = 640 * 2;
const STALE: Duration = Duration::from_millis(900);

#[derive(Default)]
struct Stream {
    sequence: u64,
    last: Option<Instant>,
    peak: f64,
    writer: Option<PipeWriter>,
}
#[derive(Clone, Default)]
pub(super) struct Feed(Arc<Mutex<Stream>>);

impl Feed {
    pub(super) fn push(&self, sequence: u64, data: &[u8]) -> bool {
        let mut s = self.0.lock().unwrap();
        if sequence <= s.sequence {
            return false;
        }
        s.sequence = sequence;
        if data.is_empty() {
            s.last = None;
            s.peak = 0.;
            return true;
        }
        s.last = Some(Instant::now());
        s.peak = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| i16::from_le_bytes([p[0], p[1]]).unsigned_abs())
            .max()
            .unwrap_or_default() as f64
            / 32768.;
        // A frame fits in PIPE_BUF. Drop it on backpressure, never block HTTPS
        // or queue speech while the assistant isn't consuming microphone data.
        if let Some(out) = s.writer.as_mut()
            && let Err(e) = out.write_all(data)
            && e.kind() != io::ErrorKind::WouldBlock
        {
            s.writer = None;
        }
        true
    }

    pub(super) fn signal(&self) -> Option<(Duration, f64)> {
        let s = self.0.lock().unwrap();
        let age = s.last?.elapsed();
        (age < STALE).then_some((age, s.peak))
    }

    pub(super) fn command(&self) -> io::Result<Command> {
        let (reader, writer) = io::pipe()?;
        rustix::fs::fcntl_setfl(&writer, rustix::fs::OFlags::NONBLOCK)?;
        let mut cmd = Command::new("cat");
        cmd.stdin(reader);
        self.0.lock().unwrap().writer = Some(writer);
        Ok(cmd)
    }
}

#[derive(Clone)]
enum Route {
    Local(Option<String>),
    Waiting,
    Phone(Feed),
}
static ROUTE: Mutex<Route> = Mutex::new(Route::Local(None));

fn choose(selection: &str, active: Option<Feed>) -> Route {
    match selection {
        "auto" => active.map_or(Route::Local(None), Route::Phone),
        "iphone" => active.map_or(Route::Waiting, Route::Phone),
        "computer" => Route::Local(None),
        name => Route::Local(Some(name.to_owned())),
    }
}

fn switch(next: Route) {
    let old = {
        let mut route = ROUTE.lock().unwrap();
        match (&*route, &next) {
            (Route::Local(a), Route::Local(b)) if a == b => return,
            (Route::Waiting, Route::Waiting) => return,
            (Route::Phone(a), Route::Phone(b)) if Arc::ptr_eq(&a.0, &b.0) => return,
            _ => std::mem::replace(&mut *route, next),
        }
    };
    crate::aria::source_changed();
    if let Route::Phone(feed) = old {
        feed.0.lock().unwrap().writer = None;
    }
}

pub(crate) fn waiting() -> bool {
    matches!(*ROUTE.lock().unwrap(), Route::Waiting)
}

pub(crate) enum Capture {
    Local(Option<String>),
    Phone(Command),
}
pub(crate) fn capture() -> Result<Capture, &'static str> {
    match &*ROUTE.lock().unwrap() {
        Route::Waiting => Err("Start the iPhone microphone in Aria settings."),
        Route::Phone(feed) => feed
            .command()
            .map(Capture::Phone)
            .map_err(|_| "Couldn’t open iPhone audio."),
        Route::Local(target) => Ok(Capture::Local(target.clone())),
    }
}

fn devices() -> Vec<(String, String)> {
    let Ok(output) = Command::new("timeout")
        .args(["2", "pactl", "-f", "json", "list", "sources"])
        .output()
    else {
        return vec![];
    };
    let Ok(list) = serde_json::from_slice::<Vec<serde_json::Value>>(&output.stdout) else {
        return vec![];
    };
    list.iter()
        .filter_map(|item| {
            let name = item["name"].as_str()?;
            if name.ends_with(".monitor") || name.starts_with("aria-") || name.is_empty() {
                return None;
            }
            let text = item["description"].as_str().unwrap_or(name);
            Some((name.into(), text.chars().take(42).collect()))
        })
        .collect()
}

struct Link {
    session: Session,
    feed: Feed,
}

pub(crate) fn settings(controls: &gtk::Box) {
    build_settings(controls, || {
        widgets::interfaces().into_iter().next().map(|(_, ip)| ip)
    });
}

fn build_settings(controls: &gtk::Box, address: fn() -> Option<std::net::Ipv4Addr>) {
    let line = section("Microphone");
    let refresh = action("Refresh inputs", "soft");
    line.append(&refresh);
    controls.append(&line);
    let items = gtk::StringList::new(&[
        "Automatic · prefer paired iPhone",
        "Computer · system default",
        "iPhone only",
    ]);
    let names = Rc::new(RefCell::new(vec![
        "auto".to_owned(),
        "computer".to_owned(),
        "iphone".to_owned(),
    ]));
    let saved = crate::read("aria-input")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "auto".into());
    let selected = names.borrow().iter().position(|n| n == &saved);
    if selected.is_none() {
        names.borrow_mut().push(saved.clone());
        items.append("Saved input · checking availability");
    }
    let picker = gtk::DropDown::new(Some(items.clone()), None::<gtk::Expression>);
    picker.update_property(&[gtk::accessible::Property::Label("Aria microphone")]);
    picker.set_selected(selected.unwrap_or(3) as u32);
    controls.append(&picker);
    let buttons = row(8);
    let pair = action("Pair iPhone", "primary");
    let end = action("End pairing", "soft");
    buttons.append(&pair);
    buttons.append(&end);
    controls.append(&buttons);
    let info = copy("");
    controls.append(&info);
    let area = col(8);
    controls.append(&area);
    let meter = gtk::ProgressBar::new();
    meter.update_property(&[gtk::accessible::Property::Label("iPhone input level")]);
    controls.append(&meter);
    let link: Rc<RefCell<Option<Link>>> = Rc::default();
    let choice = Rc::new(RefCell::new(saved));
    let draw = {
        let info = info.clone();
        let choice = choice.clone();
        let link = link.clone();
        let pair = pair.clone();
        let end = end.clone();
        let last_phase = std::cell::Cell::new(None);
        Rc::new(move || {
            let selection = choice.borrow();
            let phone = matches!(selection.as_str(), "auto" | "iphone");
            let mut slot = link.borrow_mut();
            if !phone
                || !crate::aria::enabled()
                || slot
                    .as_ref()
                    .is_some_and(|l| l.session.expires <= Instant::now())
            {
                slot.take();
            }
            pair.set_visible(phone && slot.is_none());
            end.set_visible(slot.is_some());
            buttons.set_visible(phone);
            let signal = slot.as_ref().and_then(|l| l.feed.signal());
            switch(choose(
                &selection,
                slot.as_ref()
                    .filter(|_| signal.is_some())
                    .map(|l| l.feed.clone()),
            ));
            meter.set_visible(signal.is_some());
            if let Some((_, level)) = signal {
                meter.set_fraction(level.sqrt());
            }
            let Some(l) = slot.as_ref() else {
                if last_phase.take().is_some() {
                    clear(&area);
                }
                area.set_visible(false);
                info.set_text(match selection.as_str() {
                    "auto" => "Using the computer. Aria switches back to it when the iPhone stops sending audio.",
                    "iphone" => "Waiting for iPhone. The computer mic stays off for Aria.",
                    _ => "Aria uses this input for wake words, voice commands and Live.",
                });
                return;
            };
            let session = &l.session;
            let phase = {
                let b = session.board.lock().unwrap();
                if b.approved {
                    2
                } else if b.claimed {
                    1
                } else {
                    0
                }
            };
            let mins = session
                .expires
                .saturating_duration_since(Instant::now())
                .as_secs()
                .div_ceil(60);
            let message = match (phase, signal) {
                (0, _) => "Scan on the same trusted Wi-Fi network. Open in Safari. Stop if Safari shows a certificate warning. The fingerprint below identifies the server certificate.".to_string(),
                (1, _) => "Approve only if these six digits match the code on your iPhone.".to_string(),
                (_, Some((age, _))) => format!(
                    "iPhone · receiving audio · last packet {} ms ago · {mins} min left", age.as_millis()
                ),
                _ => {
                    let fallback = if *selection == "auto" {
                        "Using the computer until audio arrives."
                    } else {
                        "Waiting for iPhone audio."
                    };
                    format!("Paired · tap Start microphone in Safari · {mins} min left. {fallback}")
                }
            };
            if info.text().as_str() != message {
                info.set_text(&message);
            }
            if last_phase.replace(Some(phase)) == Some(phase) {
                return;
            }
            clear(&area);
            area.set_visible(phase != 2);
            if phase == 0 {
                if let Some(q) = widgets::qr(&session.url, 240) {
                    area.append(&q);
                }
                area.append(&copy(session.url.split('#').next().unwrap()));
                let fp = label(
                    &format!(
                        "{}\n{}",
                        &session.fingerprint[..32],
                        &session.fingerprint[32..]
                    ),
                    "fingerprint",
                );
                fp.set_selectable(true);
                area.append(&fp);
            } else if phase == 1 {
                area.append(&label(&session.code, "headline"));
                let approve = action("Approve microphone", "primary");
                let board = Arc::downgrade(&session.board);
                approve.connect_clicked(move |_| {
                    if let Some(board) = board.upgrade() {
                        board.lock().unwrap().approved = true;
                    }
                });
                area.append(&approve);
            }
        })
    };
    {
        let link = link.clone();
        let draw = Rc::downgrade(&draw);
        pair.connect_clicked(move |_| {
            let Some(ip) = address() else {
                info.set_text("Connect to Wi-Fi and try pairing again.");
                return;
            };
            let feed = Feed::default();
            match server::start_mode(ip, Some(feed.clone())) {
                Ok(session) => {
                    link.replace(Some(Link { session, feed }));
                    if let Some(draw) = draw.upgrade() {
                        draw();
                    }
                }
                Err(e) => info.set_text(&format!("Couldn’t start iPhone pairing. {e}")),
            }
        });
    }
    {
        let link = link.clone();
        let draw = Rc::downgrade(&draw);
        end.connect_clicked(move |_| {
            link.take();
            if let Some(draw) = draw.upgrade() {
                draw();
            }
        });
    }
    let changing = Rc::new(std::cell::Cell::new(false));
    {
        let names = names.clone();
        let choice = choice.clone();
        let draw = draw.clone();
        let changing = changing.clone();
        picker.connect_selected_notify(move |p| {
            if changing.get() {
                return;
            }
            if let Some(name) = names.borrow().get(p.selected() as usize) {
                choice.replace(name.clone());
                crate::save("aria-input", name);
                draw();
            }
        });
    }
    refresh.connect_clicked(move |button| {
        button.set_sensitive(false);
        let (items, picker, names, choice, changing, button) = (
            items.clone(),
            picker.clone(),
            names.clone(),
            choice.clone(),
            changing.clone(),
            button.clone(),
        );
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(devices).await.unwrap_or_default();
            changing.set(true);
            let mut names = names.borrow_mut();
            names.truncate(3);
            let mut labels = Vec::new();
            for (name, desc) in found {
                names.push(name);
                labels.push(desc);
            }
            let selected = names
                .iter()
                .position(|n| n == &*choice.borrow())
                .unwrap_or_else(|| {
                    names.push(choice.borrow().clone());
                    labels.push("Saved input · disconnected".into());
                    names.len() - 1
                });
            items.splice(
                3,
                items.n_items() - 3,
                &labels.iter().map(String::as_str).collect::<Vec<_>>(),
            );
            picker.set_selected(selected as u32);
            changing.set(false);
            button.set_sensitive(true);
        });
    });
    refresh.emit_clicked();
    draw();
    let weak = controls.downgrade();
    glib::timeout_add_local(Duration::from_millis(120), move || {
        if weak.upgrade().is_none() {
            link.take();
            return glib::ControlFlow::Break;
        }
        if link.borrow().is_some() {
            draw();
        }
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
pub(crate) fn synthetic_phone(phrase: &str) -> (Command, impl FnOnce() + use<>) {
    let pcm = crate::aria::test_speech(phrase);
    let feed = Feed::default();
    (feed.command().unwrap(), move || {
        for (i, frame) in pcm.as_chunks::<FRAME>().0.iter().enumerate() {
            feed.push(i as u64 + 1, frame);
            std::thread::sleep(Duration::from_millis(40));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires GTK and a loopback socket, no real microphone"]
    fn microphone_picker() {
        gtk::init().unwrap();
        crate::aria::enable_for_input_test();
        let panel = col(10);
        build_settings(&panel, || Some(std::net::Ipv4Addr::LOCALHOST));
        let line = panel.first_child().unwrap();
        let picker = line
            .next_sibling()
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        let buttons = picker.next_sibling().unwrap();
        let pair = buttons
            .first_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        let end = buttons
            .last_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        let area = buttons.next_sibling().unwrap().next_sibling().unwrap();
        assert!(pair.is_visible());
        pair.emit_clicked();
        assert!(end.is_visible());
        assert!(area.first_child().unwrap().is::<gtk::Picture>());
        let context = glib::MainContext::default();
        let deadline = Instant::now() + Duration::from_millis(400);
        while Instant::now() < deadline {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(4));
        }
        end.emit_clicked();
        assert!(pair.is_visible() && !end.is_visible());
        assert!(area.first_child().is_none());
    }

    #[test]
    fn fallback_respects_input_choice() {
        let feed = Feed::default();
        assert!(matches!(choose("auto", None), Route::Local(None)));
        assert!(matches!(
            choose("auto", Some(feed.clone())),
            Route::Phone(_)
        ));
        assert!(matches!(choose("iphone", None), Route::Waiting));
        assert!(matches!(
            choose("iphone", Some(feed.clone())),
            Route::Phone(_)
        ));
        assert!(matches!(
            choose("computer", Some(feed.clone())),
            Route::Local(None)
        ));
        assert!(matches!(choose("usb", Some(feed)), Route::Local(Some(s)) if s=="usb"));
    }

    #[test]
    fn only_new_frames_reach_each_listener() {
        use std::process::Stdio;
        let feed = Feed::default();
        assert!(feed.push(1, &[0; FRAME]));
        let listen = || {
            feed.command()
                .unwrap()
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        };
        let first = listen();
        assert!(feed.push(2, &[1; FRAME]));
        assert!(!feed.push(2, &[2; FRAME]));
        let second = listen();
        assert_eq!(first.wait_with_output().unwrap().stdout, vec![1; FRAME]);
        assert!(feed.push(3, &[3; FRAME]));
        feed.0.lock().unwrap().last = Some(Instant::now() - STALE);
        assert!(feed.signal().is_none());
        assert!(feed.push(5, &[]));
        assert!(!feed.push(4, &[4; FRAME]));
        assert!(feed.signal().is_none());
        drop(feed);
        assert_eq!(second.wait_with_output().unwrap().stdout, vec![3; FRAME]);
    }
}
