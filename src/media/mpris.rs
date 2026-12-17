use super::Track;
use gtk::{
    gio,
    glib::{self, Variant, variant::ObjectPath},
    prelude::*,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    rc::Rc,
};

const NAME: &str = "org.mpris.MediaPlayer2.pomeveil";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const ROOT: &str = "org.mpris.MediaPlayer2";
type Props = BTreeMap<String, Variant>;
type Request = (String, gio::DBusMethodInvocation);
const UNSUPPORTED: &str = "org.freedesktop.DBus.Error.NotSupported";

fn micros(t: f64) -> i64 {
    (t.max(0.) * 1_000_000.) as i64
}
fn position(t: &Track) -> i64 {
    micros(
        t.playback
            .as_ref()
            .map_or(0., |p| p.position().min(t.duration.unwrap_or(f64::MAX))),
    )
}
fn props(t: &Track, id: u64, art: Option<&str>) -> Props {
    let mut meta = Props::new();
    if !t.title.is_empty() || t.playing() {
        let path = ObjectPath::try_from(format!("/io/pomeveil/track/t{id}")).unwrap();
        meta.insert("mpris:trackid".into(), path.to_variant());
        meta.insert("xesam:title".into(), t.title.to_variant());
        if !t.artist.is_empty() {
            meta.insert("xesam:artist".into(), [&t.artist].to_variant());
        }
        if !t.album.is_empty() {
            meta.insert("xesam:album".into(), t.album.to_variant());
        }
        if let Some(seconds) = t.duration {
            meta.insert("mpris:length".into(), micros(seconds).to_variant());
        }
        if let Some(url) = art {
            meta.insert("mpris:artUrl".into(), url.to_variant());
        }
    }
    let status = if t.playing() {
        "Playing"
    } else if meta.is_empty() {
        "Stopped"
    } else {
        "Paused"
    };
    let has = |c| t.commands.contains(&c);
    let rate = t
        .playback
        .as_ref()
        .filter(|p| p.rate > 0.)
        .map_or(1., |p| p.rate);
    Props::from([
        ("Metadata".into(), meta.to_variant()),
        ("PlaybackStatus".into(), status.to_variant()),
        ("Rate".into(), rate.to_variant()),
        ("MinimumRate".into(), rate.to_variant()),
        ("MaximumRate".into(), rate.to_variant()),
        ("Volume".into(), t.volume.unwrap_or(1.).to_variant()),
        ("CanControl".into(), true.to_variant()),
        ("CanSeek".into(), false.to_variant()),
        ("CanGoNext".into(), has(3).to_variant()),
        ("CanGoPrevious".into(), has(4).to_variant()),
        ("CanPlay".into(), (has(0) || has(2)).to_variant()),
        ("CanPause".into(), (has(1) || has(2)).to_variant()),
    ])
}
fn command(t: &Track, name: &str) -> Result<Option<u8>, ()> {
    let code = match name {
        "Play" if t.playing() => return Ok(None),
        "Pause" if !t.playing() => return Ok(None),
        "Play" if t.commands.contains(&0) => 0,
        "Pause" if t.commands.contains(&1) => 1,
        "Play" | "Pause" if t.playback.is_some() => 2,
        "PlayPause" => t.toggle().ok_or(())?,
        "Next" => 3,
        "Previous" => 4,
        _ => return Err(()),
    };
    t.commands.contains(&code).then_some(Some(code)).ok_or(())
}
struct State {
    track: Track,
    id: u64,
    props: Props,
    queue: VecDeque<Request>,
}
pub(super) struct Service {
    conn: gio::DBusConnection,
    state: Rc<RefCell<State>>,
    ids: Vec<gio::RegistrationId>,
    owner: Option<gio::OwnerId>,
}
impl Drop for Service {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            gio::bus_unown_name(owner);
        }
        for id in self.ids.drain(..) {
            let _ = self.conn.unregister_object(id);
        }
        for (_, reply) in self.state.borrow_mut().queue.drain(..) {
            reply.return_dbus_error(
                "org.freedesktop.DBus.Error.Disconnected",
                "iPhone unavailable",
            );
        }
    }
}
impl Service {
    pub async fn open() -> Result<Self, glib::Error> {
        let conn = gio::bus_get_future(gio::BusType::Session).await?;
        let xml = gio::DBusNodeInfo::for_xml(include_str!("mpris.xml"))?;
        let state = Rc::new(RefCell::new(State {
            track: Track::default(),
            props: props(&Track::default(), 0, None),
            id: 0,
            queue: VecDeque::new(),
        }));
        let mut service = Self {
            conn,
            state,
            ids: vec![],
            owner: None,
        };
        for name in [ROOT, PLAYER] {
            let info = xml.lookup_interface(name).unwrap();
            let read = service.state.clone();
            let write = service.state.clone();
            let id = service
                .conn
                .register_object(PATH, &info)
                .property(move |_, _, _, _, key| {
                    let s = read.borrow();
                    match key {
                        "Identity" => "Pomeveil · iPhone".to_variant(),
                        "DesktopEntry" => "io.pomeveil.Desktop".to_variant(),
                        "SupportedUriSchemes" | "SupportedMimeTypes" => {
                            Vec::<String>::new().to_variant()
                        }
                        "CanRaise" => true.to_variant(),
                        "Position" => position(&s.track).to_variant(),
                        _ => s
                            .props
                            .get(key)
                            .cloned()
                            .unwrap_or_else(|| false.to_variant()),
                    }
                })
                .method_call(move |_, _, _, _, method, _, reply| {
                    if method == "Raise" {
                        if let Some(app) = gio::Application::default() {
                            app.activate();
                        }
                        reply.return_value(None);
                        return;
                    }
                    let mut s = write.borrow_mut();
                    match command(&s.track, method) {
                        Ok(None) => reply.return_value(None),
                        Ok(Some(_)) if s.queue.len() < 8 => {
                            s.queue.push_back((method.into(), reply))
                        }
                        Ok(_) => reply.return_dbus_error(
                            "org.freedesktop.DBus.Error.LimitsExceeded",
                            "Player busy",
                        ),
                        Err(()) => reply
                            .return_dbus_error(UNSUPPORTED, "Unavailable on this iPhone player"),
                    }
                })
                .build()?;
            service.ids.push(id);
        }
        service.owner = Some(gio::bus_own_name_on_connection(
            &service.conn,
            NAME,
            gio::BusNameOwnerFlags::DO_NOT_QUEUE,
            |_, _| {},
            |_, _| eprintln!("Pomeveil could not own the MPRIS name"),
        ));
        Ok(service)
    }
    pub fn publish(&self, t: &Track, art: Option<&str>) {
        let mut s = self.state.borrow_mut();
        let old = &s.track;
        let new_track = old.title != t.title || old.album != t.album || old.artist != t.artist;
        let jump = !new_track
            && old.playback.is_some()
            && t.playback.is_some()
            && position(old).abs_diff(position(t)) > 2_000_000;
        if new_track {
            s.id += 1;
        }
        let values = props(t, s.id, art);
        let mut changes = values.clone();
        changes.retain(|k, v| s.props.get(k) != Some(v));
        s.track = t.clone();
        s.props = values;
        drop(s);
        if !changes.is_empty() {
            let _ = self.conn.emit_signal(
                None,
                PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                Some(&(PLAYER, changes, Vec::<String>::new()).to_variant()),
            );
        }
        if jump {
            let _ = self.conn.emit_signal(
                None,
                PATH,
                PLAYER,
                "Seeked",
                Some(&(position(t),).to_variant()),
            );
        }
    }
    pub async fn dispatch(&self, link: &super::Transport, t: &Track) {
        let request = self.state.borrow_mut().queue.pop_front();
        if let Some((method, reply)) = request {
            match command(t, &method) {
                Ok(Some(cmd)) => {
                    if link.send(cmd).await {
                        reply.return_value(None)
                    } else {
                        reply.return_dbus_error(
                            "org.freedesktop.DBus.Error.Failed",
                            "iPhone did not confirm playback command",
                        )
                    }
                }
                Ok(None) => reply.return_value(None),
                Err(()) => reply.return_dbus_error(UNSUPPORTED, "Player changed"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_commands() {
        let mut track = Track {
            commands: vec![2, 3],
            ..Default::default()
        };
        track.update(b"\x00\x01\x001,1,1");
        assert_eq!(command(&track, "Play"), Ok(None));
        assert_eq!(command(&track, "Pause"), Ok(Some(2)));
        assert_eq!(command(&track, "Next"), Ok(Some(3)));
        assert!(command(&track, "Previous").is_err());
        assert!(command(&track, "Seek").is_err());
        track.update(b"\x00\x01\x000,0,3");
        assert_eq!(command(&track, "Pause"), Ok(None));
        assert_eq!(position(&track), 3_000_000);
        assert_eq!(
            props(&track, 7, None)["PlaybackStatus"].str(),
            Some("Stopped")
        );
        track.title = "Song".into();
        let fields = props(&track, 7, None);
        assert_eq!(fields["PlaybackStatus"].str(), Some("Paused"));
    }

    #[test]
    #[ignore = "requires an isolated dbus-run-session"]
    fn mpris_smoke() {
        let context = glib::MainContext::new();
        context.block_on(async {
            let service = Service::open().await.unwrap();
            let mut t = Track {
                title: "Test".into(),
                artist: "Artist".into(),
                duration: Some(100.),
                commands: vec![0, 1, 3],
                ..Track::default()
            };
            t.update(b"\x00\x01\x001,1,3");
            service.publish(&t, Some("https://example.org/cover"));
            let call = |interface: &str, name: &str, params: Option<Variant>| {
                service.conn.call_future(
                    Some(NAME),
                    PATH,
                    interface,
                    name,
                    params.as_ref(),
                    None,
                    gio::DBusCallFlags::NO_AUTO_START,
                    1500,
                )
            };
            let all = call(
                "org.freedesktop.DBus.Properties",
                "GetAll",
                Some((PLAYER,).to_variant()),
            )
            .await
            .unwrap();
            let props = all.child_get::<Props>(0);
            assert_eq!(props["PlaybackStatus"].str(), Some("Playing"));
            assert!(props["Position"].get::<i64>().unwrap() >= 3_000_000);
            let meta = props["Metadata"].get::<Props>().unwrap();
            assert_eq!(
                meta["mpris:artUrl"].str(),
                Some("https://example.org/cover")
            );
            assert_eq!(meta["xesam:artist"].type_().as_str(), "as");
            assert_eq!(meta["mpris:trackid"].type_().as_str(), "o");
            call(PLAYER, "Play", None).await.unwrap();
            assert!(call(PLAYER, "Previous", None).await.is_err());
            let queue = service.state.clone();
            let task = glib::spawn_future_local(async move {
                let mut received = false;
                for _ in 0..100 {
                    glib::timeout_future(std::time::Duration::from_millis(5)).await;
                    if let Some((name, reply)) = queue.borrow_mut().queue.pop_front() {
                        assert_eq!(name, "Next");
                        reply.return_value(None);
                        received = true;
                        break;
                    }
                }
                assert!(received);
            });
            call(PLAYER, "Next", None).await.unwrap();
            task.await.unwrap();
        })
    }
}
