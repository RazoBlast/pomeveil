use super::{
    paint::{SCALE, SPLIT},
    protocol::{CALL, Choice, Event},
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

use crate::island::{Action, Frame, Rect};
use std::time::Instant;
use wayland_client::protocol::wl_output::{self, WlOutput};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Overlay {
    pub display: Sender<Option<Frame>>,
    pub clicks: Receiver<Action>,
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

pub(crate) fn hit(event: Event, x: f64, y: f64) -> Option<Choice> {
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
    geometry: Rect,
}

struct State {
    surface: Option<Surface>,
    banner: Option<Frame>,
    hover: Option<Action>,
    outputs: Vec<(u32, WlOutput, String)>,
    pointer_at: (i32, i32),
    grab: Option<(i32, i32)>,
    pressed: Option<Action>,
    dirty: bool,
    out: Sender<Action>,
    pointer: Option<wl_pointer::WlPointer>,
    manager: Option<cursor::WpCursorShapeManagerV1>,
    cursor: Option<shape::WpCursorShapeDeviceV1>,
}

fn run(rx: Receiver<Option<Frame>>, out: Sender<Action>) -> Result<()> {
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
        outputs: Vec::new(),
        pointer_at: (0, 0),
        grab: None,
        pressed: None,
        dirty: false,
        out,
        pointer: None,
        manager: globals.bind(&q, 1..=1, ()).ok(),
        cursor: None,
    };
    for g in globals.contents().clone_list() {
        if g.interface == "wl_output" && g.version >= 4 {
            s.outputs.push((
                g.name,
                globals.registry().bind(g.name, 4, &q, ()),
                String::new(),
            ));
        }
    }
    queue.roundtrip(&mut s)?;
    let mut current = Rect::default();
    let mut origin = current;
    let mut began = Instant::now();
    let mut closing = false;
    let mut pulse = Instant::now();
    let mut revealing = false;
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
        let update = if closing && began.elapsed().as_millis() >= 150 && update.is_none() {
            closing = false;
            if let Some(v) = s.surface.take() {
                v.role.destroy();
                v.base.destroy();
            }
            s.banner = None;
            conn.flush()?;
            continue;
        } else {
            update
        };
        if let Some(mut next) = update {
            while let Ok(new) = rx.try_recv() {
                next = new;
            }
            closing = false;
            if next.is_none()
                && let Some(f) = &s.banner
                && f.animate
                && f.expanded
                && !matches!(f.card.kind, crate::island::Kind::Assistant(_))
            {
                let mut last = f.clone();
                last.rect = last.start;
                last.expanded = false;
                last.card.kind = crate::island::Kind::Idle;
                last.art = None;
                last.card.title = "Pomeveil".into();
                next = Some(last);
                closing = true;
            }
            let replace = s.banner.as_ref().map(|f| (&f.output, f.legacy))
                != next.as_ref().map(|f| (&f.output, f.legacy));
            if replace {
                if let Some(v) = s.surface.take() {
                    v.role.destroy();
                    v.base.destroy();
                }
                s.grab = None;
            }
            if s.banner.as_ref().map(|f| (&f.card.kind, f.expanded))
                != next.as_ref().map(|f| (&f.card.kind, f.expanded))
            {
                s.hover = None;
                s.pressed = None;
            }
            if let Some(f) = &next
                && (replace || s.banner.as_ref().is_none_or(|v| v.rect != f.rect))
            {
                origin = if replace { f.start } else { current };
                current = origin;
                began = Instant::now();
            }
            s.banner = next;
            s.dirty = true;
        }
        queue.dispatch_pending(&mut s)?;
        if let Some(f) = &s.banner {
            let fade = f.reveal() < 1. || f.changing_level();
            s.dirty |= fade || revealing;
            revealing = fade;
            if f.pulsing() && pulse.elapsed().as_millis() >= 60 {
                s.dirty = true;
                pulse = Instant::now();
            }
            let t = if f.animate {
                ((began.elapsed().as_millis() / 16) as f64 / if closing { 8. } else { 14. }).min(1.)
            } else {
                1.
            };
            let rect = origin.interpolate(f.rect, 1. - (1. - t).powi(3));
            if current != rect {
                s.dirty = true;
                current = rect;
            }
            if s.surface.is_none() {
                let output = s
                    .outputs
                    .iter()
                    .find(|(_, _, name)| *name == f.output)
                    .map(|(_, o, _)| o);
                let base = compositor.create_surface(&q, ());
                let role = shell.get_layer_surface(
                    &base,
                    output,
                    shell::Layer::Overlay,
                    match f.card.kind {
                        crate::island::Kind::Launcher => "pomeveil-aira-button",
                        crate::island::Kind::Assistant(_) => "pomeveil-aira",
                        _ if f.legacy => "pomeveil-notifications",
                        _ => "pomeveil-island",
                    }
                    .into(),
                    &q,
                    (),
                );
                role.set_anchor(
                    layer::Anchor::Top
                        | if f.legacy {
                            layer::Anchor::Right
                        } else {
                            layer::Anchor::Left
                        },
                );
                if !f.legacy {
                    role.set_exclusive_zone(-1);
                }
                role.set_margin(
                    current.y,
                    if f.legacy { current.x } else { 0 },
                    0,
                    if f.legacy { 0 } else { current.x },
                );
                role.set_size(current.w as u32, current.h as u32);
                role.set_keyboard_interactivity(layer::KeyboardInteractivity::None);
                base.set_buffer_scale(SCALE);
                base.commit();
                s.surface = Some(Surface {
                    base,
                    role,
                    ready: false,
                    geometry: current,
                });
            }
        }
        if s.dirty
            && let (Some(v), Some(b)) = (&mut s.surface, &s.banner)
            && v.ready
        {
            if current != v.geometry {
                v.geometry = current;
                let (right, left) = if b.legacy {
                    (current.x, 0)
                } else {
                    (0, current.x)
                };
                v.role.set_margin(current.y, right, 0, left);
                v.role.set_size(current.w as u32, current.h as u32);
            }
            let mut image = b.render(s.hover, current.w, current.h)?;
            let mut file = File::from(memfd_create("pomeveil-banner", MemfdFlags::CLOEXEC)?);
            let stride = image.stride();
            let data = image.data()?;
            file.write_all(&data)?;
            let pool = shm.create_pool(file.as_fd(), data.len() as i32, &q, ());
            let buf = pool.create_buffer(
                0,
                current.w * SCALE,
                current.h * SCALE,
                stride,
                wl_shm::Format::Argb8888,
                &q,
                (),
            );
            pool.destroy();
            v.base.attach(Some(&buf), 0, 0);
            v.base
                .damage_buffer(0, 0, current.w * SCALE, current.h * SCALE);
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
                tv_nsec: if revealing
                    || s.banner
                        .as_ref()
                        .is_some_and(|f| f.animate && current != f.rect)
                {
                    12_000_000
                } else {
                    32_000_000
                },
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
        s: &mut Self,
        reg: &wl_registry::WlRegistry,
        e: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match e {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output"
                && version >= 4
                && !s.outputs.iter().any(|v| v.0 == name) =>
            {
                s.outputs
                    .push((name, reg.bind(name, 4, q, ()), String::new()))
            }
            wl_registry::Event::GlobalRemove { name } => s.outputs.retain(|v| v.0 != name),
            _ => {}
        }
    }
}
impl Dispatch<WlOutput, ()> for State {
    fn event(
        s: &mut Self,
        output: &WlOutput,
        e: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = e
            && let Some(o) = s.outputs.iter_mut().find(|v| v.1 == *output)
        {
            o.2 = name;
        }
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
                s.dirty |= !v.ready;
                v.ready = true;
            }
            layer::Event::Closed => {
                v.role.destroy();
                v.base.destroy();
                s.surface = None;
                s.dirty = true;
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
                s.pointer_at = (x as i32, y as i32);
                s.hover = b.hit(x, y);
            }
            wl_pointer::Event::Motion {
                surface_x: x,
                surface_y: y,
                ..
            } => {
                s.pointer_at = (x as i32, y as i32);
                if let Some((dx, dy)) = s.grab {
                    let _ = s.out.send(Action::Move(
                        b.rect.x + x as i32 - dx,
                        b.rect.y + y as i32 - dy,
                    ));
                }
                s.hover = b.hit(x, y);
            }
            wl_pointer::Event::Leave { .. } => {
                s.hover = None;
                s.pressed = None;
            }
            wl_pointer::Event::Button {
                button: 0x110,
                state: WEnum::Value(button),
                ..
            } => {
                if s.surface.as_ref().is_none_or(|v| v.geometry != b.rect) {
                    s.pressed = None;
                    return;
                }
                let current = b.hit(s.pointer_at.0 as f64, s.pointer_at.1 as f64);
                if b.dragging() {
                    if button == wl_pointer::ButtonState::Pressed {
                        s.grab = Some(s.pointer_at);
                    } else {
                        s.grab = None;
                        let _ = s.out.send(Action::Drop);
                    }
                    return;
                }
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
    use crate::ancs::{paint, protocol::Banner};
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
            overlay.display.send(Some(Frame::legacy(b))).unwrap();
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
