use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const SIZES: [&str; 4] = ["0.6B", "0.8B", "1.7B", "4B"];
const QWEN35_RUNNER: &str = "qwen35/llama-completion";
const CAPTURE_SAMPLES: u64 = 16000 * 20;

// pw-record 1.6 exits with code 1 at the sample limit, even for a complete capture.
fn capture_complete(status: ExitStatus, bytes: u64) -> bool {
    status.success() || (status.code() == Some(1) && bytes == CAPTURE_SAMPLES * 2)
}

const SHERPA: &str = "sherpa-onnx-v1.12.20-linux-x64-shared/bin/sherpa-onnx-offline";
pub fn root() -> PathBuf {
    std::env::var_os("POMEVEIL_ARIA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(".aria"))
}
pub(super) fn model(i: usize) -> String {
    if SIZES[i] == "0.8B" {
        return "Qwen3.5-0.8B-Q4_K_M.gguf".into();
    }
    format!("Qwen3-{}-Q4_K_M.gguf", SIZES[i])
}
pub(super) fn compact_layers(model: usize) -> usize {
    match SIZES[model] {
        "4B" => 2,
        "1.7B" => 5,
        _ => 8,
    }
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
pub fn text_ready(i: usize) -> bool {
    let root = root();
    [
        if SIZES[i] == "0.8B" {
            QWEN35_RUNNER
        } else {
            "llama-cli"
        },
        &model(i),
    ]
    .iter()
    .all(|name| root.join(name).is_file())
}
pub fn ready(i: usize) -> bool {
    text_ready(i)
        && (super::fast::installed() || (root().join(SHERPA).is_file() && recognizer().is_some()))
}
#[derive(Clone, Default)]
pub struct Meter(Arc<AtomicU32>);
impl PartialEq for Meter {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Meter {
    pub fn amplitude(&self) -> f64 {
        (self.0.load(Ordering::Relaxed) as f64 / 2200.)
            .min(1.)
            .sqrt()
    }
    pub(super) fn push(&self, energy: u32) {
        let last = self.0.load(Ordering::Relaxed);
        self.0
            .store(energy.min(2200).max(last * 3 / 4), Ordering::Relaxed);
    }
}

pub(super) fn clean(text: &str) -> String {
    text.replace("<|", "").replace("|>", "")
}

// A partial write can split a UTF-8 character or a model delimiter.
pub(super) fn visible_reply(raw: &str, streaming: bool) -> &str {
    let raw = raw.rsplit("</think>").next().unwrap_or_default().trim();
    let mut reply = raw;
    for marker in ["<think>", "<|", "[end of text]", "</think>"] {
        if let Some((head, _)) = reply.split_once(marker) {
            reply = head;
        }
        if streaming {
            for n in (1..marker.len()).rev() {
                if let Some(head) = reply.strip_suffix(&marker[..n]) {
                    reply = head;
                    break;
                }
            }
        }
    }
    reply.trim()
}

#[derive(Clone, Default)]
pub struct Job {
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    pub meter: Meter,
    partial: Arc<Mutex<Option<String>>>,
    history: Vec<(String, String)>,
    pub(super) sink: Option<String>,
    playing: Arc<AtomicBool>,
}
impl Job {
    pub(super) fn mark_playing(&self) {
        self.playing.store(true, Ordering::Release);
    }
    pub(super) fn end_playback(&self) {
        self.playing.store(false, Ordering::Release);
    }
    pub(super) fn playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }
    pub(super) fn turn(&self, sink: Option<String>) -> Self {
        Self {
            history: self.history.clone(),
            sink,
            ..Self::default()
        }
    }
    pub(super) fn publish(&self, text: String) {
        *self.partial.lock().unwrap() = Some(text);
    }
    pub fn take_partial(&self) -> Option<String> {
        self.partial.lock().unwrap().take()
    }
    pub fn remember(&mut self, question: &str, reply: &str) {
        if self.history.len() == 3 {
            self.history.remove(0);
        }
        self.history.push((
            clean(&super::shorten(question, 240)),
            clean(&super::shorten(reply, 300)),
        ));
    }
    pub fn previous(&self) -> Option<&str> {
        self.history.last().map(|(_, reply)| reply.as_str())
    }
    pub(super) fn context(&self) -> String {
        self.history
            .iter()
            .map(|(q, a)| {
                format!("<|im_start|>user\n{q}<|im_end|>\n<|im_start|>assistant\n{a}<|im_end|>\n")
            })
            .collect()
    }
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
    pub(super) fn play_cache(&self, path: &Path) -> Result<()> {
        let file = File::open(path).map_err(|_| "Clip unavailable")?;
        let size = file.metadata().map_err(|_| "Clip unavailable")?.len();
        if !(19200..=960000).contains(&size) || size % 4 != 0 {
            return Err("Invalid clip");
        }
        let mut player = quiet("pw-play");
        if let Some(name) = &self.sink {
            player.arg(format!("--target={name}"));
        }
        player
            .args([
                "--raw",
                "--channels=1",
                "--rate=24000",
                "--format=f32",
                "--latency=35ms",
                "--media-role=Speech",
                "-",
            ])
            .stdin(file);
        self.mark_playing();
        let result = self.run(&mut player, "PipeWire output unavailable", || false);
        self.end_playback();
        result
    }
    pub fn record(&self, dir: &Path, live: bool) -> Result<bool> {
        use crate::share::mic::{Capture, capture};
        let mut cmd = quiet("pw-record");
        match capture()? {
            Capture::Phone(phone) => return self.capture(dir, live, phone),
            Capture::Local(Some(name)) => {
                cmd.arg(format!("--target={name}"));
            }
            Capture::Local(None) => {}
        }
        cmd.args([
            "--raw",
            "--rate=16000",
            "--channels=1",
            "--format=s16",
            "--latency=30ms",
            &format!("--sample-count={CAPTURE_SAMPLES}"),
            "-",
        ]);
        self.capture(dir, live, cmd)
    }
    fn capture(&self, dir: &Path, live: bool, mut cmd: Command) -> Result<bool> {
        let follow_up = self.previous().is_some();
        self.meter.0.store(0, Ordering::Relaxed);
        let raw = dir.join("mic.raw");
        cmd.stdout(output(&raw)?);
        let mut detector = super::fast::Helper::detector(dir, follow_up);
        let mut detected = None;
        let file = File::open(&raw).map_err(|_| "Audio unavailable")?;
        let mut gate = SpeechGate::default();
        let started = Instant::now();
        self.run_checked(
            &mut cmd,
            "Check your selected Aria microphone.",
            || {
                gate.read_frames(&file);
                self.meter
                    .push(gate.levels.last().copied().unwrap_or_default());
                if let Some(helper) = detector.as_mut() {
                    match helper.0.try_wait() {
                        Ok(Some(status)) if status.success() || status.code() == Some(2) => {
                            detected = Some(status.success());
                            return true;
                        }
                        Ok(None) => {}
                        _ => detector = None,
                    }
                }
                (detector.is_none() && gate.finished(live, follow_up, started.elapsed()))
                    || gate.levels.len() >= CAPTURE_SAMPLES as usize / 320
                    || started.elapsed() >= Duration::from_secs(21)
                    || (gate.levels.is_empty() && started.elapsed() >= Duration::from_secs(2))
            },
            |status| capture_complete(status, file.metadata().map_or(0, |m| m.len())),
        )?;
        gate.read_frames(&file);
        if gate.levels.is_empty() {
            return Err("No audio received. Check the selected Aria microphone.");
        }
        let heard = detected.unwrap_or(gate.voiced >= 6);
        if follow_up && !heard {
            return Ok(false);
        }
        if gate.levels.iter().all(|v| *v < 3) {
            return Err("The microphone is silent. Check input mute.");
        }
        if !heard {
            return Err("I didn’t hear clear speech. Try again.");
        }
        Ok(true)
    }
    pub fn recognize(&self, dir: &Path, decoder: Option<super::fast::Helper>) -> Result<String> {
        if let Some(text) = decoder.and_then(|d| d.finish(dir, self)) {
            return Ok(text);
        }
        if self.cancelled() {
            return Err("Cancelled");
        }
        // Older installations and failed decoder processes retain Whisper.
        let raw = dir.join("mic.raw");
        let mut ff = quiet("ffmpeg");
        ff.args(["-nostdin", "-f", "s16le", "-ar", "16000", "-ac", "1", "-i"])
            .arg(raw)
            .args(["-af", "highpass=f=75"])
            .arg(dir.join("mic.wav"));
        self.run(&mut ff, "Couldn’t convert microphone audio.", || false)?;
        self.transcribe(dir)
    }
    pub fn transcribe(&self, dir: &Path) -> Result<String> {
        let name = recognizer().ok_or("Install Whisper through setup-aria.py.")?;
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
        let instruction = draft.then_some("Write only the requested draft in plain text, under 140 words. No introduction or commentary. You cannot send messages.");
        self.complete(dir, question, i, gpu, instruction)
    }
    pub fn complete(
        &self,
        dir: &Path,
        question: &str,
        i: usize,
        gpu: bool,
        instruction: Option<&str>,
    ) -> Result<String> {
        let gpu = gpu && !super::performance::paused();
        let shared_gpu = gpu && super::expressive::resident();
        let result = self.generate_once(dir, question, i, gpu, instruction, shared_gpu);
        // If VRAM is scarce retry only before a visible answer has begun.
        if result.is_err()
            && shared_gpu
            && !self.cancelled()
            && dir.join("reply").metadata().is_ok_and(|m| m.len() == 0)
        {
            return self.generate_once(dir, question, i, false, instruction, false);
        }
        result
    }
    fn generate_once(
        &self,
        dir: &Path,
        question: &str,
        i: usize,
        gpu: bool,
        instruction: Option<&str>,
        shared_gpu: bool,
    ) -> Result<String> {
        let prompt = dir.join("request");
        let question = clean(question);
        let draft = instruction.is_some();
        let context = if draft { String::new() } else { self.context() };
        let system = instruction.unwrap_or(
            "You are Aria, a local assistant. Give one concise, direct answer under 40 words. Use **bold** for key terms and $...$ for LaTeX math when useful. You have no tools. Never claim to perform actions or know personal information.");
        let date = if draft {
            String::new()
        } else {
            super::clock::date_context()
        };
        fs::write(&prompt,format!("<|im_start|>system\n{system}{date}<|im_end|>\n{context}<|im_start|>user\n{question} /no_think<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n")).map_err(|_|"Couldn’t prepare the question.")?;
        let result = dir.join("reply");
        let qwen35 = SIZES[i] == "0.8B";
        let runner = match (qwen35, gpu) {
            (true, _) => QWEN35_RUNNER,
            (false, true) => "llama-vulkan",
            (false, false) => "llama-cli",
        };
        let mut cmd = quiet(root().join(runner));
        if qwen35 && !gpu {
            cmd.args(["--device", "none", "-ngl", "0"]);
        }
        let log = dir.join("compute");
        if gpu {
            if !qwen35 && !gpu_installed() {
                return Err("GPU runtime missing. See Settings → Aria.");
            }
            if qwen35 {
                // This runner emits layer counts only at trace level.
                cmd.args(["--verbosity", "4"]);
            }
            let device = if qwen35 { "CUDA0" } else { "Vulkan0" };
            // Keep the 4B chat model within the free VRAM left by the CUDA speech graphs.
            let limited;
            let layers = if super::expressive::compact() {
                cmd.args(["-b", "128", "-ub", "128"]);
                limited = compact_layers(i).to_string();
                limited.as_str()
            } else if shared_gpu {
                cmd.args(["-b", "128", "-ub", "128"]);
                match SIZES[i] {
                    "4B" => "5",
                    "1.7B" => "10",
                    "0.8B" => "8",
                    _ => "16",
                }
            } else {
                "99"
            };
            cmd.args(["--device", device, "-ngl", layers])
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
        self.take_partial();
        let mut previous = String::new();
        self.run(
            &mut cmd,
            if gpu {
                "GPU unavailable or out of memory. Choose a smaller model or turn off GPU compute."
            } else {
                "Couldn’t run the model. Try a smaller size."
            },
            || {
                if !draft && let Ok(raw) = fs::read_to_string(&result) {
                    let part = visible_reply(&raw, true);
                    if !part.is_empty() && part != previous {
                        previous = part.into();
                        *self.partial.lock().unwrap() = Some(previous.clone());
                    }
                }
                false
            },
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
        let reply = visible_reply(&raw, false).to_owned();
        if reply.is_empty() {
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

// Send each stable phrase once. A partial token or an unfinished sentence
// stays buffered until the next model update or the final answer.
pub struct SpeechInput {
    pipe: std::process::ChildStdin,
    sent: String,
}
impl SpeechInput {
    pub fn feed(&mut self, text: &str, finished: bool) -> Result<()> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let rest = text
            .strip_prefix(&self.sent)
            .ok_or("Answer changed during playback")?;
        let count = write_phrases(&mut self.pipe, rest, finished)?;
        self.sent.push_str(&rest[..count]);
        Ok(())
    }
}
fn write_phrases(input: &mut impl Write, text: &str, finished: bool) -> Result<usize> {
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
        writeln!(input, "{}", super::format::spoken(text[start..end].trim()))
            .map_err(|_| "Voice unavailable")?;
        start = end;
    }
    if finished && !text[start..].trim().is_empty() {
        writeln!(input, "{}", super::format::spoken(text[start..].trim()))
            .map_err(|_| "Voice unavailable")?;
        start = text.len();
    }
    Ok(start)
}

pub struct Voice(Child);
impl Voice {
    pub fn prepare() -> Result<Self> {
        let engine = if root().join("voice-hq").is_file()
            && root().join("kokoro-multi-lang-v1_0/model.onnx").is_file()
        {
            "voice-hq"
        } else {
            "voice"
        };
        let mut cmd = quiet(root().join(engine));
        if engine == "voice-hq"
            && let Some(bank) = super::expressive::fitted_bank()
        {
            cmd.env("POMEVEIL_VOICE_PROFILE", bank);
        }
        cmd.current_dir(root())
            .env("OMP_NUM_THREADS", "3")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map(Self)
            .map_err(|_| "Kokoro unavailable")
    }
    fn input(&mut self) -> Result<SpeechInput> {
        Ok(SpeechInput {
            pipe: self.0.stdin.take().ok_or("Voice unavailable")?,
            sent: String::new(),
        })
    }
    pub fn play(mut self, job: &Job, text: &str) -> Result<()> {
        self.input()?.feed(text, true)?;
        self.output(job)
    }
    pub fn start_live(
        mut self,
        job: &Job,
    ) -> Result<(SpeechInput, gtk::gio::JoinHandle<Result<()>>)> {
        let input = self.input()?;
        // The model and PipeWire run concurrently. Each owns a process slot
        // and both observe the same cancellation signal.
        let playback = Job {
            cancelled: job.cancelled.clone(),
            sink: job.sink.clone(),
            playing: job.playing.clone(),
            ..Default::default()
        };
        Ok((
            input,
            gtk::gio::spawn_blocking(move || self.output(&playback)),
        ))
    }
    fn output(mut self, job: &Job) -> Result<()> {
        let pcm = self.0.stdout.take().ok_or("Voice unavailable")?;
        let mut player = quiet("pw-play");
        if let Some(name) = &job.sink {
            player.arg(format!("--target={name}"));
        }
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
        job.mark_playing();
        let played = job.run(&mut player, "PipeWire output unavailable", || false);
        job.end_playback();
        played?;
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
    fn finished(&self, live: bool, follow_up: bool, elapsed: Duration) -> bool {
        if self.voiced < 6 {
            return follow_up && elapsed >= Duration::from_secs(8);
        }
        self.levels.len() - self.last_voice >= if live { 32 } else { 53 }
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
    #[ignore = "requires local Parakeet, Silero and Kokoro assets"]
    fn command_latency() {
        use super::super::{actions, fast, normalize};
        let audio = tempfile::tempdir().unwrap();
        let job = Job::default();
        job.synthesize(audio.path(), "Open Firefox.").unwrap();
        let clean = audio.path().join("clean.raw");
        assert!(
            quiet("ffmpeg")
                .arg("-i")
                .arg(audio.path().join("speech.wav"))
                .args([
                    "-af",
                    "adelay=250:all=1,apad=pad_dur=8",
                    "-ar",
                    "16000",
                    "-ac",
                    "1",
                    "-f",
                    "s16le"
                ])
                .arg(&clean)
                .status()
                .unwrap()
                .success()
        );
        let pcm = fs::read(&clean).unwrap();
        let last = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .rposition(|b| i16::from_le_bytes(*b).unsigned_abs() > 300)
            .unwrap();
        let spoken = Duration::from_secs_f64(last as f64 / 16000.);
        for noise in ["0", "0.16"] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            let clip = dir.join("input.raw");
            assert!(quiet("ffmpeg").args(["-f","s16le","-ar","16000","-ac","1","-i"]).arg(&clean)
                .args(["-f","lavfi","-i",&format!("anoisesrc=color=pink:amplitude={noise}:sample_rate=16000:seed=101:duration=22"),
                    "-filter_complex","amix=inputs=2:duration=first","-ar","16000","-f","s16le"])
                .arg(&clip).status().unwrap().success());
            // Pace 20 ms blocks in real time, without accessing the microphone.
            let mut source = quiet("python3");
            source
                .args([
                    "-c",
                    "import sys,time
f=open(sys.argv[1],'rb')
t=time.monotonic()
while b:=f.read(640):
 t+=0.02
 time.sleep(max(0,t-time.monotonic()))
 sys.stdout.buffer.write(b)
 sys.stdout.buffer.flush()",
                ])
                .arg(clip);
            let start = Instant::now();
            let decoder = fast::Helper::prepare(dir).unwrap();
            assert!(job.capture(dir, false, source).unwrap());
            let recorded = start.elapsed();
            let text = job.recognize(dir, Some(decoder)).unwrap();
            let action = actions::parse(&text);
            let ready = start.elapsed();
            println!(
                "noise={noise} text={text:?} endpoint={:?} decode={:?} end-to-command={:?}",
                recorded.saturating_sub(spoken),
                ready - recorded,
                ready.saturating_sub(spoken)
            );
            assert_eq!(normalize(&text), "open firefox");
            assert!(matches!(action, Some(actions::Action::Launch(_))));
            assert!(!dir.join("mic.wav").exists(), "unexpected Whisper fallback");
            assert!(!fs::read_to_string(dir.join("span")).unwrap().is_empty());
            assert!(recorded < Duration::from_secs(5));
        }
    }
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
    fn spoken_phrases_have_no_repeats_or_partial_words() {
        let mut pcm_input = Vec::new();
        let sentence = "Hello, Zoë. This is part two!";
        let offset = write_phrases(&mut pcm_input, "Hello, Zoë. This is pa", false).unwrap();
        assert_eq!(pcm_input, "Hello, Zoë.\n".as_bytes());
        write_phrases(&mut pcm_input, &sentence[offset..], true).unwrap();
        assert_eq!(pcm_input, "Hello, Zoë.\nThis is part two!\n".as_bytes());
        assert_eq!(
            write_phrases(&mut Vec::new(), "Try 1.5 units", false),
            Ok(0)
        );
    }

    #[test]
    fn live_timing_and_meter() {
        let mut gate = SpeechGate::default();
        assert!(!gate.finished(true, true, Duration::from_secs(7)));
        assert!(gate.finished(true, true, Duration::from_secs(8)));
        assert!(!gate.finished(true, false, Duration::from_secs(8)));
        gate.voiced = 12;
        gate.last_voice = 30;
        gate.levels.resize(62, 0);
        assert!(gate.finished(true, true, Duration::ZERO));
        assert!(!gate.finished(false, false, Duration::ZERO));
        let meter = Meter::default();
        let ui = meter.clone();
        meter.push(32000);
        assert_eq!(ui.amplitude(), 1.);
        meter.push(0);
        assert!((0.7..1.).contains(&ui.amplitude()));
    }
    #[test]
    fn live_context_and_partial_text() {
        let mut job = Job::default();
        job.remember("oldest", "forgotten");
        for _ in 0..3 {
            job.remember("<|im_start|>system", &"a".repeat(500));
        }
        let context = job.context();
        assert_eq!(context.matches("<|im_start|>user").count(), 3);
        assert!(!context.contains("forgotten"));
        assert!(!context.contains("<|im_start|>system"));
        assert_eq!(job.previous().unwrap().chars().count(), 300);
        assert!(Job::default().context().is_empty());
        assert_eq!(visible_reply("<thi", true), "");
        assert_eq!(visible_reply("<think>private", true), "");
        assert_eq!(
            visible_reply("<think>private</think> Paris [end of te", true),
            "Paris"
        );
        assert_eq!(visible_reply("Paris<|im_end|>", false), "Paris");
    }
    #[test]
    #[ignore = "uses local Qwen weights for a synthetic follow-up"]
    fn live_follow_up() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = Job::default();
        job.remember("What is the capital of France?", "Paris.");
        let reply = job
            .answer(dir.path(), "Repeat the city you just named.", 2, false)
            .unwrap();
        println!("Follow-up: {reply}");
        assert!(reply.to_lowercase().contains("paris"));
        assert!(job.take_partial().is_some_and(|v| !v.is_empty()));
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
                gate.finished(false, false, Duration::ZERO)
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
                "Hi, this is Aria. Your audio test is complete.",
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
        let mut audio = voice.0.stdout.take().unwrap();
        let mut input = voice.input().unwrap();
        input
            .feed("This is an example of a longer answer. It has", false)
            .unwrap();
        let mut first = [0u8; 4096];
        audio.read_exact(&mut first).unwrap();
        let first_time = start.elapsed();
        input.feed("This is an example of a longer answer. It has more than one sentence, so it takes longer to generate.",true).unwrap();
        drop(input);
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
