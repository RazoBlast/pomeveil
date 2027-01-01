use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Config {
    pub enabled: bool,
    pub anchor: usize,
    pub x: i32,
    pub y: i32,
    pub size: usize,
    pub idle: usize,
    pub direction: usize,
    pub fullscreen: usize,
    pub monitor: String,
    pub respect: bool,
    pub animate: bool,
    pub translucent: bool,
    pub separate: bool,
    pub levels: bool,
    pub seconds: u32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            anchor: 1,
            x: 0,
            y: 0,
            size: 1,
            idle: 0,
            direction: 0,
            fullscreen: 0,
            monitor: "Active".into(),
            respect: true,
            animate: true,
            translucent: true,
            separate: false,
            levels: true,
            seconds: 8,
        }
    }
}
#[derive(Default, Clone, Debug, PartialEq)]
pub(super) struct Screen {
    pub name: String,
    pub w: i32,
    pub h: i32,
    pub reserved: [i32; 4],
    pub active: bool,
    pub primary: bool,
    pub full: bool,
}
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub(super) const ANCHORS: [(i32, i32); 8] = [
    (0, 0),
    (1, 0),
    (2, 0),
    (0, 1),
    (2, 1),
    (0, 2),
    (1, 2),
    (2, 2),
];
impl Config {
    pub fn load() -> Self {
        let mut c = crate::read("island.json")
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default();
        c.anchor = c.anchor.min(7);
        c.x = c.x.clamp(-16384, 16384);
        c.y = c.y.clamp(-16384, 16384);
        c.seconds = c.seconds.clamp(2, 30);
        c.size = c.size.min(2);
        c.idle = c.idle.min(2);
        c.fullscreen = c.fullscreen.min(2);
        c.direction = c.direction.min(4);
        c
    }
    pub fn select<'a>(&self, screens: &'a [Screen]) -> Option<&'a Screen> {
        screens
            .iter()
            .find(|s| match self.monitor.as_str() {
                "Primary" => s.primary,
                "Active" => s.active,
                name => name == s.name,
            })
            .or_else(|| screens.iter().find(|s| s.active))
            .or_else(|| screens.first())
    }
    pub fn bounds(&self, s: &Screen) -> Rect {
        let [l, t, r, b] = if self.respect { s.reserved } else { [0; 4] };
        Rect {
            x: l + 8,
            y: t + 8,
            w: (s.w - l - r - 16).max(1),
            h: (s.h - t - b - 16).max(1),
        }
    }
    pub fn vertical(&self) -> bool {
        matches!(self.anchor, 3 | 4)
    }
    pub fn rect(&self, s: &Screen, expanded: bool) -> Rect {
        let a = self.bounds(s);
        let (ax, ay) = ANCHORS[self.anchor];
        let scale = [0.88, 1., 1.16][self.size];
        let scaled = |v: i32| (v as f64 * scale).round() as i32;
        let (cw, ch) = if self.vertical() {
            (scaled(38).min(a.w), scaled(148).min(a.h))
        } else {
            (scaled(180).min(a.w), scaled(36).min(a.h))
        };
        let (w, h) = if expanded {
            if self.vertical() {
                (scaled(208).min(a.w), scaled(264).min(a.h))
            } else {
                (scaled(424).min(a.w), scaled(86).min(a.h))
            }
        } else {
            (cw, ch)
        };
        let (dx, dy) = match self.direction {
            1 => (1, 2),
            2 => (1, 0),
            3 => (2, 1),
            4 => (0, 1),
            _ => (ax, ay),
        };
        let x = (a.w - cw) * ax / 2 + self.x - (w - cw) * dx / 2;
        let y = (a.h - ch) * ay / 2 + self.y - (h - ch) * dy / 2;
        Rect {
            x: a.x + x.clamp(0, a.w - w),
            y: a.y + y.clamp(0, a.h - h),
            w,
            h,
        }
    }
    pub fn place(&mut self, s: &Screen, x: i32, y: i32) {
        let a = self.bounds(s);
        let rect = self.rect(s, false);
        let snap = |v: i32, max: i32| {
            let v = v.clamp(0, max);
            if v < 18 {
                0
            } else if max - v < 18 {
                max
            } else if (max / 2 - v).abs() < 12 {
                max / 2
            } else {
                v
            }
        };
        let (w, h) = (a.w - rect.w, a.h - rect.h);
        let (x, y) = (snap(x - a.x, w), snap(y - a.y, h));
        self.anchor = (0..8)
            .min_by_key(|&i| {
                let (ax, ay) = ANCHORS[i];
                (x - w * ax / 2).abs() + (y - h * ay / 2).abs()
            })
            .unwrap();
        let (ax, ay) = ANCHORS[self.anchor];
        let new = self.rect(s, false);
        let (nw, nh) = (a.w - new.w, a.h - new.h);
        let adjust = |v, old, max| {
            if v == 0 {
                0
            } else if v == old {
                max
            } else {
                snap(v + (max - old) / 2, max)
            }
        };
        self.x = adjust(x, w, nw) - nw * ax / 2;
        self.y = adjust(y, h, nh) - nh * ay / 2;
    }
}

pub(crate) fn query(request: &str) -> Option<Value> {
    let path = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?)
        .join("hypr")
        .join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?)
        .join(".socket.sock");
    let mut sock = UnixStream::connect(path).ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(400)))
        .ok()?;
    sock.write_all(request.as_bytes()).ok()?;
    let mut data = Vec::new();
    sock.take(1024 * 1024).read_to_end(&mut data).ok()?;
    serde_json::from_slice(&data).ok()
}
pub(super) fn screens() -> Option<Vec<Screen>> {
    let monitors = query("j/monitors")?;
    let workspaces = query("j/workspaces")?;
    let mut result = Vec::new();
    for m in monitors.as_array()? {
        let scale = m["scale"].as_f64()?.max(0.1);
        let mut w = (m["width"].as_f64()? / scale).round() as i32;
        let mut h = (m["height"].as_f64()? / scale).round() as i32;
        if m["transform"].as_i64()? % 2 == 1 {
            std::mem::swap(&mut w, &mut h);
        }
        let full = workspaces.as_array()?.iter().any(|space| {
            (space["id"] == m["activeWorkspace"]["id"]
                || (m["specialWorkspace"]["id"] != 0 && space["id"] == m["specialWorkspace"]["id"]))
                && space["hasfullscreen"] == true
        });
        result.push(Screen {
            name: m["name"].as_str()?.into(),
            w,
            h,
            reserved: serde_json::from_value(m["reserved"].clone()).ok()?,
            active: m["focused"] == true,
            primary: m["x"] == 0 && m["y"] == 0,
            full,
        });
    }
    if !result.iter().any(|s| s.primary) {
        result.first_mut()?.primary = true;
    }
    Some(result)
}

impl Rect {
    pub(crate) fn interpolate(self, to: Self, t: f64) -> Self {
        let f = |a: i32, b: i32| a + ((b - a) as f64 * t).round() as i32;
        Self {
            x: f(self.x, to.x),
            y: f(self.y, to.y),
            w: f(self.w, to.w),
            h: f(self.h, to.h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stays_inside_work_area() {
        let s = Screen {
            w: 1920,
            h: 1080,
            reserved: [0, 29, 0, 26],
            ..Default::default()
        };
        let mut c = Config::default();
        assert_eq!(
            c.rect(&s, true),
            Rect {
                x: 748,
                y: 37,
                w: 424,
                h: 86
            }
        );
        for i in 0..8 {
            c.anchor = i;
            for d in 0..5 {
                c.direction = d;
                for size in 0..3 {
                    c.size = size;
                    let r = c.rect(&s, true);
                    assert!(r.x >= 8 && r.y >= 37 && r.x + r.w <= 1912 && r.y + r.h <= 1046);
                }
            }
        }
        c.place(&s, 0, 1080);
        assert_eq!((c.anchor, c.x, c.y), (5, 0, 0));
        c.respect = false;
        assert_eq!(c.rect(&s, false).y + c.rect(&s, false).h, 1072);
    }
    #[test]
    fn monitor_selection() {
        let s = [
            Screen {
                name: "A".into(),
                active: true,
                ..Default::default()
            },
            Screen {
                name: "B".into(),
                primary: true,
                ..Default::default()
            },
        ];
        let mut c = Config::default();
        assert_eq!(c.select(&s), Some(&s[0]));
        c.monitor = "Primary".into();
        assert_eq!(c.select(&s), Some(&s[1]));
        c.monitor = "B".into();
        assert_eq!(c.select(&s), Some(&s[1]));
    }
}
