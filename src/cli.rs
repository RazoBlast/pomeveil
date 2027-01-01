use crate::{
    alerts::{Rules, Tracker},
    backend::{Scan, Source},
};
use gtk::glib::ExitCode;
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    time::Duration,
};

const HELP: &str = "Pomeveil  •  iPhone companion for Linux

  pomeveil                               Open or show the desktop window
  pomeveil --background | --daemon       Start in the tray, attached or detached
  pomeveil --action NAME                 Open a desktop Quick Action
  pomeveil --disable-proximity            Disarm proximity locking
  pomeveil --status [--json]              Alias for --headless status
  pomeveil --headless [COMMAND] [OPTIONS]

Quick Actions
  choose, draft, history, link, music, refresh, connect, glance, live

Commands without a display
  status    List connected devices and available readings (default)
  battery   Print battery and charging status only
  watch     Print a snapshot at startup and when anything changes
  alerts    Print battery alerts and discovery errors as they occur

Options
  --source all|usb|bluetooth    Scan both sources by default
  --json                        One JSON object per line
  --interval SECONDS            Delay between scans, 2–3600 (default 8)
  --count N                     Stop after N scans (default unlimited)
  --low PERCENT                 Low threshold for alerts only (10–50)
  --target PERCENT              Charge target for alerts only (60–100)

Interval and count apply to watch and alerts only. Stop either with Ctrl+C.
Exit codes are 0 for success, 1 for an error on the last scan and 2 for usage.";
#[derive(Debug, PartialEq, Clone, Copy)]
enum Mode {
    Status,
    Battery,
    Watch,
    Alerts,
}
#[derive(Debug, PartialEq)]
struct Options {
    mode: Mode,
    source: Option<Source>,
    json: bool,
    interval: u64,
    count: Option<u64>,
    low: Option<u8>,
    target: Option<u8>,
}
fn parse(args: &[String]) -> Result<Options, &'static str> {
    let mut it = args.iter().map(String::as_str).peekable();
    let mut result = Options {
        mode: Mode::Status,
        source: None,
        json: false,
        interval: 8,
        count: None,
        low: None,
        target: None,
    };
    if it.next() == Some("--headless") && it.peek().is_some_and(|s| !s.starts_with('-')) {
        result.mode = match it.next() {
            Some("status") => Mode::Status,
            Some("battery") => Mode::Battery,
            Some("watch") => Mode::Watch,
            Some("alerts") => Mode::Alerts,
            _ => return Err("Unknown headless command."),
        }
    }
    let mut seen = Vec::new();
    while let Some(arg) = it.next() {
        if seen.contains(&arg) {
            return Err("Duplicate option.");
        }
        seen.push(arg);
        match arg {
            "--source" => {
                result.source = match it.next() {
                    Some("usb") => Some(Source::Usb),
                    Some("bluetooth") => Some(Source::Bluetooth),
                    Some("all") => None,
                    _ => return Err("Choose all, usb or bluetooth for --source."),
                }
            }
            "--json" => result.json = true,
            "--low" | "--target" if result.mode != Mode::Alerts => {
                return Err("Only alerts accepts --low and --target.");
            }
            "--low" => {
                result.low = Some(
                    it.next()
                        .and_then(|n| n.parse().ok())
                        .filter(|n| (10..=50).contains(n))
                        .ok_or("Use a low threshold of 10 to 50 percent.")?,
                )
            }
            "--target" => {
                result.target = Some(
                    it.next()
                        .and_then(|n| n.parse().ok())
                        .filter(|n| (60..=100).contains(n))
                        .ok_or("Use a target of 60 to 100 percent.")?,
                )
            }
            "--interval" | "--count" if !matches!(result.mode, Mode::Watch | Mode::Alerts) => {
                return Err("Only watch and alerts accept --interval and --count.");
            }
            "--interval" => {
                result.interval = it
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|n| (2..=3600).contains(n))
                    .ok_or("Use an interval of 2 to 3600 seconds.")?
            }
            "--count" => {
                result.count = Some(
                    it.next()
                        .and_then(|n| n.parse().ok())
                        .filter(|n| *n > 0)
                        .ok_or("Use a positive scan count.")?,
                )
            }
            _ => return Err("Unknown option."),
        }
    }
    Ok(result)
}

struct Feed {
    source: Source,
    previous: Option<Scan>,
    tracker: Tracker,
}
impl Feed {
    fn sample(&mut self, scan: Scan, mode: Mode, rules: Rules) -> Option<Value> {
        let changed = self.previous.as_ref() != Some(&scan);
        let recovered = self.previous.as_ref().is_some_and(Result::is_err);
        self.previous = Some(scan);
        if !changed && matches!(mode, Mode::Watch | Mode::Alerts) {
            return None;
        }
        let source = self.source.label();
        let devices = match self.previous.as_ref()? {
            Err(error) => return Some(json!({"source":source,"error":error})),
            Ok(devices) => devices,
        };
        if mode == Mode::Alerts {
            let events: Vec<_> = self.tracker.update(devices, rules).into_iter().map(|(d,msg)| {
                json!({"name":d.name,"message":msg,"battery":d.battery,"charging":d.charging})
            }).collect();
            return (recovered || !events.is_empty())
                .then(|| json!({"source":source,"recovered":recovered,"alerts":events}));
        }
        let items: Vec<_> = devices
            .iter()
            .map(|d| {
                let mut v = json!({"name":d.name,"battery":d.battery,"charging":d.charging});
                if mode != Mode::Battery {
                    v["kind"] = json!(d.kind.label());
                    v["model"] = json!(d.model);
                    v["os"] = json!(d.os);
                }
                v
            })
            .collect();
        Some(json!({"source":source,"devices":items}))
    }
    fn print(&self, v: &Value, mode: Mode, out: &mut impl Write) -> io::Result<()> {
        let source = self.source.label();
        if let Some(problem) = v["error"].as_str() {
            eprintln!("{source}  {problem}");
        }
        if v["recovered"] == true {
            writeln!(out, "{source}  Discovery restored")?;
        }
        if let Some(events) = v["alerts"].as_array() {
            for e in events {
                let level = e["battery"]
                    .as_u64()
                    .map(|p| format!(" · {p}%"))
                    .unwrap_or_default();
                writeln!(
                    out,
                    "{source}  {} · {}{level}",
                    clean(e["name"].as_str().unwrap_or_default()),
                    e["message"].as_str().unwrap_or_default()
                )?;
            }
        } else if let Some(Ok(devices)) = &self.previous {
            if devices.is_empty() {
                writeln!(out, "{source}  {}", self.source.idle())?;
            }
            for d in devices {
                let mut fields = vec![clean(&d.name)];
                if mode != Mode::Battery && !d.detail().is_empty() {
                    fields.push(clean(&d.detail()));
                }
                fields.push(d.level());
                writeln!(out, "{source}  {}", fields.join(" · "))?;
            }
        }
        Ok(())
    }
}
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}
fn execute(options: Options) -> io::Result<bool> {
    let mut feeds: Vec<_> = Source::ALL
        .into_iter()
        .filter(|s| options.source.is_none_or(|wanted| wanted == *s))
        .map(|source| Feed {
            source,
            previous: None,
            tracker: Tracker::default(),
        })
        .collect();
    let rules = if options.mode == Mode::Alerts {
        Rules::load().for_stream(options.low, options.target)
    } else {
        Rules::default()
    };
    let mut out = io::stdout().lock();
    for n in 1_u64.. {
        let mut results = vec![];
        for feed in &mut feeds {
            if let Some(value) = feed.sample(feed.source.scan(), options.mode, rules) {
                if options.json {
                    results.push(value);
                } else {
                    feed.print(&value, options.mode, &mut out)?;
                }
            }
        }
        if !results.is_empty() {
            writeln!(out, "{}", json!({"scan":n,"sources":results}))?;
        }
        out.flush()?;
        if !matches!(options.mode, Mode::Watch | Mode::Alerts) || options.count == Some(n) {
            break;
        }
        std::thread::sleep(Duration::from_secs(options.interval));
    }
    Ok(feeds
        .iter()
        .all(|f| f.previous.as_ref().is_some_and(Result::is_ok)))
}
pub fn run() -> Option<ExitCode> {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    match args.first()?.as_str() {
        "--action"
            if args.len() != 2 || !crate::quick::COMMANDS.iter().any(|cmd| cmd.id == args[1]) =>
        {
            eprintln!("Choose a Quick Action from pomeveil --help.");
            return Some(ExitCode::from(2));
        }
        "--version" | "-V" => {
            println!("Pomeveil {}", env!("CARGO_PKG_VERSION"));
            return Some(ExitCode::SUCCESS);
        }
        "--headless" | "--status" | "--help" | "-h" => {}
        _ => return None,
    }
    if args.iter().any(|s| s == "--help" || s == "-h") {
        println!("{HELP}");
        return Some(ExitCode::SUCCESS);
    }
    let options = match parse(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e} Try pomeveil --help.");
            return Some(ExitCode::from(2));
        }
    };
    Some(match execute(options) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Output failed. {e}");
            ExitCode::FAILURE
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn args(s: &str) -> Result<Options, &'static str> {
        parse(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    }
    #[test]
    fn valid_options() {
        assert_eq!(args("--headless"), args("--status"));
        assert_eq!(
            args("--headless watch --json --count 3 --source usb --interval 5").unwrap(),
            Options {
                mode: Mode::Watch,
                source: Some(Source::Usb),
                json: true,
                count: Some(3),
                low: None,
                target: None,
                interval: 5
            }
        );
    }
    #[test]
    fn usage_errors() {
        for input in [
            "--count 0",
            "--interval 1",
            "--interval 3601",
            "--low 0",
            "--target 101",
            "--source",
            "--source wifi",
            "--json --json",
            "--count -2",
        ] {
            assert!(args(&format!("--headless alerts {input}")).is_err());
        }
        assert!(args("--headless status --count 1").is_err());
        assert!(args("--headless unknown").is_err());
    }
    #[test]
    fn alert_overrides_are_local_and_emit_once() {
        let options = args("--headless alerts --low 33 --target 85").unwrap();
        let rules = Rules::default().for_stream(options.low, options.target);
        let mut f = Feed {
            source: Source::Bluetooth,
            previous: None,
            tracker: Tracker::default(),
        };
        let mut sample = |battery| {
            f.sample(
                Ok(vec![crate::Device {
                    name: "Phone".into(),
                    model: "iPhone".into(),
                    os: None,
                    kind: crate::backend::Kind::IPhone,
                    battery: Some(battery),
                    charging: None,
                }]),
                Mode::Alerts,
                rules,
            )
        };
        assert_eq!(sample(32).unwrap()["alerts"][0]["message"], "Low battery");
        assert!(sample(32).is_none());
        assert!(sample(31).is_none());
        assert_eq!(
            sample(85).unwrap()["alerts"][0]["message"],
            "Charge target reached"
        );
    }
    #[test]
    fn watch_change_error_recovery_and_null() {
        let mut f = Feed {
            source: Source::Usb,
            previous: None,
            tracker: Tracker::default(),
        };
        let mut sample = |s| f.sample(s, Mode::Watch, Rules::default());
        let d = crate::Device {
            name: "a\nb".into(),
            model: "iPhone".into(),
            os: None,
            kind: crate::backend::Kind::IPhone,
            battery: None,
            charging: None,
        };
        assert_eq!(clean(&d.name), "ab");
        let v = sample(Ok(vec![d.clone()])).unwrap();
        assert!(v["devices"][0]["battery"].is_null());
        assert!(sample(Ok(vec![d])).is_none());
        assert!(sample(Err("offline".into())).is_some());
        assert!(sample(Err("offline".into())).is_none());
        assert_eq!(sample(Ok(vec![])).unwrap()["devices"], json!([]));
    }
}
