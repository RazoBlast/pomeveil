mod art;
mod avrcp;
mod mpris;
use crate::{
    gatt::{Input, Link, Service},
    ui::*,
};
pub(crate) use art::Cover;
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
    waiting: "Connect a paired iPhone with Bluetooth media sharing.",
    advice: "Couldn’t subscribe to iPhone media. Reconnecting…",
};

#[derive(Default, Clone)]
struct Track {
    connected: bool,
    app: String,
    title: String,
    artist: String,
    album: String,
    duration: Option<f64>,
    volume: Option<f64>,
    playback: Option<Playback>,
    commands: Vec<u8>,
}

#[derive(Clone)]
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
            (0, 2) => self.volume = number(&value).filter(|n| (0.0..=1.0).contains(n)),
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

thread_local! {
 static MPRIS: Cell<bool>=Cell::new(crate::saved_switch("mpris",true,false).0);
 static ART: Cell<bool>=Cell::new(crate::read("album-art").as_deref()==Some("on"));
}
pub fn settings() -> Row {
    let panel = panel();
    panel.append(&label("Now Playing", "section"));
    for (name, key, setting) in [
        ("Linux media controls (MPRIS)", "mpris", &MPRIS),
        ("Look up album covers", "album-art", &ART),
    ] {
        let line = row(8);
        line.append(&label(name, "card-title"));
        line.append(&spacer());
        let s = gtk::Switch::new();
        s.update_property(&[gtk::accessible::Property::Label(name)]);
        line.append(&s);
        panel.append(&line);
        crate::privacy_switch(&panel, &s, key, key == "mpris", false, move |v| {
            setting.set(v)
        });
    }
    panel.append(&copy("MPRIS shares iPhone playback with local media apps. Cover lookup sends the artist and song title to Apple’s iTunes Search service. Cover colors tint Now Playing and Dynamic Island."));
    panel
}

enum Transport {
    Apple(Link),
    Classic(avrcp::Player),
}
impl Transport {
    async fn open() -> Result<Self, &'static str> {
        let error = match Link::open(MEDIA).await {
            Ok(link) if register(&link).await => return Ok(Self::Apple(link)),
            Ok(link) => {
                link.stop().await;
                MEDIA.advice
            }
            Err(e) => e,
        };
        avrcp::Player::open().await.map(Self::Classic).ok_or(error)
    }
    async fn send(&self, cmd: u8) -> bool {
        match self {
            Self::Apple(l) => l.write(vec![cmd]).await,
            Self::Classic(p) => p.send(cmd).await,
        }
    }
    async fn poll(&mut self, track: &mut Track, check: bool) -> Option<bool> {
        match self {
            Self::Classic(player) => player.poll(track, check).await,
            Self::Apple(link) => {
                let mut changed = false;
                for packet in link.input.try_iter() {
                    match packet {
                        Input::Lost => return None,
                        Input::Source(bytes) => track.commands = bytes,
                        Input::Data(bytes) => track.update(&bytes),
                    }
                    changed = true;
                }
                if check {
                    if !link.current().await {
                        return None;
                    }
                    if track.title.is_empty()
                        && let Some(player) = avrcp::Player::open().await
                    {
                        let mut other = Track::default();
                        if player.poll(&mut other, true).await.is_some()
                            && !other.title.is_empty()
                            && (other.playing() || !track.playing())
                        {
                            if let Self::Apple(old) = std::mem::replace(self, Self::Classic(player))
                            {
                                old.stop().await;
                            }
                            *track = other;
                            return Some(true);
                        }
                    }
                }
                Some(changed)
            }
        }
    }
}

struct Player {
    cover: gtk::Image,
    album_style: gtk::CssProvider,
    disc: Row,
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

fn album_css(tint: Option<[u8; 3]>) -> String {
    let Some([r, g, b]) = tint else {
        return String::new();
    };
    let color = format!("{r},{g},{b}");
    format!(
        ".pomeveil .player .album-cover {{
        box-shadow: 0 12px 30px rgba(0,0,0,0.22), 0 8px 48px rgba({color},0.54);
    }}
    .pomeveil .player progressbar progress {{
        background-color: rgb({color});
        background-image: linear-gradient(rgba(255,255,255,0.35),rgba(255,255,255,0.12));
    }}
    .pomeveil .player .play-toggle {{
        box-shadow: inset 0 1px 0 rgba(255,255,255,0.42), 0 5px 22px rgba({color},0.46);
    }}"
    )
}

impl Player {
    fn artwork(&self, cover: Option<&std::sync::Arc<Cover>>) {
        self.album_style
            .load_from_string(&album_css(cover.and_then(|art| art.tint)));
        self.cover.set_visible(cover.is_some());
        self.disc.set_visible(cover.is_none());
        if let Some(art) = cover {
            self.cover.set_paintable(Some(&art.texture()));
            if crate::island::motion() {
                let weak_art = std::sync::Arc::downgrade(art);
                self.cover.set_opacity(0.);
                self.cover.add_tick_callback(move |image, _| {
                    let Some(art) = weak_art.upgrade() else {
                        return glib::ControlFlow::Break;
                    };
                    let t = crate::island::spring(art.loaded.elapsed().as_secs_f64() / 0.42);
                    image.set_opacity(t);
                    if t >= 1. {
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
            } else {
                self.cover.set_opacity(1.);
            }
        } else {
            self.cover.clear();
        }
        crate::island::cover(cover.cloned());
    }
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
    async fn listen(&self, link: &mut Transport) -> &'static str {
        let mut track = Track {
            connected: true,
            ..Track::default()
        };
        self.show(&track, "Start playback on your iPhone.");
        let mut checked = Instant::now();
        let mut art = art::Lookup::default();
        let mut service = None;
        let mut retry = Instant::now();
        while self.title.is_mapped() || crate::island::enabled() || MPRIS.get() {
            let check = checked.elapsed() > Duration::from_secs(8);
            let Some(changed) = link.poll(&mut track, check).await else {
                return "Connection changed. Reconnecting…";
            };
            if check {
                checked = Instant::now();
            }
            let new_art = art.tick(&track, ART.get());
            if new_art {
                self.artwork(art.cover.as_ref());
            }
            let mut publish = changed || new_art;
            if !MPRIS.get() {
                service = None;
            } else if service.is_none() && Instant::now() >= retry {
                service = mpris::Service::open().await.ok();
                publish = true;
                retry = Instant::now() + Duration::from_secs(10);
            }
            if let Some(bus) = &service {
                if publish {
                    bus.publish(&track, art.cover.as_ref().map(|a| a.url.as_str()));
                }
                bus.dispatch(link, &track).await;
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
            let progress = track
                .duration
                .zip(track.playback.as_ref())
                .map(|(d, p)| (100. * p.position() / d).clamp(0., 100.) as u8);
            crate::island::music(
                &track.title,
                if track.artist.is_empty() {
                    &track.app
                } else {
                    &track.artist
                },
                track.playing(),
                [
                    track.commands.contains(&4),
                    track.toggle().is_some(),
                    track.commands.contains(&3),
                ],
                progress,
            );
            let remote = crate::island::media_command();
            if let Some(index) = self.pending.take().or(remote) {
                let command = match index {
                    0 => Some(4),
                    1 => track.toggle(),
                    _ => Some(3),
                };
                if let Some(cmd) = command.filter(|c| track.commands.contains(c))
                    && !link.send(cmd).await
                {
                    self.info
                        .set_text("The iPhone didn’t confirm that command.");
                    self.info.set_visible(true);
                }
            }
            glib::timeout_future(Duration::from_millis(180)).await;
        }
        ""
    }
}

async fn register(link: &Link) -> bool {
    link.register(vec![0, 0, 1, 2]).await && link.register(vec![2, 0, 1, 2, 3]).await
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
    let cover = gtk::Image::new();
    cover.set_pixel_size(164);
    cover.set_halign(Align::Center);
    cover.add_css_class("album-cover");
    cover.set_overflow(gtk::Overflow::Hidden);
    cover.set_visible(false);
    body.append(&cover);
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
    let album_style = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &cover.display(),
        &album_style,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
    );
    let player = Rc::new(Player {
        cover,
        album_style,
        disc,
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
    glib::spawn_future_local(async move {
        loop {
            if !player.title.is_mapped() && !crate::island::enabled() && !MPRIS.get() {
                glib::timeout_future(Duration::from_millis(350)).await;
                continue;
            }
            let status = match Transport::open().await {
                Ok(mut link) => {
                    let status = player.listen(&mut link).await;
                    player.pending.take();
                    player.artwork(None);
                    crate::island::music("", "", false, [false; 3], None);
                    player.show(&Track::default(), "Checking Bluetooth…");
                    if let Transport::Apple(l) = link {
                        l.stop().await;
                    }
                    status
                }
                Err(e) => e,
            };
            if !status.is_empty() {
                player.show(&Track::default(), status);
                glib::timeout_future(Duration::from_secs(4)).await;
            }
        }
    });
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn album_style_clears_without_color() {
        assert!(album_css(None).is_empty());
        assert!(album_css(Some([18, 122, 210])).contains("rgb(18,122,210)"));
    }
    #[test]
    #[ignore = "checks dynamic styles with GTK on a display"]
    fn album_styles_parse() {
        gtk::init().unwrap();
        let provider = gtk::CssProvider::new();
        let errors = Rc::new(std::cell::RefCell::new(Vec::new()));
        let reported = errors.clone();
        provider.connect_parsing_error(move |_, _, error| {
            reported.borrow_mut().push(error.to_string())
        });
        provider.load_from_string(&album_css(Some([30, 90, 240])));
        provider.load_from_string(&album_css(None));
        assert!(errors.borrow().is_empty(), "{:?}", errors.borrow());
    }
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
                "Media registration={registered}, player update={player}, track update={track}"
            );
        });
    }
}
