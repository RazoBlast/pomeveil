use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
static PAUSED: AtomicBool = AtomicBool::new(false);
pub fn paused() -> bool {
    PAUSED.load(Ordering::Acquire)
}

fn gaming(data: &[u8]) -> Option<bool> {
    let clients: Vec<serde_json::Value> = serde_json::from_slice(data).ok()?;
    Some(clients.iter().any(|client| {
        if client["mapped"] == false {
            return false;
        }
        ["class", "initialClass"]
            .iter()
            .filter_map(|k| client[*k].as_str())
            .any(|name| {
                let class = name.to_ascii_lowercase();
                matches!(
                    class.as_str(),
                    "gamescope" | "lunarclient" | "net.minecraft.client.main.main" | "minecraft"
                ) || class.starts_with("minecraft ") && !class.starts_with("minecraft launcher")
                    || class.starts_with("lunar client ")
                    || class
                        .strip_prefix("steam_app_")
                        .and_then(|id| id.parse::<u32>().ok())
                        .is_some_and(|id| id > 0)
            })
    }))
}
fn probe() -> Option<bool> {
    let out = std::process::Command::new("timeout")
        .args(["2", "hyprctl", "-j", "clients"])
        .output()
        .ok()?;
    out.status.success().then(|| gaming(&out.stdout))?
}

#[derive(Default)]
struct Monitor {
    remaining: u8,
}
impl Monitor {
    fn update(&mut self, active: bool, game: Option<bool>) -> bool {
        if !active {
            self.remaining = 0;
            return false;
        }
        match game {
            Some(true) => {
                self.remaining = 3;
                true
            }
            Some(false) => {
                self.remaining = self.remaining.saturating_sub(1);
                self.remaining > 0
            }
            None => self.remaining > 0,
        }
    }
}
async fn apply(next: bool) {
    let was = PAUSED.swap(next, Ordering::AcqRel);
    if next {
        // Retry after any in-flight utterance releases its lock.
        if expressive::resident() {
            let _ = gio::spawn_blocking(expressive::release).await;
        }
    } else if was {
        expressive::refresh();
    }
}
pub fn settings(parent: &Row) {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return;
    }
    let switch = toggle(
        parent,
        "Adaptive Performance",
        "aria-adaptive",
        true,
        |_, _| {},
    );
    parent.append(&copy("Use CPU chat and speech while Minecraft, Gamescope or a Steam game is open. Restore GPU preferences after it closes."));
    // Defer preloading until the initial game check finishes.
    PAUSED.store(switch.is_active() && enabled(), Ordering::Release);
    let weak = switch.downgrade();
    glib::spawn_future_local(async move {
        let mut monitor = Monitor::default();
        while let Some(switch) = weak.upgrade() {
            let active = || switch.is_active() && enabled();
            let game = if active() {
                gio::spawn_blocking(probe).await.ok().flatten()
            } else {
                None
            };
            let next = monitor.update(active(), game);
            apply(next).await;
            drop(switch);
            glib::timeout_future(Duration::from_secs(3)).await;
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an isolated voice worker and NVIDIA GPU"]
    fn release_on_game() {
        assert!(std::env::var_os("POMEVEIL_ARIA_DIR").is_some());
        let mut m = Monitor::default();
        expressive::prepare();
        assert!(expressive::resident());
        for _ in 0..240 {
            if expressive::worker_ready() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        assert!(expressive::worker_ready());
        let stats = || {
            let out = std::process::Command::new("nvidia-smi")
                .args(["--query-gpu=memory.free", "--format=csv,noheader,nounits"])
                .output()
                .unwrap();
            String::from_utf8(out.stdout)
                .unwrap()
                .lines()
                .next()
                .unwrap()
                .trim()
                .parse::<i32>()
                .unwrap()
        };
        let before = stats();
        let next = m.update(
            true,
            gaming(br#"[{"class":"Minecraft 1.21.4","mapped":true}]"#),
        );
        glib::MainContext::default().block_on(apply(next));
        expressive::prepare();
        assert!(paused() && !expressive::resident());
        let after = stats();
        println!("GPU free before {before} MiB, after {after} MiB");
        assert!(after > before);
        glib::MainContext::default().block_on(apply(false));
        assert!(!paused());
    }
    #[test]
    fn resume_after_three_clear_polls() {
        let mut m = Monitor::default();
        assert!(!m.update(true, None));
        assert!(!m.update(true, Some(false)));
        assert!(m.update(true, Some(true)));
        assert!(m.update(true, Some(false)));
        assert!(m.update(true, None));
        assert!(m.update(true, Some(false)));
        assert!(!m.update(true, Some(false)));
        assert!(m.update(true, Some(true)));
        assert!(!m.update(false, Some(true)));
    }
    #[test]
    fn mapped_games_only() {
        assert_eq!(gaming(br#"[{"class":"steam"},{"class":"firefox","title":"Minecraft"},{"class":"Minecraft Launcher"},{"class":"steam_app_42","mapped":false}]"#),Some(false));
        for class in [
            "Minecraft 1.21.4",
            "steam_app_42",
            "gamescope",
            "LunarClient",
        ] {
            assert_eq!(
                gaming(format!(r#"[{{"initialClass":"{class}"}}]"#).as_bytes()),
                Some(true)
            );
        }
        assert_eq!(gaming(b"error"), None);
    }
}
