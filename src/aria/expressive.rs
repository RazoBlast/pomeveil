//! A single private child per Pomeveil process. Text and status travel by pipe.
use super::{
    STATE,
    engine::{Job, Result, root},
    stop, task, update,
};
use crate::ui::{action, copy, section};
use gtk::{gio, glib, prelude::*};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const VOICES: [&str; 4] = ["Serena", "Vivian", "Ryan", "Aiden"];
const STYLES: [&str; 6] = ["Adaptive", "Warm", "Excited", "Calm", "Playful", "Serious"];
const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/aria/expressive.py");

pub fn installed() -> bool {
    [
        "expressive/bin/python",
        "expressive/lib/python3.12/site-packages/qwen_tts/__init__.py",
        "expressive/lib/python3.12/site-packages/torch/__init__.py",
        "expressive/lib/python3.12/site-packages/faster_qwen3_tts/__init__.py",
    ]
    .iter()
    .all(|path| root().join(path).is_file())
        && (model_installed("qwen-design") || model_installed("qwen-voice"))
}
pub fn enabled() -> bool {
    !super::performance::paused()
        && installed()
        && crate::read("aria-expressive").as_deref() != Some("off")
}
fn choice(key: &str, options: &[&'static str]) -> &'static str {
    let selected = crate::read(key);
    options
        .iter()
        .copied()
        .find(|v| Some(*v) == selected.as_deref())
        .unwrap_or(options[0])
}
const MODELS: [&str; 2] = ["VoiceDesign · 1.7B", "CustomVoice · 1.7B"];
const DESCRIPTION: &str = "A young adult female voice with clear American English, soft and smooth midrange, a natural conversational cadence.";
fn model_installed(name: &str) -> bool {
    let dir = root().join(name);
    [
        "config.json",
        "model.safetensors",
        "speech_tokenizer/model.safetensors",
    ]
    .iter()
    .all(|path| dir.join(path).is_file())
}
fn use_design(has_design: bool, has_presets: bool, preferred: &str) -> bool {
    has_design && (!has_presets || preferred == MODELS[0])
}
fn design() -> bool {
    use_design(
        model_installed("qwen-design"),
        model_installed("qwen-voice"),
        choice("aria-voice-model", &MODELS),
    )
}
#[test]
fn voice_choice_respects_installed_models() {
    assert!(use_design(true, false, MODELS[1]));
    assert!(!use_design(false, true, MODELS[0]));
    assert!(use_design(true, true, MODELS[0]));
    assert!(!use_design(true, true, MODELS[1]));
}
pub(super) fn compact() -> bool {
    design() && crate::read("aria-quant").as_deref() != Some("off")
}
fn keep() -> bool {
    crate::read("aria-keep-voice").as_deref() == Some("on")
}
fn description() -> String {
    crate::read("aria-description")
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DESCRIPTION.to_owned())
}

// Only commit a stable prefix. A period in a number, initial or title
// must not start another speech request.
fn prefix(text: &str) -> Option<&str> {
    for (pos, mark) in text.match_indices(['.', '!', '?', ';', ',']) {
        let end = pos + 1;
        if !text[end..].starts_with(' ') || end < 12 {
            continue;
        }
        if matches!(mark, "," | ";") && end < 42 {
            continue;
        }
        let word = text[..pos].split_whitespace().next_back().unwrap_or("");
        if mark == "."
            && (word.len() <= 2
                || word.contains('.')
                || matches!(word, "Mrs" | "Prof" | "Dr" | "etc"))
        {
            continue;
        }
        return Some(&text[..end]);
    }
    None
}
#[derive(Default)]
pub struct Early {
    pending: Option<(String, mpsc::Sender<String>, gio::JoinHandle<Result<()>>)>,
}
impl Early {
    pub fn feed(&mut self, job: &Job, partial: &str) {
        if self.pending.is_some() || job.cancelled() {
            return;
        }
        if let Some(first) = prefix(partial) {
            let (tx, rx) = mpsc::channel();
            let job = job.clone();
            let text = first.to_owned();
            let audio = gio::spawn_blocking(move || send(&job, &text, Some(rx)));
            self.pending = Some((first.into(), tx, audio));
        }
    }
    pub async fn finish(self, job: &Job, text: &str) -> Result<()> {
        if let Some((first, tx, audio)) = self.pending {
            let Some(rest) = text.strip_prefix(&first) else {
                drop(tx);
                let _ = audio.await;
                return Err("Playback interrupted");
            };
            let _ = tx.send(rest.trim().into());
            audio.await.unwrap_or(Err("Playback interrupted"))
        } else {
            let speech = text.to_owned();
            task(job, move |j| speak(&j, &speech)).await
        }
    }
}
#[test]
fn safe_prefix() {
    assert_eq!(prefix("The value is 3.14 and rising"), None);
    assert_eq!(prefix("Please talk to Dr. Patel."), None);
    assert_eq!(
        prefix("Your flight is on time. Check in now."),
        Some("Your flight is on time.")
    );
    assert_eq!(prefix("Nothing ready yet."), None);
}
struct Worker {
    last_used: Instant,
    pinned: bool,
    child: Child,
    events: mpsc::Receiver<String>,
    ready: Arc<AtomicBool>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Worker {
    fn start() -> Result<Self> {
        let mut child = Command::new(root().join("expressive/bin/python"))
            .args(["-I", "-u", SCRIPT])
            .current_dir(root())
            .env("HF_HUB_OFFLINE", "1")
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("ARIA_QUANT", if compact() { "1" } else { "0" })
            .env("ARIA_DESIGN", if design() { "1" } else { "0" })
            .env("OMP_NUM_THREADS", "3")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "Expressive voice unavailable")?;
        let output = child.stdout.take().unwrap();
        let (tx, events) = mpsc::channel();
        let ready = Arc::new(AtomicBool::new(false));
        let status = ready.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(output)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if line == "READY" {
                    status.store(true, Ordering::Release);
                    continue;
                }
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            last_used: Instant::now(),
            pinned: keep(),
            child,
            events,
            ready,
        })
    }
    fn speak(
        &mut self,
        job: &Job,
        text: &str,
        mut remaining: Option<mpsc::Receiver<String>>,
    ) -> Result<()> {
        let payload = serde_json::json!({
            "text":super::format::spoken(text),
            "description":description(),
            "more":remaining.is_some(),
            "sink":job.sink,
            "voice":choice("aria-speaker",&VOICES),
            "style":choice("aria-expression",&STYLES)
        });
        writeln!(self.child.stdin.as_mut().unwrap(), "{payload}")
            .map_err(|_| "Voice worker unavailable")?;
        let start = Instant::now();
        let mut playing = false;
        let mut interrupted = None;
        while start.elapsed() < Duration::from_secs(90) {
            if job.cancelled() && interrupted.is_none() {
                remaining = None;
                interrupted = Some(Instant::now());
                writeln!(
                    self.child.stdin.as_mut().unwrap(),
                    "{}",
                    serde_json::json!({"cancel":true})
                )
                .map_err(|_| "Playback interrupted")?;
            }
            if interrupted.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
                break;
            }
            if let Some(rx) = remaining.as_ref() {
                match rx.try_recv() {
                    Ok(rest) => {
                        writeln!(
                            self.child.stdin.as_mut().unwrap(),
                            "{}",
                            serde_json::json!({"text":super::format::spoken(&rest)})
                        )
                        .map_err(|_| "Playback interrupted")?;
                        remaining = None;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        writeln!(
                            self.child.stdin.as_mut().unwrap(),
                            "{}",
                            serde_json::json!({"text":""})
                        )
                        .map_err(|_| "Playback interrupted")?;
                        remaining = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            match self.events.recv_timeout(Duration::from_millis(12)) {
                Ok(line) if line == "DONE" => return Ok(()),
                Ok(line) if line == "PLAYING" => {
                    playing = true;
                    job.mark_playing();
                }
                Ok(line) if line == "ERROR" => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        if playing {
            Err("Playback interrupted")
        } else {
            Err("Expressive voice unavailable")
        }
    }
}
static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
#[cfg(test)]
pub(super) fn worker_ready() -> bool {
    WORKER
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|w| w.ready.load(Ordering::Acquire))
}
pub fn resident() -> bool {
    WORKER.try_lock().map_or(true, |mut slot| {
        slot.as_mut()
            .is_some_and(|worker| matches!(worker.child.try_wait(), Ok(None)))
    })
}
// Speech owns WORKER until the player finishes. Never wait on it in GTK.
static UNLOAD_AFTER_SPEECH: AtomicBool = AtomicBool::new(false);
pub(super) fn unload_idle(closing: bool) {
    if closing {
        UNLOAD_AFTER_SPEECH.store(true, Ordering::Release);
    }
    if let Ok(mut slot) = WORKER.try_lock()
        && slot
            .as_ref()
            .is_some_and(|w| !w.pinned && (closing || w.last_used.elapsed() >= super::MODEL_IDLE))
        && let Some(mut worker) = slot.take()
    {
        let _ = worker.child.kill();
        std::thread::spawn(move || drop(worker));
    }
}
pub fn release() {
    if let Ok(mut slot) = WORKER.try_lock() {
        slot.take();
    }
}
pub fn refresh() {
    release();
    if keep() && enabled() && STATE.with_borrow(|s| s.enabled && s.speak) {
        prepare();
    }
}
pub fn prepare() {
    if super::performance::paused() {
        return;
    }
    if let Ok(mut slot) = WORKER.try_lock() {
        UNLOAD_AFTER_SPEECH.store(false, Ordering::Release);
        if let Some(w) = slot.as_mut()
            && matches!(w.child.try_wait(), Ok(None))
        {
            w.last_used = Instant::now();
        } else {
            *slot = Worker::start().ok();
        }
    }
}

fn digest(text: &str) -> String {
    glib::compute_checksum_for_data(glib::ChecksumType::Sha256, text.as_bytes())
        .unwrap()
        .to_string()
}
fn bank() -> Option<std::path::PathBuf> {
    if !design() || crate::read("aria-expressive").as_deref() == Some("off") {
        return None;
    }
    let mode = if compact() { "int4" } else { "bf16" };
    let key = [
        "aria-v1",
        mode,
        &description(),
        choice("aria-expression", &STYLES),
    ]
    .join("\0");
    Some(root().join("replies").join(digest(&key)))
}
pub(super) fn fitted_bank() -> Option<std::path::PathBuf> {
    let profile = bank()?.join("style.bin");
    profile
        .metadata()
        .is_ok_and(|m| m.len() == 28200960)
        .then_some(profile)
}
pub(super) fn compact_replies() -> bool {
    crate::read("aria-short-voice").as_deref() == Some("on") && fitted_bank().is_some()
}
pub(super) fn cached(text: &str) -> Option<std::path::PathBuf> {
    let path = bank()?.join(format!("{}.pcm", digest(text)));
    path.is_file().then_some(path)
}
pub fn speak(job: &Job, text: &str) -> Result<()> {
    if let Some(path) = cached(text) {
        return job.play_cache(&path);
    }
    send(job, text, None)
}
fn send(job: &Job, text: &str, remaining: Option<mpsc::Receiver<String>>) -> Result<()> {
    let mut slot = WORKER.lock().unwrap();
    if super::performance::paused() {
        return Err("GPU voice paused during gaming.");
    }
    if job.cancelled() {
        return Err("Cancelled");
    }
    UNLOAD_AFTER_SPEECH.store(false, Ordering::Release);
    if slot
        .as_mut()
        .is_none_or(|w| !matches!(w.child.try_wait(), Ok(None)))
    {
        *slot = Some(Worker::start()?);
    }
    let result = slot.as_mut().unwrap().speak(job, text, remaining);
    job.end_playback();
    let worker = slot.as_mut().unwrap();
    worker.last_used = Instant::now();
    if result.is_err() || (!worker.pinned && UNLOAD_AFTER_SPEECH.load(Ordering::Acquire)) {
        slot.take();
    }
    result
}
fn menu(
    parent: &gtk::Box,
    name: &str,
    key: &'static str,
    choices: &'static [&'static str],
) -> gtk::DropDown {
    let row = section(name);
    let dropdown = gtk::DropDown::from_strings(choices);
    dropdown.set_selected(
        choices
            .iter()
            .position(|s| *s == choice(key, choices))
            .unwrap_or(0) as u32,
    );
    dropdown.update_property(&[gtk::accessible::Property::Label(name)]);
    dropdown.connect_selected_notify(move |d| {
        if let Some(item) = choices.get(d.selected() as usize) {
            stop();
            crate::save(key, item);
        }
    });
    row.append(&dropdown);
    parent.append(&row);
    dropdown
}
pub fn settings(parent: &gtk::Box) {
    if !installed() {
        let pending = copy(
            "Expressive speech is waiting for the local model and GPU runtime. Using the CPU voice.",
        );
        parent.append(&pending);
        let weak = parent.downgrade();
        glib::timeout_add_local(std::time::Duration::from_secs(5), move || {
            let Some(parent) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if installed() {
                parent.remove(&pending);
                settings(&parent);
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        return;
    }
    let toggle = super::toggle(
        parent,
        "Expressive voice · NVIDIA GPU",
        "aria-expressive",
        true,
        |_, enabled| {
            if !enabled {
                release();
            }
        },
    );
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 10);
    toggle
        .bind_property("active", &box_, "visible")
        .sync_create()
        .build();
    let warm = super::toggle(
        &box_,
        "Keep voice ready",
        "aria-keep-voice",
        false,
        |_, _| {},
    );
    box_.append(&copy("Off by default. Voice loads on demand and unloads after 30 idle seconds or when Live closes. Turn on for faster first replies at the cost of GPU memory."));
    for switch in [warm, toggle.clone()] {
        switch.connect_active_notify(|_| refresh());
    }
    let voices = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let presets_installed = model_installed("qwen-voice");
    if presets_installed {
        menu(&voices, "Voice", "aria-speaker", &VOICES);
    }
    if model_installed("qwen-design") {
        let model =
            presets_installed.then(|| menu(&box_, "Voice model", "aria-voice-model", &MODELS));
        if !presets_installed {
            box_.append(&copy("VoiceDesign · 1.7B"));
        }
        let custom = gtk::Box::new(gtk::Orientation::Vertical, 6);
        super::toggle(
            &custom,
            "4-bit VoiceDesign · Lower VRAM",
            "aria-quant",
            true,
            |_, _| {},
        )
        .connect_active_notify(|_| refresh());
        custom.append(&copy("Packs speech layers on demand and keeps the text vocabulary in system RAM. Turn off for the original voice precision."));
        custom.append(&copy(
            "Describe the voice, accent and pace. The next reply uses your changes.",
        ));
        let desc = gtk::Entry::builder()
            .text(description())
            .max_length(240)
            .hexpand(true)
            .build();
        desc.connect_changed(|e| {
            crate::save("aria-description", e.text().as_str());
        });
        custom.append(&desc);
        super::toggle(
            &custom,
            "CPU voice for short Live answers",
            "aria-short-voice",
            false,
            |_, _| {},
        );
        custom.append(&copy("Uses a fitted Kokoro profile for time, date and system readings when available. It can sound different. Saved phrases use your original voice."));
        let preview = action("Preview CPU voice", "soft");
        preview.connect_clicked(|_| {
            stop();
            if fitted_bank().is_none() {
                update("Aria", "No fitted profile for these voice settings.", false);
                return;
            }
            let job = Job::default();
            STATE.with_borrow_mut(|s| s.job = Some(job.clone()));
            update(
                "Aria · CPU preview",
                "Press the green button to save your changes.",
                true,
            );
            glib::spawn_future_local(async move {
                let result = task(&job, |j| {
                    super::engine::Voice::prepare()?
                        .play(&j, "Press the green button to save your changes.")
                })
                .await;
                if !job.cancelled() {
                    if let Err(msg) = result {
                        update("Aria", msg, false);
                    } else {
                        stop()
                    }
                }
            });
        });
        custom.append(&preview);
        box_.append(&custom);
        custom.set_visible(design());
        voices.set_visible(!design());
        if let Some(model) = model {
            let presets = voices.clone();
            model.connect_selected_notify(move |d| {
                custom.set_visible(d.selected() == 0);
                presets.set_visible(d.selected() != 0);
            });
        }
    }
    box_.append(&voices);
    if keep() && enabled() && STATE.with_borrow(|s| s.enabled && s.speak) {
        prepare();
    }
    menu(&box_, "Expression", "aria-expression", &STYLES);
    let indicator = copy("");
    box_.append(&indicator);
    let weak = indicator.downgrade();
    glib::timeout_add_local(Duration::from_millis(450), move || {
        let Some(label) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        unload_idle(false);
        let status = match WORKER.try_lock() {
            Ok(mut slot) => match slot.as_mut() {
                None if super::performance::paused() => "Gaming · CPU voice active",
                None => "Voice idle",
                Some(w) => {
                    if matches!(w.child.try_wait(), Ok(None)) {
                        if w.ready.load(Ordering::Acquire) {
                            "Voice ready"
                        } else {
                            "Loading voice…"
                        }
                    } else {
                        "Voice idle"
                    }
                }
            },
            Err(_) => "Generating speech…",
        };
        if label.text() != status {
            label.set_text(status);
        }
        glib::ControlFlow::Continue
    });
    let button = action("Preview voice", "soft");
    button.connect_clicked(|_| {
        stop();
        let job = Job::default();
        STATE.with_borrow_mut(|s| s.job = Some(job.clone()));
        let sample = "Hey, it's Aria. I just found something I think you're going to love!";
        update("Aria · Voice preview", sample, true);
        glib::spawn_future_local(async move {
            let result = task(&job, move |j| speak(&j, sample)).await;
            if !job.cancelled() {
                if let Err(e) = result {
                    update("Aria", e, false);
                } else {
                    stop();
                }
            }
        });
    });
    box_.append(&button);
    parent.append(&box_);
}

#[cfg(test)]
#[test]
#[ignore = "requires CUDA, local models and simulated pw-play sink"]
fn expressive_round_trip() {
    assert!(installed());
    let sink = std::env::var("ARIA_TEST_SINK").expect("Set the simulated sink path");
    assert_eq!(
        std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .next()
            .unwrap(),
        std::path::PathBuf::from(&sink)
    );
    let job = Job::default();
    prepare();
    for index in 0..2 {
        let start = Instant::now();
        if index == 0 {
            speak(&job, "Good morning. Your first meeting starts at ten.").unwrap();
        } else {
            let path = std::path::Path::new(&sink).join("audio.raw");
            std::fs::write(&path, []).unwrap();
            let mut stream = Early::default();
            stream.feed(&job, "Your next meeting starts at ten. You");
            while path.metadata().unwrap().len() == 0 && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
            println!("First streamed audio in {:?}", start.elapsed());
            assert!(
                path.metadata().unwrap().len() > 0,
                "no audio before remainder"
            );
            glib::MainContext::default()
                .block_on(stream.finish(
                    &job,
                    "Your next meeting starts at ten. You have time for breakfast.",
                ))
                .unwrap();
        }
        let raw = std::fs::read(std::path::Path::new(&sink).join("audio.raw")).unwrap();
        assert!(raw.len() > 96000);
        assert!(
            raw.as_chunks::<4>()
                .0
                .iter()
                .any(|s| f32::from_le_bytes(*s).abs() > 0.01)
        );
        println!(
            "Voice {index} {:?}, {} seconds",
            start.elapsed(),
            raw.len() as f32 / 96000.
        );
        if index == 0 {
            let tmp = tempfile::tempdir().unwrap();
            let result = job
                .answer(tmp.path(), "What is the capital of France?", 3, true)
                .unwrap();
            assert!(result.to_lowercase().contains("paris"));
            println!("4B answer {result}");
            let log = std::fs::read_to_string(tmp.path().join("compute")).unwrap();
            println!(
                "GPU: {:?}",
                log.lines().find(|line| line.contains("layers to GPU"))
            );
        }
    }
    // Exercise actual streamed 4B text, the GUI timer and the speech queue together.
    let path = std::path::Path::new(&sink).join("audio.raw");
    std::fs::write(&path, []).unwrap();
    let first = Arc::new(std::sync::OnceLock::new());
    let stamp = first.clone();
    let started = Instant::now();
    glib::MainContext::default().block_on(async {
        let timer=glib::timeout_add_local(Duration::from_millis(10),move|| {
            if path.metadata().is_ok_and(|m|m.len()>0) {let _=stamp.set(started.elapsed());}
            glib::ControlFlow::Continue
        });
        let speech=std::rc::Rc::new(std::cell::RefCell::new(Early::default()));
        let answer=super::model_answer(&job,Arc::new(tempfile::tempdir().unwrap()),
            "Say exactly these two sentences. The sky is clear this morning. It is a perfect day for a long walk through the park with a friend.".into(),
            3,true,None,Some(speech.clone())).await.unwrap();
        let completed=started.elapsed();
        let queue=speech.take();
        queue.finish(&job,&super::shorten(&answer,300)).await.unwrap();
        timer.remove();
        println!("First audio {:?}, complete text {:?}, answer {:?}", first.get(),completed,answer);
        assert!(first.get().is_some());
    });
    release();
}

#[test]
#[ignore = "needs local Qwen TTS, CUDA and a simulated pw-play output"]
fn voice_interruption() {
    let sink = std::env::var_os("ARIA_TEST_SINK").unwrap();
    assert_eq!(
        std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .next()
            .unwrap(),
        std::path::PathBuf::from(&sink)
    );
    let path = std::path::PathBuf::from(sink).join("audio.raw");
    std::fs::write(&path, []).unwrap();
    let job = Job::default();
    let first = job.clone();
    let t = std::thread::spawn(move || {
        speak(
            &first,
            "I can explain the steps in more detail. First, start by selecting the file you want to open. Then, choose a folder for the new copy.",
        )
    });
    let until = Instant::now() + Duration::from_secs(70);
    while !job.playing() && !t.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(job.playing());
    let now = Instant::now();
    job.cancel();
    t.join().unwrap().unwrap();
    println!("Voice cancellation acknowledged in {:?}", now.elapsed());
    assert!(!job.playing() && worker_ready());
    std::fs::write(&path, []).unwrap();
    let start = Instant::now();
    let second = std::thread::spawn(|| speak(&Job::default(), "Ready for your next question."));
    while path.metadata().unwrap().len() == 0
        && !second.is_finished()
        && start.elapsed() < Duration::from_secs(10)
    {
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("Follow-up first audio in {:?}", start.elapsed());
    second.join().unwrap().unwrap();
    assert!(path.metadata().unwrap().len() > 5000);
    release();
}

#[test]
#[ignore = "requires GTK, automatic unloading, NVIDIA and a simulated pw-play sink"]
fn idle_gpu() {
    assert!(!keep());
    let sink = std::env::var_os("ARIA_TEST_SINK").unwrap();
    assert_eq!(
        std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .next()
            .unwrap(),
        std::path::PathBuf::from(sink)
    );
    gtk::init().unwrap();
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    settings(&panel);
    let wait =
        |ms| glib::MainContext::default().block_on(glib::timeout_future(Duration::from_millis(ms)));
    wait(1000);
    assert!(!resident());
    let free = || {
        let output = Command::new("nvidia-smi")
            .args(["--query-gpu=memory.free", "--format=csv,noheader,nounits"])
            .output()
            .unwrap();
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .trim()
            .parse::<i32>()
            .unwrap()
    };
    let before = free();
    speak(&Job::default(), "Testing automatic memory release.").unwrap();
    let started = Instant::now();
    let loaded = free();
    assert!(worker_ready());
    println!("Free before {before} MiB, after speech {loaded} MiB");
    wait(26000);
    assert!(worker_ready());
    while resident() && started.elapsed() < Duration::from_secs(35) {
        wait(100);
    }
    assert!(!resident());
    println!("Unloaded after {:?}", started.elapsed());
    wait(1800);
    let after = free();
    println!("Free after idle {after} MiB");
    assert!(after > loaded + 1200);
    prepare();
    assert!(resident());
    unload_idle(true);
    assert!(!resident());
}

#[test]
#[ignore = "needs local VoiceDesign reply bank and simulated pw-play"]
fn cache_bypasses_gpu() {
    let sink = std::path::PathBuf::from(std::env::var_os("ARIA_TEST_SINK").unwrap());
    assert_eq!(
        std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .find(|p| p.join("pw-play").is_file())
            .unwrap(),
        sink
    );
    assert!(!resident());
    assert!(cached("This sentence came from a private window.").is_none());
    for phrase in [
        "Opening Firefox.",
        "Hi. How can I help?",
        "You're welcome.",
        "It’s Friday.",
    ] {
        let file = cached(phrase).expect("profile or phrase missing");
        let job = Job::default();
        let start = Instant::now();
        speak(&job, phrase).unwrap();
        println!("Cached reply to simulated output {:?}", start.elapsed());
        assert!(std::fs::read(file).unwrap() == std::fs::read(sink.join("audio.raw")).unwrap());
        assert!(!resident() && !job.playing());
    }
    let job = Job::default();
    job.cancel();
    assert!(speak(&job, "Done.").is_err());
}
