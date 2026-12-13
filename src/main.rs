mod ancs;
mod backend;
mod battery;
mod bluetooth;
mod clipboard;
mod cloud;
mod devices;
mod gatt;
mod media;
mod monitor;
mod products;
mod share;
mod tools;
mod tray;
mod ui;
mod usb;
use backend::{Device, Scan};
use gtk::{Align, Box as Row, gdk, gio, glib, prelude::*};
use std::path::PathBuf;
use ui::*;

const PAGES: [&str; 9] = [
    "Overview",
    "My Devices",
    "File Sharing",
    "Notes & Clipboard",
    "Now Playing",
    "Safari",
    "AirPods",
    "Settings",
    "iCloud",
];
fn path(key: &str) -> PathBuf {
    glib::user_data_dir().join("pomeveil").join(key)
}
fn load(key: &str) -> std::io::Result<Option<String>> {
    parse_local(std::fs::read_to_string(path(key)))
}
fn parse_local(result: std::io::Result<String>) -> std::io::Result<Option<String>> {
    match result {
        Ok(text) if text.contains('\0') => Err(std::io::ErrorKind::InvalidData.into()),
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn read(key: &str) -> Option<String> {
    load(key).ok().flatten()
}
fn save(key: &str, text: &str) -> bool {
    if std::fs::create_dir_all(path("")).is_err() {
        return false;
    }
    gio::File::for_path(path(key))
        .replace_contents(
            text.as_bytes(),
            None,
            false,
            gio::FileCreateFlags::PRIVATE,
            gio::Cancellable::NONE,
        )
        .is_ok()
}
fn handle(content: &Row) -> gtk::WindowHandle {
    let h = gtk::WindowHandle::new();
    h.set_child(Some(content));
    h
}
fn controls(win: &gtk::ApplicationWindow) -> gtk::WindowHandle {
    let top = row(8);
    top.add_css_class("lights");
    for (name, tip) in [
        ("close", "Close"),
        ("min", "Minimize"),
        ("max", "Maximize or restore"),
    ] {
        let b = button("light", &icon(name, 12));
        b.set_tooltip_text(Some(tip));
        b.add_css_class(name);
        b.set_valign(Align::Center);
        let w = win.downgrade();
        b.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                match name {
                    "close" => w.close(),
                    "min" if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() => {
                        w.set_visible(false)
                    }
                    "min" => w.minimize(),
                    _ if w.is_maximized() => w.unmaximize(),
                    _ => w.maximize(),
                }
            }
        });
        top.append(&b)
    }

    handle(&top)
}
fn themes() -> Row {
    let switches = row(2);
    switches.add_css_class("switches");
    switches.set_valign(Align::Center);
    let settings = gtk::Settings::default().unwrap();
    let initial = read("theme").unwrap_or_else(|| {
        if settings.gtk_interface_color_scheme() == gtk::InterfaceColorScheme::Dark {
            "dark"
        } else {
            "light"
        }
        .to_string()
    });
    let mut first = None;
    for (id, symbol, tip) in [
        ("light", "sun", "Light mode"),
        ("dark", "moon", "Dark mode"),
    ] {
        let b = gtk::ToggleButton::new();
        b.set_tooltip_text(Some(tip));
        b.set_child(Some(&icon(symbol, 17)));
        b.add_css_class("mode");
        b.set_cursor_from_name(Some("pointer"));
        if let Some(other) = &first {
            b.set_group(Some(other))
        } else {
            first = Some(b.clone())
        }
        let settings = settings.clone();
        b.connect_toggled(move |b| {
            if b.is_active() {
                settings.set_gtk_interface_color_scheme(if id == "dark" {
                    gtk::InterfaceColorScheme::Dark
                } else {
                    gtk::InterfaceColorScheme::Light
                });
                if let Some(root) = b.root() {
                    root.remove_css_class("dark");
                    if id == "dark" {
                        root.add_css_class("dark")
                    }
                }
                if b.is_mapped() {
                    save("theme", id);
                }
            }
        });
        switches.append(&b);
        b.set_active(initial == id);
    }
    switches
}
fn navigate(stack: &gtk::Stack, b: &gtk::Button, page: &'static str) {
    let weak = stack.downgrade();
    b.connect_clicked(move |_| {
        if let Some(stack) = weak.upgrade() {
            stack.set_visible_child_name(page)
        }
    });
}
fn overview(stack: &gtk::Stack, devices: &std::rc::Rc<devices::Devices>) -> Row {
    let p = page();
    p.append(&hero(&devices.add()));
    let group = col(12);
    let title = section("My Devices");
    devices.monitor.summary.set_margin_start(6);
    title.insert_child_after(&devices.monitor.summary, title.first_child().as_ref());
    let link = row(4);
    link.append(&label("View All", "button-text"));
    link.append(&icon("next", 13));
    let all = button("link", &link);
    navigate(stack, &all, "My Devices");
    title.append(&all);
    group.append(&title);
    devices
        .monitor
        .cards
        .bind_property("visible", &devices.cards, "visible")
        .invert_boolean()
        .sync_create()
        .build();
    group.append(&devices.monitor.cards);
    group.append(&devices.cards);
    p.append(&group);
    let quick = col(12);
    quick.append(&section("Quick Actions"));
    let actions = row(12);
    actions.set_homogeneous(true);
    for (target, name, symbol) in [
        ("File Sharing", "Send Files", "send"),
        ("Notes & Clipboard", "Notes & Clips", "Notes"),
        ("Now Playing", "Now Playing", "Now Playing"),
        ("Safari", "Open Link", "Safari"),
    ] {
        let line = row(10);
        let tile = row(0);
        tile.add_css_class("tile");

        tile.append(&icon(symbol, 20));
        line.append(&tile);
        line.append(&label(name, "action-name"));
        let b = button("quick", &line);
        navigate(stack, &b, target);
        actions.append(&b);
    }
    quick.append(&actions);
    p.append(&quick);
    p
}
fn splash_enabled() -> bool {
    read("splash").as_deref() != Some("off")
}

fn startup(main: &Row) -> gtk::Widget {
    if !splash_enabled() {
        return main.clone().upcast();
    }
    let pages = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(240)
        .build();
    let splash = col(0);
    splash.set_valign(Align::Center);
    splash.set_halign(Align::Center);
    let glow = gtk::Overlay::new();
    glow.add_css_class("splash-glow");
    let orbit = row(0);
    orbit.add_css_class("splash-orbit");
    glow.set_child(Some(&orbit));
    let mark = art("Pomeveil", 112);
    mark.add_css_class("splash-mark");
    mark.set_halign(Align::Center);
    mark.set_valign(Align::Center);
    glow.add_overlay(&mark);
    splash.append(&glow);
    let name = label("Pomeveil", "splash-name");
    name.set_xalign(0.5);
    splash.append(&name);
    if gtk::Settings::default().unwrap().is_gtk_enable_animations() {
        splash.add_css_class("splash-intro");
    }
    let scene = gtk::CenterBox::new();
    scene.add_css_class("splash-scene");
    scene.set_center_widget(Some(&splash));
    pages.add_named(&scene, Some("splash"));
    pages.add_named(main, Some("main"));
    let started = std::cell::Cell::new(false);
    pages.connect_map(move |pages| {
        if started.replace(true) {
            return;
        }
        let weak = pages.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(1100), move || {
            if let Some(pages) = weak.upgrade() {
                pages.set_visible_child_name("main");
            }
        });
    });
    pages.upcast()
}

fn preferences(win: &gtk::ApplicationWindow, percentage: &gtk::Switch) -> Row {
    let p = page();
    let area = panel();
    area.append(&label("Appearance", "section"));
    let battery = row(8);
    let title = "Battery percentage";
    battery.append(&label(title, "card-title"));
    battery.append(&spacer());
    percentage.update_property(&[gtk::accessible::Property::Label(title)]);
    battery.append(percentage);
    area.append(&battery);
    let startup = row(8);
    let title = "Show splash screen on startup";
    startup.append(&label(title, "card-title"));
    startup.append(&spacer());
    let toggle = gtk::Switch::new();
    toggle.update_property(&[gtk::accessible::Property::Label(title)]);
    toggle.set_active(splash_enabled());
    let warning = copy("Couldn’t save your startup preference.");
    warning.set_visible(false);
    area.append(&startup);
    area.append(&warning);
    toggle.connect_active_notify(move |s| {
        warning.set_visible(!save("splash", if s.is_active() { "on" } else { "off" }));
    });
    startup.append(&toggle);
    let line = row(8);
    line.append(&label("Reduce motion", "card-title"));
    line.append(&spacer());
    let s = gtk::Switch::new();
    let settings = gtk::Settings::default().unwrap();
    s.set_active(!settings.is_gtk_enable_animations());
    s.connect_active_notify(move |s| {
        settings.set_gtk_enable_animations(!s.is_active());
        save("motion", if s.is_active() { "reduced" } else { "full" });
    });
    line.append(&s);
    area.append(&line);
    let transparency = row(8);
    let title = "Reduce transparency";
    transparency.append(&label(title, "card-title"));
    transparency.append(&spacer());
    let reduce = gtk::Switch::new();
    reduce.update_property(&[gtk::accessible::Property::Label(title)]);
    reduce.set_active(!win.has_css_class("glass"));
    let window = win.downgrade();
    reduce.connect_active_notify(move |s| {
        if let Some(win) = window.upgrade() {
            if s.is_active() {
                win.remove_css_class("glass");
            } else {
                win.add_css_class("glass");
            }
            save(
                "transparency",
                if s.is_active() { "reduced" } else { "full" },
            );
        }
    });
    transparency.append(&reduce);
    area.append(&transparency);
    p.append(&area);
    p.append(&ancs::settings());
    let about = panel();
    about.append(&art("Pomeveil", 66));
    let title = label("Pomeveil", "section");
    title.set_halign(Align::Center);
    about.append(&title);
    about.append(&copy(concat!("Version ",env!("CARGO_PKG_VERSION")," · Local USB and Bluetooth discovery. Profiles and notes stay on this computer. Use Connect to share tabs, text and files over Wi-Fi.")));
    p.append(&about);
    p
}
fn build(app: &gtk::Application, background: bool) {
    if let Some(win) = app
        .active_window()
        .or_else(|| app.windows().into_iter().next())
    {
        win.present();
        return;
    }
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    if let Some(motion) = read("motion") {
        gtk::Settings::default()
            .unwrap()
            .set_gtk_enable_animations(motion != "reduced")
    }
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Pomeveil")
        .default_width(1100)
        .default_height(758)
        .build();
    win.add_css_class("pomeveil");
    if read("transparency").as_deref() != Some("reduced") {
        win.add_css_class("glass");
    }
    let blank = row(0);
    blank.set_visible(false);
    win.set_titlebar(Some(&blank));
    let main = col(0);
    let content = startup(&main);
    content.add_css_class("base");
    win.set_child(Some(&content));
    let bar = row(10);
    bar.add_css_class("bar");
    bar.append(&controls(&win));
    let brand = label("Pomeveil", "brand-name");
    bar.append(&brand);
    bar.append(&spacer());
    let tabs = row(3);
    tabs.add_css_class("tabs");
    tabs.set_valign(Align::Center);
    bar.append(&tabs);
    bar.append(&spacer());
    let title = label("Overview", "title");
    title.set_visible(false);
    let sharing = share::Sharing::new(&win);
    bar.append(sharing.connect_button());
    bar.append(&themes());
    if gtk::Settings::default()
        .unwrap()
        .gtk_interface_color_scheme()
        == gtk::InterfaceColorScheme::Dark
    {
        win.add_css_class("dark")
    }
    main.append(&handle(&bar));
    main.append(&title);
    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(220)
        .build();
    main.append(&stack);
    let devices = devices::Devices::new(&win);
    let mut nav = Vec::new();
    for (index, name) in PAGES.iter().copied().enumerate() {
        let b = button("nav", &icon(name, 20));
        b.update_property(&[gtk::accessible::Property::Label(name)]);
        navigate(&stack, &b, name);
        b.set_tooltip_text(Some(name));

        if index == 0 {
            b.add_css_class("selected")
        }
        tabs.append(&b);
        nav.push(b);
        let content = match name {
            "Overview" => overview(&stack, &devices),
            "AirPods" => tools::airpods(&devices),
            "My Devices" => {
                let p = page();
                p.append(&devices.gallery());
                p.append(&devices.monitor.header());
                p.append(&devices.monitor.devices);
                p.append(&devices.compatibility());
                p
            }
            "File Sharing" => tools::files(&win, &sharing),
            "Notes & Clipboard" => clipboard::view(&win, &sharing),
            "Now Playing" => media::view(),
            "Safari" => tools::browser(&sharing),
            "iCloud" => cloud::page_content(),
            _ => preferences(&win, &devices.monitor.percentage),
        };
        stack.add_named(&scrolled(&content), Some(name));
    }
    stack.connect_visible_child_name_notify(move |s| {
        if let Some(name) = s.visible_child_name() {
            title.set_text(&name);
            title.set_visible(name != "Overview" && name != "My Devices");
            if let Some(sc) = s.visible_child().and_downcast::<gtk::ScrolledWindow>() {
                glib::idle_add_local_once(move || sc.vadjustment().set_value(0.));
            }
            for (i, b) in nav.iter().enumerate() {
                if PAGES[i] == name.as_str() {
                    b.add_css_class("selected")
                } else {
                    b.remove_css_class("selected")
                }
            }
        }
    });
    let keys = gtk::EventControllerKey::new();
    let weak = stack.downgrade();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if mods.contains(gdk::ModifierType::CONTROL_MASK)
            && let Some(i) = key.to_unicode().and_then(|c| c.to_digit(10))
            && (1..=PAGES.len() as u32).contains(&i)
            && let Some(s) = weak.upgrade()
        {
            s.set_visible_child_name(PAGES[i as usize - 1]);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(keys);
    win.connect_realize(move |w| {
        let weak = w.downgrade();
        let brand = brand.clone();
        if let Some(surface) = w.surface() {
            surface.connect_layout(move |_, width, height| {
                let Some(w) = weak.upgrade() else { return };
                for (class, active) in [
                    ("short", height < 710),
                    ("narrow", width < 935),
                    ("wide", width > 1250 && height > 815),
                ] {
                    if active {
                        w.add_css_class(class)
                    } else {
                        w.remove_css_class(class)
                    }
                }
                brand.set_visible(width >= 935);
            });
        }
    });
    let tray_ready = tray::install(&win);
    if !background || !tray_ready {
        win.present();
    }
}
fn main() -> glib::ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--daemon")
    {
        use std::process::{Command, Stdio};
        let child = std::env::current_exe().and_then(|exe| {
            Command::new("setsid")
                .arg(exe)
                .arg("--background")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        });
        return match child {
            Ok(_) => glib::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Cannot launch Pomeveil: {e}");
                glib::ExitCode::FAILURE
            }
        };
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--status")
    {
        return if backend::status() {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }
    let app = gtk::Application::builder()
        .application_id("io.pomeveil.Desktop")
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.add_main_option(
        "background",
        glib::Char::from(0),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Start in the system tray",
        None,
    );
    app.connect_startup(|app| app.set_accels_for_action("win.quit", &["<Primary>q"]));
    app.connect_activate(|app| build(app, false));
    app.connect_command_line(|app, command| {
        if command.options_dict().contains("background") {
            if !command.is_remote() {
                build(app, true);
            }
        } else {
            app.activate();
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;
    #[test]
    fn only_missing_files_get_defaults() {
        assert!(
            parse_local(Err(ErrorKind::NotFound.into()))
                .unwrap()
                .is_none()
        );
        assert!(parse_local(Err(ErrorKind::PermissionDenied.into())).is_err());
        assert!(parse_local(Ok("damaged\0note".into())).is_err());
        assert_eq!(parse_local(Ok("".into())).unwrap(), Some("".to_string()));
    }
}
