use super::*;
use crate::ancs::overlay::Overlay;
use screen::{Control, Share, Update, Window};

pub(super) enum Pending {
    Launch(String),
    Browser(browser::Plan),
    Search(String),
    Weather(String),
    Window(Control, u64),
}
struct PendingReview {
    action: Pending,
    key: Option<(String, String)>,
    summary: String,
    started: Instant,
}
#[derive(Default)]
pub(super) struct Desktop {
    pub share: RefCell<Option<Share>>,
    pending: RefCell<Option<PendingReview>>,
    preparing: RefCell<Option<(Control, u64)>>,
    guide: RefCell<Option<(String, Instant)>>,
    overlay: RefCell<Option<Overlay>>,
}
impl Desktop {
    pub fn review_info(&self) -> Option<(Instant, bool, String)> {
        self.pending
            .borrow()
            .as_ref()
            .map(|r| (r.started, r.key.is_some(), r.summary.clone()))
    }
    pub fn reviewing(&self) -> bool {
        self.pending.borrow().is_some()
    }
    pub fn clear_review(&self) {
        self.pending.take();
        self.preparing.take();
        self.guide.take();
        if let Some(overlay) = self.overlay.borrow().as_ref() {
            let _ = overlay.display.send(None);
        }
    }
    pub fn reset(&self) {
        self.clear_review();
        self.share.take();
        self.overlay.take();
    }
}
impl Session {
    pub(super) fn unshare(&self, message: &str) {
        self.interrupt();
        self.desktop.reset();
        self.memory.take();
        self.chat.take();
        self.ui.show("Sharing ended", message);
    }
    pub(super) fn use_source(&self, window: &Window) {
        self.interrupt();
        self.desktop.reset();
        self.memory.take();
        self.chat.take();
        match Share::start(window) {
            Ok(share) => {
                self.ui
                    .show("Screen access", &format!("Sharing · {}", share.name));
                self.desktop.share.replace(Some(share));
            }
            Err(e) => {
                self.ui.show("Sharing unavailable", e);
            }
        }
    }
    pub(super) fn dismiss(&self, message: &str) {
        self.interrupt();
        self.ui.show("Aria Live", message);
    }
    pub(super) fn request(&self, cmd: Command<'_>) -> Result<()> {
        let mut sharing = self.desktop.share.borrow_mut();
        let share = sharing
            .as_mut()
            .ok_or("Choose a source in Settings → Aria → Screen access.")?;
        if share.target.display.is_some() && !matches!(cmd, Command::Guide(_)) {
            return Err(
                "Entire screen is view only. Share one window to click, type or navigate inside it.",
            );
        }
        if share.acting {
            return Err("Wait for the previous action to finish.");
        }
        let control = match cmd {
            Command::Guide(text) | Command::Click(text) => {
                let name = commands::label(text);
                let click = matches!(cmd, Command::Click(_));
                let (hit, frame) = share.find(name, click)?;
                let mut overlay = self.desktop.overlay.borrow_mut();
                overlay
                    .get_or_insert_with(Overlay::start)
                    .display
                    .send(Some(frame))
                    .map_err(|_| "Highlight unavailable.")?;
                self.desktop
                    .guide
                    .replace(Some((name.to_owned(), Instant::now())));
                if !click || commands::review_only(name) {
                    self.ui.show(
                        "Highlighted",
                        &format!(
                            "Look for the outline around “{name}”. You can click it yourself."
                        ),
                    );
                    return Ok(());
                }
                Control::Click(hit)
            }
            Command::Insert(text) => {
                if text.chars().count() > 600 || text.chars().any(char::is_control) {
                    return Err("Use one line of up to 600 characters.");
                }
                Control::Insert(text.to_owned())
            }
            Command::Navigate(key) => Control::Shortcut(key),
            _ => return Err("Unsupported action."),
        };
        let page = share.page()?;
        if matches!(control, Control::Insert(_)) {
            share.prepare_field()?;
            self.desktop.preparing.replace(Some((control, page)));
            self.ui.show("Checking the text field…", "");
        } else {
            self.review(Pending::Window(control, page));
        }
        Ok(())
    }
    pub(super) fn review(&self, action: Pending) {
        let key = access::launch_key(&action);

        let text = match &action {
            Pending::Browser(plan) => plan.review(),
            Pending::Launch(name) => format!("Open the installed app “{name}”"),
            Pending::Weather(city) => {
                format!("Send the city “{city}” to wttr.in for current weather?")
            }
            Pending::Search(q) => format!("Search DuckDuckGo in your browser for “{q}”"),
            Pending::Window(c, _) => c.review(),
        };
        self.ui.show("Review this action", &text);
        self.desktop.pending.replace(Some(PendingReview {
            action,
            key,
            summary: text,
            started: Instant::now(),
        }));
    }
    pub(super) fn review_launch(self: &Rc<Self>, action: Pending) {
        self.review(action);
        let allowed = self
            .desktop
            .pending
            .borrow()
            .as_ref()
            .and_then(|r| r.key.as_ref())
            .is_some_and(access::allowed);
        if allowed {
            self.approve(false);
        }
    }
    pub(super) fn approve(self: &Rc<Self>, remember: bool) {
        let Some((stamp, _, _)) = self.desktop.review_info() else {
            return;
        };
        let s = self.clone();
        glib::spawn_future_local(async move {
            let ok = wake::verified().await;
            if s.ended.get()
                || s.desktop
                    .pending
                    .borrow()
                    .as_ref()
                    .is_none_or(|r| r.started != stamp)
            {
                return;
            }
            if !ok {
                close();
                return;
            }
            s.execute(remember);
        });
    }
    fn execute(self: &Rc<Self>, remember: bool) {
        let Some(PendingReview {
            action: pending,
            started,
            key,
            ..
        }) = self.desktop.pending.take()
        else {
            return;
        };
        self.interrupt();
        if started.elapsed() > Duration::from_secs(20) {
            return self.dismiss("Approval expired. Ask again.");
        }
        if let Some(key) = key {
            if access::launch_key(&pending).as_ref() != Some(&key) {
                return self.dismiss("The app changed. Ask again to review it.");
            }
            if remember && !access::allow(key) {
                return self.dismiss("Could not save this app permission.");
            }
        }
        let message = match pending {
            Pending::Window(c, page) => {
                let result = self
                    .desktop
                    .share
                    .borrow_mut()
                    .as_mut()
                    .ok_or("Screen sharing ended.")
                    .and_then(|s| s.perform(&c, page));
                result
                    .err()
                    .unwrap_or("Checking the shared window…")
                    .to_owned()
            }
            Pending::Browser(plan) => {
                let youtube = plan.youtube();
                let s = self.clone();
                let job = self
                    .memory
                    .borrow()
                    .turn(self.input.borrow().as_ref().and_then(audio::Input::sink));
                let announce = !matches!(plan, browser::Plan::Play(_));
                self.job.replace(Some(job.clone()));
                glib::spawn_future_local(async move {
                    let result = task(&job, move |j| plan.run(j)).await;
                    if !job.cancelled() && result.is_ok() {
                        s.youtube.set(youtube.then(Instant::now));
                    }
                    let result = result.unwrap_or_else(|e| e);
                    if job.cancelled() {
                        return;
                    }
                    s.ui.show("Firefox", result);
                    if announce
                        && s.ui.voice.get()
                        && let Some(path) = expressive::cached(result)
                    {
                        let _ = task(&job, move |j| j.play_cache(&path)).await;
                    }
                    if !job.cancelled() {
                        s.job.take();
                        s.last.set(Instant::now());
                    }
                });
                "Preparing Firefox…".to_owned()
            }
            Pending::Launch(name) => actions::launch(&name).unwrap_or_else(String::from),
            Pending::Weather(city) => {
                let s = self.clone();
                let job = Job::default();
                self.job.replace(Some(job.clone()));
                glib::spawn_future_local(async move {
                    let result = task(&job, move |_| facts::lookup(facts::Request::Weather(city)))
                        .await
                        .unwrap_or_else(String::from);
                    if job.cancelled() {
                        return;
                    }
                    s.ui.show("Current weather", &result);
                    if s.ui.voice.get() {
                        s.speaking.set(true);
                        let stream = expressive::enabled().then(expressive::Early::default);
                        s.play_reply(&job, &result, stream).await;
                        if !job.cancelled() {
                            s.speaking.set(false);
                        }
                    }
                    if !job.cancelled() {
                        s.job.take();
                    }
                });
                "Checking current conditions…".into()
            }
            Pending::Search(query) => {
                let s = self.clone();
                let job = Job::default();
                self.job.replace(Some(job.clone()));
                glib::spawn_future_local(async move {
                    if job.cancelled() {
                        return;
                    }
                    let result = actions::search(&query).await.unwrap_or_else(String::from);
                    if !job.cancelled() {
                        s.dismiss(&result);
                    }
                });
                "Opening your browser…".to_owned()
            }
        };
        self.ui.show("Aria Live", &message);
    }
    pub(super) fn poll_desktop(&self) {
        if self
            .desktop
            .pending
            .borrow()
            .as_ref()
            .is_some_and(|r| r.started.elapsed() > Duration::from_secs(20))
        {
            self.dismiss("Approval expired. Ask again.");
        }
        let event = self.desktop.share.borrow_mut().as_mut().map(Share::poll);
        match event {
            Some(Err(e)) => self.unshare(e),
            Some(Ok(Some(Update::Field))) => {
                if let Some((control, page)) = self.desktop.preparing.take() {
                    self.review(Pending::Window(control, page));
                }
            }
            Some(Ok(Some(Update::Action(message)))) => {
                self.desktop.preparing.take();
                if !self.desktop.reviewing() {
                    self.ui.show("Window action", message);
                }
            }
            Some(Ok(Some(Update::Frame))) => {
                let guide = self.desktop.guide.borrow().clone();
                if let Some((name, start)) = guide {
                    let pending = self.desktop.pending.borrow();
                    let frame = self
                        .desktop
                        .share
                        .borrow()
                        .as_ref()
                        .and_then(|s| s.find(&name, pending.is_some()).ok());
                    let moved = match (pending.as_ref().map(|r| &r.action), frame.as_ref()) {
                        (Some(Pending::Window(Control::Click(hit), _)), Some((next, _))) => {
                            hit != next
                        }
                        _ => false,
                    };
                    let confirming = pending.is_some();
                    drop(pending);
                    if moved || frame.is_none() {
                        self.dismiss("That label changed. Ask again to highlight it.");
                    } else if !confirming && start.elapsed() > Duration::from_secs(6) {
                        self.desktop.clear_review();
                    } else if let Some(o) = self.desktop.overlay.borrow().as_ref() {
                        let _ = o.display.send(frame.map(|(_, f)| f));
                    }
                }
            }
            _ => (),
        }
    }
}
