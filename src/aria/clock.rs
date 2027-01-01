use super::{glib, normalize};

fn format_for(input: &str) -> Option<&'static str> {
    let words = normalize(input);
    let mut q = words.as_str();
    while let Some(rest) = [
        "oh my god ",
        "oh my gosh ",
        "hey aria ",
        "aria ",
        "hey ",
        "um ",
        "uh ",
        "okay ",
        "please ",
        "can you tell me ",
        "could you tell me ",
        "tell me ",
        "do you know ",
        "can you identify ",
    ]
    .iter()
    .find_map(|p| q.strip_prefix(p))
    {
        q = rest;
    }
    for tail in [" please", " right now", " locally"] {
        q = q.strip_suffix(tail).unwrap_or(q);
    }
    let year_q = q
        .strip_suffix(" now")
        .or_else(|| q.strip_suffix(" today"))
        .unwrap_or(q);
    if matches!(
        year_q,
        "year"
            | "the year"
            | "current year"
            | "the current year"
            | "this year"
            | "what year"
            | "what year is it"
            | "which year is it"
            | "what year is this"
            | "which year is this"
            | "what year are we in"
            | "which year are we in"
            | "what year are we currently in"
            | "what year it is"
            | "what year we are in"
            | "what is the year"
            | "whats the year"
            | "whats the current year"
            | "what is the current year"
            | "what is this year"
            | "what the current year is"
            | "what is todays year"
            | "what year is it currently"
    ) {
        return Some("It’s %Y.");
    }
    match q {
        "time"
        | "the time"
        | "whats the time"
        | "what is the time"
        | "what time is it"
        | "what time is it now"
        | "what time is it here"
        | "current time"
        | "the current time"
        | "whats the current time"
        | "what is the current time" => Some("It’s %I:%M %p."),
        "current date"
        | "the current date"
        | "what is the current date"
        | "whats the current date"
        | "date"
        | "the date"
        | "todays date"
        | "whats todays date"
        | "what is todays date"
        | "whats the date"
        | "what is the date"
        | "what date is it"
        | "what is the date today"
        | "whats the date today" => Some("Today is %A, %B %e, %Y."),
        "what day is it"
        | "what day is today"
        | "what day is it today"
        | "what day of the week is it" => Some("It’s %A."),
        _ => None,
    }
}
pub(super) fn answer(input: &str) -> Option<String> {
    let fmt = format_for(input)?;
    let now = glib::DateTime::now_local().ok()?;
    Some(
        now.format(fmt)
            .ok()?
            .replace("It’s 0", "It’s ")
            .replace("  ", " "),
    )
}
#[test]
fn clock_route() {
    let reply = answer("Oh my god, what is the time?").unwrap();
    println!("{reply}");
    assert!(reply.contains(':'));
    assert!(answer("Hey Aria, what time is it right now?").is_some());
    assert!(answer("What's today's date?").is_some());
    for q in [
        "What is time?",
        "What time is it in Paris?",
        "What time is my appointment?",
        "Explain the time",
        "Type the time",
    ] {
        assert!(answer(q).is_none());
    }
}

pub(super) fn date_context() -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|now| {
            now.format(" The local date is %A, %B %d, %Y. The current year is %Y.")
                .ok()
        })
        .map(|s| s.to_string())
        .unwrap_or_default()
}

#[test]
fn year_uses_local_clock() {
    let year = glib::DateTime::now_local().unwrap().year();
    for q in [
        "Hey Aria, what year is it right now?",
        "Which year are we in?",
        "What’s the current year?",
        "Can you tell me what year it is?",
        "current year",
        "what year is it now",
    ] {
        assert_eq!(answer(q), Some(format!("It’s {year}.")), "{q}");
    }
    assert!(date_context().contains(&year.to_string()));
    for q in [
        "What year was Linux released?",
        "What year is it in the movie?",
        "Explain a leap year",
    ] {
        assert!(answer(q).is_none());
    }
}
