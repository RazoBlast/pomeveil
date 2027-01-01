//! Convert explicit speech or typed requests to a single reviewed Firefox destination.
use super::*;
use std::process::{Command as Process, Stdio};

#[derive(Debug, PartialEq)]
pub(super) enum Plan {
    Firefox,
    Site(String),
    Youtube,
    Search(String),
    Play(String),
}
fn skip<'a>(mut words: &'a [&'a str]) -> &'a [&'a str] {
    while matches!(
        words.first(),
        Some(
            &("yeah" | "okay" | "ok" | "hey" | "aria" | "please" | "and" | "then" | "now" | "next")
        )
    ) {
        words = &words[1..];
    }
    words
}
fn host(raw: &str) -> Option<String> {
    let name = match raw {
        "google" => "www.google.com",
        "wikipedia" => "www.wikipedia.org",
        "github" => "github.com",
        "reddit" => "www.reddit.com",
        "gmail" => "mail.google.com",
        "duckduckgo" => "duckduckgo.com",
        other => other,
    };
    actions::domain(name)
}
pub(super) fn parse(input: &str, youtube: bool) -> Option<Plan> {
    if let Some(domain) = actions::site_request(input) {
        return Some(match domain.as_str() {
            "youtube.com" | "www.youtube.com" => Plan::Youtube,
            _ => Plan::Site(domain),
        });
    }
    let text = actions::request(input).to_lowercase();
    let words = text
        .split_whitespace()
        .map(|s| s.trim_matches([',', '.', '!', '?', ':', ';', '"', '“', '”']))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let mut w = skip(&words);
    let firefox = matches!(w, ["open" | "launch" | "start", "firefox" | "fire", ..]);
    if firefox {
        w = match w {
            [_, "firefox", tail @ ..] | [_, "fire", "fox", tail @ ..] => skip(tail),
            _ => return None,
        };
        if w.is_empty() {
            return Some(Plan::Firefox);
        }
    }
    let mut nav = true;
    w = match w {
        ["go" | "navigate" | "head", "to", tail @ ..] | ["open" | "visit", tail @ ..] => tail,
        _ => {
            nav = false;
            w
        }
    };
    let mut yt = false;
    w = match w {
        ["youtube" | "youtube.com" | "www.youtube.com", tail @ ..] | ["you", "tube", tail @ ..]
            if nav || firefox =>
        {
            yt = true;
            skip(tail)
        }
        [domain] if nav => return host(domain).map(Plan::Site),
        ["search", "youtube", "for", tail @ ..] if !nav && !tail.is_empty() => {
            return Some(Plan::Search(tail.join(" ")));
        }
        _ if nav => return actions::domain(&w.join(" ")).map(Plan::Site),
        _ => w,
    };
    if yt && w.is_empty() {
        return Some(Plan::Youtube);
    }
    let play = match w.first()? {
        &"play" => true,
        &"search" | &"find" => false,
        _ => return None,
    };
    w = &w[1..];
    if !play && w.first() == Some(&"for") {
        w = &w[1..];
    }
    if let [tail @ .., "on", "youtube"] = w {
        yt = true;
        w = tail;
    }
    if !(yt || youtube) || w.is_empty() || w.len() > 45 {
        return None;
    }
    let query = w.join(" ");
    Some(if play {
        Plan::Play(query)
    } else {
        Plan::Search(query)
    })
}

fn results(q: &str) -> String {
    url::Url::parse_with_params("https://www.youtube.com/results", [("search_query", q)])
        .unwrap()
        .into()
}
fn watch(id: &str) -> Option<String> {
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
    .then(|| format!("https://www.youtube.com/watch?v={id}&autoplay=1"))
}
fn first(q: &str) -> Option<String> {
    let data = Process::new("timeout")
        .args([
            "13",
            "/usr/bin/yt-dlp",
            "--ignore-config",
            "--no-cache-dir",
            "--flat-playlist",
            "--simulate",
            "--no-warnings",
            "--socket-timeout",
            "5",
            "--retries",
            "0",
            "--print",
            "%(id)s",
            "--",
        ])
        .arg(format!("ytsearch1:{q}"))
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !data.status.success() {
        return None;
    }
    watch(std::str::from_utf8(&data.stdout).ok()?.trim())
}
impl Plan {
    pub fn youtube(&self) -> bool {
        matches!(self, Self::Youtube | Self::Play(_) | Self::Search(_))
    }
    pub fn review(&self) -> String {
        match self {
            Self::Firefox => "Open Firefox".into(),
            Self::Site(s) => format!("Open https://{s} in Firefox"),
            Self::Youtube => "Open YouTube in Firefox".into(),
            Self::Play(q) => format!("Firefox → YouTube → Play the first video for “{q}”"),
            Self::Search(q) => format!("Search YouTube in Firefox for “{q}”"),
        }
    }
    fn destination(
        &self,
        lookup: impl FnOnce(&str) -> Option<String>,
    ) -> (Option<String>, &'static str) {
        let url = match self {
            Self::Firefox => return (None, "Opening Firefox."),
            Self::Site(s) => format!("https://{s}/"),
            Self::Youtube => "https://www.youtube.com/".into(),
            Self::Search(q) => results(q),
            Self::Play(q) => {
                return match lookup(q) {
                    Some(url) => (
                        Some(url),
                        "Opening the first video in Firefox. Press Play if autoplay is blocked.",
                    ),
                    None => (
                        Some(results(q)),
                        "Couldn’t verify a video. Opening YouTube search results instead.",
                    ),
                };
            }
        };
        (Some(url), "Opening in Firefox.")
    }
    pub fn run(self, job: Job) -> Result<&'static str> {
        let (url, message) = self.destination(first);
        if job.cancelled() {
            return Err("Cancelled");
        }
        if !super::wake::unlocked() || job.cancelled() {
            return Err("Unlock your session to open Firefox.");
        }
        let mut cmd = Process::new("firefox");
        if let Some(url) = url {
            cmd.arg("--new-tab").arg(url);
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Firefox is unavailable.")?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(message)
    }
}
#[test]
fn spoken_chain() {
    let plan = parse(
        "yeah open firefox, then go to youtube. okay then play judelow",
        false,
    )
    .unwrap();
    assert_eq!(plan, Plan::Play("judelow".into()));
    assert_eq!(
        plan.destination(|_| watch("abcdefghij1")).0.unwrap(),
        "https://www.youtube.com/watch?v=abcdefghij1&autoplay=1"
    );
    assert_eq!(plan.destination(|_| None).0.unwrap(), results("judelow"));
    assert_eq!(parse("Go to YouTube.", false), Some(Plan::Youtube));
    assert_eq!(parse("Okay then play Judelow.", true), Some(plan));
    assert_eq!(parse("play music", false), None);
    assert_eq!(
        parse("Open Firefox then visit github.com", false),
        Some(Plan::Site("github.com".into()))
    );
    assert_eq!(parse("Explain how to open Firefox", false), None);
    assert!(parse("go to file:///etc/passwd", false).is_none());
    assert!(watch("oops&list=x").is_none());
    assert!(results("a & b").ends_with("a+%26+b"));
}

#[test]
fn general_domains() {
    for (phrase, host) in [
        ("Open google.com", "google.com"),
        ("Open example.org.", "example.org"),
        ("Go to docs.rust-lang.org.", "docs.rust-lang.org"),
        ("Aria, please open Google dot com.", "google.com"),
        ("Launch My dash App dot dev", "my-app.dev"),
        ("visit news.example.co.uk", "news.example.co.uk"),
        ("Open docs. example .com.", "docs.example.com"),
        ("open https://example.technology/", "example.technology"),
        ("open bücher.de", "xn--bcher-kva.de"),
    ] {
        assert_eq!(
            actions::parse(phrase),
            Some(actions::Action::Site(host.into())),
            "{phrase}"
        );
        let plan = parse(phrase, false).unwrap();
        assert_eq!(plan, Plan::Site(host.into()), "{phrase}");
        assert_eq!(
            plan.destination(|_| None).0,
            Some(format!("https://{host}/"))
        );
    }
    for phrase in [
        "open Firefox",
        "open Visual Studio Code",
        "open file:///etc/passwd",
        "open a..com",
        "open example.org@evil.com",
        "open example.org and play something",
        "explain google.com",
        "open -bad.com",
    ] {
        assert!(actions::site_request(phrase).is_none(), "{phrase}");
        assert!(
            !matches!(parse(phrase, false), Some(Plan::Site(_))),
            "{phrase}"
        );
    }
}
