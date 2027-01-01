//! One user-visible Live session. UI state belongs to GTK. Each new turn
//! invalidates the previous job, even while its decoder is winding down.
mod access;
pub(super) use access::screen_settings;
mod audio;
mod browser;
mod chat;
mod commands;
mod desktop;
mod facts;
mod screen;

use super::*;
use commands::Command;
use desktop::Desktop;
use std::{cell::Cell, time::Instant};

thread_local! {static CURRENT:RefCell<Option<Rc<Session>>>=const{RefCell::new(None)};}

#[derive(Default)]
struct View {
    prompt: RefCell<String>,
    answer: RefCell<String>,
    status: RefCell<String>,
    mic: Cell<bool>,
    voice: Cell<bool>,
    page: Cell<usize>,
}

pub(super) fn source_changed() {
    if let Some(s) = CURRENT.with_borrow(Clone::clone)
        && s.ui.mic.get()
    {
        s.interrupt();
        s.stop_input();
        s.start_input();
    }
}

impl View {
    fn show(&self, title: &str, detail: &str) {
        self.prompt.replace(title.into());
        self.answer.replace(detail.into());
        self.page.set(0);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Cancel,
    Next,
    Approve,
    Always,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Review {
    pub stamp: Instant,
    pub page: usize,
    pub more: bool,
    pub app: bool,
}
pub(crate) fn choose(review: Review, choice: Choice) {
    let Some(s) = CURRENT.with_borrow(Clone::clone) else {
        return;
    };
    if card().and_then(|d| d.review) != Some(review) {
        return;
    }
    match choice {
        Choice::Cancel => s.dismiss("Cancelled."),
        Choice::Next if review.more => {
            s.ui.page.set(review.page + 1);
            s.last.set(Instant::now());
        }
        Choice::Approve if !review.more => s.approve(false),
        Choice::Always if review.app && !review.more => s.approve(true),
        _ => (),
    }
}
pub(crate) fn tap() {
    let Some(s) = CURRENT.with_borrow(Clone::clone) else {
        super::stop();
        return;
    };
    if s.desktop.reviewing() {
        return;
    }
    if s.job.borrow().is_some() || s.speech.get().is_some() {
        s.dismiss("Interrupted.");
    } else if s.ui.mic.get() {
        s.stop_input();
        s.ui.mic.set(false);
    } else {
        s.ui.mic.set(true);
        s.start_input();
    }
}
pub(super) fn card() -> Option<Display> {
    let s = CURRENT.with_borrow(Clone::clone)?;
    let prompt = s.ui.prompt.borrow();
    let answer = s.ui.answer.borrow();
    let talking = s.speech.get().is_some();
    let mut title = if !s.ui.mic.get() && s.job.borrow().is_none() {
        "Tap to speak".to_string()
    } else {
        s.ui.status.borrow().clone()
    };
    let mut detail = if talking || answer.is_empty() {
        if prompt.as_str() == "Listening…" {
            String::new()
        } else {
            prompt.clone()
        }
    } else {
        answer.clone()
    };
    let review = s.desktop.review_info().map(|(stamp, app, summary)| {
        detail = summary;
        // A page is part of the click identity. Only the last page offers approval.
        let page = s.ui.page.get();
        let count = detail.chars().count().div_ceil(88).max(1);
        let more = page + 1 < count;
        title = if count > 1 {
            format!("Review · {}/{}", page + 1, count)
        } else {
            "Review action".into()
        };
        detail = detail.chars().skip(page * 88).take(88).collect();
        Review {
            stamp,
            app,
            more,
            page,
        }
    });
    if s.desktop.share.borrow().is_some() {
        title.push_str(" · Screen on");
    }
    Some(Display {
        title,
        detail,
        review,
        busy: s.ui.mic.get() || s.job.borrow().is_some(),
        meter: (s.ui.mic.get() && !s.speaking.get()).then(|| s.meter.clone()),
    })
}

pub(super) fn send_text(text: &str) {
    if let Some(s) = CURRENT.with_borrow(Clone::clone) {
        s.submit(text.to_owned());
    }
}
pub(super) fn current_text() -> Option<String> {
    CURRENT.with_borrow(|v| v.as_ref().map(|s| s.ui.answer.borrow().clone()))
}
pub(crate) fn active() -> bool {
    CURRENT.with_borrow(Option::is_some)
}
pub(crate) fn close() {
    let session = CURRENT.with(|s| s.take());
    if let Some(s) = session {
        s.ended.set(true);
        s.interrupt();
        s.desktop.reset();
        s.stop_input();
        s.chat.take();
        expressive::unload_idle(true);
    }
}
pub(crate) fn toggle() {
    if active() {
        close()
    } else {
        open(true, None);
    }
}
pub(super) fn invoke(manual: bool) -> bool {
    if !STATE.with_borrow(|s| s.live && !s.full) || !engine::root().join("live-audio").is_file() {
        return false;
    }
    open(manual, None)
}

pub(super) fn review_action(action: actions::Action<'_>) -> bool {
    reviewable(action).is_some_and(|pending| open(true, Some(pending)))
}
fn reviewable(action: actions::Action<'_>) -> Option<desktop::Pending> {
    use desktop::Pending;
    Some(match action {
        actions::Action::Site(host) => Pending::Browser(browser::Plan::Site(host)),
        actions::Action::Launch(name) if name.eq_ignore_ascii_case("firefox") => {
            Pending::Browser(browser::Plan::Firefox)
        }
        actions::Action::Launch(name) => Pending::Launch(name.into()),
        actions::Action::Search(query) => Pending::Search(query.into()),
        _ => return None,
    })
}

struct Session {
    ui: View,

    meter: engine::Meter,
    ended: Cell<bool>,
    job: RefCell<Option<Job>>,
    early: RefCell<Option<expressive::Early>>,
    memory: RefCell<Job>,
    chat: RefCell<Option<chat::Chat>>,
    input: RefCell<Option<audio::Input>>,
    generation: Cell<u64>,
    speech: Cell<Option<u32>>,
    ready: Cell<bool>,
    finalizing: Cell<bool>,
    speaking: Cell<bool>,
    echo_until: Cell<Instant>,
    last: Cell<Instant>,
    idle: Cell<Duration>,

    desktop: Desktop,
    youtube: Cell<Option<Instant>>,
}
fn open(manual: bool, site: Option<desktop::Pending>) -> bool {
    if !enabled() || (!cfg!(test) && !island::assistant_available()) {
        return false;
    }
    super::stop();
    let s = new_session(manual);
    begin(s, site)
}
fn new_session(manual: bool) -> Rc<Session> {
    Rc::new(Session {
        ui: View::default(),
        meter: Default::default(),
        ended: Cell::new(false),
        job: Default::default(),
        memory: Default::default(),
        chat: Default::default(),
        early: Default::default(),
        input: Default::default(),
        generation: Cell::new(0),
        speech: Cell::new(None),
        ready: Cell::new(false),
        finalizing: Cell::new(false),
        speaking: Cell::new(false),
        echo_until: Cell::new(Instant::now()),
        last: Cell::new(Instant::now()),
        idle: Cell::new(Duration::from_secs(if manual { 60 } else { 8 })),

        desktop: Default::default(),
        youtube: Cell::new(None),
    })
}
fn begin(s: Rc<Session>, site: Option<desktop::Pending>) -> bool {
    CURRENT.with_borrow_mut(|slot| *slot = Some(s.clone()));
    let ui = &s.ui;
    let weak = Rc::downgrade(&s);
    glib::timeout_add_local(Duration::from_millis(24), move || {
        if let Some(s) = weak.upgrade()
            && !s.ended.get()
        {
            s.tick();
            glib::ControlFlow::Continue
        } else {
            glib::ControlFlow::Break
        }
    });
    let weak = Rc::downgrade(&s);
    glib::spawn_future_local(async move {
        loop {
            let unlocked = wake::verified().await;
            let Some(s) = weak.upgrade().filter(|s| !s.ended.get()) else {
                break;
            };
            if !unlocked {
                close();
                break;
            }
            // Polling the lock state must never start an inference worker.
            if !cfg!(test) && !island::assistant_available() {
                close();
                break;
            }
            let config = s.chat_config();
            if s.chat.borrow().as_ref().is_some_and(|c| {
                c.config != config
                    || (s.job.borrow().is_none() && s.last.get().elapsed() >= MODEL_IDLE)
            }) {
                s.chat.take();
            }

            drop(s);
            glib::timeout_future(Duration::from_secs(1)).await;
            if weak.strong_count() == 0 {
                break;
            }
        }
    });
    let (mic, voice) = STATE.with_borrow(|s| (s.live, s.speak));
    ui.voice.set(voice);
    if let Some(host) = site {
        // A one-shot voice request needs confirmation only, not a fresh recording or capture.
        s.review_launch(host);
        return true;
    }
    ui.mic.set(mic);
    if mic {
        ui.status.replace("Listening…".into());
        s.start_input();
    }
    if let Some(source) = access::source() {
        s.use_source(&source);
    }
    true
}

fn quick_reply(question: &str) -> Option<&'static str> {
    match normalize(question).as_str() {
        "hi" | "hello" | "hello aria" | "hey aria" | "hi aria" => Some("Hi. How can I help?"),
        "aria" => Some("What would you like me to do?"),
        "are you listening" | "are you there" | "aria are you there" => Some("I'm here."),
        "thanks" | "thank you" | "thanks aria" | "thank you aria" => Some("You're welcome."),
        "good morning" => Some("Good morning."),
        "good evening" => Some("Good evening."),
        _ => None,
    }
}
// Only warm models for likely long-form prompts. Partial speech never goes
// to the model, browser, desktop controls or a network service.
fn predict_chat(text: &str) -> bool {
    let text = normalize(actions::request(text));
    let first = text.split_whitespace().next().unwrap_or_default();
    text.split_whitespace().count() >= 4
        && (matches!(
            first,
            "explain" | "compare" | "summarize" | "brainstorm" | "write" | "draft" | "why"
        ) || text.starts_with("how does ")
            || text.starts_with("tell me about "))
        && !screen::visual(&text)
        && actions::parse(&text).is_none()
}
impl Session {
    async fn play_reply(&self, job: &Job, text: &str, stream: Option<expressive::Early>) {
        let speech = shorten(text, 300);
        let fallback = if stream.is_none()
            && let Some(path) = expressive::cached(&speech)
        {
            task(job, move |j| j.play_cache(&path)).await.is_err()
        } else if let Some(early) = stream {
            matches!(early.finish(job,&speech).await,Err(e) if e!="Playback interrupted")
        } else {
            true
        };
        if fallback
            && !job.cancelled()
            && task(job, move |j| engine::Voice::prepare()?.play(&j, &speech))
                .await
                .is_err()
            && !job.cancelled()
        {
            self.ui.status.replace("Voice unavailable".into());
        }
    }
    fn chat_config(&self) -> chat::Config {
        STATE.with_borrow(|s| chat::Config {
            model: if self.desktop.share.borrow().is_some() && engine::text_ready(3) {
                3
            } else if s.live_fast && engine::text_ready(1) {
                1
            } else {
                s.model
            },
            gpu: s.gpu && !performance::paused(),
        })
    }
    fn ensure_chat(&self) -> chat::Chat {
        let config = self.chat_config();

        let mut slot = self.chat.borrow_mut();
        if slot.as_ref().is_none_or(|c| c.config != config) {
            *slot = Some(chat::Chat::start(config));
        }
        slot.as_ref().unwrap().clone()
    }
    fn interrupt(&self) {
        if let Some(j) = self.job.take() {
            j.cancel();
        }
        self.early.take();
        self.speech.set(None);
        self.speaking.set(false);
        self.desktop.clear_review();

        self.last.set(Instant::now());
    }
    fn input_failed(&self, message: &str) {
        self.stop_input();
        self.ui.mic.set(false);
        self.dismiss(message);
    }
    fn stop_input(&self) {
        self.generation.set(self.generation.get() + 1);
        self.input.take();
        self.ready.set(false);

        self.speech.set(None);
    }
    fn start_input(self: &Rc<Self>) {
        self.last.set(Instant::now());
        if crate::share::mic::waiting() {
            return;
        }
        // Reserve the input before dispatch so a delayed worker cannot take
        // the pipe from a newer Live session.
        let source = crate::share::mic::capture();
        let weak = Rc::downgrade(self);
        let generation = self.generation.get();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                if !wake::unlocked() {
                    return Err("Unlock your session to speak.");
                }
                audio::Input::start(source?)
            })
            .await
            .unwrap_or(Err("Couldn’t open the microphone."));
            let Some(s) = weak.upgrade().filter(|s| s.generation.get() == generation) else {
                return;
            };
            match result {
                Ok(input) => {
                    s.input.replace(Some(input));
                }
                Err(e) => {
                    s.input_failed(e);
                }
            }
        });
    }
    fn audio(self: &Rc<Self>, event: audio::Event) {
        use audio::Event::*;
        match event {
            Meter(level) => {
                self.meter.push(level);
            }
            Ready => self.ready.set(true),
            Onset(id) => {
                if Instant::now() < self.echo_until.get() {
                    return;
                }
                self.interrupt();
                self.speech.set(Some(id));
                self.finalizing.set(false);
                self.ui.show("Listening…", "");
            }
            Partial(id, text) if self.speech.get() == Some(id) => {
                self.ui.prompt.replace(text.clone());
                if !self.finalizing.get() && !performance::paused() && predict_chat(&text) {
                    self.ensure_chat();
                    if self.ui.voice.get() && expressive::enabled() {
                        expressive::prepare();
                    }
                }
            }
            Endpoint(id) if self.speech.get() == Some(id) => self.finalizing.set(true),
            Final(id, text) if self.speech.get() == Some(id) => {
                self.speech.set(None);
                if text.is_empty() {
                    self.ui.show("Try again", "I didn’t catch that.")
                } else {
                    self.submit(text)
                }
            }
            _ => (),
        }
    }
    fn tick(self: &Rc<Self>) {
        let playing = self.job.borrow().as_ref().is_some_and(Job::playing);
        if playing
            && self
                .input
                .borrow()
                .as_ref()
                .is_some_and(|i| i.sink().is_none())
        {
            self.echo_until
                .set(Instant::now() + Duration::from_millis(300));
        }
        let events = self
            .input
            .borrow()
            .as_ref()
            .map(|i| i.events.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for event in events {
            self.audio(event);
            if self.ended.get() {
                return;
            }
        }
        if self.input.borrow_mut().as_mut().is_some_and(|i| !i.alive()) {
            self.input_failed("Microphone disconnected. Check your input and tap to retry.");
        }
        self.poll_desktop();
        let busy = self.job.borrow().is_some();
        let talking = self.speech.get().is_some();
        if !busy
            && !talking
            && !self.desktop.reviewing()
            && self.last.get().elapsed() > self.idle.get()
        {
            close();
            return;
        }
        if let Some(j) = self.job.borrow().as_ref()
            && !self.speaking.get()
            && let Some(part) = j.take_partial()
        {
            self.ui.answer.replace(part.clone());
            if let Some(early) = self.early.borrow_mut().as_mut() {
                early.feed(j, &part)
            }
        }
        let status = if self.desktop.reviewing() {
            "Waiting for approval"
        } else if talking {
            if self.finalizing.get() {
                "Transcribing…"
            } else {
                "Listening…"
            }
        } else if playing {
            "Speaking"
        } else if self.speaking.get() {
            "Preparing voice…"
        } else if busy {
            "Thinking…"
        } else if !self.ui.mic.get() {
            "Tap to speak"
        } else if crate::share::mic::waiting() {
            "Waiting for iPhone"
        } else if !self.ready.get() {
            "Starting microphone…"
        } else if self
            .input
            .borrow()
            .as_ref()
            .is_some_and(|i| i.sink().is_none())
        {
            "Listening · manual interrupt"
        } else {
            "Listening"
        };
        if *self.ui.status.borrow() != status {
            self.ui.status.replace(status.into());
        }
    }
}

impl Session {
    fn submit(self: &Rc<Self>, question: String) {
        self.interrupt();
        if let Some(request) = playback::parse(&question) {
            let job = Job::default();
            self.job.replace(Some(job.clone()));
            self.ui.show(&question, "");
            let s = self.clone();
            glib::spawn_future_local(async move {
                if !wake::verified().await {
                    if !job.cancelled() {
                        close();
                    }
                    return;
                }
                if job.cancelled() {
                    return;
                }
                let reply = playback::run(&job, request).await;
                if !job.cancelled() {
                    s.ui.show(&question, &reply);
                    s.job.take();
                    s.last.set(Instant::now());
                }
            });
            return;
        }
        let cmd = commands::parse(&question);
        match cmd {
            Command::End => return close(),
            Command::Interrupt => return self.dismiss("Interrupted."),
            Command::Mute => {
                self.ui.voice.set(false);
                return self.dismiss("Voice off.");
            }
            Command::Share => {
                return self.dismiss("Choose a source in Settings → Aria → Screen access.");
            }
            Command::Unshare => {
                access::disable();
                return self.unshare("Screen access off.");
            }
            Command::Read | Command::Ask => (),
            _ => {
                if let Err(e) = self.request(cmd) {
                    self.ui.show(&question, e);
                }
                return;
            }
        }
        if self
            .desktop
            .share
            .borrow()
            .as_ref()
            .is_some_and(|s| s.acting)
        {
            self.ui
                .show(&question, "Wait for the previous action to finish.");
            return;
        }
        let youtube = self
            .youtube
            .get()
            .is_some_and(|t| t.elapsed() < Duration::from_secs(180));
        if let Some(plan) = browser::parse(&question, youtube) {
            return self.review_launch(desktop::Pending::Browser(plan));
        }
        if let Some(pending) = actions::parse(&question).and_then(reviewable) {
            return self.review_launch(pending);
        }
        let local_reply =
            clock::answer(&question).or_else(|| quick_reply(&question).map(str::to_owned));
        let facts = facts::parse(&question, self.desktop.share.borrow().is_some());
        if let Some(facts::Request::Weather(city)) = facts {
            return self.review(desktop::Pending::Weather(city));
        }
        let picture = if local_reply.is_none()
            && facts.is_none()
            && screen::visual(&question)
            && !matches!(cmd, Command::Read)
        {
            self.desktop
                .share
                .borrow()
                .as_ref()
                .map(|s| s.target.clone())
        } else {
            None
        };
        let screen = match self
            .desktop
            .share
            .borrow()
            .as_ref()
            .filter(|_| local_reply.is_none() && facts.is_none() && picture.is_none())
            .map(|s| s.text(&question))
            .transpose()
        {
            Ok(value) => value.unwrap_or_default(),
            Err(e) => {
                self.ui.show(&question, e);
                return;
            }
        };
        let job = self
            .memory
            .borrow()
            .turn(self.input.borrow().as_ref().and_then(audio::Input::sink));
        self.job.replace(Some(job.clone()));
        let speak = self.ui.voice.get();
        let direct = local_reply.is_some() || facts.is_some();
        let fast_voice = direct && speak && expressive::compact_replies();
        if speak && !fast_voice && expressive::enabled() {
            // Wait for local facts before allocating CUDA. Many have an exact clip.
            if picture.is_some() {
                expressive::prepare();
            }
            self.early.replace(Some(expressive::Early::default()));
        }
        self.ui.show(
            &question,
            if picture.is_some() {
                "Looking at the shared window…"
            } else {
                ""
            },
        );
        let s = self.clone();
        glib::spawn_future_local(async move {
            if job.cancelled() {
                return;
            }
            let result = match local_reply {
                Some(reply) => Ok(reply),
                None => {
                    if let Some(request) = facts {
                        task(&job, move |_| facts::lookup(request)).await
                    } else if let Some(window) = picture {
                        let q = question.clone();
                        task(&job, move |j| screen::see(j, window, q)).await
                    } else {
                        s.answer(&job, &question, screen).await
                    }
                }
            };
            if job.cancelled() {
                return;
            }
            let stream = s.early.take();
            match result {
                Ok(text) => {
                    s.ui.show(&question, &text);
                    s.memory.borrow_mut().remember(&question, &text);
                    if speak {
                        s.speaking.set(true);
                        s.play_reply(&job, &text, stream).await;
                    }
                }
                Err(e) => {
                    s.ui.show(&question, e);
                    job.cancel();
                }
            }
            if !job.cancelled() || s.job.borrow().as_ref().is_some_and(Job::cancelled) {
                s.job.take();
                s.speaking.set(false);
                s.last.set(Instant::now());
            }
        });
    }
    async fn answer(&self, job: &Job, question: &str, screen: String) -> Result<String> {
        if matches!(commands::parse(question), Command::Read) {
            return if screen.is_empty() {
                Err("Choose a window in Settings → Aria → Screen access.")
            } else {
                Ok(screen)
            };
        }
        if let Some(actions::Action::Dictate(text)) = actions::parse(question) {
            return Ok(text.to_owned());
        }
        let words = normalize(question);
        if screen.is_empty() {
            if let Some(text) = island::answer(&words) {
                return Ok(text);
            }
            if words
                .split_whitespace()
                .any(|s| matches!(s, "calendar" | "schedule" | "agenda" | "appointments"))
            {
                return Ok(crate::cloud::agenda(words.contains("tomorrow")).await);
            }
        }
        if self.early.borrow().is_some() {
            expressive::prepare();
        }
        let chat = self.ensure_chat();
        let q = question.to_owned();
        task(job, move |j| chat.answer(&j, &q, &screen)).await
    }
}

#[test]
#[ignore = "needs an unlocked GTK session and live-chat with 0.8B. Simulated mic events only"]
fn panel_turns() {
    gtk::init().unwrap();
    STATE.with_borrow_mut(|s| {
        s.enabled = true;
        s.model = 1;
        s.speak = false;
        s.live = false;
    });
    let sandbox = std::env::var_os("ARIA_PERMISSION_TEST").map(std::path::PathBuf::from);
    if let Some(dir) = &sandbox {
        assert!(dir.starts_with("/tmp") && glib::user_data_dir() == *dir);
        assert_eq!(
            glib::find_program_in_path("firefox").unwrap(),
            dir.join("firefox")
        );
        access::test_monitor();
    }
    toggle();
    let s = CURRENT.with_borrow(|c| c.clone()).unwrap();
    let wait =
        |ms| glib::MainContext::default().block_on(glib::timeout_future(Duration::from_millis(ms)));
    wait(1250);
    assert!(s.chat.borrow().is_none() && !expressive::resident());
    assert!(!s.ui.mic.get() && s.desktop.share.borrow().is_none());
    let click = |choice| {
        let frame = display().unwrap();
        let review = frame.review.unwrap();
        let x = match choice {
            Choice::Cancel => 70.,
            Choice::Always => 220.,
            _ => 365.,
        };
        let h = frame.height() as f64;
        assert_eq!(review.hit(440., h, x, 35.), None);
        let hit = review.hit(440., h, x, h - 39.).unwrap();
        assert_eq!(hit, choice);
        choose(review, hit);
    };
    assert!(display().unwrap().detail.is_empty());
    s.audio(audio::Event::Onset(51));
    s.audio(audio::Event::Final(51, "Open google.com".into()));
    assert!(s.desktop.reviewing());
    assert_eq!(
        s.ui.answer.borrow().as_str(),
        "Open https://google.com in Firefox"
    );
    click(Choice::Cancel);
    s.submit("Search for a very long question that should never fit on one page and needs another page before the action can be approved.".into());
    let old = display().unwrap().review.unwrap();
    assert!(old.more);
    click(Choice::Next);
    assert_ne!(display().unwrap().review.unwrap(), old);
    click(Choice::Cancel);
    s.submit("Share screen".into());
    assert!(display().unwrap().detail.contains("Settings"));
    assert!(s.desktop.share.borrow().is_none());
    send_text("Open Firefox");
    choose(old, Choice::Cancel);
    assert!(display().unwrap().review.is_some());
    if let Some(dir) = &sandbox {
        assert!(display().unwrap().review.unwrap().app);
        click(Choice::Always);
        wait(450);
        s.submit("Open Firefox".into());
        assert!(!s.desktop.reviewing());
        wait(450);
        assert_eq!(std::fs::read_to_string(dir.join("launches")).unwrap(), "xx");
        s.submit("Open YouTube".into());
        assert!(s.desktop.reviewing() && !display().unwrap().review.unwrap().app);
        click(Choice::Cancel);
        access::test_revoke();
    } else {
        click(Choice::Cancel);
    }
    s.submit("Open Firefox".into());
    assert!(s.desktop.reviewing());
    click(Choice::Cancel);
    assert!(!s.desktop.reviewing());
    s.submit("Yeah open Firefox, then go to YouTube. Okay then play Judelow.".into());
    assert!(s.desktop.reviewing());
    assert!(s.ui.answer.borrow().as_str().contains("judelow"));
    click(Choice::Cancel);
    if let Some(sink) = std::env::var_os("ARIA_TEST_SINK") {
        let sink = std::path::PathBuf::from(sink);
        assert_eq!(
            std::env::split_paths(&std::env::var_os("PATH").unwrap())
                .find(|p| p.join("pw-play").is_file())
                .unwrap(),
            sink
        );
        let phrase = expressive::cached("You're welcome.").unwrap();
        std::fs::write(sink.join("audio.raw"), []).unwrap();
        s.ui.voice.set(true);
        s.submit("Thanks!".into());
        wait(650);
        assert!(s.chat.borrow().is_none() && !expressive::resident() && s.job.borrow().is_none());
        assert!(std::fs::read(phrase).unwrap() == std::fs::read(sink.join("audio.raw")).unwrap());
        s.ui.voice.set(false);
    }
    s.submit("List five European countries".into());
    let first = s.job.borrow().clone().unwrap();
    s.audio(audio::Event::Onset(1));
    assert!(first.cancelled());
    s.audio(audio::Event::Partial(1, "What is".into()));
    s.audio(audio::Event::Onset(2));
    s.audio(audio::Event::Final(1, "Open Firefox".into()));
    assert!(!s.desktop.reviewing());
    s.audio(audio::Event::Final(
        2,
        "What is the capital of France?".into(),
    ));
    for _ in 0..400 {
        wait(50);
        if s.job.borrow().is_none() {
            break;
        }
    }
    assert!(
        s.ui.answer.borrow().as_str().contains("Paris"),
        "{}",
        s.ui.answer.borrow().as_str()
    );
    assert!(s.chat.borrow().is_some());
    s.last.set(Instant::now() - MODEL_IDLE);
    wait(2200);
    assert!(s.chat.borrow().is_none());
    assert!(s.memory.borrow().previous().is_some());
    s.submit("Stop sharing".into());
    assert!(s.memory.borrow().previous().is_none());
    s.submit("Stop listening.".into());
    assert!(!active());
    if let Some(dir) = sandbox {
        STATE.with_borrow_mut(|state| state.live = true);
        review_action(actions::Action::Site("google.com".into()));
        let review = CURRENT.with_borrow(Clone::clone).unwrap();
        assert!(review.desktop.reviewing() && !review.ui.mic.get());
        assert!(review.desktop.share.borrow().is_none());
        assert_eq!(
            review.ui.answer.borrow().as_str(),
            "Open https://google.com in Firefox"
        );
        click(Choice::Approve);
        wait(500);
        assert_eq!(
            std::fs::read_to_string(dir.join("launches")).unwrap(),
            "xxx"
        );
        close();
    }
}

#[test]
fn predictive_routing() {
    for phrase in [
        "Explain how a battery works",
        "Why is the sky blue",
        "Can you tell me about Rust",
    ] {
        assert!(predict_chat(phrase), "{phrase}");
    }
    for phrase in [
        "Open Firefox then go to YouTube",
        "what time is it",
        "What is on my screen",
        "hello",
        "please click on the green button",
        "write down this number",
    ] {
        assert!(!predict_chat(phrase), "{phrase}");
    }
    assert_eq!(quick_reply("Thank you, Aria!"), Some("You're welcome."));
    assert_eq!(quick_reply("Hello, please open Firefox"), None);
}

#[test]
fn review_survives_only_while_valid() {
    for advance in [false, true] {
        let session = new_session(true);
        CURRENT.with_borrow_mut(|slot| *slot = Some(session.clone()));
        session.review(desktop::Pending::Search("a".repeat(102)));
        let first = card().unwrap();
        assert!(first.review.unwrap().more);
        session.ui.show("Another event", "Unrelated status");
        assert_eq!(card().unwrap().detail, first.detail);
        if advance {
            choose(first.review.unwrap(), Choice::Next);
            assert!(!card().unwrap().review.unwrap().more);
        }
        let last = card().unwrap().review.unwrap();
        session.input_failed("Disconnected");
        assert!(card().unwrap().review.is_none());
        choose(last, Choice::Approve);
        assert!(session.job.borrow().is_none());
        assert_eq!(card().unwrap().detail, "Disconnected");
        close();
    }
}
#[test]
fn action_policy_covers_fallback() {
    use actions::Action;
    use desktop::Pending;
    assert!(matches!(
        reviewable(Action::Launch("Files")),
        Some(Pending::Launch(_))
    ));
    assert!(matches!(
        reviewable(Action::Site("example.org".into())),
        Some(Pending::Browser(_))
    ));
    assert!(matches!(
        reviewable(Action::Search("a")),
        Some(Pending::Search(_))
    ));
    assert!(reviewable(Action::Dictate("example")).is_none());
}
