use crate::ui::*;
use gtk::{gio, glib, prelude::*};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    io::Write,
    path::Path,
    process::{Command, Stdio},
    rc::Rc,
    time::Duration,
};

const WORKER: &str = include_str!("dav.py");
const PYTHON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/.sync-env/bin/python");

fn sync(user: &str, password: &str) -> Result<Value, &'static str> {
    let mut child = Command::new(PYTHON)
        .args(["-I", "-B", "-c", WORKER])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Sync needs the Orchard Python environment. See the setup guide.")?;
    let input = json!({"user":user,"password":password,"data":crate::path("icloud")});
    let sent = child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes());
    let output = child
        .wait_with_output()
        .map_err(|_| "Couldn’t finish syncing.")?;
    if sent.is_err() || !output.status.success() {
        return Err(
            "Sync unavailable. Check the Orchard sync installation and local folder permissions.",
        );
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Couldn’t read the sync result.")
}

fn message(code: &str) -> &'static str {
    match code {
        "ok" => "Up to date",
        "conflict" => {
            "Both copies changed. Review the local and iCloud versions and make them match."
        }
        "duplicate" => "Duplicate identifiers. Review the collection before retrying.",
        "auth" => "Sign-in failed. Check your Apple Account and app-specific password.",
        "denied" => "Access denied. Check iCloud permissions and shared calendars.",
        "empty" => "Stopped because a collection was emptied. Check both copies.",
        "none" => "No collections found. Create one in iCloud first.",
        "timeout" => "Timed out. Retry when connected.",
        "tls" => "Couldn’t verify the server certificate.",
        "unsafe" => "Remove symbolic links from the sync folder first.",
        _ => "Sync failed. Check your connection, credentials and local files.",
    }
}

fn report_text(data: &Value) -> String {
    let code = data["status"].as_str().unwrap_or_default();
    let n = data["items"].as_array().map_or(0, Vec::len);
    let mut text = message(code).to_owned();
    if code == "ok" {
        text = format!(
            "{n} local {} · {text}",
            if n == 1 { "file" } else { "files" }
        );
    }
    if let Some(files) = data["conflicts"].as_array() {
        for filename in files.iter().take(4).filter_map(Value::as_str) {
            text.push('\n');
            text.push_str(filename);
        }
        if files.len() > 4 {
            text.push_str(&format!("\n+ {} more", files.len() - 4));
        }
    }
    text
}

fn list(
    data: &Value,
    selected: u32,
    query: &str,
    body: &gtk::Box,
    more: &gtk::Button,
    limit: usize,
) {
    clear(body);
    let key = if selected == 0 {
        "calendar"
    } else {
        "contacts"
    };
    let Some(items) = data[key]["items"].as_array() else {
        more.set_visible(false);
        return;
    };
    let query = query.trim().to_lowercase();
    let mut count = 0;
    for item in items {
        let title = item[0].as_str().unwrap_or_default();
        let detail = item[1].as_str().unwrap_or_default();
        if !query.is_empty()
            && !title.to_lowercase().contains(&query)
            && !detail.to_lowercase().contains(&query)
        {
            continue;
        }
        count += 1;
        if count > limit {
            break;
        }
        let line = col(3);
        let name = label(title, "card-title");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_selectable(true);
        line.append(&name);
        if !detail.is_empty() {
            let text = copy(detail);
            text.set_selectable(true);
            line.append(&text);
        }
        line.set_tooltip_text(item[2].as_str());
        body.append(&line);
    }
    if count == 0 {
        body.append(&copy(if query.is_empty() {
            "No local items."
        } else {
            "No matches."
        }));
    }
    more.set_visible(count > limit);
}

pub fn page_content() -> gtk::Box {
    let page = page();
    let account = panel();
    let header = row(10);
    header.append(&icon("iCloud", 26));
    header.append(&label("Calendar & Contacts", "section"));
    header.append(&spacer());
    let disconnect = action("Disconnect", "soft");
    disconnect.set_visible(false);
    header.append(&disconnect);
    account.append(&header);
    let fields = col(12);
    let email = gtk::Entry::builder()
        .placeholder_text("Apple Account email")
        .input_purpose(gtk::InputPurpose::Email)
        .build();
    let password = gtk::PasswordEntry::builder()
        .placeholder_text("App-specific password")
        .build();
    fields.append(&email);
    password.add_css_class("cloud-secret");
    fields.append(&password);
    let help = action("Create an app-specific password ↗", "link");
    help.set_halign(gtk::Align::Start);
    help.connect_clicked(|_| {
        gtk::UriLauncher::new("https://account.apple.com/").launch(
            gtk::Window::NONE,
            gio::Cancellable::NONE,
            |_| {},
        )
    });
    fields.append(&help);
    fields.append(&copy("Two-way sync starts with a new local copy for each account. Later edits and deletions sync both ways. Your app-specific password stays in this session."));
    account.append(&fields);
    let controls = row(10);
    let go = action("Connect & Sync", "primary");
    let spin = gtk::Spinner::new();
    let auto = gtk::Switch::new();
    auto.set_valign(gtk::Align::Center);
    auto.update_property(&[gtk::accessible::Property::Label("Sync every 15 minutes")]);
    controls.append(&go);
    controls.append(&spin);
    controls.append(&spacer());
    controls.append(&label("Every 15 minutes", "secondary"));
    controls.append(&auto);
    account.append(&controls);
    let state = copy("");
    state.set_visible(false);
    account.append(&state);
    page.append(&account);
    let library = panel();
    library.set_visible(false);
    let data = Rc::new(RefCell::new(Value::Null));
    let mut reports = vec![];
    for (name, key) in [("Calendar", "calendar"), ("Contacts", "contacts")] {
        let line = row(10);
        line.append(&icon(name, 22));
        let text = col(3);
        text.set_hexpand(true);
        text.append(&label(name, "card-title"));
        let report = copy("");
        report.set_selectable(true);
        report.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        text.append(&report);
        line.append(&text);
        let folder = action("Open Folder", "soft");
        let snapshot = data.clone();
        folder.connect_clicked(move |_| {
            if let Some(root) = snapshot.borrow()["root"].as_str() {
                let file = gio::File::for_path(Path::new(root).join(key));
                gtk::FileLauncher::new(Some(&file)).launch(
                    gtk::Window::NONE,
                    gio::Cancellable::NONE,
                    |_| {},
                );
            }
        });
        line.append(&folder);
        library.append(&line);
        reports.push((key, report));
    }
    library.append(&copy("Use a vdir-compatible editor for local changes. Calendar shows the first date of each recurring series."));
    let bar = row(12);
    let choice = gtk::DropDown::from_strings(&["Calendar", "Contacts"]);
    bar.append(&choice);
    let search = gtk::SearchEntry::new();
    search.set_hexpand(true);
    search.set_placeholder_text(Some("Search local items"));
    bar.append(&search);
    library.append(&bar);
    let body = col(14);
    library.append(&body);
    let more = action("Show more", "soft");
    library.append(&more);
    page.append(&library);
    let limit = Rc::new(Cell::new(40));
    let draw = {
        let data = data.clone();
        let body = body.clone();
        let limit = limit.clone();
        let search = search.downgrade();
        let choice = choice.downgrade();
        let more = more.downgrade();
        Rc::new(move || {
            if let (Some(c), Some(q), Some(m)) =
                (choice.upgrade(), search.upgrade(), more.upgrade())
            {
                list(
                    &data.borrow(),
                    c.selected(),
                    &q.text(),
                    &body,
                    &m,
                    limit.get(),
                );
            }
        })
    };
    let redraw = draw.clone();
    let size = limit.clone();
    more.connect_clicked(move |_| {
        size.set(size.get() + 40);
        redraw();
    });
    let redraw = draw.clone();
    let size = limit.clone();
    choice.connect_selected_notify(move |_| {
        size.set(40);
        redraw();
    });
    let redraw = draw.clone();
    search.connect_search_changed(move |_| {
        limit.set(40);
        redraw();
    });
    let timer = Rc::new(Cell::new(None::<std::time::Instant>));
    {
        let button = go.downgrade();
        let auto = auto.downgrade();
        let timer = timer.clone();
        glib::timeout_add_seconds_local(15, move || {
            let (Some(button), Some(auto)) = (button.upgrade(), auto.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            if auto.is_active()
                && button.is_sensitive()
                && timer
                    .get()
                    .is_some_and(|last| last.elapsed() >= Duration::from_secs(900))
            {
                button.emit_clicked();
            }
            glib::ControlFlow::Continue
        });
    }
    {
        let fields = fields.clone();
        let library = library.clone();
        let state = state.clone();
        let auto = auto.clone();
        let data = data.clone();
        let password = password.clone();
        let go = go.downgrade();
        let timer = timer.clone();
        let email = email.clone();
        disconnect.connect_clicked(move |btn| {
            timer.set(None);
            auto.set_active(false);
            password.set_text("");
            email.set_text("");
            search.set_text("");
            *data.borrow_mut() = Value::Null;
            clear(&body);
            fields.set_visible(true);
            library.set_visible(false);
            btn.set_visible(false);
            state.set_text("Disconnected. Local copies remain on this computer.");
            if let Some(go) = go.upgrade() {
                go.set_child(Some(&label("Connect & Sync", "button-text")));
            }
        });
    }
    let reports = Rc::new(reports);
    go.connect_clicked(move |btn| {
        let user = email.text().trim().to_owned();
        let secret = password.text().trim().to_owned();
        state.set_visible(true);
        if !user.contains('@') || secret.is_empty() {
            state.set_text("Enter your email and an app-specific password.");
            return;
        }
        state.set_text("Syncing calendars and contacts…");
        btn.set_sensitive(false);
        fields.set_sensitive(false);
        disconnect.set_sensitive(false);
        spin.start();
        let btn = btn.clone();
        let reports = reports.clone();
        let fields = fields.clone();
        let disconnect = disconnect.clone();
        let auto = auto.clone();
        let timer = timer.clone();
        let state = state.clone();
        let spin = spin.clone();
        let data = data.clone();
        let library = library.clone();
        let draw = draw.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || sync(&user, &secret)).await;
            spin.stop();
            btn.set_sensitive(true);
            fields.set_sensitive(true);
            disconnect.set_sensitive(true);
            match result {
                Ok(Ok(snapshot)) => {
                    let mut complete = true;
                    for (key, report) in reports.iter() {
                        report.set_text(&report_text(&snapshot[*key]));
                        complete &= snapshot[*key]["status"] == "ok";
                    }
                    if complete {
                        let clock = glib::DateTime::now_local()
                            .unwrap()
                            .format("%H:%M")
                            .unwrap();
                        state.set_text(&format!(
                            "Last synced at {clock} · Edits and deletions sync both ways."
                        ));
                        timer.set(Some(std::time::Instant::now()));
                        btn.set_child(Some(&label("Sync Now", "button-text")));
                        fields.set_visible(false);
                    } else {
                        auto.set_active(false);
                        timer.set(None);
                        fields.set_visible(true);
                        btn.set_child(Some(&label("Retry Sync", "button-text")));
                        state.set_text(
                            "Sync incomplete. Automatic sync is paused. Check the details below.",
                        );
                    }
                    disconnect.set_visible(true);
                    library.set_visible(true);
                    *data.borrow_mut() = snapshot;
                    draw();
                }
                other => {
                    auto.set_active(false);
                    state.set_text(if let Ok(Err(e)) = other {
                        e
                    } else {
                        "Sync worker stopped."
                    });
                }
            }
        });
    });
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_preserves_conflict_names_and_hides_unverified_counts() {
        let msg = report_text(&json!({"status":"conflict","conflicts":["test.ics"]}));
        assert!(msg.contains("test.ics"));
        assert!(!report_text(&json!({"status":"auth","items":[]})).contains("0 local"));
        assert!(report_text(&json!({"status":"ok","items":[[]]})).starts_with("1 local file ·"));
    }

    #[test]
    #[ignore = "needs Wayland"]
    fn cloud_ui() {
        gtk::init().unwrap();
        let page = page_content();
        let panel = page.first_child().unwrap();
        let controls = panel
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .next_sibling()
            .unwrap();
        controls
            .first_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        let msg = panel
            .last_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(msg.text().contains("Enter your email"));
        let body = col(1);
        let more = action("Show more", "soft");
        let data = json!({"contacts":{"items":[["First","123"],["Second","900"]]}});
        list(&data, 1, "900", &body, &more, 40);
        let text = body
            .first_child()
            .unwrap()
            .first_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert_eq!(text.text(), "Second");
    }
}
