use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub const CALL: u8 = 1;
const EXISTING: u8 = 4;
const POSITIVE: u8 = 8;
const NEGATIVE: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Event {
    pub uid: u32,
    pub category: u8,
    pub flags: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Accept,
    Decline,
    Hide,
}

impl Event {
    pub fn allows(self, choice: Choice) -> bool {
        match choice {
            Choice::Hide => true,
            Choice::Accept => self.category == CALL && self.flags & POSITIVE != 0,
            Choice::Decline => self.category == CALL && self.flags & NEGATIVE != 0,
        }
    }

    pub fn action(self, choice: Choice) -> Option<Vec<u8>> {
        if choice == Choice::Hide || !self.allows(choice) {
            return None;
        }
        let mut out = vec![2];
        out.extend(self.uid.to_le_bytes());
        out.push(u8::from(choice == Choice::Decline));
        Some(out)
    }

    fn attributes(self) -> Vec<u8> {
        let mut ids = vec![0, 1, 2, 3];
        if self.allows(Choice::Accept) {
            ids.push(6)
        }
        if self.allows(Choice::Decline) {
            ids.push(7)
        }
        ids
    }
    fn request(self) -> Vec<u8> {
        let mut out = vec![0];
        out.extend(self.uid.to_le_bytes());
        for id in self.attributes() {
            out.push(id);
            match id {
                1 | 2 => out.extend(128u16.to_le_bytes()),
                3 => out.extend(384u16.to_le_bytes()),
                _ => {}
            }
        }
        out
    }
}

#[derive(Clone, PartialEq)]
pub struct Banner {
    pub event: Event,
    pub title: String,
    pub detail: String,
    pub app: String,
    pub accept: String,
    pub decline: String,
}

fn app_name(id: &str) -> &str {
    match id {
        "com.apple.MobileSMS" => "Messages",
        "com.apple.mobilephone" => "Phone",
        "com.apple.facetime" => "FaceTime",
        "com.apple.mobilemail" => "Mail",
        "net.whatsapp.WhatsApp" => "WhatsApp",
        "com.apple.mobiletimer" => "Clock",
        "" => "iPhone",
        _ => id.rsplit('.').next().unwrap_or(id),
    }
}

fn decode(event: Event, bytes: &[u8]) -> Result<Option<Banner>, ()> {
    if bytes.len() < 5 {
        return Ok(None);
    }
    if bytes[0] != 0 || bytes[1..5] != event.uid.to_le_bytes() {
        return Err(());
    }
    let mut rest = &bytes[5..];
    let mut fields: [String; 8] = Default::default();
    for id in event.attributes() {
        let [key, lo, hi, tail @ ..] = rest else {
            return Ok(None);
        };
        let len = u16::from_le_bytes([*lo, *hi]) as usize;
        if *key != id || len > 1024 {
            return Err(());
        }
        if tail.len() < len {
            return Ok(None);
        }
        let raw = String::from_utf8_lossy(&tail[..len]);
        fields[id as usize] = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace('\0', "");
        rest = &tail[len..];
    }
    if !rest.is_empty() {
        return Err(());
    }
    let [
        id,
        mut title,
        subtitle,
        message,
        _,
        _,
        mut accept,
        mut decline,
    ] = fields;
    let app = app_name(&id).to_owned();
    let call = event.category == CALL;
    if title.is_empty() {
        title = if call {
            "Incoming call".into()
        } else {
            app.clone()
        }
    }
    let detail = if call {
        if !subtitle.is_empty() {
            subtitle
        } else if !message.is_empty() {
            message
        } else if app == "FaceTime" {
            "FaceTime".into()
        } else {
            "Incoming call".into()
        }
    } else if message.is_empty() {
        subtitle
    } else {
        message
    };
    if accept.is_empty() {
        accept = "Accept".into()
    }
    if decline.is_empty() {
        decline = "Decline".into()
    }
    Ok(Some(Banner {
        event,
        title,
        detail,
        app,
        accept,
        decline,
    }))
}

struct Request {
    event: Event,
    started: Instant,
    data: Vec<u8>,
    cancelled: bool,
}

#[derive(Default)]
pub struct Feed {
    queue: VecDeque<Event>,
    pending: Option<Request>,
}
impl Feed {
    pub fn source(&mut self, b: &[u8]) -> Option<u32> {
        if b.len() != 8 || b[0] > 2 {
            return None;
        }
        let uid = u32::from_le_bytes(b[4..8].try_into().ok()?);
        self.queue.retain(|e| e.uid != uid);
        if let Some(p) = &mut self.pending
            && p.event.uid == uid
        {
            p.cancelled = true;
        }
        if b[0] == 2 || b[1] & EXISTING != 0 {
            return Some(uid);
        }
        let event = Event {
            uid,
            category: b[2],
            flags: b[1],
        };
        if self.queue.len() >= 32 {
            self.queue.pop_back();
        }
        if event.category == CALL {
            self.queue.push_front(event)
        } else {
            self.queue.push_back(event)
        }
        Some(uid)
    }
    pub fn next(&mut self) -> Option<Vec<u8>> {
        if self.pending.is_some() {
            return None;
        }
        let event = self.queue.pop_front()?;
        self.pending = Some(Request {
            event,
            started: Instant::now(),
            data: vec![],
            cancelled: false,
        });
        Some(event.request())
    }
    pub fn failed(&mut self) {
        self.pending = None;
    }
    pub fn expired(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.started.elapsed() > Duration::from_secs(5))
    }
    pub fn data(&mut self, b: &[u8]) -> Result<Option<Banner>, ()> {
        let Some(p) = &mut self.pending else {
            return Ok(None);
        };
        if p.data.len() + b.len() > 4096 {
            return Err(());
        }
        p.data.extend(b);
        let Some(banner) = decode(p.event, &p.data)? else {
            return Ok(None);
        };
        let cancelled = p.cancelled;
        self.pending = None;
        Ok((!cancelled).then_some(banner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn response() -> Vec<u8> {
        let mut r = vec![0, 4, 3, 2, 1];
        for (id, s) in [
            (0, "com.apple.facetime"),
            (1, "Renée"),
            (2, ""),
            (3, "FaceTime Audio"),
            (6, "Accept"),
            (7, "Decline"),
        ] {
            r.extend([id, s.len() as u8, 0]);
            r.extend(s.as_bytes());
        }
        r
    }
    #[test]
    fn fragmented_call_and_actions() {
        let mut feed = Feed::default();
        feed.source(&[0, 24, 1, 1, 4, 3, 2, 1]);
        assert_eq!(
            feed.next().unwrap(),
            [0, 4, 3, 2, 1, 0, 1, 128, 0, 2, 128, 0, 3, 128, 1, 6, 7]
        );
        let b = response();
        for v in &b[..b.len() - 1] {
            assert!(feed.data(&[*v]).unwrap().is_none());
        }
        let call = feed.data(&b[b.len() - 1..]).unwrap().unwrap();
        assert_eq!(call.title, "Renée");
        assert_eq!(call.detail, "FaceTime Audio");
        assert_eq!(
            call.event.action(Choice::Accept).unwrap(),
            [2, 4, 3, 2, 1, 0]
        );
        assert_eq!(
            call.event.action(Choice::Decline).unwrap(),
            [2, 4, 3, 2, 1, 1]
        );
        assert!(call.event.action(Choice::Hide).is_none());
    }
    #[test]
    fn stale_events_and_unsupported_actions_are_ignored() {
        let mut f = Feed::default();
        f.source(&[0, 4, 2, 1, 0, 0, 0, 0]);
        assert!(f.next().is_none());
        f.source(&[0, 24, 1, 1, 4, 3, 2, 1]);
        f.next();
        f.source(&[2, 0, 1, 0, 4, 3, 2, 1]);
        assert!(f.data(&response()).unwrap().is_none());
        let e = Event {
            uid: 123,
            category: 1,
            flags: NEGATIVE,
        };
        assert!(e.action(Choice::Accept).is_none());
        assert!(Event { category: 4, ..e }.action(Choice::Decline).is_none());
        f.source(&[0, 0, 2, 1, 0, 0, 0, 0]);
        f.next();
        assert!(f.data(&response()).is_err());
    }
}
