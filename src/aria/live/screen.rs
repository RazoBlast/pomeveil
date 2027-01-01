use super::super::engine::{self, Result};
use crate::island::{self, Frame, Rect};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(super) struct Window {
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub display: Option<(String, i64)>,
    address: String,
    #[serde(rename = "stableId")]
    id: String,
    pid: u32,
    class: String,
    #[serde(skip_serializing, default)]
    title: String,
}
impl Window {
    pub fn name(&self) -> String {
        if let Some((name, _)) = &self.display {
            return format!("Entire screen · {name}");
        }
        let name = self.class.rsplit('.').next().unwrap_or(&self.class);
        if self.title.is_empty() {
            return name.to_string();
        }
        format!(
            "{name} · {}",
            super::super::shorten(&self.title.replace(['\n', '\r'], " "), 43)
        )
    }
    pub fn displays() -> Vec<Self> {
        let Some(serde_json::Value::Array(outputs)) = island::compositor_query("j/monitors") else {
            return vec![];
        };
        outputs
            .into_iter()
            .filter(|m| m["disabled"] != true)
            .filter_map(|m| {
                let name = m["name"].as_str()?;
                if name.is_empty() {
                    return None;
                }
                Some(Self {
                    display: Some((name.to_string(), m["id"].as_i64()?)),
                    address: String::new(),
                    id: String::new(),
                    pid: 0,
                    class: String::new(),
                    title: String::new(),
                })
            })
            .collect()
    }
    pub fn windows() -> Vec<Self> {
        let Some(serde_json::Value::Array(mut clients)) = island::compositor_query("j/clients")
        else {
            return vec![];
        };
        clients.sort_by_key(|v| v["focusHistoryID"].as_u64().unwrap_or(u64::MAX));
        clients
            .into_iter()
            .filter(|v| v["mapped"] == true && v["hidden"] == false && v["visible"] == true)
            .filter_map(|v| serde_json::from_value::<Window>(v).ok())
            .filter(|w| w.pid != std::process::id() && !w.class.is_empty() && !w.id.is_empty())
            .collect()
    }
}

#[derive(Deserialize, Debug)]
struct Word(String, i32, i32, i32, i32, i32);
#[derive(Deserialize, Debug)]
struct Snapshot {
    size: [i32; 2],
    at: [i32; 2],
    logical: [i32; 2],
    output: String,
    revision: u64,
    page: u64,
    #[serde(default)]
    title: String,
    words: Option<Vec<Word>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Hit {
    pub label: String,
    rect: Rect,
    confidence: i32,
}
fn cleaned(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
fn same_line(a: &Word, b: &Word) -> bool {
    (a.2 + a.4 / 2 - b.2 - b.4 / 2).abs() <= a.4.max(b.4) * 2 / 3
        && b.1 >= a.1
        && b.1 - a.1 - a.3 < 3 * a.4.max(b.4)
}
impl Snapshot {
    fn outline(&self, r: Rect) -> Frame {
        let [w, h] = self.size;
        let [lw, lh] = self.logical;
        let rect = Rect {
            x: self.at[0] + r.x * lw / w - 12,
            y: self.at[1] + r.y * lh / h - 10,
            w: r.w * lw / w + 24,
            h: r.h * lh / h + 20,
        };
        Frame::guide(self.output.clone(), rect)
    }
    fn find(&self, name: &str) -> Result<Hit> {
        let key = cleaned(name);
        if key.is_empty() {
            return Err("Name a visible label.");
        }
        let mut hit = None;
        let words = self.words.as_deref().unwrap_or_default();
        for (i, w) in words.iter().enumerate() {
            let mut rect = Rect {
                x: w.1,
                y: w.2,
                w: w.3,
                h: w.4,
            };
            let mut phrase = String::new();
            let mut confidence = 100;
            for (j, part) in words.iter().skip(i).take(10).enumerate() {
                if j > 0 && !same_line(&words[i + j - 1], part) {
                    break;
                }
                let text = cleaned(&part.0);
                if text.is_empty() {
                    break;
                }
                phrase.push_str(&text);
                if !key.starts_with(&phrase) {
                    break;
                }
                confidence = confidence.min(part.5);
                let bottom = (rect.y + rect.h).max(part.2 + part.4);
                rect.y = rect.y.min(part.2);
                rect.h = bottom - rect.y;
                rect.w = part.1 + part.3 - rect.x;
                if key == phrase {
                    if hit.is_some() {
                        return Err("Several labels match. Try a longer, unique phrase.");
                    }
                    hit = Some(Hit {
                        label: name.into(),
                        rect,
                        confidence,
                    });
                    break;
                }
            }
        }
        hit.ok_or("I can’t see that label. Try its exact visible wording.")
    }
    fn text(&self, question: &str, layout: bool) -> String {
        let terms = question
            .split_whitespace()
            .map(cleaned)
            .filter(|s| s.len() >= 4)
            .collect::<Vec<_>>();
        let mut lines = vec![];
        let mut positions = vec![];
        let mut last = None;
        for w in self.words.as_deref().unwrap_or_default() {
            if w.5 < 25 {
                continue;
            }
            if !last.is_some_and(|v| same_line(v, w)) {
                lines.push(String::new());
                let col =
                    ["left", "center", "right"][(w.1 * 3 / self.size[0]).clamp(0, 2) as usize];
                let row =
                    ["top", "middle", "bottom"][(w.2 * 3 / self.size[1]).clamp(0, 2) as usize];
                positions.push(format!("[{row} {col}] "));
            }
            let line = lines.last_mut().unwrap();
            if !line.is_empty() {
                line.push(' ')
            }
            line.push_str(&w.0);
            last = Some(w);
        }
        let mut remaining = if layout { 3600 } else { 1450 };
        let mut ranked = lines.iter().enumerate().collect::<Vec<_>>();
        ranked.sort_by_key(|(_, line)| {
            std::cmp::Reverse(
                terms
                    .iter()
                    .filter(|term| line.to_lowercase().contains(term.as_str()))
                    .count(),
            )
        });
        let mut selected = vec![];
        for (index, line) in ranked {
            let len = line.len() + 1 + if layout { positions[index].len() } else { 0 };
            if len <= remaining {
                selected.push(index);
                remaining -= len;
            }
        }
        selected.sort_unstable();
        let mut out = String::new();
        for index in selected {
            if layout {
                out.push_str(&positions[index]);
            }
            out.push_str(&lines[index]);
            out.push('\n');
        }
        out
    }
}
#[derive(Clone, Debug)]
pub(super) enum Control {
    Click(Hit),
    Insert(String),
    Shortcut(&'static str),
}
impl Control {
    pub fn review(&self) -> String {
        match self {
            Self::Click(hit) => format!("Click “{}”", hit.label),
            Self::Insert(text) => format!("Insert at the caret\n{text}"),
            Self::Shortcut(action) => format!("Navigate · {action}"),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Packet {
    Frame(Snapshot),
    Action { status: String },
}
pub(super) enum Update {
    Field,
    Frame,
    Action(&'static str),
}

pub(super) struct Share {
    pub target: Window,
    process: Child,
    rx: Receiver<Packet>,
    current: Option<Snapshot>,
    requested: Option<Instant>,
    updated: Instant,
    pub name: String,
    pub acting: bool,
}
impl Drop for Share {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
impl Share {
    pub fn start(window: &Window) -> Result<Self> {
        let mut process = Command::new("python3")
            .args(["-I", "-B", "-u", "-c", include_str!("screen.py")])
            .current_dir(engine::root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Python is unavailable.")?;
        let reader = BufReader::new(process.stdout.take().unwrap());
        let (tx, rx) = mpsc::sync_channel(3);
        std::thread::spawn(move || {
            for line in reader.lines().map_while(std::result::Result::ok) {
                let Ok(packet) = serde_json::from_str::<Packet>(&line) else {
                    break;
                };
                if tx.send(packet).is_err() {
                    break;
                }
            }
        });
        let mut share = Self {
            target: window.clone(),
            process,
            rx,
            current: None,
            updated: Instant::now(),
            requested: None,
            name: window.name(),
            acting: false,
        };
        share.write(&serde_json::to_string(window).unwrap())?;
        share.write("read")?;
        Ok(share)
    }
    fn write(&mut self, text: &str) -> Result<()> {
        writeln!(self.process.stdin.as_mut().unwrap(), "{text}")
            .map_err(|_| "Window sharing disconnected.")?;
        self.requested = Some(Instant::now());
        Ok(())
    }
    fn snapshot(&self) -> Result<&Snapshot> {
        if self.updated.elapsed()
            > Duration::from_secs(if self.target.display.is_some() { 8 } else { 4 })
        {
            return Err("Waiting for an updated view of the window.");
        }
        self.current
            .as_ref()
            .ok_or("Reading this window. Try again in a moment.")
    }
    pub fn text(&self, question: &str) -> Result<String> {
        let frame = self.snapshot()?;
        let read = matches!(super::commands::parse(question), super::Command::Read);
        let text = frame.text(question, !read);
        if text.trim().is_empty() {
            return Err(
                "No readable text yet. I can read labels and text, but can’t see pictures or unlabeled icons.",
            );
        }
        if read {
            return Ok(text);
        }
        Ok(format!(
            "Window: {}\n{text}",
            frame.title.replace(['\n', '\r'], " ")
        ))
    }
    pub fn find(&self, label: &str, click: bool) -> Result<(Hit, Frame)> {
        let frame = self.snapshot()?;
        let hit = frame.find(label)?;
        if click && hit.confidence < 70 {
            return Err("This label is unclear. Please click it yourself.");
        }
        let outline = frame.outline(hit.rect);
        Ok((hit, outline))
    }
    pub fn page(&self) -> Result<u64> {
        Ok(self.snapshot()?.page)
    }
    pub fn prepare_field(&mut self) -> Result<()> {
        let revision = self.snapshot()?.revision;
        self.write(&serde_json::json!({"op":"prepare","revision":revision}).to_string())?;
        self.acting = true;
        Ok(())
    }
    pub fn perform(&mut self, control: &Control, page: u64) -> Result<()> {
        if self.target.display.is_some() {
            return Err("Select a single window to control it.");
        }
        if self.acting {
            return Err("Wait for the previous action to finish.");
        }
        let frame = self.snapshot()?;
        if frame.page != page {
            return Err("The shared view changed. Review it and ask again.");
        }
        let mut action = match control {
            Control::Click(hit) => {
                if frame.find(&hit.label)?.rect != hit.rect {
                    return Err("The label moved. Ask again to highlight it.");
                }
                let Rect { x, y, w, h } = hit.rect;
                serde_json::json!({"op":"click","rect":[x,y,w,h]})
            }
            Control::Insert(s) => serde_json::json!({"op":"insert","text":s}),
            Control::Shortcut(key) => serde_json::json!({"op":key}),
        };
        action["revision"] = serde_json::json!(frame.revision);
        self.write(&action.to_string())?;
        self.acting = true;
        Ok(())
    }
    pub fn poll(&mut self) -> Result<Option<Update>> {
        match self.rx.try_recv() {
            Ok(Packet::Action { status }) => {
                self.acting = false;
                self.write("read")?;
                if status == "prepared" {
                    return Ok(Some(Update::Field));
                }
                Ok(Some(Update::Action(match status.as_str() {
                    "clicked" => "Click sent to the shared window.",
                    "inserted" => "Inserted and verified. Nothing was submitted.",
                    "navigation" => "Shortcut sent to the shared window.",
                    "no-field" => {
                        "Focus a supported empty or unselected text field. You can also copy the text."
                    }
                    "sensitive" => {
                        "This window is restricted to reading. Take over to make changes."
                    }
                    "stale" => "The view or focus changed. Check the window and try again.",
                    "invalid" => "Use a single line of plain text.",
                    _ => "I couldn’t verify that action. Check the app before retrying.",
                })))
            }
            Ok(Packet::Frame(mut frame)) => {
                if frame
                    .size
                    .iter()
                    .chain(&frame.logical)
                    .any(|&x| !(1..=32768).contains(&x))
                {
                    return Err("Invalid window size.");
                }
                if frame.words.is_none()
                    && let Some(old) = self.current.take()
                    && old.revision == frame.revision
                {
                    frame.words = old.words;
                }
                self.current = Some(frame);
                self.updated = Instant::now();
                if !self.acting {
                    self.requested = None;
                }
                Ok(Some(Update::Frame))
            }
            Err(TryRecvError::Empty) => {
                if self.requested.is_some_and(|t| {
                    t.elapsed()
                        > Duration::from_secs(if self.target.display.is_some() { 12 } else { 6 })
                }) {
                    return Err("The window stopped responding. Sharing ended.");
                }
                if self.requested.is_none() && self.updated.elapsed() >= Duration::from_millis(475)
                {
                    self.write("read")?;
                }
                Ok(None)
            }
            Err(TryRecvError::Disconnected) => {
                Err("Sharing ended. Check window visibility and local OCR support.")
            }
        }
    }
}

pub(super) fn visual(q: &str) -> bool {
    let q = super::normalize(q);
    [
        "what do you see",
        "what can you see",
        "what am i looking at",
        "whats on my screen",
        "what is on my screen",
        "describe this",
        "describe my screen",
        "describe the screen",
        "look at this",
        "what is this",
        "whats this",
        "what am i seeing",
        "analyze this",
    ]
    .iter()
    .any(|p| q.starts_with(p))
        || q.split_whitespace().any(|w| {
            matches!(
                w,
                "image"
                    | "images"
                    | "picture"
                    | "photo"
                    | "icon"
                    | "icons"
                    | "colour"
                    | "color"
                    | "colors"
                    | "colours"
                    | "logo"
                    | "diagram"
                    | "graph"
                    | "chart"
                    | "visually"
                    | "screenshot"
                    | "wallpaper"
                    | "drawing"
                    | "illustration"
            )
        })
}

pub(super) fn see(job: engine::Job, window: Window, q: String) -> Result<String> {
    use std::io::Read;
    const FAILED: &str = "I couldn’t verify the image. Keep the window visible and try again.";
    if job.cancelled() {
        return Err("Cancelled");
    }
    let mut child = Command::new("python3")
        .args([
            "-I",
            "-B",
            "-u",
            "-c",
            include_str!("screen.py"),
            "--vision",
        ])
        .current_dir(engine::root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let q = engine::clean(&q)
        .replace(['\r', '\n'], " ")
        .replace("<__media__>", "");
    let mut input = child.stdin.take().unwrap();
    let data = format!(
        "{}\n{}\n",
        serde_json::to_string(&window).unwrap(),
        serde_json::to_string(&q).unwrap()
    );
    let _ = input.write_all(data.as_bytes());
    drop(input);
    let mut pipe = child.stdout.take().unwrap();
    let j = job.clone();
    let reader = std::thread::spawn(move || {
        let mut raw = vec![];
        let mut chunk = [0; 512];
        while let Ok(n) = pipe.read(&mut chunk) {
            if n == 0 || raw.len() > 12000 {
                break;
            }
            raw.extend_from_slice(&chunk[..n]);
            if let Ok(s) = std::str::from_utf8(&raw)
                && !j.cancelled()
            {
                j.publish(s.to_owned());
            }
        }
        String::from_utf8_lossy(&raw).trim().to_string()
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let reply = reader.join().map_err(|_| FAILED)?;
                return if status.success() && !reply.is_empty() {
                    Ok(reply)
                } else {
                    Err(FAILED)
                };
            }
            Ok(None) if !job.cancelled() && start.elapsed() < Duration::from_secs(35) => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(FAILED);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_only_distinct_visible_words() {
        let frame:Snapshot=serde_json::from_str(r#"{"size":[600,400],"at":[100,200],"logical":[300,200],"output":"DP","revision":3,"page":1,
        "words":[["Show",20,60,50,20,92],["details",80,60,70,20,95],["Show",20,120,50,20,93],["more",80,120,60,20,95]]}"#).unwrap();
        assert!(
            frame
                .text("details", true)
                .contains("[top left] Show details")
        );
        let hit = frame.find("Show details").unwrap();
        assert_eq!(
            frame.outline(hit.rect).rect,
            Rect {
                x: 98,
                y: 220,
                w: 89,
                h: 30
            }
        );
        for text in ["Show", "Show det", "details show", "", "more details"] {
            assert!(frame.find(text).is_err())
        }
        assert!(
            frame
                .text("details", false)
                .contains("Show details\nShow more")
        );
    }
}
