use super::{STATE, engine};
use gtk::{gio, glib, prelude::*};
use std::{
    cell::RefCell,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Listener {
    microphone: Child,
    detector: Child,
}
impl Drop for Listener {
    fn drop(&mut self) {
        for process in [&mut self.microphone, &mut self.detector] {
            let _ = process.kill();
            let _ = process.wait();
        }
    }
}
impl Listener {
    fn start() -> std::io::Result<Self> {
        use crate::share::mic::{Capture, capture};
        let mut record = Command::new("pw-record");
        record.stdin(Stdio::null());
        match capture().map_err(std::io::Error::other)? {
            Capture::Phone(cmd) => return Self::pipe(cmd),
            Capture::Local(Some(name)) => {
                record.arg(format!("--target={name}"));
            }
            Capture::Local(None) => {}
        }
        record.args([
            "--raw",
            "--rate=16000",
            "--channels=1",
            "--format=s16",
            "--latency=40ms",
            "-",
        ]);
        Self::pipe(record)
    }
    fn pipe(mut source: Command) -> std::io::Result<Self> {
        let mut microphone = source
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let detector = Command::new(engine::root().join("wake-aria"))
            .current_dir(engine::root())
            .stdin(microphone.stdout.take().unwrap())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env("OMP_NUM_THREADS", "1")
            .spawn();
        match detector {
            Ok(detector) => Ok(Self {
                microphone,
                detector,
            }),
            Err(e) => {
                let _ = microphone.kill();
                let _ = microphone.wait();
                Err(e)
            }
        }
    }
}

thread_local! {static LISTENER:RefCell<Option<Listener>>=const{RefCell::new(None)};}
pub fn pause() {
    LISTENER.with_borrow_mut(|l| {
        l.take();
    });
}

pub(super) async fn verified() -> bool {
    gio::spawn_blocking(unlocked).await.unwrap_or(false)
}
pub(super) fn unlocked() -> bool {
    let session = std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "auto".into());
    let Ok(info) = Command::new("timeout")
        .args(["-k", "0.2", "0.7", "loginctl"])
        .args([
            "show-session",
            "-p",
            "Active",
            "-p",
            "LockedHint",
            "--",
            &session,
        ])
        .output()
    else {
        return false;
    };
    let properties = String::from_utf8_lossy(&info.stdout);
    info.status.success()
        && ["Active=yes", "LockedHint=no"]
            .iter()
            .all(|p| properties.lines().any(|line| line == *p))
        && Command::new("timeout")
            .args(["-k", "0.2", "0.7", "pgrep"])
            .args(["-x", "hyprlock|swaylock"])
            .output()
            .is_ok_and(|r| r.status.code() == Some(1))
}
fn available() -> bool {
    !crate::share::mic::waiting()
        && !super::live::active()
        && STATE.with_borrow(|s| {
            s.enabled
                && s.wake
                && (s.full || crate::island::enabled())
                && !s.display.as_ref().is_some_and(|d| d.busy)
                && engine::ready(s.model)
        })
}
pub fn settings(controls: &gtk::Box) {
    let toggle = super::toggle(controls, "Hey Aria · CPU", "aria-wake", false, |s, on| {
        s.wake = on
    });
    controls.append(&crate::ui::copy("Zipformer 3.3M uses one CPU thread and the microphone while idle, including in the tray. Say “Hey Aria”, wait for Listening, then speak. Try AR-ee-uh, AIR-uh, EYE-ruh, AY-ruh or AH-ee-ruh. Anyone nearby can trigger commands."));
    let status = crate::ui::copy("");
    controls.append(&status);
    toggle
        .bind_property("active", &status, "visible")
        .sync_create()
        .build();
    let weak = controls.downgrade();
    glib::spawn_future_local(async move {
        let mut next_check = Instant::now();
        let mut allowed = false;
        let mut retry = Instant::now();
        loop {
            glib::timeout_future(Duration::from_millis(100)).await;
            if weak.upgrade().is_none() {
                pause();
                break;
            }
            if !toggle.is_active() || !super::enabled() {
                pause();
                next_check = Instant::now();
                continue;
            }
            if !available() {
                pause();
                status.set_text(if crate::share::mic::waiting() {
                    "Paused · waiting for iPhone audio."
                } else {
                    "Paused · Aria must be ready with Dynamic Island or fullscreen enabled."
                });
                retry = Instant::now() + Duration::from_millis(500);
                continue;
            }
            if Instant::now() >= next_check {
                allowed = gio::spawn_blocking(unlocked).await.unwrap_or(false);
                next_check = Instant::now() + Duration::from_secs(2);
                if !available() {
                    continue;
                }
            }
            if !allowed {
                pause();
                status.set_text("Paused · session locked, inactive or unavailable.");
                continue;
            }
            if Instant::now() < retry {
                continue;
            }
            let result = LISTENER.with_borrow_mut(|slot| {
                if slot.is_none() {
                    *slot = Some(Listener::start()?);
                }
                slot.as_mut().unwrap().detector.try_wait()
            });
            match result {
                Ok(None) => {
                    if status.text() != "Listening for “Hey Aria” on CPU" {
                        status.set_text("Listening for “Hey Aria” on CPU");
                    }
                }
                Ok(Some(code)) if code.success() => {
                    pause();
                    if verified().await && available() && !super::live::invoke(false) {
                        super::start(String::new());
                    }
                    next_check = Instant::now();
                }
                _ => {
                    pause();
                    status.set_text("Wake listener unavailable. Check PipeWire and rerun setup-aria.py. Retrying in 10 seconds.");
                    retry = Instant::now() + Duration::from_secs(10);
                }
            }
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "uses local CPU wake model with synthetic speech, no microphone"]
    fn phone_wake() {
        let (command, play) = crate::share::mic::synthetic_phone("Hey Aria");
        let mut listener = Listener::pipe(command).unwrap();
        play();
        assert!(listener.detector.wait().unwrap().success());
    }
    #[test]
    #[ignore = "requires installed CPU wake model and Kokoro"]
    fn synthetic_wake() {
        for (phrase, expected) in [
            ("Hey Aria", true),
            ("Open Firefox", false),
            ("Hey Aaron", false),
            ("Hey Aurora", false),
            ("Hey Arya", true),
            ("Hey Air uh", true),
            ("Hey Eye ruh", true),
            ("Hey Ay ruh", true),
            ("Hey Ah ee ruh", true),
            ("Hey there", false),
            ("Hey Sam", false),
            ("Hey Lucy", false),
            ("Aria", false),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            engine::Job::default()
                .synthesize(tmp.path(), phrase)
                .unwrap();
            let mut source = Command::new("ffmpeg");
            source
                .args(["-nostdin", "-i"])
                .arg(tmp.path().join("speech.wav"))
                .args([
                    "-af",
                    "adelay=500:all=1,apad=pad_dur=1",
                    "-ar",
                    "16000",
                    "-f",
                    "s16le",
                    "-",
                ]);
            let mut listener = Listener::pipe(source).unwrap();
            assert_eq!(
                listener.detector.wait().unwrap().code(),
                Some(if expected { 0 } else { 2 }),
                "{phrase}"
            );
        }
    }
    #[test]
    #[ignore = "requires desktop session"]
    fn check_session() {
        assert!(unlocked());
    }
}
