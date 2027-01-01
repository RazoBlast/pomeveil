use super::*;
use std::fs;

#[derive(Debug, PartialEq)]
pub(super) enum Request {
    Battery,
    Resources,
    Weather(String),
    City,
    NoScreen,
}
pub(super) fn parse(question: &str, sharing: bool) -> Option<Request> {
    let q = normalize(actions::request(question));
    let has = |word: &str| q.split_whitespace().any(|v| v == word);
    if has("weather")
        && (q.starts_with("weather")
            || q.starts_with("what")
            || q.starts_with("how")
            || q.starts_with("check"))
    {
        let city = q
            .rsplit_once(" in ")
            .or_else(|| q.rsplit_once(" for "))
            .map(|(_, s)| s.trim_end_matches(" today").trim());
        return Some(match city {
            Some(c)
                if !c.is_empty()
                    && c.len() <= 60
                    && c.chars().all(|v| v.is_alphabetic() || v == ' ' || v == '-') =>
            {
                Request::Weather(c.into())
            }
            _ => Request::City,
        });
    }
    if has("battery") && (has("laptop") || has("computer") || has("laptops") || has("pc")) {
        return Some(Request::Battery);
    }
    if matches!(
        q.as_str(),
        "system usage" | "system stats" | "cpu usage" | "ram usage" | "memory usage"
    ) || ((has("cpu") || has("ram") || has("memory"))
        && (has("usage") || has("using") || has("used") || has("free") || has("available")))
    {
        return Some(Request::Resources);
    }
    if !sharing
        && (q.contains("my screen")
            || q.contains("this window")
            || q == "what do you see"
            || q == "what can you see"
            || q.contains("this image"))
    {
        return Some(Request::NoScreen);
    }
    None
}
fn cpu() -> Option<(u64, u64)> {
    let data = fs::read_to_string("/proc/stat").ok()?;
    let v = data
        .lines()
        .next()?
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(str::parse::<u64>)
        .collect::<std::result::Result<Vec<_>, _>>()
        .ok()?;
    Some((v.iter().sum(), v.get(3)? + v.get(4)?))
}
fn resources() -> Option<String> {
    let (total, idle) = cpu()?;
    std::thread::sleep(Duration::from_millis(180));
    let (now, rest) = cpu()?;
    let load = 100. - 100. * rest.checked_sub(idle)? as f64 / now.checked_sub(total)?.max(1) as f64;
    let mem = fs::read_to_string("/proc/meminfo").ok()?;
    let gib = |key: &str| {
        Some(
            mem.lines()
                .find(|s| s.starts_with(key))?
                .split_whitespace()
                .nth(1)?
                .parse::<f64>()
                .ok()?
                / 1048576.,
        )
    };
    let all = gib("MemTotal:")?;
    let free = gib("MemAvailable:")?;
    Some(format!(
        "CPU usage is {load:.0}%. RAM usage is {:.1} of {all:.1} GiB, with {free:.1} GiB available.",
        all - free
    ))
}
fn battery() -> Option<String> {
    for entry in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        if !entry.file_name().to_string_lossy().starts_with("BAT") {
            continue;
        }
        let cap = fs::read_to_string(entry.path().join("capacity"))
            .ok()?
            .trim()
            .parse::<u8>()
            .ok()?;
        let state = fs::read_to_string(entry.path().join("status")).ok()?;
        return Some(format!(
            "Laptop battery is at {cap}%, {}.",
            state.trim().to_lowercase()
        ));
    }
    None
}
fn weather(city: &str) -> Option<String> {
    let mut url = url::Url::parse("https://wttr.in/").ok()?;
    url.path_segments_mut().ok()?.push(city);
    url.set_query(Some("format=j1"));
    let out = std::process::Command::new("curl")
        .args([
            "-qfsS",
            "--max-time",
            "8",
            "--max-filesize",
            "1000000",
            url.as_str(),
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let cur = &data["current_condition"][0];
    let temp = cur["temp_C"].as_str()?.parse::<i32>().ok()?;
    let description = cur["weatherDesc"][0]["value"].as_str()?;
    if description.len() > 80 || description.chars().any(char::is_control) {
        return None;
    }
    Some(format!("In {city}, it’s {temp}°C. {description}."))
}
pub(super) fn lookup(request: Request) -> Result<String> {
    match request {
        Request::Battery => battery().ok_or("I couldn’t read the laptop battery."),
        Request::Resources => resources().ok_or("I couldn’t read system usage."),
        Request::City => Ok("Which city? Try “Weather in Paris”.".into()),
        Request::NoScreen => {
            Ok("Screen access is off. Choose a source in Settings → Aria → Screen access.".into())
        }
        Request::Weather(city) => {
            weather(&city).ok_or("I couldn’t verify current weather for that city.")
        }
    }
}
#[test]
fn routing() {
    assert_eq!(
        parse("What's the weather in Paris?", false),
        Some(Request::Weather("paris".into()))
    );
    assert_eq!(
        parse("What is my laptop battery?", false),
        Some(Request::Battery)
    );
    assert_eq!(parse("What’s my iPhone battery?", false), None);
    assert_eq!(
        parse("What is on my screen?", false),
        Some(Request::NoScreen)
    );
    assert_eq!(parse("What is on my screen?", true), None);
    assert!(super::screen::visual("Describe this icon"));
    assert!(!super::screen::visual("What does the label say?"));
}
