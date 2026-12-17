mod accent;
mod aira;
mod alerts;
mod ancs;
mod backend;
mod battery;
mod bluetooth;
mod cli;
mod clipboard;
mod cloud;
mod desktop;
mod devices;
mod gatt;
mod history;
mod island;
mod media;
mod monitor;
mod navigation;
mod products;
mod quick;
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
    for cmd in quick::COMMANDS.iter().take(4) {
        let line = row(10);
        let tile = row(0);
        tile.add_css_class("tile");

        tile.append(&icon(cmd.icon, 18));
        line.append(&tile);
        let caption = label(
            if cmd.id == "draft" {
                "Clip Draft"
            } else {
                cmd.title
            },
            "action-name",
        );
        caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.append(&caption);
        tile.set_valign(Align::Center);
        let b = button("quick", &line);
        b.set_hexpand(true);
        b.set_action_name(Some(&format!("win.{}", cmd.id)));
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
    p.add_css_class("preferences");
    let appearance = col(9);
    appearance.append(&label("Appearance", "group-heading"));
    area.add_css_class("preference-list");
    area.set_spacing(0);
    area.append(&accent::picker(win));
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
    for r in [&battery, &startup, &line] {
        r.add_css_class("preference-row");
    }
    s.update_property(&[gtk::accessible::Property::Label("Reduce motion")]);
    appearance.append(&area);
    p.append(&appearance);
    p.append(&alerts::settings());
    p.append(&island::settings());
    p.append(&desktop::proximity());
    p.append(&aira::settings());
    p.append(&media::settings());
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
fn workspace(win: &gtk::ApplicationWindow) -> (Row, gtk::Stack) {
    let sharing = share::Sharing::new(win);
    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(220)
        .build();

    let devices = devices::Devices::new(win);
    let main = navigation::shell(win, &stack, sharing.connect_button());
    quick::register(win, &stack, "music", || {});
    let connect = sharing.connect_button().downgrade();
    quick::register(win, &stack, "connect", move || {
        if let Some(b) = connect.upgrade() {
            b.emit_clicked()
        }
    });
    for name in PAGES {
        let content = match name {
            "Overview" => overview(&stack, &devices),
            "AirPods" => tools::airpods(&devices),
            "My Devices" => {
                let p = page();
                p.append(&devices.gallery());
                p.append(&desktop::mirroring());
                let live = col(12);
                live.append(&devices.monitor.header());
                live.append(&devices.monitor.devices);
                p.append(&live);
                let monitor = devices.monitor.clone();
                quick::register(win, &stack, "refresh", move || {
                    monitor.poll();
                    let weak = live.downgrade();
                    glib::idle_add_local_once(move || {
                        if let Some(group) = weak.upgrade()
                            && let Some(viewport) = group
                                .ancestor(gtk::Viewport::static_type())
                                .and_downcast::<gtk::Viewport>()
                        {
                            viewport.scroll_to(&group, None);
                        }
                    });
                });
                p.append(&devices.compatibility());
                p
            }
            "File Sharing" => tools::files(win, &stack, &sharing),
            "Notes & Clipboard" => clipboard::view(win, &stack, &sharing),
            "Now Playing" => media::view(),
            "Safari" => tools::browser(win, &stack, &sharing),
            "iCloud" => cloud::page_content(),
            _ => preferences(win, &devices.monitor.percentage),
        };
        let view = scrolled(&content);
        view.set_hscrollbar_policy(gtk::PolicyType::Automatic);
        stack.add_named(&view, Some(name));
    }
    (main, stack)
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
    let blank = row(0);
    blank.set_visible(false);
    win.set_titlebar(Some(&blank));
    let (main, _) = workspace(&win);
    win.set_child(Some(&startup(&main)));
    let tray_ready = tray::install(&win);
    if !background || !tray_ready {
        win.present();
    }
}
fn main() -> glib::ExitCode {
    if let Some(status) = cli::run() {
        return status;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--disable-proximity")
    {
        return if save("proximity", "off") {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }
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
    app.add_main_option(
        "action",
        glib::Char::from(0),
        glib::OptionFlags::NONE,
        glib::OptionArg::String,
        "Open a Quick Action",
        Some("NAME"),
    );
    app.connect_shutdown(|_| aira::stop());
    app.connect_startup(|app| {
        for (id, key) in [
            ("quit", "<Primary>q"),
            ("actions", "<Primary><Shift>p"),
            ("history", "<Primary><Shift>h"),
            ("refresh", "<Primary>r"),
        ] {
            app.set_accels_for_action(&format!("win.{id}"), &[key]);
        }
    });
    app.connect_activate(|app| build(app, false));
    app.connect_command_line(|app, command| {
        let options = command.options_dict();
        if let Ok(Some(id)) = options.lookup::<String>("action") {
            if options.contains("background") || !quick::COMMANDS.iter().any(|cmd| cmd.id == id) {
                return glib::ExitCode::from(2);
            }
            app.activate();
            let Some(win) = app
                .windows()
                .into_iter()
                .find_map(|w| w.downcast::<gtk::ApplicationWindow>().ok())
            else {
                return glib::ExitCode::FAILURE;
            };
            if let Some(startup) = win.child().and_downcast::<gtk::Stack>() {
                startup.set_visible_child_name("main");
            }
            gio::prelude::ActionGroupExt::activate_action(&win, &id, None);
        } else if options.contains("background") {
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
