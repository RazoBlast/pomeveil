use gtk::{gio, glib, prelude::*};
use ksni::{Icon, MenuItem, ToolTip, blocking::TrayMethods, menu::StandardItem};

struct Tray {
    window: glib::SendWeakRef<gtk::ApplicationWindow>,
    icons: Vec<Icon>,
}

impl Tray {
    fn dispatch(&self, f: impl FnOnce(gtk::ApplicationWindow) + Send + 'static) {
        let weak = self.window.clone();
        glib::idle_add_once(move || {
            if let Some(win) = weak.upgrade() {
                f(win);
            }
        });
    }

    fn present(&self) {
        let token = ksni::current_xdg_activation_token();
        self.dispatch(move |win| {
            if let Some(id) = token {
                win.set_startup_id(&id);
            }
            win.present();
        });
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "pomeveil".into()
    }
    fn title(&self) -> String {
        "Pomeveil".into()
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icons.clone()
    }
    fn icon_name(&self) -> String {
        "io.pomeveil.Desktop".into()
    }
    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.title(),
            description: "Open Pomeveil".into(),
            ..Default::default()
        }
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.present()
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            StandardItem {
                label: "Open Pomeveil".into(),
                activate: Box::new(|t: &mut Self| t.present()),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];
        for cmd in crate::quick::COMMANDS {
            items.push(
                StandardItem {
                    label: cmd.title.into(),
                    activate: Box::new(move |t: &mut Self| {
                        if cmd.id != "glance" && cmd.id != "live" {
                            t.present();
                        }
                        t.dispatch(move |w| {
                            gio::prelude::ActionGroupExt::activate_action(&w, cmd.id, None)
                        });
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit Pomeveil".into(),
                activate: Box::new(|t: &mut Self| {
                    t.dispatch(|w| {
                        gio::prelude::ActionGroupExt::activate_action(&w, "quit", None);
                    })
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.dispatch(|win| win.set_hide_on_close(false));
        true
    }
    fn watcher_online(&self) {
        self.dispatch(|win| win.set_hide_on_close(true));
    }
}

fn icon(size: i32) -> Result<Icon, glib::Error> {
    let data = glib::Bytes::from_static(include_bytes!("../assets/pomeveil.svg"));
    let stream = gio::MemoryInputStream::from_bytes(&data);
    let pix = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        size,
        size,
        true,
        gio::Cancellable::NONE,
    )?;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for row in pix.read_pixel_bytes().chunks(pix.rowstride() as usize) {
        for pixel in row
            .chunks_exact(pix.n_channels() as usize)
            .take(size as usize)
        {
            data.extend_from_slice(&[
                pixel.get(3).copied().unwrap_or(255),
                pixel[0],
                pixel[1],
                pixel[2],
            ]);
        }
    }
    Ok(Icon {
        width: size,
        height: size,
        data,
    })
}

pub fn install(win: &gtk::ApplicationWindow) -> bool {
    let tray = Tray {
        window: win.downgrade().into(),
        icons: [22, 32, 48]
            .into_iter()
            .filter_map(|size| icon(size).ok())
            .collect(),
    };
    match tray.spawn() {
        Ok(handle) => {
            win.set_hide_on_close(true);
            win.connect_destroy(move |_| {
                handle.shutdown();
            });
            true
        }
        Err(e) => {
            eprintln!("Pomeveil tray unavailable: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_art_is_argb() {
        for size in [22, 32, 48] {
            let pix = icon(size).unwrap();
            assert_eq!(pix.data.len(), (size * size * 4) as usize);
            assert!(pix.data.as_chunks::<4>().0.iter().any(|p| p[0] == 255));
        }
    }
}
