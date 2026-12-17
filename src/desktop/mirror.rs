use super::*;
use crate::ui::*;
use std::{
    cell::RefCell,
    io::{BufRead, BufReader, Write},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

const DECODER: &str = "openh264dec";
const DISPLAY: &str = "ximagesink force-aspect-ratio=true";
struct Receiver {
    process: Service,
    _session: tempfile::TempDir,
    pin: String,
    events: mpsc::Receiver<&'static str>,
}
fn stage(line: &str) -> Option<&'static str> {
    if line.contains("gst_parse_launch failed") || line.contains("GStreamer error (video)") {
        Some("Video output failed. Stop the receiver and check GStreamer.")
    } else if line.contains("GStreamer error (audio)") {
        Some("Audio output failed. Check the desktop output device.")
    } else if line.contains("client authentication failed") {
        Some("Pairing failed. Check the four digits and try again.")
    } else if line.contains("PAIR-PIN-START") {
        Some("Enter this four-digit code on your iPhone.")
    } else if line.contains("starting mirroring") {
        Some("Connected · Waiting for video…")
    } else if line.contains("Begin streaming to GStreamer video pipeline") {
        Some("Receiving video")
    } else if line.contains("lost connection with client")
        || line.contains("tcp socket was closed by client")
        || line.contains("Stopping RAOP Server")
    {
        Some("Stream ended · Ready to reconnect")
    } else {
        None
    }
}
fn start() -> std::io::Result<Receiver> {
    let pin = (1000 + random()? % 9000).to_string();
    let session = tempfile::Builder::new()
        .prefix("pomeveil-")
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir()?;
    let config = session.path().join("receiver.conf");
    writeln!(std::fs::File::create_new(&config)?, "pin {pin}")?;
    let mut process = Service(
        quiet("stdbuf")
            .arg("-oL")
            .arg(tool("uxplay"))
            .env("GST_PLUGIN_PATH", tool("gst"))
            .arg("-rc")
            .arg(&config)
            .arg("-key")
            .arg(session.path().join("session.pem"))
            .args([
                "-m",
                "-n",
                "Pomeveil",
                "-nh",
                "-avdec",
                "-srgb",
                "no",
                "-vd",
                DECODER,
                "-vs",
                DISPLAY,
                "-as",
                "pulsesink",
            ])
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let stdout = process.0.stdout.take().unwrap();
    let (tx, events) = mpsc::sync_channel(12);
    std::thread::spawn(move || {
        for data in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            if let Some(message) = stage(&String::from_utf8_lossy(&data)) {
                let _ = tx.try_send(message);
            }
        }
    });
    Ok(Receiver {
        process,
        _session: session,
        pin,
        events,
    })
}
pub fn panel() -> gtk::Box {
    let body = crate::ui::panel();
    let title = section("Screen Mirroring");
    let button = action("Start receiver", "soft");
    title.append(&button);
    body.append(&title);
    body.append(&copy("On the same Wi-Fi, open Control Center on your iPhone, choose Screen Mirroring, then Pomeveil. Stop the receiver when finished."));
    let status = copy("Off · Your desktop is hidden.");
    let code = label("", "section");
    code.set_visible(false);
    body.append(&status);
    body.append(&code);
    let current = Rc::new(RefCell::new(None::<Receiver>));
    shutdown(&current);
    let state = current.clone();
    let s = status.clone();
    let c = code.clone();
    button.connect_clicked(move |b| {
        let mut session = state.borrow_mut();
        if session.take().is_some() {
            b.set_label("Start receiver");
            s.set_text("Receiver stopped.");
            c.set_visible(false);
            c.set_text("");
        } else {
            if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
                s.set_text("Screen Mirroring needs XWayland or an X11 display.");
                return;
            }
            match start() {
                Ok(receiver) => {
                    c.set_text(&format!("AirPlay PIN   {}", receiver.pin));
                    c.set_visible(true);
                    b.set_label("Stop receiver");
                    s.set_text("Ready · Enter the four digits on your iPhone.");
                    *session = Some(receiver);
                }
                Err(_) => {
                    s.set_text("Couldn’t start UxPlay. Check the local receiver installation.")
                }
            }
        }
    });
    let weak = body.downgrade();
    glib::timeout_add_local(Duration::from_millis(200), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let mut slot = current.borrow_mut();
        if let Some(receiver) = slot.as_ref() {
            for message in receiver.events.try_iter() {
                status.set_text(message);
            }
        }
        if slot.as_mut().is_some_and(|r| r.process.exited()) {
            slot.take();
            status.set_text("Receiver exited. Check the local network and GStreamer plugins.");
            code.set_text("");
            code.set_visible(false);
            button.set_label("Start receiver");
        }
        glib::ControlFlow::Continue
    });
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receiver_messages_only_use_known_states() {
        assert_eq!(
            stage("client sent PAIR-PIN-START request"),
            Some("Enter this four-digit code on your iPhone.")
        );
        assert_eq!(stage("*** CLIENT MUST NOW ENTER PIN = [private]"), None);
        assert_eq!(
            stage("Begin streaming to GStreamer video pipeline"),
            Some("Receiving video")
        );
        assert_eq!(stage("connection request from [private]"), None);
        assert!(
            stage("GStreamer error (video): [private]")
                .unwrap()
                .starts_with("Video output failed")
        );
    }
    #[test]
    #[ignore = "requires local UxPlay decoder plugins and GStreamer CLI"]
    fn video_pipeline() {
        assert!(
            Command::new("gst-inspect-1.0")
                .args(["--exists", DISPLAY.split_whitespace().next().unwrap()])
                .status()
                .unwrap()
                .success()
        );
        let result = Command::new("gst-launch-1.0")
            .env("GST_PLUGIN_PATH", tool("gst"))
            .args([
                "-q",
                "videotestsrc",
                "num-buffers=10",
                "!",
                "video/x-raw,format=I420,width=886,height=1920",
                "!",
                "openh264enc",
                "!",
                "h264parse",
                "!",
            ])
            .args([
                DECODER,
                "!",
                "videoconvert",
                "!",
                "videoscale",
                "!",
                "video/x-raw,format=BGRx",
                "!",
                "fakesink",
            ])
            .status()
            .unwrap();
        assert!(result.success());
    }
}
