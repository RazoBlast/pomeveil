// Explicit local commands only. No player input comes from a model or screen text.
use super::{actions, engine::Job, gio, island, normalize};
use std::{process::Command, sync::Mutex};

#[derive(Debug, PartialEq, Clone, Copy)]
enum Operation {
    Pause,
    Play,
    Next,
    Previous,
    Info,
    Seek(i32),
}
#[derive(Debug, PartialEq, Clone, Copy)]
enum Target {
    Auto,
    Phone,
    Firefox,
    Spotify,
    Desktop,
}
#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) struct Request(Operation, Target);

fn seconds(s: &str) -> Option<i32> {
    let n = match s {
        "five" => 5,
        "ten" => 10,
        "fifteen" => 15,
        "twenty" => 20,
        "thirty" => 30,
        "sixty" => 60,
        _ => s.parse().ok()?,
    };
    (1..=600).contains(&n).then_some(n)
}
pub(super) fn parse(text: &str) -> Option<Request> {
    use Operation::*;
    let sentence = normalize(actions::request(text));
    let mut q = sentence.trim_end_matches(" please");
    let mut target = Target::Auto;
    for (suffix, device) in [
        (" on my iphone", Target::Phone),
        (" on iphone", Target::Phone),
        (" on my phone", Target::Phone),
        (" on my laptop", Target::Desktop),
        (" on my computer", Target::Desktop),
        (" on youtube", Target::Firefox),
        (" youtube", Target::Firefox),
        (" in firefox", Target::Firefox),
        (" on spotify", Target::Spotify),
        (" spotify", Target::Spotify),
        (" spotifast", Target::Spotify),
    ] {
        if let Some(prefix) = q.strip_suffix(suffix) {
            target = device;
            q = prefix;
            break;
        }
    }
    // Keep "play <title> on YouTube" and "open YouTube" in browser routing.
    let op = match q {
        "pause" | "pause it" | "pause playback" | "pause music" | "pause the music"
        | "pause the song" | "pause the video" | "pause video" | "stop music"
        | "stop the music" | "stop playback" | "stop the video" => Pause,
        "play" | "play it" | "play music" | "play the music" | "play the video" | "resume"
        | "resume it" | "resume playback" | "resume music" | "resume the music"
        | "resume the video" | "unpause" | "continue playing" => Play,
        "next"
        | "next track"
        | "next song"
        | "next video"
        | "skip"
        | "skip track"
        | "skip song"
        | "skip this song"
        | "skip this track"
        | "skip this video"
        | "skip to the next song" => Next,
        "previous" | "previous song" | "previous track" | "previous video" | "last song"
        | "go back a song" => Previous,
        "whats playing"
        | "what is playing"
        | "what song is this"
        | "what song is playing"
        | "whats playing right now"
        | "now playing" => Info,
        _ => match q.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["skip" | "forward", n, "seconds"] | ["skip" | "fast", "forward", n, "seconds"] => {
                Seek(seconds(n)?)
            }
            ["rewind", n, "seconds"] | ["go" | "skip", "back", n, "seconds"] => Seek(-seconds(n)?),
            _ => return None,
        },
    };
    Some(Request(op, target))
}

static LAST: Mutex<Option<String>> = Mutex::new(None);
fn select<'a>(rows: &'a str, target: Target, last: Option<&str>) -> Option<(&'a str, &'a str)> {
    rows.lines()
        .filter_map(|r| r.split_once(' '))
        .filter(|(id, state)| {
            if !matches!(*state, "Playing" | "Paused" | "Stopped") || id.is_empty() {
                return false;
            }
            let name = id.split('.').next().unwrap_or_default();
            match target {
                Target::Firefox => name == "firefox",
                Target::Spotify => matches!(name, "spotify" | "spotifast"),
                Target::Phone => false,
                Target::Desktop | Target::Auto => !matches!(name, "pomeveil" | "playerctld"),
            }
        })
        .max_by_key(|(id, state)| {
            (
                match *state {
                    "Playing" => 2,
                    "Paused" => 1,
                    _ => 0,
                },
                Some(*id) == last,
            )
        })
}
fn command(args: &[&str]) -> Option<String> {
    let result = Command::new("/usr/bin/timeout")
        .args(["2", "/usr/bin/playerctl"])
        .args(args)
        .output()
        .ok()?;
    result
        .status
        .success()
        .then(|| String::from_utf8_lossy(&result.stdout).trim().to_string())
}
fn local(job: &Job, request: Request) -> Option<String> {
    use Operation::*;
    let Request(op, target) = request;
    let rows = command(&["-a", "-f", "{{playerInstance}} {{status}}", "status"])?;
    let (id, state) = select(&rows, target, LAST.lock().unwrap().as_deref())?;
    if job.cancelled() {
        return Some("Cancelled.".into());
    }
    let mut args = vec!["-p", id];
    let offset;
    let reply = match op {
        Pause if state == "Paused" => return Some("Already paused.".into()),
        Play if state == "Playing" => return Some("Already playing.".into()),
        Pause => {
            args.push("pause");
            "Paused."
        }
        Play => {
            args.push("play");
            "Playing."
        }
        Next => {
            args.push("next");
            "Next track."
        }
        Previous => {
            args.push("previous");
            "Previous track."
        }
        Info => {
            args.extend(["-f", "{{title}} · {{artist}}", "metadata"]);
            ""
        }
        Seek(n) => {
            offset = format!("{}{}", n.abs(), if n < 0 { "-" } else { "+" });
            args.extend(["position", &offset]);
            "Playback position updated."
        }
    };
    let Some(value) = command(&args) else {
        return Some("That player couldn’t perform this action.".into());
    };
    LAST.lock().unwrap().replace(id.to_owned());
    Some(if op == Info {
        let title = value.trim_matches([' ', '·']);
        if title.is_empty() {
            "No track information available.".into()
        } else {
            super::shorten(title, 160)
        }
    } else {
        reply.into()
    })
}
pub(super) async fn run(job: &Job, req: Request) -> String {
    use Operation::*;
    if req.1 != Target::Phone {
        let j = job.clone();
        if let Ok(Some(result)) = gio::spawn_blocking(move || local(&j, req)).await {
            return result;
        }
    }
    if job.cancelled() {
        return "Cancelled.".into();
    }
    if !matches!(req.1, Target::Phone | Target::Auto) {
        return "That media player is unavailable.".into();
    }
    island::answer(match req.0 {
        Pause => "pause",
        Play => "resume",
        Next => "next song",
        Previous => "previous song",
        Info => "whats playing",
        Seek(_) => return "No desktop player available for seeking.".into(),
    })
    .unwrap_or_else(|| "No player available.".into())
}
#[test]
fn media_routing() {
    use Operation::*;
    use Target::*;
    for (q, op, target) in [
        ("Hey Aria, pause.", Pause, Auto),
        ("resume the music", Play, Auto),
        ("next song on my iPhone", Next, Phone),
        ("previous track", Previous, Auto),
        ("what’s playing?", Info, Auto),
        ("skip forward 15 seconds", Seek(15), Auto),
        ("rewind ten seconds", Seek(-10), Auto),
        ("pause Spotify", Pause, Spotify),
        ("pause YouTube", Pause, Firefox),
    ] {
        assert_eq!(parse(q), Some(Request(op, target)), "{q}");
    }
    for q in [
        "stop listening",
        "play judelow on youtube",
        "open youtube",
        "next tab",
        "don't pause",
        "explain how to pause",
        "skip 10000 seconds",
    ] {
        assert_eq!(parse(q), None);
    }
    let rows = "pomeveil Playing\nfirefox.instance_1 Paused\nspotifast Playing";
    assert_eq!(select(rows, Auto, None).unwrap().0, "spotifast");
    assert_eq!(select(rows, Firefox, None).unwrap().0, "firefox.instance_1");
    assert!(select("pomeveil Stopped", Auto, None).is_none());
}

#[test]
#[ignore = "requires a private D-Bus session with only the simulated Spotifast player"]
fn isolated_controls() {
    assert_eq!(
        std::env::var("ARIA_MOCK_BUS").unwrap(),
        std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap()
    );
    let job = Job::default();
    assert_eq!(
        local(&job, parse("what's playing").unwrap()).as_deref(),
        Some("Test Clip · Test Artist")
    );
    for (phrase, reply) in [
        ("pause", "Paused."),
        ("pause music", "Already paused."),
        ("resume", "Playing."),
        ("next song", "Next track."),
        ("previous track", "Previous track."),
        ("rewind ten seconds", "Playback position updated."),
        ("skip forward 30 seconds", "Playback position updated."),
    ] {
        assert_eq!(
            local(&job, parse(phrase).unwrap()).as_deref(),
            Some(reply),
            "{phrase}"
        );
    }
}
