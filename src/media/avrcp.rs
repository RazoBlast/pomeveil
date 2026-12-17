use super::{Playback, Track};
use crate::{
    backend::Kind,
    bluetooth::{self, Objects, Properties},
};
use gtk::{gio, glib};
use std::{cell::Cell, rc::Rc, time::Instant};

const PLAYER: &str = "org.bluez.MediaPlayer1";
const CONTROL: &str = "org.bluez.MediaControl1";
const DEVICE: &str = "org.bluez.Device1";

fn selected(objects: &Objects) -> Option<(String, String, Track)> {
    let mut phones = objects.iter().filter(|(_, o)| {
        o.get(DEVICE)
            .and_then(|d| d.get("Bonded"))
            .and_then(|v| v.get::<bool>())
            == Some(true)
            && bluetooth::connected_device(o).is_some_and(|d| d.kind == Kind::IPhone)
    });
    let (phone, o) = phones.next()?;
    if phones.next().is_some() {
        return None;
    }
    let control = o.get(CONTROL)?;
    if !control.get("Connected")?.get::<bool>()? {
        return None;
    }
    let path = control.get("Player")?.get::<glib::variant::ObjectPath>()?;
    let player = objects.get(&path)?.get(PLAYER)?;
    if player.get("Device")?.str()? != phone.as_str() {
        return None;
    }
    Some((phone.to_string(), path.to_string(), parse(player)))
}

fn seconds(p: &Properties, key: &str) -> Option<f64> {
    p.get(key)?
        .get::<u32>()
        .filter(|n| *n != u32::MAX)
        .map(|n| f64::from(n) / 1000.)
}
fn parse(p: &Properties) -> Track {
    let mut track = Track {
        connected: true,
        app: "Bluetooth".into(),
        commands: vec![0, 1, 3, 4],
        ..Default::default()
    };
    let (state, rate) = match p.get("Status").and_then(glib::Variant::str) {
        Some("playing") => (1, 1.),
        Some("reverse-seek") => (2, -1.),
        Some("forward-seek") => (3, 1.),
        Some("paused") => (0, 0.),
        Some("stopped" | "error") => return track,
        _ => (0, 0.),
    };
    let position = seconds(p, "Position");
    track.playback = Some(Playback {
        state,
        rate,
        elapsed: position.unwrap_or_default(),
        at: Instant::now(),
    });
    if let Some(meta) = p.get("Track").and_then(|v| v.get::<Properties>()) {
        let text = |key: &str| {
            meta.get(key)
                .and_then(glib::Variant::str)
                .unwrap_or_default()
                .to_owned()
        };
        track.title = text("Title");
        track.artist = text("Artist");
        track.album = text("Album");
        track.duration = position
            .and_then(|_| seconds(&meta, "Duration"))
            .filter(|d| *d > 0.);
    }
    track
}

async fn snapshot() -> Option<(gio::DBusConnection, String, String, Track)> {
    gio::spawn_blocking(|| {
        let (bus, reply) = bluetooth::snapshot().ok()?;
        let (objects,) = reply.get::<(Objects,)>()?;
        let (phone, path, t) = selected(&objects)?;
        Some((bus, phone, path, t))
    })
    .await
    .ok()
    .flatten()
}

pub(super) struct Player {
    bus: gio::DBusConnection,
    phone: String,
    path: String,
    dirty: Rc<Cell<bool>>,
    _watch: Vec<gio::SignalSubscription>,
}
impl Player {
    pub async fn open() -> Option<Self> {
        let (bus, phone, path, _) = snapshot().await?;
        let dirty = Rc::new(Cell::new(true));
        let mut watch = Vec::new();
        for (object, interface) in [(&phone, DEVICE), (&phone, CONTROL), (&path, PLAYER)] {
            let changed = dirty.clone();
            watch.push(bus.subscribe_to_signal(
                Some("org.bluez"),
                Some("org.freedesktop.DBus.Properties"),
                Some("PropertiesChanged"),
                Some(object),
                Some(interface),
                gio::DBusSignalFlags::NONE,
                move |s| {
                    let fields = s.parameters.child_get::<Properties>(1);
                    if fields.keys().any(|k| {
                        matches!(
                            k.as_str(),
                            "Track" | "Status" | "Position" | "Player" | "Connected" | "Bonded"
                        )
                    }) || !s.parameters.child_get::<Vec<String>>(2).is_empty()
                    {
                        changed.set(true);
                    }
                },
            ));
        }
        Some(Self {
            bus,
            phone,
            path,
            dirty,
            _watch: watch,
        })
    }
    pub async fn poll(&self, t: &mut Track, check: bool) -> Option<bool> {
        if !self.dirty.replace(false) && !check {
            return Some(false);
        }
        let (_, phone, path, track) = snapshot().await?;
        if phone != self.phone || path != self.path {
            return None;
        }
        *t = track;
        Some(true)
    }
    pub async fn send(&self, cmd: u8) -> bool {
        let Some(method) = method(cmd) else {
            return false;
        };
        self.bus
            .call_future(
                Some("org.bluez"),
                &self.path,
                PLAYER,
                method,
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                3000,
            )
            .await
            .is_ok()
    }
}
fn method(cmd: u8) -> Option<&'static str> {
    match cmd {
        0 => Some("Play"),
        1 => Some("Pause"),
        3 => Some("Next"),
        4 => Some("Previous"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glib::variant::{ObjectPath, ToVariant};
    fn example() -> Properties {
        let meta = Properties::from([
            ("Title".into(), "Round Around".to_variant()),
            ("Artist".into(), "HXI, NATEKI".to_variant()),
            ("Duration".into(), 150500u32.to_variant()),
        ]);
        Properties::from([
            ("Status".into(), "playing".to_variant()),
            ("Position".into(), 12345u32.to_variant()),
            ("Track".into(), meta.to_variant()),
        ])
    }
    #[test]
    fn tracks_changes_and_playback_units() {
        let mut p = example();
        let track = parse(&p);
        assert!(track.playing());
        assert_eq!(track.title, "Round Around");
        assert_eq!(track.artist, "HXI, NATEKI");
        assert_eq!(track.duration, Some(150.5));
        assert_eq!(track.playback.as_ref().unwrap().elapsed, 12.345);
        assert_eq!(track.toggle().and_then(method), Some("Pause"));
        p.insert("Status".into(), "paused".to_variant());
        p.insert(
            "Track".into(),
            Properties::from([("Title".into(), "Second".to_variant())]).to_variant(),
        );
        let track = parse(&p);
        assert_eq!(track.title, "Second");
        assert!(track.artist.is_empty() && track.duration.is_none());
        assert_eq!(track.toggle().and_then(method), Some("Play"));
        p.insert("Status".into(), "stopped".to_variant());
        assert!(parse(&p).title.is_empty());
        assert_eq!(method(3), Some("Next"));
        assert_eq!(method(4), Some("Previous"));
        assert_eq!(method(2), None);
    }
    #[test]
    fn only_active_player_on_bonded_phone() {
        let phone = ObjectPath::try_from("/org/bluez/hci0/dev_01").unwrap();
        let player = ObjectPath::try_from("/org/bluez/hci0/dev_01/player0").unwrap();
        let dev = Properties::from([
            ("Alias".into(), "iPhone".to_variant()),
            ("Bonded".into(), true.to_variant()),
            ("Connected".into(), true.to_variant()),
        ]);
        let ctl = Properties::from([
            ("Player".into(), player.to_variant()),
            ("Connected".into(), true.to_variant()),
        ]);
        let mut props = example();
        props.insert("Device".into(), phone.to_variant());
        let mut objects = Objects::from([
            (
                phone.clone(),
                [(DEVICE.into(), dev), (CONTROL.into(), ctl)].into(),
            ),
            (player.clone(), [(PLAYER.into(), props)].into()),
        ]);
        assert!(selected(&objects).is_some());
        objects
            .get_mut(&phone)
            .unwrap()
            .get_mut(DEVICE)
            .unwrap()
            .insert("Bonded".into(), false.to_variant());
        assert!(selected(&objects).is_none());
        objects
            .get_mut(&phone)
            .unwrap()
            .get_mut(DEVICE)
            .unwrap()
            .insert("Bonded".into(), true.to_variant());
        objects
            .get_mut(&player)
            .unwrap()
            .get_mut(PLAYER)
            .unwrap()
            .insert(
                "Device".into(),
                ObjectPath::try_from("/other").unwrap().to_variant(),
            );
        assert!(selected(&objects).is_none());
    }
    #[test]
    #[ignore = "reads the active Bluetooth Classic player without controlling playback"]
    fn live_classic() {
        glib::MainContext::new().block_on(async {
            let p = Player::open().await.expect("No active Bluetooth player");
            let mut track = Track::default();
            assert_eq!(p.poll(&mut track, false).await, Some(true));
            assert!(track.connected && !track.title.is_empty() && !track.artist.is_empty());
            println!(
                "Title and artist received. Playing={}, timeline={}",
                track.playing(),
                track.duration.is_some()
            );
        })
    }
}
