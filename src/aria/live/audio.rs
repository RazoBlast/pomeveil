//! Microphone ownership is scoped to the live mic toggle. The echo canceller
//! connects only Aria's playback to its capture reference, never the desktop mix.
use super::super::{
    engine::{self, Result},
    fast,
};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq)]
pub(super) enum Event {
    Meter(u32),
    Open,
    Ready,
    Onset(u32),
    Partial(u32, String),
    Endpoint(u32),
    Final(u32, String),
}
impl Event {
    fn parse(line: &str) -> Option<Self> {
        let mut parts = line.splitn(3, ' ');
        let kind = parts.next()?;
        let n = parts.next()?.parse().ok()?;
        let value = parts.next().unwrap_or("").trim();
        if value.len() > 4000 || value.contains('\0') {
            return None;
        }
        Some(match kind {
            "M" => Self::Open,
            "R" => Self::Ready,
            "L" => Self::Meter(n),
            "S" => Self::Onset(n),
            "E" => Self::Endpoint(n),
            "P" => Self::Partial(n, value.into()),
            "F" => Self::Final(n, value.into()),
            _ => return None,
        })
    }
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Echo {
    process: Process,
    source: String,
    sink: String,
}
impl Echo {
    fn start() -> Option<Self> {
        static SERIAL: AtomicU64 = AtomicU64::new(1);
        let name = format!(
            "aria-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        );
        let source = format!("{name}-mic");
        let sink = format!("{name}-voice");
        let mut process = Process(
            Command::new("pw-cli")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()?,
        );
        let command = format!(
            "load-module libpipewire-module-echo-cancel {{ audio.channels = 1 audio.position = [ MONO ] node.latency = 480/48000 capture.props = {{ node.name = {name}-input }} playback.props = {{ node.name = {name}-output }} source.props = {{ node.name = {source} node.description = \"Aria Live mic\" priority.session = 1 }} sink.props = {{ node.name = {sink} node.description = \"Aria Live voice\" priority.session = 1 }} }}"
        );
        writeln!(process.0.stdin.as_mut()?, "{command}").ok()?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(800) {
            std::thread::sleep(Duration::from_millis(35));
            if process.0.try_wait().ok()?.is_some() {
                return None;
            }
            let out = Command::new("timeout")
                .args(["0.3", "pw-cli", "ls", "Node"])
                .output()
                .ok()?;
            let list = String::from_utf8_lossy(&out.stdout);
            if list.contains(&source) && list.contains(&sink) {
                return Some(Self {
                    process,
                    source,
                    sink,
                });
            }
        }
        None
    }
}
pub(super) struct Input {
    mic: Process,
    decoder: Process,
    echo: Option<Echo>,
    pub events: Receiver<Event>,
}
impl Input {
    pub fn start(source: crate::share::mic::Capture) -> Result<Self> {
        if !fast::installed() || !engine::root().join("live-audio").is_file() {
            return Err("Run python3 setup-live.py --audio for live speech.");
        }
        use crate::share::mic::Capture;
        let target = match source {
            Capture::Phone(cmd) => return Self::pipe(cmd, None),
            Capture::Local(target) => target,
        };
        let echo = if target.is_none() {
            Echo::start()
        } else {
            None
        };
        let mut record = Command::new("pw-record");
        record.stdin(Stdio::null());
        if let Some(name) = target {
            record.arg(format!("--target={name}"));
        }
        if let Some(ref device) = echo {
            record.arg(format!("--target={}", device.source));
        }
        record.args([
            "--raw",
            "--rate=16000",
            "--channels=1",
            "--format=s16",
            "--latency=25ms",
            "--media-role=Communication",
            "-",
        ]);
        Self::pipe(record, echo)
    }
    fn pipe(mut record: Command, echo: Option<Echo>) -> Result<Self> {
        let mut mic = Process(
            record
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Microphone unavailable.")?,
        );
        let mut decoder = Process(
            Command::new(engine::root().join("live-audio"))
                .current_dir(engine::root())
                .env("OMP_NUM_THREADS", "3")
                .stdin(mic.0.stdout.take().unwrap())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Live speech recognition unavailable.")?,
        );
        let pipe = decoder.0.stdout.take().unwrap();
        let (tx, events) = mpsc::sync_channel(80);
        std::thread::spawn(move || {
            for line in BufReader::new(pipe)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if let Some(event) = Event::parse(&line)
                    && tx.send(event).is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            mic,
            decoder,
            echo,
            events,
        })
    }
    pub fn sink(&self) -> Option<String> {
        self.echo.as_ref().map(|e| e.sink.clone())
    }
    pub fn alive(&mut self) -> bool {
        let alive = |p: &mut Process| matches!(p.0.try_wait(), Ok(None));
        alive(&mut self.mic)
            && alive(&mut self.decoder)
            && self.echo.as_mut().is_none_or(|e| alive(&mut e.process))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_phrases_are_separate() {
        assert_eq!(
            Event::parse("P 4 Open File"),
            Some(Event::Partial(4, "Open File".into()))
        );
        assert_eq!(
            Event::parse("F 4 Open Firefox."),
            Some(Event::Final(4, "Open Firefox.".into()))
        );
        assert_eq!(Event::parse("F 4 "), Some(Event::Final(4, String::new())));
        assert_eq!(Event::parse("F 2 a\0b"), None);
        assert_eq!(Event::parse("Open Firefox"), None);
    }
    #[test]
    #[ignore = "uses synthetic speech and local CPU speech models, no microphone"]
    fn phone_speech() {
        let (command, play) = crate::share::mic::synthetic_phone("Open Firefox.");
        let input = Input::start(crate::share::mic::Capture::Phone(command)).unwrap();
        play();
        let mut heard = false;
        while let Ok(event) = input.events.recv_timeout(Duration::from_secs(5)) {
            if let Event::Final(_, text) = event {
                assert!(text.to_lowercase().contains("firefox"), "{text}");
                heard = true;
                break;
            }
        }
        assert!(heard);
    }
    #[test]
    #[ignore = "needs local live-audio and Kokoro, no microphone"]
    fn continuous() {
        let dir = tempfile::tempdir().unwrap();
        engine::Job::default()
            .synthesize(dir.path(), "Open Firefox.")
            .unwrap();
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-nostdin", "-re", "-stream_loop", "1", "-i"])
            .arg(dir.path().join("speech.wav"))
            .args([
                "-ar",
                "16000",
                "-af",
                "adelay=750:all=1,apad=pad_dur=1",
                "-ac",
                "1",
                "-f",
                "s16le",
                "-",
            ]);
        let input = Input::pipe(cmd, None).unwrap();
        let mut partial = false;
        let mut completed = 0;
        while let Ok(v) = input.events.recv_timeout(Duration::from_secs(4)) {
            match v {
                Event::Partial(..) => partial = true,
                Event::Final(_, text) => {
                    assert!(text.to_lowercase().contains("firefox"), "{text}");
                    completed += 1;
                }
                _ => (),
            }
        }
        assert!(partial);
        assert!(completed > 0);
    }
}
