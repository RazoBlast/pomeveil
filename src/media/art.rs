use super::Track;
use gtk::{
    gdk_pixbuf::{Colorspace, Pixbuf},
    gio, glib,
};
use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use url::Url;

#[derive(PartialEq)]
pub(crate) struct Cover {
    pub url: String,
    pub loaded: Instant,
    pub tint: Option<[u8; 3]>,
    pixels: glib::Bytes,
    stride: i32,
    alpha: bool,
}
impl Cover {
    #[cfg(test)]
    pub fn synthetic(rgb: [u8; 3]) -> Self {
        let pixels = glib::Bytes::from_owned(rgb.repeat(320 * 320));
        Self {
            url: String::new(),
            loaded: Instant::now(),
            tint: cover_tint(&pixels, 960, false),
            pixels,
            stride: 960,
            alpha: false,
        }
    }
    pub fn texture(&self) -> gtk::gdk::MemoryTexture {
        use gtk::gdk::{MemoryFormat, MemoryTexture};
        let format = if self.alpha {
            MemoryFormat::R8g8b8a8
        } else {
            MemoryFormat::R8g8b8
        };
        MemoryTexture::new(320, 320, format, &self.pixels, self.stride as usize)
    }
    pub fn pixbuf(&self) -> Pixbuf {
        Pixbuf::from_bytes(
            &self.pixels,
            Colorspace::Rgb,
            self.alpha,
            8,
            320,
            320,
            self.stride,
        )
    }
}

// Sample once on the lookup worker. Keep a saturated cluster instead of
// averaging complementary colors into grey. Ignore transparent pixels and borders.
fn cover_tint(pixels: &[u8], stride: usize, alpha: bool) -> Option<[u8; 3]> {
    let channels = if alpha { 4 } else { 3 };
    let mut bins = [[0u32; 4]; 512];
    for y in (8..312).step_by(4) {
        for x in (8..312).step_by(4) {
            let offset = y * stride + x * channels;
            let pixel = pixels.get(offset..offset + channels)?;
            if alpha && pixel[3] < 160 {
                continue;
            }
            let [r, g, b] = [pixel[0], pixel[1], pixel[2]];
            let peak = r.max(g).max(b);
            let chroma = peak - r.min(g).min(b);
            if peak < 44 || chroma < 24 {
                continue;
            }
            let index = usize::from(r >> 5) * 64 + usize::from(g >> 5) * 8 + usize::from(b >> 5);
            let weight = u32::from(chroma);
            let bin = &mut bins[index];
            bin[0] += weight;
            for (sum, value) in bin[1..].iter_mut().zip([r, g, b]) {
                *sum += weight * u32::from(value);
            }
        }
    }
    let [weight, r, g, b] = bins.into_iter().max_by_key(|bin| bin[0])?;
    if weight < 1500 {
        return None;
    }
    Some([r, g, b].map(|v| (v / weight) as u8))
}

fn fetch(url: &Url) -> Option<Vec<u8>> {
    let mut child = Command::new("curl")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--max-time",
            "8",
            "--max-filesize",
            "2097152",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    writeln!(child.stdin.take()?, "url = \"{url}\"").ok()?;
    let output = child.wait_with_output().ok()?;
    output.status.success().then_some(output.stdout)
}
#[derive(Clone, PartialEq)]
struct Key {
    artist: String,
    title: String,
    album: String,
}
fn norm(v: &str) -> String {
    v.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn match_cover(key: &Key, results: &Value) -> Option<Url> {
    let artist = norm(&key.artist);
    let album = norm(&key.album);
    let title = norm(&key.title);
    if artist.is_empty() || title.is_empty() {
        return None;
    }
    let mut best = None;
    for row in results["results"].as_array()? {
        let text = |k: &str| row[k].as_str().unwrap_or("");
        let name = norm(text("artistName"));
        if name.is_empty()
            || !(artist == name
                || artist.starts_with(&name) && name.len() >= 5
                || name.starts_with(&artist) && artist.len() >= 5)
        {
            continue;
        }
        if title != norm(text("trackName")) {
            continue;
        }
        let Ok(url) = Url::parse(text("artworkUrl100")) else {
            continue;
        };
        if url.scheme() != "https"
            || !url.host_str().is_some_and(|h| h.ends_with(".mzstatic.com"))
            || !url.username().is_empty()
            || url.port().is_some()
        {
            continue;
        }
        if !album.is_empty() && album == norm(text("collectionName")) {
            return Some(url);
        }
        if best.is_none() {
            best = Some(url)
        }
    }
    best
}
fn lookup(key: &Key) -> Option<Cover> {
    let mut search = Url::parse("https://itunes.apple.com/search").ok()?;
    let term = format!("{} {}", key.artist, key.title);
    search
        .query_pairs_mut()
        .append_pair("term", &term)
        .append_pair("entity", "song")
        .append_pair("limit", "12")
        .append_pair("country", "IN");
    let data = fetch(&search)?;
    let found = match_cover(key, &serde_json::from_slice(&data).ok()?)?;
    let mut url = Url::parse(&found.as_str().replace("100x100bb", "320x320bb")).ok()?;
    let data = fetch(&url).or_else(|| {
        url = found;
        fetch(&url)
    })?;
    if !data.starts_with(&[0xff, 0xd8]) && !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(data));
    let image =
        Pixbuf::from_stream_at_scale(&stream, 320, 320, false, gio::Cancellable::NONE).ok()?;
    if image.width() != 320 || image.height() != 320 {
        return None;
    }
    let pixels = image.read_pixel_bytes();
    let tint = cover_tint(&pixels, image.rowstride() as usize, image.has_alpha());
    Some(Cover {
        tint,
        loaded: Instant::now(),
        url: url.into(),
        pixels,
        stride: image.rowstride(),
        alpha: image.has_alpha(),
    })
}
#[derive(Default)]
pub(super) struct Lookup {
    key: Option<Key>,
    due: Option<Instant>,
    last: Option<Instant>,
    pending: Option<mpsc::Receiver<(Key, Option<Cover>)>>,
    pub cover: Option<Arc<Cover>>,
}
impl Lookup {
    pub fn tick(&mut self, t: &Track, enabled: bool) -> bool {
        let key =
            (enabled && !t.artist.trim().is_empty() && !t.title.trim().is_empty()).then(|| Key {
                artist: t.artist.clone(),
                album: t.album.clone(),
                title: t.title.clone(),
            });
        let mut changed = false;
        if self.key != key {
            self.key = key;
            self.due = self
                .key
                .as_ref()
                .map(|_| Instant::now() + Duration::from_millis(550));
            changed = self.cover.take().is_some();
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((key, value)) => {
                    self.pending = None;
                    if self.key.as_ref() == Some(&key) {
                        self.cover = value.map(Arc::new);
                        self.due = None;
                        changed = true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                _ => {}
            }
        }
        if self.pending.is_none()
            && self.due.is_some_and(|d| Instant::now() >= d)
            && self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
            && let Some(k) = self.key.clone()
        {
            self.due = None;
            self.last = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            std::thread::spawn(move || {
                let value = lookup(&k);
                let _ = tx.send((k, value));
            });
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_sampling_handles_alpha_and_padding() {
        let mut data = vec![0; 1284 * 320];
        for row in data.as_chunks_mut::<1284>().0 {
            for (i, pixel) in row[..1280].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                pixel.copy_from_slice(if i < 100 {
                    &[210, 30, 140, 255]
                } else {
                    &[0, 255, 0, 0]
                });
            }
        }
        assert_eq!(cover_tint(&data, 1284, true), Some([210, 30, 140]));
        assert_eq!(
            cover_tint(&[155, 155, 155].repeat(320 * 320), 960, false),
            None
        );
        assert_eq!(
            cover_tint(&[0, 128, 220].repeat(320 * 320), 960, false),
            Some([0, 128, 220])
        );
    }
    #[test]
    fn matches_title_artist_and_prefers_album() {
        let k = Key {
            title: "Track".into(),
            artist: "Artist".into(),
            album: "Album".into(),
        };
        let mut data = serde_json::json!({"results":[{"trackName":"Track","artistName":"Another","artworkUrl100":"https://a.mzstatic.com/a"},{"trackName":"Track","artistName":"Artist","artworkUrl100":"https://example.org/wrong"}]});
        assert!(match_cover(&k, &data).is_none());
        data["results"][1]["artworkUrl100"] = "https://a.mzstatic.com/b".into();
        assert_eq!(match_cover(&k, &data).unwrap().path(), "/b");
    }
    #[test]
    #[ignore = "needs Apple artwork service"]
    fn sample_cover() {
        let k = Key {
            title: "Better Together".into(),
            artist: "Jack Johnson".into(),
            album: "In Between Dreams".into(),
        };
        let c = lookup(&k).expect("No Apple cover");
        assert_eq!(c.pixbuf().width(), 320);
    }
}
