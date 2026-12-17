mod drive;
mod lock;
mod mirror;
pub use drive::panel as drive;
use gtk::{gio, glib, prelude::*};
pub use lock::panel as proximity;
pub use mirror::panel as mirroring;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".desktop-tools")
        .join(name)
}
fn quiet(path: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(path);
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}
fn random() -> std::io::Result<u64> {
    let mut bytes = [0; 8];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(u64::from_ne_bytes(bytes))
}
struct Service(Child);
impl Service {
    fn exited(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        if !self.exited() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn shutdown<T: 'static>(state: &std::rc::Rc<std::cell::RefCell<Option<T>>>) {
    if let Some(app) = gio::Application::default() {
        let weak = std::rc::Rc::downgrade(state);
        app.connect_shutdown(move |_| {
            if let Some(slot) = weak.upgrade() {
                slot.borrow_mut().take();
            }
        });
    }
}
fn open(program: &str, uri: &str) -> bool {
    if let Ok(mut child) = quiet(program).arg(uri).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires a GTK display and isolated application data"]
    fn desktop_panels() {
        gtk::init().unwrap();
        use gtk::prelude::*;
        for panel in [super::drive(), super::mirroring(), super::proximity()] {
            assert!(panel.first_child().is_some());
            let (_, width, _, _) = panel.measure(gtk::Orientation::Horizontal, -1);
            let (height, _, _, _) = panel.measure(gtk::Orientation::Vertical, 720);
            assert!(width > 0 && height > 0);
        }
    }
}
