mod actions;
mod engine;
pub(crate) mod visual;
use crate::{island, ui::*};
use engine::{Job, Result, SIZES};
use gtk::{Box as Row, gio, glib, prelude::*};
use std::{cell::RefCell, sync::Arc, time::Duration};

#[derive(Default)]
struct State {
    enabled: bool,
    full: bool,
    speak: bool,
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
}
impl Display {
    pub fn height(&self) -> i32 {
        if self.detail.is_empty() {
            return 132;
        }
        let lines = self.detail.chars().count().div_ceil(38).clamp(1, 8) as i32;
        148 + lines * 21
    }
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
pub fn enabled() -> bool {
    STATE.with_borrow(|s| s.enabled)
}
pub fn display() -> Option<Display> {
    STATE.with_borrow(|s| s.display.clone())
}
pub fn fullscreen() -> bool {
    STATE.with_borrow(|s| s.window.is_some())
}
pub fn stop() {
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
        })
    });
}
pub fn listen() {
    if !enabled() {
        return;
    }
    if display().is_some() {
        stop();
        return;
    }
    start(String::new());
}
fn start(input: String) {
    if !enabled() {
        return;
    }
    stop();
    let job = Job::default();
    let (model, full, speak, gpu) = STATE.with_borrow_mut(|s| {
        s.job = Some(job.clone());
        (s.model, s.full, s.speak, s.gpu)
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
    glib::spawn_future_local(async move {
        let answer = if engine::ready(model) {
            process(&job, input, model, speak, gpu).await
        } else {
            Err("Install the selected model. See Settings → Aira.")
        };
        if job.cancelled() {
            return;
        }
        match answer {
            Ok((title, reply)) => update(title, &reply, false),
            Err(message) => update("Aira", message, false),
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
        .map_err(|_| "Aira couldn’t finish.")?;
    if job.cancelled() {
        return Err("Cancelled");
    }
    result
}
async fn process(
    job: &Job,
    mut input: String,
    model: usize,
    speak: bool,
    gpu: bool,
) -> Result<(&'static str, String)> {
    let tmp = Arc::new(tempfile::tempdir().map_err(|_| "Couldn’t open temporary storage.")?);
    let voice = speak.then(engine::Voice::prepare);
    if input.is_empty() {
        let d = tmp.clone();
        task(job, move |j| j.record(d.path())).await?;
        update("Transcribing…", "", true);
        let d = tmp.clone();
        input = task(job, move |j| j.transcribe(d.path())).await?;
    }
    update("Thinking…", &input, true);
    let words = normalize(&input);
    use actions::Action;
    let answer = match actions::parse(&input) {
        Some(Action::Launch(name)) => actions::launch(name)?,
        Some(Action::Search(query)) => actions::search(query).await?,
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
                let d = tmp.clone();
                task(job, move |j| j.answer(d.path(), &input, model, gpu)).await?
            }
        }
    };
    if job.cancelled() {
        return Err("Cancelled");
    }
    let text = shorten(&answer, 300);
    if let Some(voice) = voice {
        update("Aira", &text, true);
        let speech = text.clone();
        if let Err(reason) = task(job, move |j| voice?.play(&j, &speech)).await {
            return Ok((reason, text));
        }
    }
    Ok(("Aira", text))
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
pub fn settings() -> Row {
    let panel = panel();
    let toggle_main = toggle(&panel, "Aira", "aira", false, |s, v| s.enabled = v);
    panel.append(&copy("Local assistant. Click the round waveform button beside the island to speak. Click the top-right panel to stop."));
    let controls = col(14);
    toggle_main
        .bind_property("active", &controls, "visible")
        .sync_create()
        .build();
    panel.append(&controls);
    controls.append(&copy(match engine::recognizer() {
        Some("distil-large-v3.5") => "Speech recognition · Distil-Whisper Large v3.5 English",
        Some("small.en") => "Speech recognition · Whisper Small English",
        Some(_) => "Speech recognition · Whisper Tiny English. Rerun setup-aira.py to upgrade.",
        None => "Speech recognition · Run setup-aira.py to install Whisper.",
    }));
    controls.append(&copy("Try “Open Firefox”, “Look up lunar eclipses”, “Write down…” or “Draft a thank-you note”. Searches go to DuckDuckGo in your browser. Drafts open for review."));
    let line = section("Qwen3 · 4-bit");
    let models =
        gtk::DropDown::from_strings(&["0.6B  ·  Light", "1.7B  ·  Balanced", "4B  ·  Quality"]);
    let index = crate::read("aira-model")
        .and_then(|v| SIZES.iter().position(|x| *x == v))
        .unwrap_or(0);
    models.set_selected(index as u32);
    STATE.with_borrow_mut(|s| s.model = index);
    models.update_property(&[gtk::accessible::Property::Label("Aira model")]);
    models.connect_selected_notify(|menu| {
        let i = menu.selected() as usize;
        if let Some(size) = SIZES.get(i) {
            stop();
            STATE.with_borrow_mut(|s| s.model = i);
            crate::save("aira-model", size);
        }
    });
    line.append(&models);
    controls.append(&line);
    toggle(&controls, "GPU compute", "aira-gpu", false, |s, v| {
        s.gpu = v
    });
    controls.append(&copy(
        "Use Vulkan for Qwen replies. Speech stays on the CPU. Turn off to save VRAM and battery.",
    ));
    toggle(&controls, "Fullscreen glow", "aira-full", false, |s, v| {
        s.full = v
    });
    toggle(&controls, "Speak answers", "aira-voice", true, |s, v| {
        s.speak = v
    });
    let prompt = row(8);
    let entry = gtk::Entry::builder()
        .placeholder_text("Ask Aira…")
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
    let e = entry.clone();
    ask.connect_clicked(move |_| {
        let text = e.text().trim().to_owned();
        if !text.is_empty() {
            e.set_text("");
            start(text);
        }
    });
    let a = ask.clone();
    entry.connect_activate(move |_| {
        if a.is_sensitive() {
            a.emit_clicked();
        }
    });
    mic.connect_clicked(|_| start(String::new()));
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
        let i = models.selected().min(2) as usize;
        let ready = engine::ready(i);
        let busy = current.as_ref().is_some_and(|d| d.busy);
        ask.set_sensitive(ready && !busy);
        mic.set_sensitive(ready && !busy && (island::enabled() || STATE.with_borrow(|s| s.full)));
        cancel.set_sensitive(current.is_some());
        let message = if let Some(d) = current {
            format!("{}  {}", d.title, d.detail)
        } else if !ready {
            format!(
                "Install this model from the project folder with python3 setup-aira.py {}",
                SIZES[i]
            )
        } else if STATE.with_borrow(|s| s.gpu) && !engine::gpu_installed() {
            format!(
                "Install GPU support with python3 setup-aira.py --vulkan {}",
                SIZES[i]
            )
        } else if !island::enabled() {
            "Turn on Dynamic Island to show the waveform button.".into()
        } else {
            "Ready · English voice · No background listening".into()
        };
        if status.text() != message {
            status.set_text(&message);
        }
        glib::ControlFlow::Continue
    });
    panel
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
#[ignore = "shows a temporary fullscreen Aira question without recording or playing audio"]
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
    let aira = settings();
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
    drop(aira);
}
