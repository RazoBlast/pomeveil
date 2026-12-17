use super::{Card, Kind};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
static ACTIVE: Mutex<Vec<(Card, Option<Instant>)>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1 << 60);
pub struct Progress {
    id: u64,
    total: Option<u64>,
    done: u64,
}
impl Progress {
    pub fn start(title: &str, total: Option<u64>) -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut entries = ACTIVE.lock().unwrap();
        entries.retain(|(_, until)| until.is_none());
        entries.push((
            Card {
                id,
                kind: Kind::File,
                title: title.into(),
                detail: "Starting transfer…".into(),
                progress: None,
            },
            None,
        ));
        Self { id, total, done: 0 }
    }
    pub fn add(&mut self, n: u64) {
        self.done += n;
        if let Some((c, _)) = ACTIVE
            .lock()
            .unwrap()
            .iter_mut()
            .find(|(c, _)| c.id == self.id)
        {
            c.progress = self
                .total
                .filter(|v| *v > 0)
                .map(|v| (self.done.saturating_mul(100) / v).min(100) as u8);
            c.detail = match c.progress {
                Some(p) => format!("{p}% · {:.1} MB", self.done as f64 / 1e6),
                None => format!("{:.1} MB", self.done as f64 / 1e6),
            };
        }
    }
    pub fn finish(&mut self) {
        if let Some((c, until)) = ACTIVE
            .lock()
            .unwrap()
            .iter_mut()
            .find(|(c, _)| c.id == self.id)
        {
            c.progress = Some(100);
            c.detail = format!("Complete · {:.1} MB", self.done as f64 / 1e6);
            *until = Some(Instant::now() + Duration::from_secs(3));
        }
    }
}
impl Drop for Progress {
    fn drop(&mut self) {
        ACTIVE
            .lock()
            .unwrap()
            .retain(|(c, until)| c.id != self.id || until.is_some());
    }
}
pub(super) fn current() -> Option<Card> {
    let mut entries = ACTIVE.lock().unwrap();
    entries.retain(|(_, end)| end.is_none_or(|t| t > Instant::now()));
    entries
        .iter()
        .min_by_key(|(_, end)| end.is_some())
        .map(|(c, _)| c.clone())
}
