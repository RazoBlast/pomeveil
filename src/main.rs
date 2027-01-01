mod accent;
mod alerts;
mod ancs;
mod aria;
mod backend;
mod battery;
mod bluetooth;
mod cli;
mod clipboard;
mod cloud;
mod desktop;
mod devices;
mod gatt;
mod glass;
mod history;
mod island;
mod media;
mod monitor;
mod navigation;
mod preferences;
mod products;
mod quick;
mod share;
mod theme;
mod tools;
mod tray;
mod ui;
mod usb;
use backend::{Device, Scan};
use gtk::{Align, Box as Row, gdk, gio, glib, prelude::*};
use std::path::PathBuf;
use ui::*;

const PAGES: [&str; 10] = [
    "Overview",
    "My Devices",
    "File Sharing",
    "Notes & Clipboard",
    "Now Playing",
    "Safari",
    "AirPods",
    "Settings",
    "iCloud",
    "Notifications",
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
    persist(key, text).is_ok()
}
fn persist(key: &str, text: &str) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(path(""))?;
    gio::File::for_path(path(key)).replace_contents(
        text.as_bytes(),
        None,
        false,
        gio::FileCreateFlags::PRIVATE,
        gio::Cancellable::NONE,
    )?;
    Ok(())
}
fn saved_switch(key: &str, initial: bool, protective: bool) -> (bool, bool) {
    decode_switch(load(key), initial, protective)
}
fn decode_switch(
    result: std::io::Result<Option<String>>,
    initial: bool,
    protective: bool,
) -> (bool, bool) {
    match result {
        Ok(None) => (initial, true),
        Ok(Some(v)) if v == "on" || v == "off" => (v == "on", true),
        _ => (protective, false),
    }
}
fn verified_save(key: &str, value: &str) -> bool {
    persist(key, value).is_ok() && matches!(load(key),Ok(Some(v)) if v==value)
}
// Restrictive choices apply immediately. Never enable sharing on a failed write.
fn privacy_switch(
    parent: &Row,
    switch: &gtk::Switch,
    key: &'static str,
    initial: bool,
    protective: bool,
    apply: impl Fn(bool) + 'static,
) {
    let (active, valid) = saved_switch(key, initial, protective);
    switch.set_active(active);
    apply(active);
    let retry = action(
        "Setting unavailable · Retry saving protected choice",
        "soft",
    );
    retry.set_visible(!valid);
    parent.append(&retry);
    let write = move |v| verified_save(key, if v { "on" } else { "off" });
    let weak = switch.downgrade();
    retry.connect_clicked(move |b| {
        if let Some(s) = weak.upgrade() {
            b.set_visible(!write(s.is_active()));
        }
    });
    let mutating = std::cell::Cell::new(false);
    switch.connect_active_notify(move |s| {
        if mutating.get() {
            return;
        }
        let next = s.is_active();
        if next == protective {
            apply(next);
        }
        let saved = write(next);
        if next != protective {
            if saved {
                apply(next);
            } else {
                mutating.set(true);
                s.set_active(protective);
                mutating.set(false);
                apply(protective);
            }
        }
        retry.set_label("Protected for this session only · Retry saving");
        retry.set_visible(!saved);
    });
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

fn startup(main: &gtk::Overlay) -> gtk::Widget {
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

fn workspace(win: &gtk::ApplicationWindow) -> (gtk::Overlay, gtk::Stack) {
    let sharing = share::Sharing::new(win);
    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(220)
        .build();

    let devices = devices::Devices::new(win);
    let (modes, theme) = theme::controls(win);
    let main = navigation::shell(win, &stack, sharing.connect_button(), &modes);
    let parent = win.downgrade();
    quick::register(win, &stack, "glance", move || {
        if let Some(win) = parent.upgrade() {
            aria::glance::show(&win);
        }
    });
    quick::register(win, &stack, "live", aria::live::toggle);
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
            "Notifications" => ancs::center::page_content(),
            _ => preferences::view(win, &devices.monitor.percentage, &theme),
        };
        let view = scrolled(&glass::Columns::clamp(&content, 1360));
        view.set_hscrollbar_policy(gtk::PolicyType::Automatic);
        stack.add_named(&view, Some(name));
    }
    (main, stack)
}
fn build(app: &gtk::Application, background: bool) {
    if let Some(win) = app
        .windows()
        .into_iter()
        .find(|w| w.is::<gtk::ApplicationWindow>())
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
        .default_width(1180)
        .default_height(780)
        .build();
    win.add_css_class("pomeveil");
    // Rounds the backdrop with the window.
    win.set_overflow(gtk::Overflow::Hidden);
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
    app.connect_shutdown(|_| aria::stop());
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
            if id == "glance" || id == "live" {
                if !command.is_remote() {
                    build(app, true);
                }
            } else {
                app.activate();
            }
            let Some(win) = app
                .windows()
                .into_iter()
                .find_map(|w| w.downcast::<gtk::ApplicationWindow>().ok())
            else {
                return glib::ExitCode::FAILURE;
            };
            if id != "glance"
                && id != "live"
                && let Some(startup) = win.child().and_downcast::<gtk::Stack>()
            {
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
    fn invalid_privacy_settings_use_protected_values() {
        for safe in [false, true] {
            assert_eq!(decode_switch(Ok(None), !safe, safe), (!safe, true));
            assert_eq!(
                decode_switch(Ok(Some("unknown".into())), !safe, safe),
                (safe, false)
            );
            assert_eq!(
                decode_switch(Err(ErrorKind::PermissionDenied.into()), !safe, safe),
                (safe, false)
            );
        }
    }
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
