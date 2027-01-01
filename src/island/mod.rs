mod draw;
mod layout;
mod levels;
mod settings;
mod transfer;
use crate::{
    ancs::protocol::{Banner, CALL, Choice, Event},
    backend::{Device, Scan, Source},
};
use layout::{Config, Screen};
pub(crate) use layout::{Rect, query as compositor_query};
pub use settings::settings;
use std::{
    cell::RefCell,
    collections::VecDeque,
    time::{Duration, Instant},
};
pub use transfer::Progress;

#[derive(Clone, PartialEq)]
pub(crate) enum Kind {
    Idle,
    Launcher,
    Guide,
    Assistant(crate::aria::Display),
    Position,
    Level(levels::Transition),
    Music(bool, [bool; 3]),
    Notification(Banner),
    Connection,
    Battery,
    File,
    Calendar,
}
#[derive(Clone, PartialEq)]
pub(crate) struct Card {
    id: u64,
    pub kind: Kind,
    pub title: String,
    detail: String,
    progress: Option<u8>,
}
#[derive(Clone, PartialEq)]
pub(crate) struct Frame {
    pub card: Card,
    pub rect: Rect,
    pub output: String,
    pub expanded: bool,
    pub vertical: bool,
    pub start: Rect,
    pub animate: bool,
    pub legacy: bool,
    pub translucent: bool,
    pub art: Option<std::sync::Arc<crate::media::Cover>>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Action {
    Notification(Event, Choice),
    Media(u64, u8),
    Dismiss(u64),
    Toggle(u64),
    Move(i32, i32),
    Drop,
    Assistant,
    TapAssistant,
    Review(crate::aria::live::Review, crate::aria::live::Choice),
}
struct Hub {
    config: Config,
    screens: Vec<Screen>,
    serial: u64,
    positioning: bool,
    preview: Option<Instant>,
    notice: Option<Card>,
    response: Option<(Event, Choice)>,
    alerts: VecDeque<(Instant, Card)>,
    level: Option<(Instant, Card)>,
    media: Option<Card>,
    cover: Option<std::sync::Arc<crate::media::Cover>>,
    command: Option<(u64, u8)>,
    expanded: Option<(u64, bool)>,
    media_until: Option<Instant>,
    battery_rules: crate::alerts::Rules,
    batteries: [crate::alerts::Tracker; 2],
    last_scan: [Option<Vec<Device>>; 2],
    samples: [Option<Instant>; 2],
    reduced_motion: bool,
    failed: bool,
}
impl Hub {
    fn new() -> Self {
        Self {
            config: Config::load(),
            screens: vec![],
            serial: 1,
            positioning: false,
            preview: None,
            notice: None,
            response: None,
            alerts: VecDeque::new(),
            level: None,
            media: None,
            cover: None,
            command: None,
            expanded: None,
            media_until: None,
            battery_rules: crate::alerts::Rules::load(),
            batteries: Default::default(),
            last_scan: [None, None],
            samples: [None, None],
            reduced_motion: false,
            failed: false,
        }
    }
    fn enabled(&self) -> bool {
        self.config.enabled && !self.screens.is_empty() && !self.failed
    }
    fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
    fn deadline(&self) -> Instant {
        Instant::now() + Duration::from_secs(self.config.seconds as u64)
    }
    fn rebase_alerts(&mut self) {
        let mut deadline = self.deadline();
        let step = Duration::from_secs(self.config.seconds as u64);
        for (until, _) in &mut self.alerts {
            *until = (*until).min(deadline);
            deadline = *until + step;
        }
    }
    fn alert(&mut self, kind: Kind, title: String, detail: String) {
        if !self.enabled() && !matches!(kind, Kind::Battery) {
            return;
        }
        let id = self.next();
        if self.alerts.len() >= 8 {
            self.alerts.pop_front();
            self.rebase_alerts();
        }
        let until = self.alerts.back().map_or_else(
            || self.deadline(),
            |(time, _)| {
                (*time).max(Instant::now()) + Duration::from_secs(self.config.seconds as u64)
            },
        );
        self.alerts.push_back((
            until,
            Card {
                id,
                kind,
                title,
                detail,
                progress: None,
            },
        ));
    }
    fn choose(&mut self, now: Instant) -> Option<(Card, bool)> {
        self.alerts.retain(|(until, _)| *until > now);
        if let Some(c) = &self.notice
            && !self.separate_notice()
        {
            return Some((c.clone(), true));
        }
        let idle = Card {
            id: 0,
            kind: Kind::Idle,
            title: "Pomeveil".into(),
            detail: "No current activity".into(),
            progress: None,
        };
        if self.positioning {
            return Some((
                Card {
                    kind: Kind::Position,
                    title: "Drag to position".into(),
                    ..idle
                },
                false,
            ));
        }
        if self.preview.is_some_and(|until| until > now) {
            return Some((
                Card {
                    detail: "Dynamic Island preview".into(),
                    ..idle
                },
                true,
            ));
        }
        if let Some((_, c)) = self
            .alerts
            .iter()
            .find(|(_, c)| matches!(c.kind, Kind::Battery) && c.progress.is_some_and(|v| v <= 10))
        {
            return Some((c.clone(), true));
        }
        if self.config.levels
            && let Some((until, c)) = &self.level
            && *until > now
        {
            return Some((c.clone(), false));
        }
        self.level = None;
        if let Some((_, c)) = self.alerts.front() {
            return Some((c.clone(), true));
        }
        if let Some(card) = transfer::current() {
            return Some((card, true));
        }
        if let Some(c) = &self.media {
            let fresh = self.media_until.is_some_and(|until| until > now);
            if fresh || matches!(c.kind, Kind::Music(true, _)) || self.config.idle == 2 {
                return Some((c.clone(), fresh || self.config.idle == 2));
            }
        }
        match self.config.idle {
            0 => None,
            1 => Some((idle, false)),
            _ => Some((idle, true)),
        }
    }
    fn separate_notice(&self) -> bool {
        self.config.separate
            && matches!(self.notice.as_ref().map(|c|&c.kind),Some(Kind::Notification(b)) if b.event.category!=CALL)
    }
    fn banner(&self, island: Option<&Frame>) -> Option<Frame> {
        if !self.enabled() || !self.separate_notice() {
            return None;
        }
        let s = self.config.select(&self.screens)?;
        if s.full && self.config.fullscreen != 1 {
            return None;
        }
        let Kind::Notification(b) = &self.notice.as_ref()?.kind else {
            return None;
        };
        let mut f = Frame::legacy(b.clone());
        f.output = s.name.clone();
        let [left, top, right, _] = s.reserved;
        let r = self.config.rect(s, true);
        if let Some(panel) = self.assistant() {
            f.rect.y = panel.rect.y + panel.rect.h + 12 - top;
            if island.is_some()
                && r.x + r.w + 12 > s.w - right - f.rect.x - f.rect.w
                && r.y < top + f.rect.y + f.rect.h + 12
                && r.y + r.h + 12 > top + f.rect.y
            {
                f.rect.x = (s.w - left - right - f.rect.w - 16).max(16);
            }
            return Some(f);
        }
        if island.is_some()
            && r.x + r.w + 12 > s.w - right - f.rect.x - f.rect.w
            && r.y < top + f.rect.y + f.rect.h + 12
        {
            if r.x >= left + f.rect.x + f.rect.w + 12 {
                f.rect.x = s.w - left - right - f.rect.w - f.rect.x;
            } else {
                f.rect.y = r.y + r.h + 12 - top;
            }
        }
        Some(f)
    }
    fn accessory(&self, s: &Screen, kind: Kind, rect: Rect) -> Frame {
        let expanded = matches!(kind, Kind::Assistant(_));
        let start = if expanded {
            Rect {
                x: rect.x + rect.w - 42,
                y: rect.y,
                w: 42,
                h: 42,
            }
        } else {
            rect
        };
        Frame {
            card: Card {
                id: u64::MAX,
                kind,
                title: String::new(),
                detail: String::new(),
                progress: None,
            },
            rect,
            output: s.name.clone(),
            expanded,
            vertical: false,
            start,
            animate: self.config.animate && !self.reduced_motion,
            legacy: false,
            translucent: self.config.translucent,
            art: None,
        }
    }
    fn assistant(&self) -> Option<Frame> {
        let d = crate::aria::display()?;
        if crate::aria::fullscreen() || self.failed {
            return None;
        }
        let s = self.config.select(&self.screens)?;
        let [left, top, right, bottom] = s.reserved;
        let w = 440.min((s.w - left - right - 32).max(1));
        let rect = Rect {
            x: (s.w - right - w - 16).max(0),
            y: top + 14,
            w,
            h: d.height().min((s.h - top - bottom - 28).max(1)),
        };
        Some(self.accessory(s, Kind::Assistant(d), rect))
    }
    fn launcher(&self, island: Option<&Frame>) -> Option<Frame> {
        if !crate::aria::enabled()
            || !self.enabled()
            || self.positioning
            || crate::aria::fullscreen()
        {
            return None;
        }
        let s = self.config.select(&self.screens)?;
        if s.full && self.config.fullscreen != 1
            || self
                .notice
                .as_ref()
                .is_some_and(|c| matches!(&c.kind,Kind::Notification(b) if b.event.category==CALL))
        {
            return None;
        }
        let bounds = self.config.bounds(s);
        let anchor = self.config.rect(s, false);
        let size = anchor.w.min(anchor.h);
        let vertical = self.config.vertical();
        let mut r = Rect {
            x: anchor.x + (anchor.w - size) / 2,
            y: anchor.y + (anchor.h - size) / 2,
            w: size,
            h: size,
        };
        if let Some(f) = island {
            let a = f.rect;
            r.x = a.x + (a.w - size) / 2;
            r.y = a.y + (a.h - size) / 2;
            if vertical {
                r.y = if a.y + a.h + 8 + size <= bounds.y + bounds.h {
                    a.y + a.h + 8
                } else {
                    a.y - size - 8
                };
            } else {
                r.x = if a.x + a.w + 8 + size <= bounds.x + bounds.w {
                    a.x + a.w + 8
                } else {
                    a.x - size - 8
                };
            }
        }
        if let Some(panel) = self.assistant()
            && r.x + size > panel.rect.x
            && r.y < panel.rect.y + panel.rect.h + 8
        {
            return None;
        }
        Some(self.accessory(s, Kind::Launcher, r))
    }
    fn frame(&mut self) -> Option<Frame> {
        if !self.enabled() {
            self.alerts
                .retain(|(until, c)| *until > Instant::now() && matches!(c.kind, Kind::Battery));
            return self
                .notice
                .clone()
                .or_else(|| self.alerts.front().map(|(_, c)| c.clone()))
                .map(Frame::standalone);
        }
        let (card, default) = self.choose(Instant::now())?;
        let s = self.config.select(&self.screens)?;
        let critical = matches!(&card.kind,Kind::Notification(b) if b.event.category==CALL)
            || matches!(card.kind, Kind::Battery) && card.progress.is_some_and(|v| v <= 10);
        if s.full && (self.config.fullscreen == 0 || self.config.fullscreen == 2 && !critical) {
            return None;
        }
        let expanded = self
            .expanded
            .filter(|(id, _)| *id == card.id)
            .map_or(default, |(_, v)| v);
        let mut rect = self.config.rect(s, expanded);
        if let Some(panel) = self.assistant() {
            let p = panel.rect;
            if rect.x + rect.w + 56 > p.x && rect.y < p.y + p.h + 12 {
                rect.y = (p.y + p.h + 12)
                    .min(s.h - s.reserved[3] - rect.h - 8)
                    .max(0);
            }
        }
        Some(Frame {
            vertical: self.config.vertical(),
            start: self.config.rect(s, false),
            rect,
            output: s.name.clone(),
            expanded,
            animate: self.config.animate && !self.reduced_motion && !self.positioning,
            art: if matches!(card.kind, Kind::Music(..)) {
                self.cover.clone()
            } else {
                None
            },
            translucent: self.config.translucent,
            card,
            legacy: false,
        })
    }
    fn action(&mut self, a: Action) {
        match a {
            Action::Notification(e, c) => {
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|n| matches!(&n.kind,Kind::Notification(b) if b.event==e))
                {
                    self.response = Some((e, c))
                }
            }
            Action::Media(id, i) => self.command = Some((id, i)),
            Action::Toggle(id) => {
                if let Some(f) = self.frame()
                    && f.card.id == id
                {
                    self.expanded = Some((id, !f.expanded))
                }
            }
            Action::Dismiss(id) => {
                if self.level.as_ref().is_some_and(|(_, c)| c.id == id) {
                    self.level = None;
                }
                self.alerts.retain(|(_, c)| c.id != id);
                self.rebase_alerts();
                self.preview = None;
                self.expanded = Some((id, false));
            }
            Action::Move(x, y) if self.positioning => {
                if let Some(s) = self.config.select(&self.screens) {
                    self.config.place(s, x, y);
                }
            }
            Action::Drop
            | Action::Move(..)
            | Action::Assistant
            | Action::TapAssistant
            | Action::Review(..) => {}
        }
    }
}
thread_local! {static HUB:RefCell<Hub>=RefCell::new(Hub::new());}
fn with<T>(f: impl FnOnce(&mut Hub) -> T) -> T {
    HUB.with_borrow_mut(f)
}
pub(crate) fn assistant_available() -> bool {
    with(|h| !h.failed && h.config.select(&h.screens).is_some())
}
pub fn enabled() -> bool {
    with(|h| h.enabled())
}
// Critically damped step, normalized to finish on the target pixel.
pub(crate) fn spring(progress: f64) -> f64 {
    let x = 7.5 * progress.clamp(0., 1.);
    (1. - (1. + x) * (-x).exp()) / (1. - 8.5 * (-7.5_f64).exp())
}

#[test]
fn spring_is_bounded_and_settles() {
    let mut last = 0.;
    for n in 0..=120 {
        let t = spring(n as f64 / 100.);
        assert!((last..=1.).contains(&t));
        last = t;
    }
    assert_eq!(spring(0.), 0.);
    assert_eq!(last, 1.);
}

pub fn motion() -> bool {
    with(|h| h.config.animate && !h.reduced_motion)
}
pub fn answer(words: &str) -> Option<String> {
    with(|h| {
        if words
            .split_whitespace()
            .any(|w| matches!(w, "battery" | "charge"))
            && !words.contains("laptop")
        {
            let device = h
                .samples
                .iter()
                .enumerate()
                .filter_map(|(i, at)| Some(((*at)?, h.last_scan[i].as_ref()?)))
                .filter(|(at, _)| at.elapsed() <= Duration::from_secs(30))
                .filter_map(|(at, devices)| {
                    devices
                        .iter()
                        .find(|d| d.kind == crate::backend::Kind::IPhone && d.battery.is_some())
                        .map(|d| (at, d))
                })
                .max_by_key(|(at, _)| *at)
                .map(|(_, d)| d);
            return Some(device.map_or_else(
                || "iPhone battery unavailable.".into(),
                |d| format!("{} · {}", d.name, d.level()),
            ));
        }
        if words.contains("playing") || words.contains("what song") {
            return Some(h.media.as_ref().map_or_else(
                || "No iPhone track available.".into(),
                |m| format!("{} · {}", m.title, m.detail),
            ));
        }
        let index = match words.trim_start_matches("please ") {
            "previous track" | "previous song" => 0,
            "pause" | "pause music" | "pause the music" => 1,
            "resume" | "resume music" | "play music" | "resume the music" => 1,
            "skip" | "next track" | "next song" | "skip song" | "skip this song" => 2,
            _ => return None,
        };
        if let Some(card) = &h.media
            && let Kind::Music(playing, keys) = card.kind
            && keys[index]
        {
            if index == 1 && words.contains("pause") != playing {
                return Some(
                    if playing {
                        "Already playing."
                    } else {
                        "Already paused."
                    }
                    .into(),
                );
            }
            h.command = Some((card.id, index as u8));
            return Some("Playback command queued.".into());
        }
        Some("That playback control is unavailable.".into())
    })
}
pub fn duration() -> u64 {
    with(|h| {
        if h.enabled() {
            h.config.seconds as u64
        } else {
            8
        }
    })
}
pub fn notification(b: Option<Banner>) {
    if b.as_ref().is_some_and(|b| b.event.category == CALL) {
        crate::aria::stop();
    }
    with(|h| {
        h.response = None;
        h.notice = b.map(|b| Card {
            id: h.next(),
            title: b.title.clone(),
            detail: b.detail.clone(),
            kind: Kind::Notification(b),
            progress: None,
        });
    })
}
pub fn response() -> Result<Option<(Event, Choice)>, ()> {
    with(|h| {
        if h.failed {
            Err(())
        } else {
            Ok(h.response.take())
        }
    })
}
pub fn cover(art: Option<std::sync::Arc<crate::media::Cover>>) {
    with(|h| h.cover = art)
}
pub fn music(title: &str, artist: &str, playing: bool, buttons: [bool; 3], progress: Option<u8>) {
    with(|h| {
        if !h.enabled() || title.is_empty() && !playing {
            h.media = None;
            h.command = None;
            return;
        }
        let title = if title.is_empty() {
            "Playing on iPhone"
        } else {
            title
        };
        let same = h
            .media
            .as_ref()
            .filter(|c| {
                c.title == title
                    && c.detail == artist
                    && matches!(c.kind,Kind::Music(p,_) if p==playing)
            })
            .map(|c| c.id);
        let id = same.unwrap_or_else(|| {
            h.media_until = Some(h.deadline());
            h.next()
        });
        h.media = Some(Card {
            id,
            kind: Kind::Music(playing, buttons),
            title: title.into(),
            detail: artist.into(),
            progress,
        });
    });
}
pub fn media_command() -> Option<u8> {
    with(|h| {
        let (id, i) = h.command.take()?;
        (h.media.as_ref()?.id == id && h.enabled()).then_some(i)
    })
}
pub fn calendar(title: String, time: String) {
    with(|h| h.alert(Kind::Calendar, title, time))
}
pub fn battery_rules() -> crate::alerts::Rules {
    with(|h| h.battery_rules)
}
pub fn set_battery_rules(rules: crate::alerts::Rules) {
    with(|h| {
        h.battery_rules = rules;
        h.alerts.retain(|(_, c)| !matches!(c.kind, Kind::Battery));
        h.rebase_alerts();
        h.batteries = Default::default();
    })
}
pub fn devices(source: Source, result: &Scan) {
    with(|h| {
        let index = usize::from(source == Source::Bluetooth);
        h.samples[index] = result.is_ok().then(Instant::now);
        let Ok(current) = result else { return };
        let events = h.batteries[index].update(current, h.battery_rules);
        for (d, caption) in events {
            let detail = match d.battery {
                Some(p) => format!("{caption} · {p}%"),
                None => caption.into(),
            };
            h.alert(Kind::Battery, d.name.clone(), detail);
            if let Some((_, card)) = h.alerts.back_mut() {
                card.progress = d.battery;
            }
        }
        let old = h.last_scan[index].replace(current.clone());
        let Some(old) = old else { return };
        if !h.enabled() {
            return;
        }
        for d in &old {
            if !current.iter().any(|n| n.name == d.name) {
                h.alert(
                    Kind::Connection,
                    d.name.clone(),
                    format!("{} disconnected", source.label()),
                );
            }
        }
        for d in current {
            let previous = old.iter().find(|n| n.name == d.name);
            if previous.is_none() {
                h.alert(
                    Kind::Connection,
                    d.name.clone(),
                    format!("{} connected · {}", source.label(), d.level()),
                );
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hub() -> Hub {
        let mut h = Hub::new();
        h.config = Config::default();
        h.screens.push(Screen {
            name: "Test".into(),
            w: 1920,
            h: 1080,
            active: true,
            ..Default::default()
        });
        h
    }
    #[test]
    fn filters_and_call_targets() {
        let mut h = hub();
        h.screens[0].full = true;
        let event = Event {
            uid: 5,
            category: CALL,
            flags: 24,
        };
        let b = Banner {
            event,
            title: "Test".into(),
            app: "Phone".into(),
            detail: String::new(),
            accept: "Accept".into(),
            decline: "Decline".into(),
        };
        h.notice = Some(Card {
            id: 7,
            kind: Kind::Notification(b),
            title: String::new(),
            detail: String::new(),
            progress: None,
        });
        assert!(h.frame().is_none());
        h.config.fullscreen = 2;
        let f = h.frame().unwrap();
        assert_eq!(
            f.hit(340., 22.),
            Some(Action::Notification(event, Choice::Accept))
        );
        assert_eq!(
            f.hit(340., 65.),
            Some(Action::Notification(event, Choice::Decline))
        );
        h.action(Action::Notification(
            Event { uid: 6, ..event },
            Choice::Accept,
        ));
        assert!(h.response.is_none());
        for anchor in [3, 4] {
            h.config.anchor = anchor;
            let f = h.frame().unwrap();
            assert!(f.rect.h > f.rect.w);
            assert_eq!(
                f.hit(80., 180.),
                Some(Action::Notification(event, Choice::Accept))
            );
            assert_eq!(
                f.hit(80., 225.),
                Some(Action::Notification(event, Choice::Decline))
            );
            assert_eq!(
                f.hit(180., 20.),
                Some(Action::Notification(event, Choice::Hide))
            );
        }
        h.config.enabled = false;
        assert!(h.frame().unwrap().legacy);
    }
    #[test]
    fn battery_without_island_and_fullscreen() {
        let mut h = hub();
        h.config.enabled = false;
        h.alert(
            Kind::Battery,
            "iPhone".into(),
            "Critical battery · 9%".into(),
        );
        h.alerts.back_mut().unwrap().1.progress = Some(9);
        let f = h.frame().unwrap();
        assert!(f.legacy && f.expanded && !f.translucent);
        f.render(None, f.rect.w, f.rect.h).unwrap();
        assert_eq!(f.hit(399., 40.), Some(Action::Dismiss(f.card.id)));
        h.config.enabled = true;
        h.screens[0].full = true;
        h.config.fullscreen = 2;
        assert!(!h.frame().unwrap().legacy);
        h.alerts.back_mut().unwrap().1.progress = Some(20);
        assert!(h.frame().is_none());
        h.action(Action::Dismiss(f.card.id));
        assert!(h.alerts.is_empty());
    }
    #[test]
    fn meters_retarget_without_jumping() {
        use levels::Meter::Brightness;
        let mut h = hub();
        let now = Instant::now();
        h.indicate((Brightness, 20), (Brightness, 80), now);
        let Kind::Level(a) = h.frame().unwrap().card.kind else {
            panic!()
        };
        let midway = now + Duration::from_millis(50);
        assert!(a.fill(midway) > 0.2 && a.fill(midway) < 0.8);
        h.indicate((Brightness, 80), (Brightness, 45), midway);
        let Kind::Level(b) = h.frame().unwrap().card.kind else {
            panic!()
        };
        assert!((a.fill(midway) - b.fill(midway)).abs() < 1e-6);
        assert_eq!(a.opacity(midway), b.opacity(midway));
        let settled = midway + Duration::from_millis(200);
        assert!(!b.moving(settled));
        assert_eq!(b.fill(settled), 0.45);
        assert_eq!(b.opacity(settled), 1.);
        assert!(b.opacity(midway + Duration::from_millis(1450)) < 0.5);
        h.reduced_motion = true;
        let f = h.frame().unwrap();
        assert!(!f.changing_level());
        let mut image = f.render(None, 180, 36).unwrap();
        let stride = image.stride() as usize;
        let i = 36 * stride + 112 * 4;
        assert_eq!(&image.data().unwrap()[i..i + 4], &[255; 4]);
    }
    #[test]
    fn meters_replace_and_expire() {
        use levels::Meter;
        let mut h = hub();
        let now = Instant::now();
        h.alert(Kind::Connection, "iPhone".into(), "Connected".into());
        h.indicate((Meter::Volume(false), 60), (Meter::Volume(false), 128), now);
        let first = h.frame().unwrap();
        assert_eq!(first.card.progress, Some(100));
        assert!(!first.expanded);
        first.render(None, 180, 36).unwrap();
        h.config.anchor = 3;
        h.indicate((Meter::Brightness, 30), (Meter::Brightness, 36), now);
        let side = h.frame().unwrap();
        assert!(side.vertical);
        assert_eq!(side.card.id, first.card.id);
        assert_eq!(side.card.title, "36%");
        side.render(None, 38, 148).unwrap();
        assert!(matches!(
            h.choose(now + Duration::from_secs(2)).unwrap().0.kind,
            Kind::Connection
        ));
        h.indicate(
            (Meter::Volume(false), 70),
            (Meter::Volume(true), 70),
            Instant::now(),
        );
        let muted = h.frame().unwrap();
        assert_eq!(muted.card.progress, Some(0));
        h.action(muted.hit(10., 10.).unwrap());
        assert!(matches!(h.frame().unwrap().card.kind, Kind::Connection));
    }
    #[test]
    fn native_alpha_is_optional() {
        let mut h = hub();
        h.config.idle = 1;
        let middle = |frame: Frame| {
            let mut image = frame.render(None, 180, 36).unwrap();
            let stride = image.stride() as usize;
            let index = 18 * stride + 180 * 4;
            let data = image.data().unwrap();
            u32::from_ne_bytes(data[index..index + 4].try_into().unwrap())
        };
        // Both are opaque: nothing depends on the compositor blurring behind.
        let glass = middle(h.frame().unwrap());
        assert_eq!(glass >> 24, 255);
        h.config.translucent = false;
        let plain = middle(h.frame().unwrap());
        assert_eq!(plain >> 24, 255);
        assert_ne!(glass, plain);
    }
    #[test]
    fn separate_banners_keep_music_visible() {
        let mut h = hub();
        h.config.anchor = 2;
        h.config.separate = true;
        let event = Event {
            uid: 17,
            category: 0,
            flags: 0,
        };
        let b = Banner {
            event,
            title: "Example".into(),
            app: "Example".into(),
            detail: String::new(),
            accept: String::new(),
            decline: String::new(),
        };
        h.notice = Some(Frame::legacy(b).card);
        h.media = Some(Card {
            id: 3,
            kind: Kind::Music(true, [true; 3]),
            title: "Song".into(),
            detail: String::new(),
            progress: None,
        });
        let music = h.frame().unwrap();
        assert!(music.pulsing());
        let banner = h.banner(Some(&music)).unwrap();
        assert!(banner.legacy);
        assert!(banner.rect.x >= music.rect.w + music.rect.w / 2);
        assert_eq!(
            banner.hit(396., 22.),
            Some(Action::Notification(event, Choice::Hide))
        );
        h.reduced_motion = true;
        assert!(!h.frame().unwrap().pulsing());
        h.screens[0].full = true;
        assert!(h.banner(None).is_none());
        h.config.fullscreen = 2;
        if let Kind::Notification(b) = &mut h.notice.as_mut().unwrap().kind {
            b.event.category = CALL;
        }
        assert!(h.banner(None).is_none());
        assert!(matches!(
            h.frame().unwrap().card.kind,
            Kind::Notification(_)
        ));
    }
    #[test]
    fn artwork_updates_in_both_orientations_and_preserves_alpha() {
        let mut h = hub();
        h.reduced_motion = true;
        h.media = Some(Card {
            id: 9,
            kind: Kind::Music(true, [true; 3]),
            title: "Song".into(),
            detail: "Album".into(),
            progress: Some(56),
        });
        for (vertical, expanded, w, height) in [
            (true, false, 38, 148),
            (true, true, 208, 264),
            (false, false, 180, 36),
            (false, true, 424, 82),
        ] {
            let mut f = h.frame().unwrap();
            f.vertical = vertical;
            f.expanded = expanded;
            let render = |frame: &Frame| {
                let mut surface = frame.render_material(None, w, height, true).unwrap();
                surface.data().unwrap().to_vec()
            };
            let plain = render(&f);
            f.art = Some(std::sync::Arc::new(crate::media::Cover::synthetic([
                214, 30, 146,
            ])));
            assert_eq!(f.reveal(), 1.);
            let tinted = render(&f);
            assert_ne!(plain, tinted);
            assert_eq!(&tinted[..4], &[0; 4]);
            let mut neutral = crate::media::Cover::synthetic([214, 30, 146]);
            neutral.tint = None;
            f.art = Some(std::sync::Arc::new(neutral));
            let untinted = render(&f);
            assert_ne!(untinted, tinted);
            for (a, b) in tinted
                .as_chunks::<4>()
                .0
                .iter()
                .zip(untinted.as_chunks::<4>().0.iter())
            {
                assert_eq!(a[3], b[3]);
            }
        }
    }
    #[test]
    fn only_supported_commands() {
        let mut h = hub();
        h.media = Some(Card {
            id: 8,
            title: "Song".into(),
            detail: "Album".into(),
            kind: Kind::Music(true, [false, true, true]),
            progress: Some(32),
        });
        h.media_until = Some(h.deadline());
        let f = h.frame().unwrap();
        assert!(f.hit(305., 40.).is_none());
        assert_eq!(f.hit(347., 40.), Some(Action::Media(8, 1)));
        assert_eq!(f.hit(388., 40.), Some(Action::Media(8, 2)));
        h.config.anchor = 4;
        let side = h.frame().unwrap();
        assert_eq!(side.hit(104., 210.), Some(Action::Media(8, 1)));
        assert_eq!(side.hit(145., 210.), Some(Action::Media(8, 2)));
        h.action(Action::Toggle(8));
        let collapsed = h.frame().unwrap();
        assert!(collapsed.rect.h > collapsed.rect.w);
        assert_eq!(collapsed.hit(19., 45.), Some(Action::Toggle(8)));
        assert!(!h.frame().unwrap().expanded);
        h.screens[0].full = true;
        h.config.fullscreen = 2;
        assert!(h.frame().is_none());
    }
    #[test]
    fn saved_position_roundtrip() {
        let mut h = hub();
        h.config.place(&h.screens[0], 1910, 520);
        assert_eq!(h.config.anchor, 4);
        let json = serde_json::to_string(&h.config).unwrap();
        let restored: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(h.config, restored);
        assert_eq!(h.config.rect(&h.screens[0], false).x, 1920 - 38 - 8);
    }
    #[test]
    #[ignore = "displays a temporary positioning preview on Hyprland"]
    fn island_preview() {
        let mut h = hub();
        h.screens = layout::screens().expect("Hyprland IPC");
        h.config.fullscreen = 1;
        let overlay = crate::ancs::overlay::Overlay::start();
        h.preview = Some(h.deadline());
        for a in [1, 4, 4] {
            if h.config.anchor == 4 {
                h.expanded = Some((0, false));
            }
            h.config.anchor = a;
            let f = h.frame().unwrap();
            println!("Expected {} {:?}", f.output, f.rect);
            overlay.display.send(Some(f)).unwrap();
            std::thread::sleep(Duration::from_millis(1250));
        }
        overlay.display.send(None).unwrap();
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[test]
fn audit_alert_eviction() {
    let mut h = Hub::new();
    h.config.seconds = 8;
    for n in 1..=20 {
        h.alert(Kind::Battery, n.to_string(), String::new());
    }
    let (until, front) = h.alerts.front().unwrap();
    let left = until.saturating_duration_since(Instant::now());
    println!(
        "{} alerts left. Front number {}, deadline in {left:?}",
        h.alerts.len(),
        front.title
    );
    assert!(left <= Duration::from_secs(9));
}
#[test]
fn audit_battery_after_failed_scan() {
    let reading = |p| {
        Ok(vec![Device {
            kind: crate::backend::Kind::IPhone,
            name: "Simulated phone".into(),
            model: "Test".into(),
            os: None,
            battery: Some(p),
            charging: None,
        }])
    };
    devices(Source::Usb, &reading(93));
    devices(Source::Usb, &Err("Simulated failure".into()));
    devices(Source::Bluetooth, &reading(24));
    let reply = answer("phone battery").unwrap();
    println!("Answer after USB failure and fresh Bluetooth sample: {reply}");
    assert!(reply.contains("24%"));
}
