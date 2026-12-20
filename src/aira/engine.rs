use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const SIZES: [&str; 3] = ["0.6B", "1.7B", "4B"];
const CAPTURE_SAMPLES: u64 = 16000 * 20;

// pw-record 1.6 exits with code 1 at the sample limit, even for a complete capture.
fn capture_complete(status: ExitStatus, bytes: u64) -> bool {
    status.success() || (status.code() == Some(1) && bytes == CAPTURE_SAMPLES * 2)
}

const SHERPA: &str = "sherpa-onnx-v1.12.20-linux-x64-shared/bin/sherpa-onnx-offline";
pub fn root() -> PathBuf {
    std::env::var_os("POMEVEIL_AIRA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(".aira"))
}
fn model(i: usize) -> String {
    format!("Qwen3-{}-Q4_K_M.gguf", SIZES[i])
}
pub fn gpu_installed() -> bool {
    root().join("llama-vulkan").is_file()
}
pub fn recognizer() -> Option<&'static str> {
    ["distil-large-v3.5", "small.en", "tiny.en"]
        .into_iter()
        .find(|name| {
            let base = root().join(format!("sherpa-onnx-whisper-{name}"));
            ["encoder.int8.onnx", "decoder.int8.onnx", "tokens.txt"]
                .iter()
                .all(|suffix| base.join(format!("{name}-{suffix}")).is_file())
        })
}
pub fn ready(i: usize) -> bool {
    let root = root();
    [
        "llama-cli",
        SHERPA,
        "voice",
        "kokoro-en-v0_19/model.onnx",
        &model(i),
    ]
    .iter()
    .all(|name| root.join(name).is_file())
        && recognizer().is_some()
}
#[derive(Clone, Default)]
pub struct Job {
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}
impl Job {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    fn run(&self, cmd: &mut Command, why: &'static str, done: impl FnMut() -> bool) -> Result<()> {
        self.run_checked(cmd, why, done, |status| status.success())
    }
    fn run_checked(
        &self,
        cmd: &mut Command,
        why: &'static str,
        mut done: impl FnMut() -> bool,
        success: impl Fn(ExitStatus) -> bool,
    ) -> Result<()> {
        {
            let mut slot = self.child.lock().unwrap();
            if self.cancelled() {
                return Err("Cancelled");
            }
            *slot = Some(
                cmd.current_dir(root())
                    .env("OMP_NUM_THREADS", "4")
                    .spawn()
                    .map_err(|_| why)?,
            );
        }
        let start = Instant::now();
        loop {
            let mut slot = self.child.lock().unwrap();
            let child = slot.as_mut().unwrap();
            match child.try_wait() {
                Ok(Some(status)) => {
                    slot.take();
                    return success(status).then_some(()).ok_or(why);
                }
                Ok(None) if !self.cancelled() && start.elapsed() < Duration::from_secs(60) => {
                    if !done() {
                        drop(slot);
                        std::thread::sleep(Duration::from_millis(35));
                        continue;
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    slot.take();
                    return Ok(());
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    slot.take();
                    return Err(why);
                }
            }
        }
    }
    pub fn record(&self, dir: &Path) -> Result<()> {
        let raw = dir.join("mic.raw");
        let mut cmd = quiet("pw-record");
        cmd.args([
            "--raw",
            "--rate=16000",
            "--channels=1",
            "--format=s16",
            "--latency=30ms",
            &format!("--sample-count={CAPTURE_SAMPLES}"),
            "-",
        ])
        .stdout(output(&raw)?);
        let file = File::open(&raw).map_err(|_| "Audio unavailable")?;
        let mut gate = SpeechGate::default();
        let started = Instant::now();
        self.run_checked(
            &mut cmd,
            "Check your PipeWire microphone.",
            || {
                gate.read_frames(&file);
                gate.complete()
                    || started.elapsed() >= Duration::from_secs(21)
                    || (gate.levels.is_empty() && started.elapsed() >= Duration::from_secs(2))
            },
            |status| capture_complete(status, file.metadata().map_or(0, |m| m.len())),
        )?;
        gate.read_frames(&file);
        if gate.levels.is_empty() {
            return Err("PipeWire sent no audio. Check the default input.");
        }
        if gate.levels.iter().all(|v| *v < 3) {
            return Err("The microphone is silent. Check input mute.");
        }
        if gate.voiced < 6 {
            return Err("I didn’t hear clear speech. Try again.");
        }
        let mut ff = quiet("ffmpeg");
        ff.args(["-nostdin", "-f", "s16le", "-ar", "16000", "-ac", "1", "-i"])
            .arg(raw)
            .args(["-af", "highpass=f=75"])
            .arg(dir.join("mic.wav"));
        self.run(&mut ff, "Couldn’t convert microphone audio.", || false)
    }
    pub fn transcribe(&self, dir: &Path) -> Result<String> {
        let name = recognizer().ok_or("Install Whisper through setup-aira.py.")?;
        let text = self.decode(dir, name)?;
        if name == "distil-large-v3.5" {
            let words = text.split_whitespace().collect::<Vec<_>>();
            if words.len() >= 4
                && words.len().is_multiple_of(2)
                && words[..words.len() / 2] == words[words.len() / 2..]
            {
                if root()
                    .join("sherpa-onnx-whisper-small.en/small.en-encoder.int8.onnx")
                    .is_file()
                {
                    return self.decode(dir, "small.en");
                }
                return self.decode_long(dir, name, 1500);
            }
        }
        Ok(text)
    }
    fn decode(&self, dir: &Path, name: &str) -> Result<String> {
        // Short Distil-Whisper clips can loop without enough trailing context.
        let padding = if name == "distil-large-v3.5" {
            let frames = dir
                .join("mic.wav")
                .metadata()
                .map_err(|_| "Audio unavailable")?
                .len()
                / 320;
            1200_u64.saturating_sub(frames).max(300)
        } else {
            50
        };
        self.decode_long(dir, name, padding)
    }
    fn decode_long(&self, dir: &Path, name: &str, padding: u64) -> Result<String> {
        let mut cmd = quiet(root().join(SHERPA));
        let result = dir.join("words");
        let base = format!("sherpa-onnx-whisper-{name}/{name}");
        cmd.args([
            "--num-threads=3",
            "--model-type=whisper",
            "--whisper-language=en",
            &format!("--whisper-tail-paddings={padding}"),
            &format!("--whisper-encoder={base}-encoder.int8.onnx"),
            &format!("--whisper-decoder={base}-decoder.int8.onnx"),
            &format!("--tokens={base}-tokens.txt"),
        ])
        .arg(dir.join("mic.wav"))
        .stderr(output(&result)?);
        self.run(&mut cmd, "Whisper couldn’t read the recording.", || false)?;
        fs::read_to_string(result)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find_map(|v| v["text"].as_str().map(|s| s.trim().to_owned()))
            .filter(|s| !s.is_empty() && !s.starts_with(['[', '(']))
            .ok_or("I didn’t catch that. Try again.")
    }
    pub fn answer(&self, dir: &Path, question: &str, i: usize, gpu: bool) -> Result<String> {
        self.generate(dir, question, i, gpu, false)
    }
    pub fn generate(
        &self,
        dir: &Path,
        question: &str,
        i: usize,
        gpu: bool,
        draft: bool,
    ) -> Result<String> {
        let prompt = dir.join("request");
        let question = question.replace("<|", "").replace("|>", "");
        let system = if draft {
            "Write only the requested draft in plain text, under 140 words. No introduction or commentary. You cannot send messages."
        } else {
            "You are Aira, a local assistant. Give one concise, direct answer under 40 words, plain text. You have no tools. Never claim to perform actions or know personal information."
        };
        fs::write(&prompt,format!("<|im_start|>system\n{system}<|im_end|>\n<|im_start|>user\n{question} /no_think<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n")).map_err(|_|"Couldn’t prepare the question.")?;
        let result = dir.join("reply");
        let mut cmd = quiet(root().join(if gpu { "llama-vulkan" } else { "llama-cli" }));
        let log = dir.join("compute");
        if gpu {
            if !gpu_installed() {
                return Err("GPU runtime missing. See Settings → Aira.");
            }
            cmd.args(["--device", "Vulkan0", "-ngl", "99"])
                .stderr(output(&log)?);
        }
        cmd.args([
            "-m",
            &model(i),
            "-t",
            "4",
            "--no-display-prompt",
            "--no-conversation",
            "-c",
            "2048",
            "-n",
            if draft { "320" } else { "100" },
            "--temp",
            "0.6",
            "-f",
        ])
        .arg(prompt)
        .stdout(output(&result)?);
        self.run(
            &mut cmd,
            if gpu {
                "GPU unavailable or out of memory. Choose a smaller model or turn off GPU compute."
            } else {
                "Couldn’t run the model. Try a smaller size."
            },
            || false,
        )?;
        if gpu
            && !fs::read_to_string(log)
                .unwrap_or_default()
                .lines()
                .any(|line| {
                    line.split_once("offloaded ")
                        .and_then(|(_, v)| v.split_once('/'))
                        .is_some_and(|(layers, rest)| {
                            layers.parse::<u32>().is_ok_and(|n| n > 0)
                                && rest.contains("layers to GPU")
                        })
                })
        {
            return Err("GPU offload unavailable. Turn off GPU compute to use the CPU.");
        }
        let raw = fs::read_to_string(result).unwrap_or_default();
        let reply = raw
            .rsplit("</think>")
            .next()
            .unwrap_or("")
            .split("[end of text]")
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        if reply.is_empty() || reply.starts_with("<think>") {
            return Err("No answer returned. Try rephrasing.");
        }
        Ok(reply)
    }
    #[cfg(test)]
    pub fn synthesize(&self, dir: &Path, text: &str) -> Result<()> {
        let mut input = tempfile::tempfile_in(dir).map_err(|_| "Can’t prepare voice.")?;
        use std::io::Seek;
        writeln!(
            input,
            "{}",
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        )
        .and_then(|_| input.rewind())
        .map_err(|_| "Can’t prepare voice.")?;
        let mut cmd = quiet(root().join("voice"));
        cmd.arg(dir.join("speech.wav")).stdin(input);
        self.run(&mut cmd, "Kokoro voice unavailable.", || false)
    }
}

pub struct Voice(Child);
impl Voice {
    pub fn prepare() -> Result<Self> {
        quiet(root().join("voice"))
            .current_dir(root())
            .env("OMP_NUM_THREADS", "3")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map(Self)
            .map_err(|_| "Kokoro unavailable")
    }
    fn submit(&mut self, text: &str) -> Result<std::process::ChildStdout> {
        let mut input = self.0.stdin.take().ok_or("Voice unavailable")?;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut start = 0;
        for (i, part) in text.match_indices(['.', '!', '?', ';', ',']) {
            let end = i + part.len();
            if !text[end..].starts_with(' ') {
                continue;
            }
            if (part == "," || part == ";") && end - start < 48 {
                continue;
            }
            if part == "."
                && text[start..end]
                    .split_whitespace()
                    .next_back()
                    .is_some_and(|v| v.len() <= 3)
            {
                continue;
            }
            writeln!(input, "{}", text[start..end].trim()).map_err(|_| "Voice unavailable")?;
            start = end;
        }
        writeln!(input, "{}", text[start..].trim()).map_err(|_| "Voice unavailable")?;
        self.0.stdout.take().ok_or("Voice unavailable")
    }
    pub fn play(mut self, job: &Job, text: &str) -> Result<()> {
        let pcm = self.submit(text)?;
        let mut player = quiet("pw-play");
        player
            .args([
                "--raw",
                "--channels=1",
                "--rate=24000",
                "--format=f32",
                "--latency=40ms",
                "--media-role=Speech",
                "-",
            ])
            .stdin(pcm);
        job.run(&mut player, "PipeWire output unavailable", || false)?;
        if !self.0.wait().is_ok_and(|s| s.success()) {
            return Err("Kokoro unavailable");
        }
        Ok(())
    }
}
impl Drop for Voice {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Default)]
struct SpeechGate {
    levels: Vec<u32>,
    last_voice: usize,
    voiced: usize,
}
impl SpeechGate {
    fn read_frames(&mut self, file: &File) {
        let mut buf = [0u8; 640];
        while self.levels.len() < CAPTURE_SAMPLES as usize / 320
            && file
                .read_exact_at(&mut buf, self.levels.len() as u64 * 640)
                .is_ok()
        {
            self.push(&buf);
        }
    }

    fn push(&mut self, buf: &[u8; 640]) {
        let samples = buf.as_chunks::<2>().0;
        let mean = samples
            .iter()
            .map(|b| i16::from_le_bytes(*b) as i32)
            .sum::<i32>()
            / 320;
        let energy = samples
            .iter()
            .map(|b| (i16::from_le_bytes(*b) as i32 - mean).unsigned_abs())
            .sum::<u32>()
            / 320;
        self.levels.push(energy);
        let mut sorted = self.levels.clone();
        let pos = sorted.len() / 6;
        let noise = *sorted.select_nth_unstable(pos).1;
        let threshold = (noise * 17 / 10).max(110);
        self.voiced = 0;
        self.last_voice = 0;
        for (i, level) in self.levels.iter().enumerate() {
            if *level > threshold {
                self.last_voice = i + 1;
                self.voiced += 1;
            }
        }
    }
    fn complete(&self) -> bool {
        self.voiced >= 6 && self.levels.len() - self.last_voice >= 53
    }
}
fn output(path: &Path) -> Result<File> {
    File::create(path).map_err(|_| "Couldn’t create temporary data.")
}
fn quiet(path: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Vulkan GPU and local models"]
    fn gpu_inference() {
        let dir = tempfile::tempdir().unwrap();
        for (i, size) in SIZES.iter().enumerate() {
            let answer = Job::default()
                .answer(dir.path(), "What is the capital of France?", i, true)
                .unwrap();
            assert!(!answer.is_empty());
            for line in fs::read_to_string(dir.path().join("compute"))
                .unwrap()
                .lines()
                .filter(|l| l.contains("offloaded ") || l.contains("using device Vulkan"))
            {
                println!("{size}: {line}");
            }
        }
    }
    #[test]
    fn recorder_exit_requires_all_samples() {
        use std::os::unix::process::ExitStatusExt;
        let limit = ExitStatus::from_raw(1 << 8);
        assert!(capture_complete(limit, 640000));
        assert!(!capture_complete(limit, 639998));
        assert!(!capture_complete(limit, 0));
        assert!(!capture_complete(ExitStatus::from_raw(2 << 8), 640000));
        assert!(!capture_complete(ExitStatus::from_raw(9), 640000));
        assert!(capture_complete(ExitStatus::from_raw(0), 64000));
    }
    #[test]
    fn speech_gate_tracks_background_and_pause() {
        for noise in [8i16, 600] {
            let mut gate = SpeechGate::default();
            let mut add = |amp: i16, n: usize| {
                let data = std::array::from_fn(|i| {
                    (if i % 4 < 2 { amp } else { -amp }).to_le_bytes()[i % 2]
                });
                for _ in 0..n {
                    gate.push(&data);
                }
                gate.complete()
            };
            assert!(!add(noise, 50));
            assert!(!add(1850, 26));
            assert!(!add(noise, 44));
            assert!(add(noise, 10));
        }
    }
    #[test]
    #[ignore = "plays one short phrase through the default PipeWire output"]
    fn pipewire_voice() {
        let voice = Voice::prepare().unwrap();
        std::thread::sleep(Duration::from_secs(1));
        voice
            .play(
                &Job::default(),
                "Hi, this is Aira. Your audio test is complete.",
            )
            .unwrap();
    }
    #[test]
    #[ignore = "requires Kokoro runtime"]
    fn streaming_voice() {
        use std::io::Read;
        let mut voice = Voice::prepare().unwrap();
        std::thread::sleep(Duration::from_secs(1));
        let start = Instant::now();
        let mut audio=voice.submit("This is an example of a longer answer. It has more than one sentence, so it takes longer to generate.").unwrap();
        let mut first = [0u8; 4096];
        audio.read_exact(&mut first).unwrap();
        let first_time = start.elapsed();
        let mut remaining = Vec::new();
        audio.read_to_end(&mut remaining).unwrap();
        println!("first audio {:?}, total {:?}", first_time, start.elapsed());
        assert!(remaining.len() > 96000 && remaining.iter().any(|v| *v != 0));
        assert!(voice.0.wait().unwrap().success());
    }
    #[test]
    #[ignore = "requires installed local speech and model files"]
    fn local_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let job = Job::default();
        job.synthesize(path, "What is the capital of France?")
            .unwrap();
        assert!(
            Command::new("ffmpeg")
                .args(["-loglevel", "error", "-i"])
                .arg(path.join("speech.wav"))
                .args(["-ar", "16000"])
                .arg(path.join("mic.wav"))
                .status()
                .unwrap()
                .success()
        );
        let q = job.transcribe(path).unwrap();
        println!("Synthetic question: {q}");
        assert!(q.to_lowercase().contains("france"));
        for (i, size) in SIZES.iter().enumerate() {
            assert!(ready(i));
            let answer = job.answer(path, &q, i, false).unwrap();
            println!("{}: {}", size, answer);
            assert!(answer.to_lowercase().contains("paris"));
        }
        job.cancel();
        assert!(job.answer(path, &q, 0, false).is_err());
    }
}
