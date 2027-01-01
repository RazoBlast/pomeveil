use super::engine::Result;
use gtk::{gio, prelude::*};

#[derive(Debug, PartialEq)]
pub(super) enum Action<'a> {
    Site(String),
    Launch(&'a str),
    Search(&'a str),
    Dictate(&'a str),
    Write(&'a str),
}

pub(super) fn after<'a>(text: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|p| {
        let head = text.get(..p.len())?;
        let tail = &text[p.len()..];
        if !head.eq_ignore_ascii_case(p) || !tail.starts_with([' ', ':', ',']) {
            return None;
        }
        let rest = tail.trim_start_matches([' ', ':', ',']);
        (!rest.is_empty()).then_some(rest)
    })
}

pub(super) fn request(text: &str) -> &str {
    let mut text = text.trim();
    for group in [
        &[
            "hey aria", "hey arya", "hey ira", "hey era", "hey area", "hey ayra", "hey aira",
            "aria",
        ][..],
        &["could you", "can you", "would you"],
        &["please"],
    ] {
        text = after(text, group).unwrap_or(text);
    }
    text
}

// Normalize only an explicit navigation target. Never join unrelated words,
// search a transcript for embedded links, or interpret a URL as a command.
pub(super) fn domain(raw: &str) -> Option<String> {
    let raw = raw
        .trim_matches([' ', ',', '.', '!', '?', '"', '“', '”'])
        .to_lowercase();
    let raw = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
        .unwrap_or(&raw);
    let mut name = String::new();
    for part in raw.strip_suffix('/').unwrap_or(raw).split_whitespace() {
        let part = match part {
            "dot" => ".",
            "dash" | "hyphen" => "-",
            other => other,
        };
        if !name.is_empty() && !name.ends_with(['.', '-']) && !part.starts_with(['.', '-']) {
            return None;
        }
        name.push_str(part);
    }
    if !name.contains('.')
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-'))
    {
        return None;
    }
    let url::Host::Domain(ascii) = url::Host::parse(&name).ok()? else {
        return None;
    };
    if ascii.len() > 253
        || ascii.split('.').any(|label| {
            label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-')
        })
    {
        return None;
    }
    let suffix = ascii.rsplit_once('.')?.1;
    (suffix.starts_with("xn--")
        || suffix.len() >= 2 && suffix.bytes().all(|b| b.is_ascii_alphabetic()))
    .then_some(ascii)
}

pub(super) fn site_request(text: &str) -> Option<String> {
    let target = after(
        request(text),
        &["open", "launch", "visit", "go to", "navigate to", "head to"],
    )?;
    domain(target)
}

pub(super) fn parse(text: &str) -> Option<Action<'_>> {
    if let Some(site) = site_request(text) {
        return Some(Action::Site(site));
    }
    let text = request(text);
    let target = text.trim_end_matches(['.', '!', '?']).trim_end();
    if let Some(name) = after(target, &["launch", "open", "start the app"]) {
        return Some(Action::Launch(name));
    }
    if let Some(query) = after(
        target,
        &[
            "search the web for",
            "search for",
            "look up",
            "google",
            "search",
        ],
    ) {
        return Some(Action::Search(query));
    }
    if let Some(content) = after(text, &["write down", "take a note", "dictate"]) {
        return Some(Action::Dictate(content));
    }
    after(text, &["write", "draft", "compose"]).map(Action::Write)
}

fn app_key(name: &str) -> String {
    name.to_lowercase().replace([' ', '-'], "")
}

pub(super) fn resolve_app(name: &str) -> Result<gio::AppInfo> {
    let key = app_key(name);
    let mut matches = gio::AppInfo::all().into_iter().filter(|app| {
        app.should_show()
            && [app.name(), app.display_name()]
                .iter()
                .any(|n| app_key(n) == key)
    });
    let app = matches
        .next()
        .ok_or("I couldn’t find that app. Try its menu name.")?;
    if matches.next().is_some() {
        return Err("Several apps match. Use a more specific menu name.");
    }
    Ok(app)
}

pub(super) fn launch(name: &str) -> Result<String> {
    let app = resolve_app(name)?;
    app.launch(&[], None::<&gio::AppLaunchContext>)
        .map_err(|_| "I couldn’t launch that app.")?;
    Ok(format!("Opening {}.", app.name()))
}

fn search_url(query: &str) -> url::Url {
    url::Url::parse_with_params("https://duckduckgo.com/", [("q", query)]).unwrap()
}

pub(super) async fn search(query: &str) -> Result<String> {
    gio::AppInfo::launch_default_for_uri_future(
        search_url(query).as_str(),
        None::<&gio::AppLaunchContext>,
    )
    .await
    .map_err(|_| "I couldn’t open your default browser.")?;
    Ok("Opened the search in your browser.".into())
}

pub(super) fn draft(text: &str) -> String {
    let window = gtk::Window::builder()
        .title("Aria · Draft")
        .default_width(510)
        .default_height(330)
        .build();
    let layout = crate::ui::col(12);
    layout.set_margin_top(16);
    layout.set_margin_bottom(16);
    layout.set_margin_start(16);
    layout.set_margin_end(16);
    let editor = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(12)
        .left_margin(12)
        .right_margin(12)
        .bottom_margin(12)
        .build();
    let buffer = editor.buffer();
    buffer.set_text(text);
    layout.append(
        &gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&editor)
            .build(),
    );
    let copy = crate::ui::action("Copy draft", "soft");
    copy.connect_clicked(move |button| {
        let (start, end) = buffer.bounds();
        button
            .clipboard()
            .set_text(&buffer.text(&start, &end, false));
    });
    layout.append(&copy);
    window.set_child(Some(&layout));
    window.present();
    "Your draft is ready to edit.".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local Whisper and Kokoro weights"]
    fn spoken_commands() {
        use super::super::engine::Job;
        for (sentence, expected) in [
            ("Open Firefox.", Action::Launch("Firefox")),
            ("Look up lunar eclipses.", Action::Search("lunar eclipses")),
            (
                "Write down, buy milk tomorrow.",
                Action::Dictate("buy milk tomorrow."),
            ),
            (
                "Draft a short thank you email.",
                Action::Write("a short thank you email."),
            ),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path();
            let job = Job::default();
            job.synthesize(path, sentence).unwrap();
            assert!(
                std::process::Command::new("ffmpeg")
                    .args(["-loglevel", "error", "-i"])
                    .arg(path.join("speech.wav"))
                    .args(["-ar", "16000", "-af", "highpass=f=75"])
                    .arg(path.join("mic.wav"))
                    .status()
                    .unwrap()
                    .success()
            );
            let words = job.transcribe(path).unwrap();
            println!("{sentence} -> {words}");
            assert_eq!(parse(&words), Some(expected));
        }
    }
    #[test]
    #[ignore = "requires local Qwen and GTK display"]
    fn draft_preview() {
        gtk::init().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let text = super::super::engine::Job::default()
            .generate(
                tmp.path(),
                "Write a short thank you note for a birthday gift.",
                0,
                false,
                true,
            )
            .unwrap();
        assert!(!text.is_empty());
        draft(&text);
        let window = gtk::Window::list_toplevels()
            .into_iter()
            .find_map(|widget| {
                widget
                    .downcast::<gtk::Window>()
                    .ok()
                    .filter(|w| w.title().as_deref() == Some("Aria · Draft"))
            })
            .unwrap();
        assert!(window.is_visible());
        window.close();
    }
    #[test]
    fn routes_explicit_requests_only() {
        assert_eq!(
            parse("Aria, could you please open Firefox?"),
            Some(Action::Launch("Firefox"))
        );
        assert_eq!(
            parse("Look up GTK & Rust."),
            Some(Action::Search("GTK & Rust"))
        );
        assert_eq!(
            parse("Write down: Open Firefox."),
            Some(Action::Dictate("Open Firefox."))
        );
        assert_eq!(
            parse("Draft a thank-you note."),
            Some(Action::Write("a thank-you note."))
        );
        for s in [
            "Don't open Firefox",
            "How do I open Firefox?",
            "open.",
            "Searchlight",
            "Start the music",
            "📝",
        ] {
            assert_eq!(parse(s), None);
        }
        assert_eq!(app_key("Fire Fox"), app_key("Firefox"));
        assert_ne!(app_key("Firefox; ls"), app_key("Firefox"));
        let url = search_url("C++ & Rust #1");
        assert_eq!(
            url.query_pairs().collect::<Vec<_>>(),
            vec![("q".into(), "C++ & Rust #1".into())]
        );
    }
}
