// Only Settings can grant access. Persist a selected monitor name, never a
// window ID (the compositor can recycle those) or a private window title.
use super::*;
use screen::Window;
thread_local! {
    static SOURCE: RefCell<Option<Window>> = const {RefCell::new(None)};
    static SWITCH: RefCell<Option<glib::WeakRef<gtk::Switch>>> = const {RefCell::new(None)};
}
pub(super) fn source() -> Option<Window> {
    SOURCE.with_borrow(Clone::clone)
}
pub(super) fn disable() {
    let switch = SWITCH.with_borrow(|w| w.as_ref().and_then(|w| w.upgrade()));
    if let Some(switch) = switch {
        switch.set_active(false);
    }
}
fn select(window: Option<Window>, status: &gtk::Label) {
    status.set_text(
        &window
            .as_ref()
            .map(Window::name)
            .unwrap_or_else(|| "Choose a source to allow access.".into()),
    );
    SOURCE.with_borrow_mut(|v| *v = window.clone());
    if let Some(s) = CURRENT.with_borrow(Clone::clone) {
        if let Some(w) = window
            && enabled()
        {
            s.use_source(&w);
        } else if s.desktop.share.borrow().is_some() {
            s.unshare("Screen access off.");
        }
    }
}
fn populate(list: &Row, status: &gtk::Label, remember: &gtk::CheckButton) {
    clear(list);
    let mut sources = Window::displays();
    sources.extend(Window::windows());
    if sources.is_empty() {
        list.append(&copy("No visible sources. Open an app and refresh."));
    }
    for window in sources {
        let title = label(&window.name(), "button-text");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_hexpand(true);
        title.set_max_width_chars(1);
        let b = button("soft", &title);
        let status = status.clone();
        let weak = list.downgrade();
        let remember = remember.clone();
        b.connect_clicked(move |_| {
            if let Some(list) = weak.upgrade() {
                remember.set_active(false);
                remember.set_sensitive(window.display.is_some());
                select(Some(window.clone()), &status);
                list.set_visible(false);
            }
        });
        list.append(&b);
    }
}
pub(in crate::aria) fn screen_settings(controls: &Row) {
    let line = section("Screen access");
    let switch = gtk::Switch::new();
    switch.set_valign(gtk::Align::Center);
    switch.update_property(&[gtk::accessible::Property::Label("Screen access")]);
    SWITCH.with_borrow_mut(|w| *w = Some(switch.downgrade()));
    line.append(&switch);
    controls.append(&line);
    let panel = col(8);
    panel.append(&copy("Only while Live is open, including Hey Aria. Monitors include notifications and all visible apps. Access is view only. Selections expire when Pomeveil exits unless you permanently allow a monitor. Window actions require approval."));
    let status = copy("Choose a source to allow access.");
    panel.append(&status);
    let remember = gtk::CheckButton::with_label("Permanently allow this monitor");
    remember.set_sensitive(false);
    panel.append(&remember);
    let refresh = action("Choose or refresh source", "soft");
    panel.append(&refresh);
    controls.append(&panel);
    let retry = action("Couldn’t clear monitor permission · Retry", "soft");
    controls.append(&retry);
    retry.set_visible(false);
    retry.connect_clicked(|b| b.set_visible(!crate::verified_save("aria-screen-output", "")));
    let list = col(4);
    panel.append(&list);
    if let Some(name) = crate::read("aria-screen-output").filter(|v| !v.is_empty())
        && let Some(w) = Window::displays()
            .into_iter()
            .find(|w| w.display.as_ref().is_some_and(|(n, _)| n == &name))
    {
        status.set_text(&w.name());
        SOURCE.with_borrow_mut(|v| *v = Some(w));
        switch.set_active(true);
        remember.set_sensitive(true);
        remember.set_active(true);
    } else if crate::read("aria-screen-output").is_some_and(|name| !name.is_empty()) {
        // Never carry over an unavailable monitor to a different output.
        retry.set_visible(!crate::verified_save("aria-screen-output", ""));
    } else if crate::load("aria-screen-output").is_err() {
        retry.set_visible(true);
    }
    let warning = status.clone();
    let error = retry.clone();
    remember.connect_toggled(move |b| {
        let name = source()
            .and_then(|w| w.display)
            .filter(|_| b.is_active())
            .map(|(name, _)| name)
            .unwrap_or_default();
        let ok = crate::verified_save("aria-screen-output", &name);
        error.set_visible(!ok);
        if !ok && b.is_active() {
            warning.set_text("Could not save the screen permission. Access is temporary.");
            b.set_active(false);
        }
    });
    panel.set_visible(switch.is_active());
    let dest = list.clone();
    let caption = status.clone();
    let choice = remember.clone();
    refresh.connect_clicked(move |_| {
        populate(&dest, &caption, &choice);
        dest.set_visible(true);
    });
    switch.connect_active_notify(move |t| {
        panel.set_visible(t.is_active());
        if t.is_active() {
            populate(&list, &status, &remember);
            list.set_visible(true);
        } else {
            if remember.is_active() {
                remember.set_active(false);
            } else {
                retry.set_visible(!crate::verified_save("aria-screen-output", ""));
            }
            remember.set_sensitive(false);
            clear(&list);
            select(None, &status);
        }
    });
    controls.append(&section("Allowed app launches"));
    let apps = col(5);
    controls.append(&apps);
    APP_LIST.with_borrow_mut(|slot| *slot = Some(apps.downgrade()));
    refresh_apps();
}

type Apps = std::collections::BTreeMap<String, String>;
thread_local! {
    static REVOKED: RefCell<std::collections::BTreeSet<String>> = const {RefCell::new(std::collections::BTreeSet::new())};
    static APP_LIST: RefCell<Option<glib::WeakRef<Row>>> = const {RefCell::new(None)};
}
fn apps() -> Apps {
    crate::read("aria-allowed-launches")
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
fn store_apps(list: &Apps) -> bool {
    let saved = crate::verified_save(
        "aria-allowed-launches",
        &serde_json::to_string(list).unwrap(),
    );
    if saved {
        refresh_apps();
    }
    saved
}
pub(super) fn launch_key(action: &desktop::Pending) -> Option<(String, String)> {
    use desktop::Pending;
    match action {
        Pending::Launch(name) => {
            let app = actions::resolve_app(name).ok()?;
            let cmd = app.commandline()?;
            Some((
                format!("desktop:{}:{}", app.id()?, cmd.to_str()?),
                app.name().to_string(),
            ))
        }
        Pending::Browser(browser::Plan::Firefox) => {
            let path = glib::find_program_in_path("firefox")?.canonicalize().ok()?;
            Some((format!("firefox:{}", path.to_str()?), "Firefox".into()))
        }
        _ => None,
    }
}
pub(super) fn allowed((key, name): &(String, String)) -> bool {
    // A simulated review must never launch an app from real saved permissions.
    #[cfg(test)]
    if std::env::var_os("ARIA_PERMISSION_TEST").is_none() {
        return false;
    }
    !REVOKED.with_borrow(|set| set.contains(key)) && apps().get(key) == Some(name)
}
pub(super) fn allow((key, name): (String, String)) -> bool {
    let mut list = apps();
    list.insert(key.clone(), name);
    if !store_apps(&list) {
        return false;
    }
    REVOKED.with_borrow_mut(|s| s.remove(&key));
    true
}
fn refresh_apps() {
    let Some(panel) = APP_LIST.with_borrow(|v| v.as_ref().and_then(|r| r.upgrade())) else {
        return;
    };
    clear(&panel);
    let list = apps();
    if list.is_empty() {
        panel.append(&copy("Choose “Permanently allow” when approving an app in Live. Web destinations and window actions still require review."));
    }
    for (key, name) in list {
        let line = section(&name);
        let revoke = action(
            if REVOKED.with_borrow(|r| r.contains(&key)) {
                "Revoked for this session · Retry saving"
            } else {
                "Revoke"
            },
            "soft",
        );
        revoke.connect_clicked(move |b| {
            let mut current = apps();
            current.remove(&key);
            REVOKED.with_borrow_mut(|s| s.insert(key.clone()));
            if !store_apps(&current) {
                b.set_label("Revoked for this session · Retry saving");
            }
        });
        line.append(&revoke);
        panel.append(&line);
    }
}

#[cfg(test)]
pub(super) fn test_monitor() {
    // Called with isolated XDG data and no Live session. No capture is started.
    assert!(!active());
    let controls = col(5);
    screen_settings(&controls);
    let switch = SWITCH.with_borrow(|s| s.as_ref().unwrap().upgrade().unwrap());
    assert!(!switch.is_active());
    switch.set_active(true);
    let panel = controls.first_child().unwrap().next_sibling().unwrap();
    let list = panel.last_child().unwrap();
    let monitor = list
        .first_child()
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    monitor.emit_clicked();
    let output = source().unwrap().display.unwrap().0;
    assert!(
        crate::read("aria-screen-output")
            .unwrap_or_default()
            .is_empty()
    );
    let remember = list
        .prev_sibling()
        .unwrap()
        .prev_sibling()
        .unwrap()
        .downcast::<gtk::CheckButton>()
        .unwrap();
    remember.set_active(true);
    assert_eq!(crate::read("aria-screen-output").unwrap(), output);
    SOURCE.with(|s| s.take());
    let restored = col(5);
    screen_settings(&restored);
    assert_eq!(source().unwrap().display.unwrap().0, output);
    disable();
    assert!(source().is_none());
    assert!(
        crate::read("aria-screen-output")
            .unwrap_or_default()
            .is_empty()
    );
}
#[cfg(test)]
pub(super) fn test_revoke() {
    let panel = col(5);
    APP_LIST.with_borrow_mut(|p| *p = Some(panel.downgrade()));
    refresh_apps();
    assert_eq!(apps().len(), 1);
    panel
        .first_child()
        .unwrap()
        .last_child()
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap()
        .emit_clicked();
    assert!(apps().is_empty());
}
