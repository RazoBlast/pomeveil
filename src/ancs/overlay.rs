use super::{
    paint::{self, HEIGHT, SCALE, SPLIT, WIDTH},
    protocol::{Banner, CALL, Choice, Event},
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
};
use std::{
    fs::File,
    io::Write,
    os::fd::AsFd,
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_compositor, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1 as shape, wp_cursor_shape_manager_v1 as cursor,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};

pub type Click = (Event, Choice);
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Overlay {
    pub display: Sender<Option<Banner>>,
    pub clicks: Receiver<Click>,
}
impl Overlay {
    pub fn start() -> Self {
        let (display, rx) = mpsc::channel();
        let (tx, clicks) = mpsc::channel();
        std::thread::spawn(move || {
            if let Err(e) = run(rx, tx) {
                eprintln!("Pomeveil overlay unavailable: {e}");
            }
        });
        Self { display, clicks }
    }
}

fn hit(event: Event, x: f64, y: f64) -> Option<Choice> {
    if event.category != CALL {
        return (x >= 382. && y <= 38.).then_some(Choice::Hide);
    }
    if x < SPLIT {
        return None;
    }
    let accept = event.allows(Choice::Accept);
    let decline = event.allows(Choice::Decline);
    Some(match (accept, decline, y < 41.) {
        (true, _, true) => Choice::Accept,
        (false, true, true) | (true, true, false) => Choice::Decline,
        _ => Choice::Hide,
    })
}

struct Surface {
    base: wl_surface::WlSurface,
    role: layer::ZwlrLayerSurfaceV1,
    ready: bool,
}

struct State {
    surface: Option<Surface>,
    banner: Option<Banner>,
    hover: Option<Choice>,
    pressed: Option<Click>,
    dirty: bool,
    out: Sender<Click>,
    pointer: Option<wl_pointer::WlPointer>,
    manager: Option<cursor::WpCursorShapeManagerV1>,
    cursor: Option<shape::WpCursorShapeDeviceV1>,
}

fn run(rx: Receiver<Option<Banner>>, out: Sender<Click>) -> Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&q, 4..=5, ())?;
    let shell: shell::ZwlrLayerShellV1 = globals.bind(&q, 1..=4, ())?;
    let shm: wl_shm::WlShm = globals.bind(&q, 1..=1, ())?;
    let _seat: wl_seat::WlSeat = globals.bind(&q, 5..=7, ())?;
    let mut s = State {
        surface: None,
        banner: None,
        hover: None,
        pressed: None,
        dirty: false,
        out,
        pointer: None,
        manager: globals.bind(&q, 1..=1, ()).ok(),
        cursor: None,
    };
    queue.roundtrip(&mut s)?;
    loop {
        let update = if s.banner.is_none() {
            match rx.recv() {
                Ok(value) => Some(value),
                Err(_) => break,
            }
        } else {
            match rx.try_recv() {
                Ok(value) => Some(value),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => break,
            }
        };
        if let Some(b) = update {
            s.banner = b;
            s.hover = None;
            s.pressed = None;
            s.dirty = true;
            if s.banner.is_none() {
                if let Some(v) = s.surface.take() {
                    v.role.destroy();
                    v.base.destroy();
                }
            } else if s.surface.is_none() {
                let base = compositor.create_surface(&q, ());
                let role = shell.get_layer_surface(
                    &base,
                    None,
                    shell::Layer::Overlay,
                    "pomeveil-notifications".into(),
                    &q,
                    (),
                );
                role.set_anchor(layer::Anchor::Top | layer::Anchor::Right);
                role.set_margin(14, 16, 0, 0);
                role.set_size(WIDTH as u32, HEIGHT as u32);
                role.set_keyboard_interactivity(layer::KeyboardInteractivity::None);
                base.set_buffer_scale(SCALE);
                base.commit();
                s.surface = Some(Surface {
                    base,
                    role,
                    ready: false,
                });
            }
        }
        queue.dispatch_pending(&mut s)?;
        if s.dirty
            && let (Some(v), Some(b)) = (&s.surface, &s.banner)
            && v.ready
        {
            let mut image = paint::render(b, s.hover)?;
            let mut file = File::from(memfd_create("pomeveil-banner", MemfdFlags::CLOEXEC)?);
            let stride = image.stride();
            let data = image.data()?;
            file.write_all(&data)?;
            let pool = shm.create_pool(file.as_fd(), data.len() as i32, &q, ());
            let buf = pool.create_buffer(
                0,
                WIDTH * SCALE,
                HEIGHT * SCALE,
                stride,
                wl_shm::Format::Argb8888,
                &q,
                (),
            );
            pool.destroy();
            v.base.attach(Some(&buf), 0, 0);
            v.base.damage_buffer(0, 0, WIDTH * SCALE, HEIGHT * SCALE);
            v.base.commit();
            if std::env::var_os("POMEVEIL_DIAGNOSTICS").is_some() {
                eprintln!("Pomeveil overlay frame committed");
            }
            buf.destroy();
            s.dirty = false;
        }
        conn.flush()?;
        if s.banner.is_some()
            && let Some(guard) = queue.prepare_read()
        {
            let mut fds = [PollFd::from_borrowed_fd(
                guard.connection_fd(),
                PollFlags::IN,
            )];
            let delay = Timespec {
                tv_sec: 0,
                tv_nsec: 32_000_000,
            };
            if poll(&mut fds, Some(&delay))? != 0 {
                match guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(e))
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                        ) => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State:ignore wl_compositor::WlCompositor);
delegate_noop!(State:ignore wl_shm::WlShm);
delegate_noop!(State:ignore wl_shm_pool::WlShmPool);
delegate_noop!(State:ignore wl_surface::WlSurface);
delegate_noop!(State:ignore wl_buffer::WlBuffer);
delegate_noop!(State:ignore shell::ZwlrLayerShellV1);
delegate_noop!(State:ignore cursor::WpCursorShapeManagerV1);
delegate_noop!(State:ignore shape::WpCursorShapeDeviceV1);

impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        s: &mut Self,
        role: &layer::ZwlrLayerSurfaceV1,
        e: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(v) = s.surface.as_mut().filter(|v| v.role == *role) else {
            return;
        };
        match e {
            layer::Event::Configure { serial, .. } => {
                role.ack_configure(serial);
                v.ready = true;
                s.dirty = true;
            }
            layer::Event::Closed => {
                v.role.destroy();
                v.base.destroy();
                s.surface = None;
                if let Some(b) = s.banner.take() {
                    let _ = s.out.send((b.event, Choice::Hide));
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        seat: &wl_seat::WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            if c.contains(wl_seat::Capability::Pointer) {
                if s.pointer.is_none() {
                    let pointer = seat.get_pointer(q, ());
                    s.cursor = s.manager.as_ref().map(|m| m.get_pointer(&pointer, q, ()));
                    s.pointer = Some(pointer);
                }
            } else if let Some(p) = s.pointer.take() {
                if let Some(cursor) = s.cursor.take() {
                    cursor.destroy();
                }
                p.release();
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_pointer::WlPointer,
        e: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(b) = &s.banner else { return };
        let prev = s.hover;
        match e {
            wl_pointer::Event::Enter {
                serial,
                surface_x: x,
                surface_y: y,
                ..
            } => {
                if let Some(c) = &s.cursor {
                    c.set_shape(serial, shape::Shape::Pointer);
                }
                s.hover = hit(b.event, x, y);
            }
            wl_pointer::Event::Motion {
                surface_x: x,
                surface_y: y,
                ..
            } => s.hover = hit(b.event, x, y),
            wl_pointer::Event::Leave { .. } => {
                s.hover = None;
                s.pressed = None;
            }
            wl_pointer::Event::Button {
                button: 0x110,
                state: WEnum::Value(button),
                ..
            } => {
                let current = s.hover.map(|choice| (b.event, choice));
                if button == wl_pointer::ButtonState::Pressed {
                    s.pressed = current;
                } else if let Some(click) = s.pressed.take()
                    && Some(click) == current
                {
                    let _ = s.out.send(click);
                }
            }
            _ => {}
        }
        s.dirty |= prev != s.hover;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EVENT: Event = Event {
        uid: 42,
        flags: 24,
        category: CALL,
    };
    #[test]
    fn hit_targets_follow_supported_actions() {
        assert_eq!(hit(EVENT, 200., 26.), None);
        assert_eq!(hit(EVENT, 352., 26.), Some(Choice::Accept));
        assert_eq!(hit(EVENT, 352., 60.), Some(Choice::Decline));
        assert_eq!(
            hit(Event { flags: 0, ..EVENT }, 352., 26.),
            Some(Choice::Hide)
        );
        assert_eq!(
            hit(Event { flags: 16, ..EVENT }, 352., 26.),
            Some(Choice::Decline)
        );
        assert_eq!(
            hit(
                Event {
                    category: 4,
                    ..EVENT
                },
                352.,
                26.
            ),
            None
        );
    }
    #[test]
    #[ignore = "requires an interactive Wayland session"]
    fn wayland_preview() {
        let overlay = Overlay::start();
        for event in [
            EVENT,
            Event {
                category: 4,
                flags: 0,
                ..EVENT
            },
        ] {
            let call = event.category == CALL;
            let b = Banner {
                event,
                title: "Pomeveil Test".into(),
                detail: if call {
                    "Incoming call preview"
                } else {
                    "Notification preview"
                }
                .into(),
                app: "Pomeveil".into(),
                accept: "Accept".into(),
                decline: "Decline".into(),
            };
            if let Some(dir) = std::env::var_os("POMEVEIL_PREVIEW_DIR") {
                let mut surface = paint::render(&b, None).unwrap();
                std::fs::write(
                    std::path::PathBuf::from(dir).join(if call {
                        "call.bgra"
                    } else {
                        "notification.bgra"
                    }),
                    &*surface.data().unwrap(),
                )
                .unwrap();
            }
            overlay.display.send(Some(b)).unwrap();
            assert!(!matches!(
                overlay
                    .clicks
                    .recv_timeout(std::time::Duration::from_secs(4)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ));
            overlay.display.send(None).unwrap();
        }
    }
}
