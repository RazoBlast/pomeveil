mod idle;
pub(crate) mod mic;
mod server;
mod widgets;
use std::{
    fs::File,
    io::{self, Read},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;
use tokio::sync::oneshot;
pub use widgets::{Sharing, link_qr};

const TTL: Duration = Duration::from_secs(15 * 60);
const FILE_LIMIT: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 20;
const MAX_TEXT: usize = 65536;
const MAX_LINKS: usize = 40;

#[derive(Clone)]
struct Transfer {
    id: String,
    name: String,
    size: u64,
    data: Arc<NamedTempFile>,
}

#[derive(Clone, Default)]
struct Items {
    text: String,
    tabs: Vec<String>,
    files: Vec<Transfer>,
}
impl Items {
    fn add_tabs(&mut self, links: Vec<String>) {
        for link in links {
            self.tabs.retain(|v| v != &link);
            self.tabs.push(link);
        }
        self.tabs.drain(..self.tabs.len().saturating_sub(MAX_LINKS));
    }
}
#[derive(Default)]
struct Board {
    claimed: bool,
    approved: bool,
    incoming: Items,
    outgoing: Items,
    revision: u64,
}
type Shared = Arc<Mutex<Board>>;

struct Session {
    url: String,
    fingerprint: String,
    #[cfg(test)]
    certificate: Vec<u8>,
    code: String,
    board: Shared,
    expires: Instant,
    shutdown: Option<oneshot::Sender<()>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn web_address(s: &str) -> bool {
    s.len() <= 4096
        && !s.contains(['\\', '\0'])
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
        && url::Url::parse(s).is_ok_and(|url| {
            matches!(url.scheme(), "https" | "http")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
                && s.to_ascii_lowercase()
                    .starts_with(&format!("{}://", url.scheme()))
        })
}

fn valid_filename(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('.')
        && s.trim() == s
        && !s.contains(['/', '\\'])
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn random_key() -> io::Result<String> {
    let mut buf = [0u8; 24];
    File::open("/dev/urandom")?.read_exact(&mut buf)?;
    Ok(hex(&buf))
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn prepare(paths: Vec<PathBuf>) -> Result<Vec<Transfer>, String> {
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err("Choose 1–20 files.".into());
    }
    let mut remaining = FILE_LIMIT;
    paths
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .and_then(|v| v.to_str())
                .filter(|v| valid_filename(v))
                .ok_or("Choose files with visible, standard names.")?
                .to_owned();
            let mut snapshot =
                NamedTempFile::new().map_err(|_| "Couldn’t create temporary file.")?;
            let error = || format!("Couldn’t prepare {name}.");
            let input = File::open(&path).map_err(|_| error())?;
            let meta = input.metadata().map_err(|_| error())?;
            if !meta.is_file() {
                return Err(error());
            }
            if meta.len() > remaining {
                return Err("Limit each batch to 256 MiB.".into());
            }
            let size = io::copy(&mut input.take(remaining + 1), snapshot.as_file_mut())
                .map_err(|_| error())?;
            if size != meta.len() {
                return Err("A file changed. Select it again.".into());
            }
            remaining -= size;
            Ok(Transfer {
                id: random_key().map_err(|_| error())?,
                name,
                size,
                data: Arc::new(snapshot),
            })
        })
        .collect()
}
