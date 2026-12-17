use super::*;
use crate::{
    bluetooth::{self, Objects},
    ui::*,
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
const DELAY: Duration = Duration::from_secs(30);
const LOCKER: &str = "/usr/bin/hyprlock";
const CONFIG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/desktop/lock.conf");

fn available() -> bool {
    use wayland_client::{
        Connection, Dispatch, QueueHandle, globals::registry_queue_init, protocol::wl_registry,
    };
    struct Check;
    impl Dispatch<wl_registry::WlRegistry, wayland_client::globals::GlobalListContents> for Check {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &wayland_client::globals::GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none()
        || ![LOCKER, CONFIG, "/etc/pam.d/hyprlock"]
            .iter()
            .all(|p| Path::new(p).is_file())
    {
        return false;
    }
    Connection::connect_to_env()
        .ok()
        .and_then(|c| registry_queue_init::<Check>(&c).ok())
        .is_some_and(|(g, _)| {
            g.contents()
                .clone_list()
                .iter()
                .any(|i| i.interface == "ext_session_lock_manager_v1")
        })
}
#[derive(Debug, PartialEq)]
enum Signal {
    Here(String),
    Away,
    Unknown,
}
fn observe(objects: &Objects, target: Option<&str>) -> Signal {
    let mut phones = Vec::new();
    for (path, interfaces) in objects {
        let Some(device) = interfaces.get("org.bluez.Device1") else {
            continue;
        };
        if device.get("Bonded").and_then(|v| v.get::<bool>()) != Some(true) {
            continue;
        }
        let Some(id) = device.get("Address").and_then(|v| v.str()) else {
            continue;
        };
        if target.is_some_and(|wanted| id != wanted) {
            continue;
        }
        let Some((prefix, _)) = path.as_str().rsplit_once('/') else {
            continue;
        };
        let powered = objects
            .iter()
            .find(|(k, _)| k.as_str() == prefix)
            .and_then(|(_, a)| a.get("org.bluez.Adapter1")?.get("Powered")?.get::<bool>());
        if powered != Some(true) {
            continue;
        }
        match device.get("Connected").and_then(|v| v.get::<bool>()) {
            Some(true)
                if target.is_some()
                    || bluetooth::connected_device(interfaces)
                        .is_some_and(|d| d.kind == crate::backend::Kind::IPhone) =>
            {
                phones.push(id.to_owned())
            }
            Some(false) if target == Some(id) => return Signal::Away,
            _ => {}
        }
    }
    if phones.len() == 1 {
        Signal::Here(phones.pop().unwrap())
    } else {
        Signal::Unknown
    }
}
fn sample(target: Option<String>) -> Signal {
    let Ok((_, reply)) = bluetooth::snapshot() else {
        return Signal::Unknown;
    };
    let Some((objects,)) = reply.get::<(Objects,)>() else {
        return Signal::Unknown;
    };
    observe(&objects, target.as_deref())
}
#[derive(Default)]
struct Guard {
    armed: bool,
    lost: Option<Instant>,
    previous: Option<Instant>,
}
impl Guard {
    fn check(&mut self, signal: &Signal, now: Instant) -> bool {
        if self
            .previous
            .replace(now)
            .is_some_and(|last| now.duration_since(last) > Duration::from_secs(8))
        {
            self.lost = None;
        }
        match signal {
            Signal::Here(_) => {
                self.armed = true;
                self.lost = None;
            }
            Signal::Unknown => self.lost = None,
            Signal::Away if self.armed => {
                let since = *self.lost.get_or_insert(now);
                if now.duration_since(since) >= DELAY {
                    *self = Self::default();
                    return true;
                }
            }
            _ => {}
        }
        false
    }
}
fn preference() -> Option<String> {
    crate::read("proximity").filter(|s| {
        s.len() == 17
            && s.split(':').count() == 6
            && s.split(':')
                .all(|x| x.len() == 2 && u8::from_str_radix(x, 16).is_ok())
    })
}
pub fn panel() -> gtk::Box {
    let body = crate::ui::panel();
    let header = section("Proximity lock");
    let toggle = gtk::Switch::new();
    toggle.set_active(preference().is_some());
    toggle.update_property(&[gtk::accessible::Property::Label("Proximity lock")]);
    header.append(&toggle);
    body.append(&header);
    body.append(&copy("Connect one bonded iPhone to enable. After 30 seconds of confirmed Bluetooth disconnection, Hyprlock locks this session. Unlock with your Linux password."));
    let status = copy("Off");
    body.append(&status);
    let epoch = Rc::new(Cell::new(0u64));
    let version = epoch.clone();
    let info = status.clone();
    toggle.connect_active_notify(move |s| {
        version.set(version.get() + 1);
        if !s.is_active() {
            info.set_text(if crate::save("proximity", "off") {
                "Off"
            } else {
                "Off for now. Couldn’t save this setting."
            });
        } else {
            info.set_text("Checking your iPhone and session locker…");
        }
    });
    glib::spawn_future_local(async move {
        let mut generation = 0;
        let mut target = preference();
        let mut guard = Guard::default();
        let mut child: Option<Child> = None;
        let mut checked = false;
        loop {
            glib::timeout_future(Duration::from_secs(2)).await;
            if generation != epoch.get() {
                generation = epoch.get();
                guard = Guard::default();
                target = None;
                checked = false;
            }
            if let Some(lock) = child.as_mut() {
                match lock.try_wait() {
                    Ok(None) => continue,
                    Ok(Some(s)) if s.success() => {
                        child = None;
                        guard = Guard::default();
                    }
                    _ => {
                        child = None;
                        toggle.set_active(false);
                        status.set_text("Hyprlock exited unexpectedly. Proximity lock is off.");
                        continue;
                    }
                }
            }
            if !toggle.is_active() {
                continue;
            }
            if target.is_some() && preference() != target {
                toggle.set_active(false);
                continue;
            }
            if !checked {
                checked = gio::spawn_blocking(available).await.unwrap_or(false);
                if generation != epoch.get() {
                    continue;
                }
                if !checked {
                    toggle.set_active(false);
                    status.set_text("Hyprlock or Wayland session lock is unavailable.");
                    continue;
                }
            }
            let wanted = target.clone();
            let signal = gio::spawn_blocking(move || sample(wanted))
                .await
                .unwrap_or(Signal::Unknown);
            if generation != epoch.get() {
                continue;
            }
            if target.is_none() {
                if let Signal::Here(id) = &signal
                    && crate::save("proximity", id)
                {
                    target = Some(id.clone());
                } else {
                    toggle.set_active(false);
                    status.set_text("Connect exactly one bonded iPhone and try again.");
                    continue;
                }
            }
            let now = Instant::now();
            if guard.check(&signal, now) {
                if preference() != target {
                    toggle.set_active(false);
                    continue;
                }
                match quiet(LOCKER)
                    .args(["--config", CONFIG, "--grace", "0", "--immediate-render"])
                    .spawn()
                {
                    Ok(p) => {
                        child = Some(p);
                        status.set_text("Lock requested.");
                    }
                    Err(_) => {
                        toggle.set_active(false);
                        status.set_text("Couldn’t start Hyprlock.");
                    }
                }
            } else if let Some(since) = guard.lost {
                status.set_text(&format!(
                    "Disconnected · Locking in {} seconds",
                    30 - now.duration_since(since).as_secs()
                ));
            } else {
                status.set_text(match signal {
                    Signal::Here(_) => "Armed · iPhone connected",
                    Signal::Unknown => "Bluetooth state unavailable · Countdown paused",
                    Signal::Away => "Waiting for the same iPhone to reconnect",
                });
            }
        }
    });
    body
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmed_disconnect_only() {
        let mut guard = Guard::default();
        let now = Instant::now();
        let mut tick = |s, t| guard.check(&s, now + Duration::from_secs(t));
        for t in 0..40 {
            assert!(!tick(Signal::Away, t));
        }
        assert!(!tick(Signal::Here("phone".into()), 40));
        for t in 41..60 {
            assert!(!tick(Signal::Away, t));
        }
        assert!(!tick(Signal::Unknown, 60));
        for t in 61..80 {
            assert!(!tick(Signal::Away, t));
        }
        assert!(!tick(Signal::Here("phone".into()), 80));
        for t in 81..100 {
            assert!(!tick(Signal::Away, t));
        }
        for t in 150..180 {
            assert!(!tick(Signal::Away, t));
        }
        assert!(tick(Signal::Away, 180));
        for t in 181..230 {
            assert!(!tick(Signal::Away, t));
        }
    }
    #[test]
    #[ignore = "read-only Hyprland protocol and BlueZ probe"]
    fn probe_lock() {
        assert!(available());
        println!(
            "Exactly one compatible iPhone connected: {}",
            matches!(sample(None), Signal::Here(_))
        );
    }
}
