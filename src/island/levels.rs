use super::{Card, Hub, Kind, with};
use gtk::{gio, glib, prelude::*};
use std::{
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Meter {
    Volume(bool),
    Brightness,
}

type Reading = (Meter, u16);

fn parse_volume(text: &str) -> Option<Reading> {
    let v = text
        .strip_prefix("Volume: ")?
        .split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()?;
    (v.is_finite() && v >= 0.).then(|| {
        (
            Meter::Volume(text.contains("[MUTED]")),
            (v * 100.).round() as u16,
        )
    })
}
fn volume() -> Option<Reading> {
    let out = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_volume(std::str::from_utf8(&out.stdout).ok()?)
}
fn brightness(dir: &Path) -> Option<Reading> {
    let value = |name: &str| {
        std::fs::read_to_string(dir.join(name))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()
    };
    let max = value("max_brightness")?;
    let n = value("brightness")?;
    (max > 0 && n <= max).then(|| {
        (
            Meter::Brightness,
            (100. * n as f64 / max as f64).round() as u16,
        )
    })
}
fn backlight() -> Option<PathBuf> {
    std::fs::read_dir("/sys/class/backlight")
        .ok()?
        .flatten()
        .map(|d| d.path())
        .find(|p| brightness(p).is_some())
}
const LIFETIME: Duration = Duration::from_millis(1500);
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Transition {
    pub meter: Meter,
    from: f64,
    to: f64,
    opened: Instant,
    changed: Instant,
}
fn fraction((meter, v): Reading) -> f64 {
    if meter == Meter::Volume(true) {
        0.
    } else {
        f64::from(v.min(100)) / 100.
    }
}
impl Transition {
    pub fn fill(self, now: Instant) -> f64 {
        let t = (now.saturating_duration_since(self.changed).as_secs_f64() / 0.135).min(1.);
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
    pub fn opacity(self, now: Instant) -> f64 {
        let age = now.saturating_duration_since(self.opened).as_secs_f64();
        let left = (self.changed + LIFETIME)
            .saturating_duration_since(now)
            .as_secs_f64();
        (age / 0.09).min(left / 0.14).min(1.)
    }
    pub fn moving(self, now: Instant) -> bool {
        now.saturating_duration_since(self.changed) < Duration::from_millis(140)
            || self.opacity(now) < 1.
    }
}
impl Hub {
    pub(super) fn indicate(&mut self, old: Reading, reading: Reading, now: Instant) {
        let (meter, percent) = reading;
        let mut transition = Transition {
            meter,
            from: fraction(old),
            to: fraction(reading),
            opened: now,
            changed: now,
        };
        let id = if let Some((until, c)) = &self.level
            && *until > now
            && let Kind::Level(last) = c.kind
        {
            transition.opened = last.opened;
            if matches!(last.meter, Meter::Brightness) == matches!(meter, Meter::Brightness) {
                transition.from = last.fill(now);
            }
            c.id
        } else {
            self.next()
        };
        let muted = meter == Meter::Volume(true);
        self.level = Some((
            now + LIFETIME,
            Card {
                id,
                kind: Kind::Level(transition),
                title: if muted {
                    "0%".into()
                } else {
                    format!("{percent}%")
                },
                detail: String::new(),
                progress: Some(if muted { 0 } else { percent.min(100) as u8 }),
            },
        ));
    }
}
fn update(prev: &mut Option<Reading>, value: Reading) -> bool {
    if let Some(old) = prev.replace(value)
        && old != value
    {
        with(|h| {
            if h.enabled() && h.config.levels {
                h.indicate(old, value, Instant::now())
            }
        });
        return true;
    }
    false
}
struct Watch(gio::Subprocess);
impl Drop for Watch {
    fn drop(&mut self) {
        if self.0.identifier().is_some() {
            self.0.force_exit();
        }
    }
}
fn subscribe() -> Option<Watch> {
    let launch = gio::SubprocessLauncher::new(
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    );
    launch.setenv("LC_ALL", "C", true);
    let process = launch
        .spawn(&["pactl".as_ref(), "subscribe".as_ref()])
        .ok()?;
    let lines = gio::DataInputStream::new(&process.stdout_pipe()?);
    let (dirty, mut reads) = tokio::sync::mpsc::channel(1);
    let _ = dirty.try_send(());
    glib::spawn_future_local(async move {
        let mut prev = None;
        while reads.recv().await.is_some() {
            if let Ok(Some(value)) = gio::spawn_blocking(volume).await {
                update(&mut prev, value);
            }
            glib::timeout_future(Duration::from_millis(15)).await;
        }
    });
    glib::spawn_future_local(async move {
        while let Ok(Some(line)) = lines.read_line_future(glib::Priority::DEFAULT).await {
            let event = String::from_utf8_lossy(&line);
            if event.contains(" on sink #") || event.contains(" on server #") {
                let _ = dirty.try_send(());
            }
        }
    });
    Some(Watch(process))
}
pub(super) fn start(panel: &gtk::Box) {
    let weak = panel.downgrade();
    let subscription = Rc::new(std::cell::RefCell::new(None::<Watch>));
    if let Some(app) = gio::Application::default() {
        let slot = subscription.clone();
        app.connect_shutdown(move |_| {
            slot.borrow_mut().take();
        });
    }
    glib::spawn_future_local(async move {
        let mut burst = Instant::now();
        let mut display = backlight();
        let mut prev = None;
        let mut retry = Instant::now();
        while weak.upgrade().is_some() {
            if !with(|h| h.enabled() && h.config.levels) {
                subscription.borrow_mut().take();
                with(|h| h.level = None);
                prev = None;
                retry = Instant::now();
                glib::timeout_future(Duration::from_millis(500)).await;
                continue;
            }
            if Instant::now() >= retry {
                if subscription
                    .borrow()
                    .as_ref()
                    .is_none_or(|w| w.0.identifier().is_none())
                {
                    *subscription.borrow_mut() = subscribe();
                }
                if display.is_none() {
                    display = backlight();
                }
                retry = Instant::now() + Duration::from_secs(5);
            }
            let path = display.clone();
            if let Some(dir) = path {
                if let Ok(Some(value)) = gio::spawn_blocking(move || brightness(&dir)).await {
                    if update(&mut prev, value) {
                        burst = Instant::now() + Duration::from_millis(600);
                    }
                } else {
                    display = None;
                }
            }
            let interval = if display.is_none() {
                500
            } else if Instant::now() < burst {
                20
            } else {
                75
            };
            glib::timeout_future(Duration::from_millis(interval)).await;
        }
        subscription.borrow_mut().take();
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels() {
        assert_eq!(
            parse_volume("Volume: 0.67 [MUTED]\n"),
            Some((Meter::Volume(true), 67))
        );
        assert_eq!(
            parse_volume("Volume: 1.22\n"),
            Some((Meter::Volume(false), 122))
        );
        assert_eq!(parse_volume("Volume: NaN"), None);
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("brightness"), "180\n").unwrap();
        std::fs::write(d.path().join("max_brightness"), "240\n").unwrap();
        assert_eq!(brightness(d.path()), Some((Meter::Brightness, 75)));
    }
    #[test]
    #[ignore = "read-only PipeWire and laptop backlight check"]
    fn probe_levels() {
        assert!(volume().is_some());
        assert!(backlight().is_some());
    }
}
