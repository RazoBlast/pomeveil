//! Local CPU speech. Start the decoder before capture and hand it only the
//! selected range of the mono 16 kHz recording once the microphone has stopped.
use super::engine::{Job, root};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const MODEL: &str = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8";

pub fn installed() -> bool {
    let base = root();
    let model = base.join(MODEL);
    base.join("listen-aria").is_file()
        && base.join("silero_vad.onnx").is_file()
        && [
            "encoder.int8.onnx",
            "encoder.int8.weights",
            "decoder.int8.onnx",
            "joiner.int8.onnx",
            "tokens.txt",
        ]
        .iter()
        .all(|p| model.join(p).is_file())
}

pub struct Helper(pub Child);
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Helper {
    fn spawn(dir: &Path, mode: &str, output: &str) -> Option<Self> {
        if !installed() {
            return None;
        }
        let decode = mode == "decode";
        Command::new(root().join("listen-aria"))
            .current_dir(if decode { root().join(MODEL) } else { root() })
            .env("OMP_NUM_THREADS", if decode { "3" } else { "1" })
            .arg(mode)
            .arg(dir.join("mic.raw"))
            .stdin(if decode {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(File::create(dir.join(output)).ok()?)
            .stderr(Stdio::null())
            .spawn()
            .ok()
            .map(Self)
    }
    pub fn prepare(dir: &Path) -> Option<Self> {
        Self::spawn(dir, "decode", "transcript")
    }
    pub fn detector(dir: &Path, follow_up: bool) -> Option<Self> {
        Self::spawn(dir, if follow_up { "followup" } else { "listen" }, "span")
    }
    pub fn finish(mut self, dir: &Path, job: &Job) -> Option<String> {
        if job.cancelled() {
            return None;
        }
        let span = fs::read_to_string(dir.join("span")).unwrap_or_default();
        let span = if span.trim().is_empty() {
            "0 320000"
        } else {
            span.trim()
        };
        writeln!(self.0.stdin.take()?, "{span}").ok()?;
        let start = Instant::now();
        while !job.cancelled() && start.elapsed() < Duration::from_secs(8) {
            if let Some(status) = self.0.try_wait().ok()? {
                if !status.success() {
                    return None;
                }
                let text = fs::read_to_string(dir.join("transcript"))
                    .ok()?
                    .trim()
                    .to_owned();
                return (!text.is_empty() && !text.starts_with(['[', '('])).then_some(text);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }
}
