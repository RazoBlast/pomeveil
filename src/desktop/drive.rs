use super::*;
use crate::ui::*;
use std::{
    cell::RefCell,
    io::{BufRead, BufReader},
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};

const KEY: &str = "secret-tool lookup application pomeveil service drive";
fn config() -> PathBuf {
    crate::path("drive/rclone.conf")
}
fn sign_in() -> std::io::Result<Child> {
    let script = include_str!("signin.sh");
    quiet("alacritty")
        .args([
            "--title",
            "Pomeveil · iCloud Drive",
            "--hold",
            "-e",
            "sh",
            "-c",
            script,
            "pomeveil-drive",
        ])
        .arg(tool("rclone"))
        .arg(config())
        .spawn()
}
fn remote() -> Command {
    let mut cmd = quiet(tool("rclone"));
    cmd.arg("--config")
        .arg(config())
        .args(["--password-command", KEY, "--ask-password=false"]);
    cmd
}
fn port(line: &str) -> Option<u16> {
    line.split_once("WebDav Server started on [http://127.0.0.1:")?
        .1
        .split_once('/')?
        .0
        .parse()
        .ok()
}
struct Drive {
    server: Service,
    pass: String,
    port: Option<u16>,
    ready: mpsc::Receiver<u16>,
    started: Instant,
}
impl Drive {
    fn start(mut cmd: Command, source: &str, readonly: bool) -> std::io::Result<Self> {
        let pass = format!("{:016x}{:016x}", random()?, random()?);
        cmd.args([
            "serve",
            "webdav",
            source,
            "--addr",
            "127.0.0.1:0",
            "--vfs-cache-mode",
            "off",
            "--dir-cache-time",
            "30s",
        ])
        .env("RCLONE_USER", "pomeveil")
        .env("RCLONE_PASS", &pass)
        .stderr(Stdio::piped());
        if readonly {
            cmd.arg("--read-only");
        }
        let mut server = Service(cmd.spawn()?);
        let stderr = server.0.stderr.take().unwrap();
        let (send, ready) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if let Some(p) = port(&line) {
                    let _ = send.send(p);
                }
            }
        });
        Ok(Self {
            server,
            pass,
            port: None,
            ready,
            started: Instant::now(),
        })
    }
    fn uri(&self, app: &str) -> Option<String> {
        let scheme = if app == "dolphin" { "webdav" } else { "dav" };
        Some(format!("{scheme}://pomeveil@127.0.0.1:{}/", self.port?))
    }
}
pub fn panel() -> gtk::Box {
    let body = crate::ui::panel();
    let header = section("iCloud Drive");
    let setup = action("Sign in", "soft");
    let connect = action("Connect", "soft");
    header.append(&setup);
    header.append(&connect);
    body.append(&header);
    body.append(&copy("Sign in through rclone with your Apple Account and two-factor authentication. Your desktop keyring protects the local configuration. Changes and deletions sync to iCloud."));
    let controls = row(10);
    let ro = gtk::Switch::new();
    ro.set_active(crate::read("drive-read-only").as_deref() == Some("on"));
    ro.set_valign(gtk::Align::Center);
    ro.update_property(&[gtk::accessible::Property::Label("Read only")]);
    ro.connect_active_notify(|r| {
        crate::save("drive-read-only", if r.is_active() { "on" } else { "off" });
    });
    controls.append(&label("Read only", "card-title"));
    controls.append(&ro);
    controls.append(&spacer());
    let current = Rc::new(RefCell::new(None::<Drive>));
    shutdown(&current);
    let status = copy("Disconnected · Local WebDAV");
    let files = row(8);
    for (name, app) in [("Dolphin", "dolphin"), ("Nautilus", "nautilus")] {
        let b = action(name, "soft");
        let slot = current.clone();
        let info = status.clone();
        b.connect_clicked(move |_| {
            if let Some(uri) = slot.borrow().as_ref().and_then(|d| d.uri(app))
                && !open(app, &uri)
            {
                info.set_text("Couldn’t open the selected file manager.");
            }
        });
        files.append(&b);
    }
    files.set_visible(false);
    controls.append(&files);
    body.append(&controls);
    let password = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .editable(false)
        .hexpand(true)
        .build();
    let credentials = row(10);
    credentials.append(&label("Local password", "card-title"));
    credentials.append(&password);
    let copy_key = action("Copy", "soft");
    let slot = current.clone();
    copy_key.connect_clicked(move |b| {
        if let Some(d) = slot.borrow().as_ref() {
            let copied = crate::history::copy_secret(&b.clipboard(), &d.pass);
            b.set_tooltip_text((!copied).then_some("Couldn’t copy the local password."));
        }
    });
    credentials.append(&copy_key);
    credentials.set_visible(false);
    body.append(&credentials);
    body.append(&status);
    let s = status.clone();
    let c = connect.clone();
    setup.connect_clicked(move |b| {
        let Ok(mut terminal) = sign_in() else {
            s.set_text("Sign-in requires Alacritty and rclone.");
            return;
        };
        s.set_text("Complete sign-in in the terminal and close it to return.");
        b.set_sensitive(false);
        c.set_sensitive(false);
        let (b, c, s) = (b.clone(), c.clone(), s.clone());
        glib::spawn_future_local(async move {
            let _ = gio::spawn_blocking(move || terminal.wait()).await;
            b.set_sensitive(true);
            c.set_sensitive(true);
            s.set_text("Select Connect after completing sign-in.");
        });
    });
    let slot = current.clone();
    let s = status.clone();
    let readonly = ro.clone();
    let sign = setup.clone();
    connect.connect_clicked(move |b| {
        let mut session = slot.borrow_mut();
        if session.take().is_some() {
            s.set_text("Disconnected. The temporary password has expired.");
        } else {
            if !config().is_file() {
                s.set_text("Sign in to iCloud Drive first.");
                return;
            }
            match Drive::start(remote(), "drive:", readonly.is_active()) {
                Ok(d) => {
                    *session = Some(d);
                    s.set_text("Connecting to iCloud Drive…");
                }
                Err(_) => s.set_text("Couldn’t start rclone. Check the local installation."),
            }
        }
        let on = session.is_some();
        sign.set_sensitive(!on);
        readonly.set_sensitive(!on);
        b.set_label(if on { "Disconnect" } else { "Connect" });
    });
    let weak = body.downgrade();
    glib::timeout_add_local(Duration::from_millis(300), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let mut slot = current.borrow_mut();
        if let Some(d) = slot.as_mut() {
            if d.server.exited()
                || d.port.is_none() && d.started.elapsed() > Duration::from_secs(60)
            {
                slot.take();
                status.set_text("Connection failed. Unlock your keyring or sign in again.");
                setup.set_sensitive(true);
                ro.set_sensitive(true);
                connect.set_label("Connect");
            } else if d.port.is_none()
                && let Ok(p) = d.ready.try_recv()
            {
                d.port = Some(p);
                password.set_text(&d.pass);
                status.set_text("Use “pomeveil” and the temporary local password in your file manager. Don’t save it. Finish transfers before disconnecting.");
                files.set_visible(true);
                credentials.set_visible(true);
            }
        }
        if slot.is_none() && credentials.is_visible() {
            password.set_text("");
            credentials.set_visible(false);
            files.set_visible(false);
        }
        glib::ControlFlow::Continue
    });
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "starts an authenticated local WebDAV server with scratch files"]
    fn local_drive() {
        for readonly in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let mut cmd = quiet(tool("rclone"));
            cmd.args(["--config", "/dev/null"]);
            let mut d = Drive::start(cmd, dir.path().to_str().unwrap(), readonly).unwrap();
            let p = d.ready.recv_timeout(Duration::from_secs(6)).unwrap();
            d.port = Some(p);
            assert!(d.uri("dolphin").unwrap().starts_with("webdav://"));
            assert!(d.uri("nautilus").unwrap().starts_with("dav://"));
            let request = |method: &str, auth: bool| {
                use std::io::{Read, Write};
                let mut stream = std::net::TcpStream::connect(("127.0.0.1", p)).unwrap();
                let key = if auth {
                    format!(
                        "Authorization: Basic {}\r\n",
                        glib::base64_encode(format!("pomeveil:{}", d.pass).as_bytes())
                    )
                } else {
                    String::new()
                };
                let data = if method == "PUT" { "sample" } else { "" };
                let message = format!(
                    "{method} /sample.txt HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\n{key}Connection: close\r\nContent-Length: {}\r\n\r\n{data}",
                    data.len()
                );
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                stream.write_all(message.as_bytes()).unwrap();
                let mut stream = BufReader::new(stream);
                let mut out = String::new();
                stream.read_line(&mut out).unwrap();
                if method == "GET" && auth {
                    stream.read_to_string(&mut out).unwrap();
                }
                out
            };
            assert!(request("GET", false).starts_with("HTTP/1.1 401"));
            let result = request("PUT", true);
            if readonly {
                assert!(
                    result.starts_with("HTTP/1.1 4") || result.starts_with("HTTP/1.1 5"),
                    "{result}"
                );
                assert!(!dir.path().join("sample.txt").exists());
            } else {
                assert!(result.starts_with("HTTP/1.1 201"), "{result}");
                assert!(request("GET", true).ends_with("sample"));
                assert!(request("PROPFIND", true).starts_with("HTTP/1.1 207"));
            }
        }
    }
}
