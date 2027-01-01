mod actions;
mod clock;
mod engine;
mod expressive;
mod fast;
mod format;
pub(crate) mod glance;
pub(crate) mod live;
mod performance;
mod playback;
pub(crate) mod visual;
mod wake;
use crate::{island, ui::*};
use engine::{Job, Result, SIZES};
use gtk::{Box as Row, gio, glib, prelude::*};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

const MODEL_IDLE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct State {
    enabled: bool,
    full: bool,
    speak: bool,
    live: bool,
    live_fast: bool,
    wake: bool,
    model: usize,
    gpu: bool,
    job: Option<Job>,
    display: Option<Display>,
    window: Option<gtk::Window>,
}
#[derive(Clone, PartialEq)]
pub struct Display {
    pub title: String,
    pub detail: String,
    pub busy: bool,
    pub(crate) review: Option<live::Review>,
    meter: Option<engine::Meter>,
}
impl Display {
    pub fn height(&self) -> i32 {
        if self.review.is_some() {
            let lines = self
                .detail
                .lines()
                .map(|line| {
                    line.chars()
                        .map(|c| {
                            if c.is_ascii() && !c.is_ascii_uppercase() {
                                1
                            } else {
                                2
                            }
                        })
                        .sum::<usize>()
                        .div_ceil(25)
                        .max(1)
                })
                .sum::<usize>();
            return 170 + (lines.max(1) as i32) * 22;
        }
        if self.detail.is_empty() {
            return 132;
        }
        let lines = self
            .detail
            .lines()
            .map(|line| line.chars().count().div_ceil(38).max(1))
            .sum::<usize>()
            .clamp(1, 8) as i32;
        148 + lines * 21
    }
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
pub fn enabled() -> bool {
    STATE.with_borrow(|s| s.enabled)
}
pub fn display() -> Option<Display> {
    STATE.with_borrow(|s| s.display.clone()).or_else(live::card)
}
pub fn fullscreen() -> bool {
    STATE.with_borrow(|s| s.window.is_some())
}
pub(crate) fn source_changed() {
    wake::pause();
    if live::active() {
        live::source_changed();
    } else if STATE.with_borrow(|s| s.display.as_ref().is_some_and(|d| d.meter.is_some())) {
        stop();
    }
}
pub fn stop() {
    live::close();
    wake::pause();
    let window = STATE.with_borrow_mut(|s| {
        if let Some(job) = s.job.take() {
            job.cancel();
        }
        s.display = None;
        s.window.take()
    });
    if let Some(w) = window {
        w.destroy();
    }
}
fn update(title: &str, detail: &str, busy: bool) {
    STATE.with_borrow_mut(|s| {
        s.display = Some(Display {
            title: title.into(),
            detail: detail.into(),
            busy,
            review: None,
            meter: None,
        })
    });
}
pub fn listen() {
    if !enabled() {
        return;
    }
    if display().is_some() || live::active() {
        stop();
        return;
    }
    if !live::invoke(true) {
        start(String::new());
    }
}
fn start(input: String) {
    if !enabled() {
        return;
    }
    stop();
    let mut job = Job::default();
    let (model, full, speak, gpu, live) = STATE.with_borrow_mut(|s| {
        s.job = Some(job.clone());
        (s.model, s.full, s.speak, s.gpu, s.live && input.is_empty())
    });
    update(
        if input.is_empty() {
            "Listening…"
        } else {
            "Thinking…"
        },
        &input,
        true,
    );
    if full {
        let window = visual::window();
        window.fullscreen();
        window.present();
        STATE.with_borrow_mut(|s| s.window = Some(window));
    }
    let monitor = job.clone();
    glib::spawn_future_local(async move {
        while !monitor.cancelled() {
            glib::timeout_future(Duration::from_secs(1)).await;
            if monitor.cancelled() {
                break;
            }
            if !wake::verified().await && !monitor.cancelled() {
                stop();
                break;
            }
        }
    });
    glib::spawn_future_local(async move {
        let ready = if input.is_empty() {
            engine::ready(model)
        } else {
            engine::text_ready(model)
        };
        let answer = if ready {
            let mut question = input;
            loop {
                if job.cancelled() {
                    return;
                }
                match process(&mut job, question, model, speak, gpu, live).await {
                    Ok(Turn::Continue) => question = String::new(),
                    Ok(Turn::End) => {
                        if !job.cancelled() {
                            stop();
                        }
                        return;
                    }
                    Ok(Turn::Show(title, text)) => break Ok((title, text)),
                    Err(e) => break Err(e),
                }
            }
        } else {
            Err("Install the selected model. See Settings → Aria.")
        };
        if job.cancelled() {
            return;
        }
        match answer {
            Ok((title, reply)) => update(title, &reply, false),
            Err(message) => update("Aria", message, false),
        }
        glib::timeout_future(Duration::from_secs(16)).await;
        if !job.cancelled() {
            stop();
        }
    });
}
async fn task<T: Send + 'static>(
    job: &Job,
    work: impl FnOnce(Job) -> Result<T> + Send + 'static,
) -> Result<T> {
    if job.cancelled() {
        return Err("Cancelled");
    }
    let j = job.clone();
    let result = gio::spawn_blocking(move || work(j))
        .await
        .map_err(|_| "Aria couldn’t finish.")?;
    if job.cancelled() {
        return Err("Cancelled");
    }
    result
}
enum Turn {
    Continue,
    End,
    Show(&'static str, String),
}
fn ends_conversation(words: &str) -> bool {
    matches!(
        words.trim_start_matches("please "),
        "stop"
            | "stop listening"
            | "end conversation"
            | "thats all"
            | "goodbye"
            | "goodbye aria"
            | "aria stop"
    )
}

async fn model_answer(
    job: &Job,
    dir: Arc<tempfile::TempDir>,
    question: String,
    model: usize,
    gpu: bool,
    speaker: Option<Rc<RefCell<engine::SpeechInput>>>,
    early: Option<Rc<RefCell<expressive::Early>>>,
) -> Result<String> {
    job.take_partial();
    if early.is_some() {
        expressive::prepare();
    }
    let monitor = job.clone();
    let timer = glib::timeout_add_local(Duration::from_millis(45), move || {
        if !monitor.cancelled()
            && let Some(text) = monitor.take_partial()
        {
            let preview = shorten(&text, 300);
            if let Some(voice) = &early {
                voice.borrow_mut().feed(&monitor, &preview);
            }
            if let Some(input) = &speaker {
                // The final write reports any playback failure with the full reply.
                let _ = input.borrow_mut().feed(&preview, false);
            }
            update("Aria · Answering…", &preview, true);
        }
        glib::ControlFlow::Continue
    });
    let result = task(job, move |j| j.answer(dir.path(), &question, model, gpu)).await;
    timer.remove();
    result
}

async fn process(
    job: &mut Job,
    mut input: String,
    model: usize,
    speak: bool,
    gpu: bool,
    live: bool,
) -> Result<Turn> {
    let tmp = Arc::new(tempfile::tempdir().map_err(|_| "Couldn’t open temporary storage.")?);
    let follow_up = job.previous().is_some();
    if !wake::verified().await || job.cancelled() {
        return Ok(Turn::End);
    }
    if input.is_empty() {
        let d = tmp.clone();
        STATE.with_borrow_mut(|s| {
            s.display = Some(Display {
                title: if live {
                    "Aria Live · Listening…"
                } else {
                    "Listening…"
                }
                .into(),
                detail: job.previous().unwrap_or_default().into(),
                busy: true,
                review: None,
                meter: Some(job.meter.clone()),
            })
        });
        let (heard, decoder) = task(job, move |j| {
            let decoder = fast::Helper::prepare(d.path());
            Ok((j.record(d.path(), live)?, decoder))
        })
        .await?;
        if !heard {
            return Ok(Turn::End);
        }
        update("Transcribing…", "", true);
        let d = tmp.clone();
        input = task(job, move |j| j.recognize(d.path(), decoder)).await?;
    }
    if !wake::verified().await || job.cancelled() {
        return Ok(Turn::End);
    }
    update("Thinking…", &input, true);
    let words = normalize(&input);
    if live && ends_conversation(&words) {
        return Ok(Turn::End);
    }
    if !follow_up && let Some(request) = playback::parse(&input) {
        let reply = playback::run(job, request).await;
        return Ok(Turn::Show("Playback", reply));
    }
    let expressive = speak && expressive::enabled();
    let early = expressive.then(|| Rc::new(RefCell::new(expressive::Early::default())));
    let voice = (speak && !expressive && !live).then(engine::Voice::prepare);
    let streaming = (speak && !expressive && live).then(|| {
        engine::Voice::prepare()?
            .start_live(job)
            .map(|(input, playback)| (Rc::new(RefCell::new(input)), playback))
    });
    let speaker = || {
        streaming
            .as_ref()?
            .as_ref()
            .ok()
            .map(|(input, _)| input.clone())
    };
    use actions::Action;
    // Only an explicit invocation may trigger desktop actions or online requests.
    let action = actions::parse(&input);
    let answer = if let Some(reply) = clock::answer(&input) {
        reply
    } else if follow_up {
        if action.is_some() {
            "Stop listening and start a new request to run a command.".to_owned()
        } else {
            model_answer(
                job,
                tmp.clone(),
                input.clone(),
                model,
                gpu,
                speaker(),
                early.clone(),
            )
            .await?
        }
    } else {
        match action {
            Some(a @ (Action::Site(_) | Action::Launch(_) | Action::Search(_))) => {
                if live::review_action(a) {
                    return Ok(Turn::End);
                }
                return Err("Aria needs a visible review card for this action.");
            }
            Some(Action::Dictate(content)) => actions::draft(content),
            Some(Action::Write(request)) => {
                let d = tmp.clone();
                let prompt = format!("Write {request}");
                let draft = task(job, move |j| {
                    j.generate(d.path(), &prompt, model, gpu, true)
                })
                .await?;
                actions::draft(&draft)
            }
            None => {
                if let Some(text) = island::answer(&words) {
                    text
                } else if words
                    .split_whitespace()
                    .any(|s| matches!(s, "calendar" | "schedule" | "agenda" | "appointments"))
                {
                    crate::cloud::agenda(words.contains("tomorrow")).await
                } else {
                    model_answer(
                        job,
                        tmp.clone(),
                        input.clone(),
                        model,
                        gpu,
                        speaker(),
                        early.clone(),
                    )
                    .await?
                }
            }
        }
    };
    if job.cancelled() {
        return Err("Cancelled");
    }
    let text = shorten(&answer, 300);
    if let Some(early) = early {
        update("Aria · Expressive voice…", &text, true);
        let stream = early.take();
        if let Err(reason) = stream.finish(job, &text).await {
            if job.cancelled() || reason == "Playback interrupted" {
                return Ok(Turn::Show(reason, text));
            }
            update("Aria · CPU voice fallback", &text, true);
            let speech = text.clone();
            if let Err(reason) =
                task(job, move |j| engine::Voice::prepare()?.play(&j, &speech)).await
            {
                return Ok(Turn::Show(reason, text));
            }
        }
    } else if let Some(stream) = streaming {
        update("Aria Live · Speaking…", &text, true);
        let result = match stream {
            Ok((input, playback)) => {
                let sent = input.borrow_mut().feed(&text, true);
                drop(input);
                let played = playback.await.unwrap_or(Err("Voice unavailable"));
                sent.and(played)
            }
            Err(error) => Err(error),
        };
        if let Err(reason) = result {
            return Ok(Turn::Show(reason, text));
        }
    } else if let Some(voice) = voice {
        update("Aria · Speaking…", &text, true);
        let speech = text.clone();
        if let Err(reason) = task(job, move |j| voice?.play(&j, &speech)).await {
            return Ok(Turn::Show(reason, text));
        }
    }
    if live {
        job.remember(&input, &text);
        Ok(Turn::Continue)
    } else {
        Ok(Turn::Show("Aria", text))
    }
}
fn normalize(text: &str) -> String {
    text.to_lowercase()
        .replace(['.', '!', '?', ',', '’', '\''], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.into();
    }
    let prefix = s.chars().take(max - 1).collect::<String>();
    format!(
        "{}…",
        prefix.rsplit_once(' ').map_or(prefix.as_str(), |p| p.0)
    )
}
fn toggle(
    parent: &Row,
    title: &str,
    key: &'static str,
    default: bool,
    apply: fn(&mut State, bool),
) -> gtk::Switch {
    let line = section(title);
    let switch = gtk::Switch::new();
    switch.set_valign(gtk::Align::Center);
    switch.update_property(&[gtk::accessible::Property::Label(title)]);
    if matches!(key, "aria" | "aria-wake" | "aria-live") {
        line.append(&switch);
        parent.append(&line);
        let initializing = std::cell::Cell::new(true);
        crate::privacy_switch(parent, &switch, key, default, false, move |v| {
            if !initializing.replace(false) {
                stop();
            }
            STATE.with_borrow_mut(|s| apply(s, v));
        });
        return switch;
    }
    let active = crate::read(key).map_or(default, |v| v == "on");
    switch.set_active(active);
    STATE.with_borrow_mut(|s| apply(s, active));
    switch.connect_active_notify(move |t| {
        stop();
        let active = t.is_active();
        STATE.with_borrow_mut(|s| apply(s, active));
        crate::save(key, if active { "on" } else { "off" });
    });
    line.append(&switch);
    parent.append(&line);
    switch
}
pub fn settings() -> (Row, Vec<(gtk::Expander, &'static str)>) {
    let panel = panel();
    let toggle_main = toggle(&panel, "Aria", "aria", false, |s, v| s.enabled = v);
    let hint = copy("Turn on Aria to configure voice, microphone and screen access.");
    toggle_main
        .bind_property("active", &hint, "visible")
        .invert_boolean()
        .sync_create()
        .build();
    panel.append(&hint);
    let controls = col(14);
    toggle_main
        .bind_property("active", &controls, "visible")
        .sync_create()
        .build();
    panel.append(&controls);
    let prompt = row(8);
    let entry = gtk::Entry::builder()
        .placeholder_text("Ask Aria…")
        .max_length(360)
        .hexpand(true)
        .build();
    let ask = action("Ask", "soft");
    let mic = action("Listen", "soft");
    let cancel = action("Stop", "soft");
    prompt.append(&entry);
    prompt.append(&ask);
    prompt.append(&mic);
    prompt.append(&cancel);
    controls.append(&prompt);
    let status = copy("");
    status.set_selectable(true);
    controls.append(&status);
    let mut folds = Vec::new();
    let mut fold = |title: &str, keywords: &'static str| {
        let expander = gtk::Expander::new(Some(title));
        expander.add_css_class("aria-section");
        let body = col(12);
        body.set_margin_top(12);
        expander.set_child(Some(&body));
        controls.append(&expander);
        folds.push((expander, keywords));
        body
    };
    let controls = fold(
        "Model & performance",
        "qwen 4b 1.7b 0.8b 0.6b cuda vulkan vram gaming gaming mode gpu cpu",
    );
    let line = section("Qwen · 4-bit");
    let models = gtk::DropDown::from_strings(&[
        "0.6B  ·  Light",
        "0.8B  ·  Qwen3.5",
        "1.7B  ·  Balanced",
        "4B  ·  Quality",
    ]);
    let index = crate::read("aria-model")
        .and_then(|v| SIZES.iter().position(|x| *x == v))
        .unwrap_or(0);
    models.set_selected(index as u32);
    STATE.with_borrow_mut(|s| s.model = index);
    models.update_property(&[gtk::accessible::Property::Label("Aria model")]);
    models.connect_selected_notify(|menu| {
        let i = menu.selected() as usize;
        if let Some(size) = SIZES.get(i) {
            stop();
            STATE.with_borrow_mut(|s| s.model = i);
            crate::save("aria-model", size);
        }
    });
    line.append(&models);
    controls.append(&line);
    toggle(&controls, "GPU compute", "aria-gpu", false, |s, v| {
        s.gpu = v
    });
    controls.append(&copy(
        "Use CUDA for 0.8B and Vulkan for other sizes. Speech recognition stays on the CPU. Turn off to save VRAM and battery.",
    ));
    toggle(&controls, "Fullscreen glow", "aria-full", false, |s, v| {
        s.full = v
    });
    performance::settings(&controls);
    let controls = fold(
        "Voice & speech",
        "tts expressive voicedesign kokoro voice model speaker quant preview",
    );
    toggle_main.connect_active_notify(|_| expressive::refresh());
    toggle(&controls, "Speak answers", "aria-voice", true, |s, v| {
        s.speak = v
    })
    .connect_active_notify(|_| expressive::refresh());
    expressive::settings(&controls);
    let controls = fold(
        "Microphone & wake phrase",
        "input audio iphone pairing hey aria zipformer silero recognition",
    );
    controls.append(&copy(if fast::installed() {
        "Speech recognition · Parakeet TDT 0.6B V3 INT8 · 3 CPU threads · Silero 550 ms"
    } else {
        match engine::recognizer() {
            Some("distil-large-v3.5") => "Speech recognition · Distil-Whisper Large v3.5 English",
            Some("small.en") => "Speech recognition · Whisper Small English",
            Some(_) => "Speech recognition · Whisper Tiny English. Rerun setup-aria.py to upgrade.",
            None => "Speech recognition · Run setup-aria.py to install speech models.",
        }
    }));
    crate::share::mic::settings(&controls);
    wake::settings(&controls);
    let controls = fold(
        "Aria Live & permissions",
        "screen access privacy sharing permanent allow apps windows",
    );
    toggle(&controls, "Aria Live", "aria-live", false, |s, v| {
        s.live = v
    });
    toggle(
        &controls,
        "Fast voice chat · 0.8B outside sharing",
        "aria-live-fast",
        false,
        |s, v| s.live_fast = v,
    );
    live::screen_settings(&controls);
    controls.append(&copy("Open Aria Live from Quick Actions. Enable Live to start with the mic on and use Live from the waveform or Hey Aria. Speak over replies to interrupt. Tap the waveform to pause or resume the mic, or interrupt a reply. Approve actions on the card. Click × to end Live."));
    let controls = fold("Commands & Glance", "examples prompts shortcuts");
    controls.append(&copy("Try “Open Firefox”, “Look up lunar eclipses”, “Write down…” or “Draft a thank-you note”. Searches go to DuckDuckGo in your browser. Drafts open for review."));
    controls.append(&copy("Aria Glance · Select text and open Glance from Quick Actions to explain, summarize, rewrite or translate it locally."));
    let e = entry.clone();
    ask.connect_clicked(move |_| {
        let text = e.text().trim().to_owned();
        if !text.is_empty() {
            e.set_text("");
            if live::active() {
                live::send_text(&text);
            } else {
                start(text);
            }
        }
    });
    let a = ask.clone();
    entry.connect_activate(move |_| {
        if a.is_sensitive() {
            a.emit_clicked();
        }
    });
    mic.connect_clicked(|_| listen());
    cancel.connect_clicked(|_| stop());
    let weak = panel.downgrade();
    glib::timeout_add_local(Duration::from_millis(200), move || {
        if weak.upgrade().is_none() {
            stop();
            return glib::ControlFlow::Break;
        }
        if !enabled() {
            return glib::ControlFlow::Continue;
        }
        let current = display();
        let i = (models.selected() as usize).min(SIZES.len() - 1);
        let ready = engine::text_ready(i);
        let busy = live::active() || current.as_ref().is_some_and(|d| d.busy);
        ask.set_sensitive(live::active() || (ready && !busy));
        mic.set_sensitive(
            engine::ready(i) && !busy && (island::enabled() || STATE.with_borrow(|s| s.full)),
        );
        cancel.set_sensitive(current.is_some() || live::active());
        let format_answer = current
            .as_ref()
            .is_some_and(|d| d.review.is_none() && !d.detail.is_empty());
        let message = if let Some(answer) = live::current_text() {
            if answer.is_empty() {
                "Aria Live open".into()
            } else {
                answer
            }
        } else if let Some(d) = current {
            format!("{}  {}", d.title, d.detail)
        } else if !ready && SIZES[i] == "0.8B" {
            "Check the Qwen3.5 GGUF and qwen35/llama-completion in .aria.".into()
        } else if !ready {
            format!(
                "Install this model from the project folder with python3 setup-aria.py {}",
                SIZES[i]
            )
        } else if STATE.with_borrow(|s| s.gpu) && SIZES[i] != "0.8B" && !engine::gpu_installed() {
            format!(
                "Install GPU support with python3 setup-aria.py --vulkan {}",
                SIZES[i]
            )
        } else if !island::enabled() {
            "Turn on Dynamic Island to show the waveform button.".into()
        } else {
            if STATE.with_borrow(|s| s.wake) {
                "Ready · See Hey Aria above for microphone status".into()
            } else if STATE.with_borrow(|s| s.live) {
                "Aria Live ready · Microphone off".into()
            } else {
                "Ready · English voice · No background listening".into()
            }
        };
        if format_answer {
            let rich = format::markup(&message);
            if !status.uses_markup() || status.label() != rich {
                status.set_markup(&rich);
            }
        } else if status.uses_markup() || status.text() != message {
            status.set_text(&message);
        }
        glib::ControlFlow::Continue
    });
    (panel, folds)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn off_by_default_and_stop_cancels() {
        assert!(!enabled());
        listen();
        assert!(display().is_none());
        let job = Job::default();
        STATE.with_borrow_mut(|s| s.job = Some(job.clone()));
        update("Testing", "", true);
        stop();
        assert!(job.cancelled());
        assert!(display().is_none());
    }
    #[test]
    fn live_stop_is_a_complete_phrase() {
        assert!(ends_conversation(&normalize("Please stop listening!")));
        assert!(ends_conversation(&normalize("That's all.")));
        assert!(!ends_conversation(&normalize("When does the music stop?")));
    }
    #[test]
    fn normalized_input() {
        assert_eq!(normalize("  What’s Playing? "), "whats playing");
        assert_eq!(shorten("A longer phrase", 10), "A longer…");
        assert!(island::answer("what is the capital of france").is_none());
        assert!(
            island::answer("pause the music")
                .unwrap()
                .contains("unavailable")
        );
    }
}

#[cfg(test)]
#[test]
#[ignore = "shows a temporary fullscreen Aria question without recording or playing audio"]
fn fullscreen_check() {
    gtk::init().unwrap();
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("../style.css"));
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let panel = settings();
    STATE.with_borrow_mut(|s| {
        s.enabled = true;
        s.full = true;
        s.speak = false;
        s.model = 0;
    });
    let context = glib::MainContext::default();
    context.block_on(async {
        start("What is the capital of France?".into());
        for _ in 0..200 {
            glib::timeout_future(Duration::from_millis(50)).await;
            if display().is_some_and(|d| !d.busy) {
                break;
            }
        }
        assert!(display().is_some_and(|d| d.detail.to_lowercase().contains("paris")));
        assert!(STATE.with_borrow(|s| s.window.as_ref().unwrap().is_mapped()));
        stop();
        assert!(!fullscreen());
    });
    drop(panel);
}

#[cfg(test)]
#[test]
#[ignore = "displays a typed assistant query on a temporary Wayland island"]
fn island_check() {
    gtk::init().unwrap();
    let panel = island::settings();
    let aria = settings();
    STATE.with_borrow_mut(|s| {
        s.enabled = true;
        s.full = false;
        s.speak = false;
        s.model = 0;
    });
    glib::MainContext::default().block_on(async {
        for _ in 0..60 {
            glib::timeout_future(Duration::from_millis(50)).await;
            if island::enabled() {
                break;
            }
        }
        assert!(island::enabled());
        island::music("Sample track", "Test", true, [true; 3], Some(42));
        glib::timeout_future(Duration::from_millis(300)).await;
        start("What is the capital of France?".into());
        for _ in 0..200 {
            glib::timeout_future(Duration::from_millis(50)).await;
            if display().is_some_and(|d| !d.busy) {
                break;
            }
        }
        assert!(display().is_some_and(|d| d.detail.to_lowercase().contains("paris")));
        glib::timeout_future(Duration::from_millis(1500)).await;
        listen();
        assert!(display().is_none());
        STATE.with_borrow_mut(|s| s.enabled = false);
        glib::timeout_future(Duration::from_millis(300)).await;
    });
    drop(panel);
    drop(aria);
}

#[cfg(test)]
pub(crate) fn test_speech(phrase: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    engine::Job::default()
        .synthesize(dir.path(), phrase)
        .unwrap();
    let pcm = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-i"])
        .arg(dir.path().join("speech.wav"))
        .args([
            "-af",
            "adelay=750:all=1,apad=pad_dur=1",
            "-ar",
            "16000",
            "-ac",
            "1",
            "-f",
            "s16le",
            "-",
        ])
        .output()
        .unwrap();
    assert!(pcm.status.success());
    pcm.stdout
}

#[cfg(test)]
pub(crate) fn enable_for_input_test() {
    STATE.with_borrow_mut(|s| s.enabled = true);
}
