use crate::{
    gatt::{Input, Link, Service},
    ui::*,
};
use gtk::{Align, Box as Row, glib, prelude::*};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

const REMOTE: &str = "9b3c81d8-57b1-4a8a-b8df-0e56f7ca51c2";
const MEDIA: Service = Service {
    uuid: "89d3502b-0f36-433a-8ef4-c502ad55f8dc",
    source: REMOTE,
    data: "2f7cabce-808d-411f-9a0c-bb92ba96c102",
    control: REMOTE,
    waiting: "Connect a paired iPhone with Apple Media Service over Bluetooth.",
    advice: "Couldn’t subscribe to iPhone media. Reconnecting…",
};

#[derive(Default)]
struct Track {
    connected: bool,
    app: String,
    title: String,
    artist: String,
    album: String,
    duration: Option<f64>,
    playback: Option<Playback>,
    commands: Vec<u8>,
}

struct Playback {
    state: u8,
    rate: f64,
    elapsed: f64,
    at: Instant,
}
fn number(value: &str) -> Option<f64> {
    value.parse::<f64>().ok().filter(|v| v.is_finite())
}
impl Playback {
    fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split(',');
        let state = fields.next()?.parse::<u8>().ok()?;
        let rate = number(fields.next()?)?;
        let elapsed = number(fields.next()?)?;
        if state > 3 || fields.next().is_some() {
            return None;
        }
        Some(Self {
            state,
            rate,
            elapsed,
            at: Instant::now(),
        })
    }
    fn position(&self) -> f64 {
        if self.state == 0 {
            self.elapsed
        } else {
            self.elapsed + self.at.elapsed().as_secs_f64() * self.rate
        }
    }
}
impl Track {
    fn update(&mut self, packet: &[u8]) {
        let [entity, attr, flags, raw @ ..] = packet else {
            return;
        };
        let mut value = String::from_utf8_lossy(raw).replace('\0', "");
        if flags & 1 != 0 {
            value.truncate(value.trim_end_matches('�').len());
            value.push('…');
        }
        match (*entity, *attr) {
            (0, 0) => self.app = value,
            (0, 1) => self.playback = Playback::parse(&value),
            (2, 0) => self.artist = value,
            (2, 1) => self.album = value,
            (2, 2) => self.title = value,
            (2, 3) => self.duration = number(&value).filter(|s| *s > 0.),
            _ => {}
        }
    }
    fn playing(&self) -> bool {
        self.playback.as_ref().is_some_and(|p| p.state != 0)
    }
    fn toggle(&self) -> Option<u8> {
        let command = u8::from(self.playing());
        if self.commands.contains(&command) && self.playback.is_some() {
            Some(command)
        } else if self.commands.contains(&2) {
            Some(2)
        } else if self.playback.is_none() && self.commands.contains(&0) {
            Some(0)
        } else {
            None
        }
    }
}

fn clock(s: f64) -> String {
    let s = s as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

struct Player {
    title: gtk::Label,
    subtitle: gtk::Label,
    source: gtk::Label,
    info: gtk::Label,
    timeline: Row,
    elapsed: gtk::Label,
    total: gtk::Label,
    progress: gtk::ProgressBar,
    buttons: [gtk::Button; 3],
    pending: Cell<Option<u8>>,
}

impl Player {
    fn show(&self, t: &Track, message: &str) {
        self.info.set_text(message);
        self.info.set_visible(!message.is_empty());
        self.title.set_text(if !t.connected {
            "Waiting for iPhone"
        } else if !t.title.is_empty() {
            &t.title
        } else if t.playing() {
            "Playing on iPhone"
        } else {
            "Nothing Playing"
        });
        let details = [t.artist.as_str(), t.album.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        self.subtitle.set_text(&details);
        self.subtitle.set_visible(!details.is_empty());
        let state = match t.playback.as_ref().map(|p| p.state) {
            Some(0) if !t.title.is_empty() => "Paused",
            Some(1) => "Playing",
            Some(2) => "Rewinding",
            Some(3) => "Fast forwarding",
            _ => "",
        };
        let source = ["iPhone", &t.app, state]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        self.source.set_text(&source);
        let toggle = &self.buttons[1];
        let (name, tip) = if t.playing() {
            ("pause", "Pause")
        } else {
            ("play", "Play")
        };
        toggle.set_child(Some(&icon(name, 26)));
        toggle.set_tooltip_text(Some(tip));
        toggle.update_property(&[gtk::accessible::Property::Label(tip)]);
        self.buttons[0].set_sensitive(t.commands.contains(&4));
        toggle.set_sensitive(t.toggle().is_some());
        self.buttons[2].set_sensitive(t.commands.contains(&3));
        self.tick(t);
    }
    fn tick(&self, t: &Track) {
        let (Some(total), Some(playback)) = (t.duration, &t.playback) else {
            self.timeline.set_visible(false);
            return;
        };
        let elapsed = playback.position().clamp(0., total);
        self.timeline.set_visible(true);
        self.elapsed.set_text(&clock(elapsed));
        self.total.set_text(&clock(total));
        self.progress.set_fraction(elapsed / total);
    }
    async fn listen(&self, link: &Link) -> &'static str {
        if !register(link).await {
            return MEDIA.advice;
        }
        let mut track = Track {
            connected: true,
            ..Track::default()
        };
        self.show(&track, "Start playback on your iPhone.");
        let mut checked = Instant::now();
        while self.title.is_mapped() {
            let mut changed = false;
            for packet in link.input.try_iter() {
                match packet {
                    Input::Lost => return "Connection changed. Reconnecting…",
                    Input::Source(bytes) => track.commands = bytes,
                    Input::Data(bytes) => track.update(&bytes),
                }
                changed = true;
            }
            if changed {
                let message = if track.title.is_empty() && !track.playing() {
                    "Start playback on your iPhone."
                } else {
                    ""
                };
                self.show(&track, message);
            } else {
                self.tick(&track);
            }
            if let Some(index) = self.pending.take() {
                let command = match index {
                    0 => Some(4),
                    1 => track.toggle(),
                    _ => Some(3),
                };
                if let Some(cmd) = command.filter(|c| track.commands.contains(c))
                    && !link.write(vec![cmd]).await
                {
                    self.info
                        .set_text("The iPhone didn’t confirm that command.");
                    self.info.set_visible(true);
                }
            }
            if checked.elapsed() > Duration::from_secs(8) {
                if !link.current().await {
                    return "Waiting for your iPhone…";
                }
                checked = Instant::now();
            }
            glib::timeout_future(Duration::from_millis(180)).await;
        }
        ""
    }
}

async fn register(link: &Link) -> bool {
    link.register(vec![0, 0, 1]).await && link.register(vec![2, 0, 1, 2, 3]).await
}

fn line(style: &str) -> gtk::Label {
    let l = label("", style);
    l.set_single_line_mode(true);
    l.set_xalign(0.5);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l
}

pub fn view() -> Row {
    let page = page();
    let card = panel();
    card.add_css_class("player");
    card.set_vexpand(true);
    let body = col(12);
    body.set_valign(Align::Center);
    body.set_vexpand(true);
    let disc = row(0);
    disc.add_css_class("record");
    disc.set_halign(Align::Center);
    let mark = icon("Now Playing", 50);
    mark.set_hexpand(true);
    disc.append(&mark);
    body.append(&disc);
    let source = line("secondary");
    let title = line("track-title");
    let subtitle = line("secondary");
    body.append(&source);
    body.append(&title);
    body.append(&subtitle);
    let timeline = row(14);
    timeline.set_halign(Align::Center);
    let elapsed = label("", "muted");
    let total = label("", "muted");
    let progress = gtk::ProgressBar::new();
    progress.set_valign(Align::Center);
    progress.set_size_request(285, -1);
    timeline.append(&elapsed);
    timeline.append(&progress);
    timeline.append(&total);
    body.append(&timeline);
    let controls = row(22);
    controls.set_halign(Align::Center);
    let buttons = [
        ("back", "Previous track"),
        ("play", "Play"),
        ("skip", "Next track"),
    ]
    .map(|(name, tip)| {
        let b = button(
            if name == "play" {
                "play-toggle"
            } else {
                "transport"
            },
            &icon(name, 24),
        );
        b.set_valign(Align::Center);
        b.set_tooltip_text(Some(tip));
        b.update_property(&[gtk::accessible::Property::Label(tip)]);
        controls.append(&b);
        b
    });
    body.append(&controls);
    let info = copy("");
    info.set_halign(Align::Center);
    info.set_justify(gtk::Justification::Center);
    body.append(&info);
    card.append(&body);
    page.append(&card);
    let player = Rc::new(Player {
        source,
        title,
        subtitle,
        timeline,
        elapsed,
        total,
        progress,
        buttons,
        info,
        pending: Cell::new(None),
    });
    for (i, b) in player.buttons.iter().enumerate() {
        let weak = Rc::downgrade(&player);
        b.connect_clicked(move |_| {
            if let Some(player) = weak.upgrade() {
                player.pending.set(Some(i as u8));
            }
        });
    }
    player.show(&Track::default(), "Checking Bluetooth…");
    let running = Rc::new(Cell::new(false));
    page.connect_map(move |_| {
        if running.replace(true) {
            return;
        }
        let player = player.clone();
        let running = running.clone();
        glib::spawn_future_local(async move {
            while player.title.is_mapped() {
                let status = match Link::open(MEDIA).await {
                    Ok(link) => {
                        let status = player.listen(&link).await;
                        player.pending.take();
                        player.show(&Track::default(), "Checking Bluetooth…");
                        link.stop().await;
                        status
                    }
                    Err(e) => e,
                };
                if !status.is_empty() {
                    player.show(&Track::default(), status);
                    glib::timeout_future(Duration::from_secs(4)).await;
                }
            }
            running.set(false);
        });
    });
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ams_updates_and_supported_controls() {
        let mut t = Track::default();
        t.update(b"\x02\x02\x00Morning");
        t.update(b"\x02\x00\x01Artist");
        t.update(b"\x02\x03\x00187.0");
        t.update(b"\x00\x01\x001,1.0,68.25");
        assert_eq!(t.title, "Morning");
        assert_eq!(t.artist, "Artist…");
        assert_eq!(clock(t.duration.unwrap()), "3:07");
        assert!(t.playing());
        assert_eq!(t.toggle(), None);
        t.commands = vec![0, 1, 3, 4];
        assert_eq!(t.toggle(), Some(1));
        t.update(b"\x00\x01\x000,0,72.5");
        assert_eq!(t.toggle(), Some(0));
        assert_eq!(t.playback.as_ref().unwrap().position(), 72.5);
        t.commands = vec![2];
        assert_eq!(t.toggle(), Some(2));
        t.update(b"\x02\x02\x00");
        assert!(t.title.is_empty());
    }
    #[test]
    fn malformed_updates_are_safe() {
        let mut t = Track::default();
        t.update(&[2, 2]);
        t.update(b"\x02\x03\x00NaN");
        t.update(b"\x00\x01\x001,inf,0");
        assert!(t.duration.is_none() && t.playback.is_none());
    }
    #[test]
    #[ignore = "requires one bonded iPhone exposing Apple Media Service"]
    fn live_media() {
        glib::MainContext::new().block_on(async {
            let link = Link::open(MEDIA).await.unwrap();
            let registered = register(&link).await;
            let mut player = false;
            let mut track = false;
            for _ in 0..40 {
                glib::timeout_future(Duration::from_millis(150)).await;
                for input in link.input.try_iter() {
                    if let Input::Data(bytes) = input {
                        player |= matches!(bytes.as_slice(), [0, 0..=1, _, ..]);
                        track |= matches!(bytes.as_slice(), [2, 0..=3, _, ..]);
                    }
                }
                if player && track {
                    break;
                }
            }
            link.stop().await;
            assert!(
                registered && player && track,
                "Missing player or track updates"
            );
        });
    }
}
