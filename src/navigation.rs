use super::{PAGES, controls, handle, navigate, themes};
use crate::ui::*;
use gtk::{Align, Box as Row, gdk, glib, prelude::*};

fn matches(page: &str, query: &str) -> bool {
    let keywords = match page {
        "Overview" => "home quick actions",
        "My Devices" => "iphone bluetooth usb screen mirroring battery profiles",
        "Safari" => "links tabs browser qr url",
        "Notes & Clipboard" => "text copy paste history clips",
        "Now Playing" => "music audio media",
        "AirPods" => "headphones earbuds",
        "File Sharing" => "send downloads transfer",
        "Settings" => {
            "appearance notifications dynamic island aira proximity lock startup battery percentage motion theme color purple pink orange alerts charging"
        }
        "iCloud" => "calendar contacts sync drive dolphin nautilus",
        _ => "",
    };
    let text = format!("{} {keywords}", page.to_lowercase());
    query
        .to_lowercase()
        .split_whitespace()
        .all(|term| text.contains(term))
}

pub fn shell(win: &gtk::ApplicationWindow, stack: &gtk::Stack, connect: &gtk::Button) -> Row {
    let root = row(0);
    root.add_css_class("base");
    let rail = col(0);
    rail.add_css_class("sidebar");
    rail.set_hexpand(false);
    root.append(&rail);
    let top = controls(win);
    top.add_css_class("sidebar-top");
    rail.append(&top);
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search")
        .build();
    search.set_width_chars(8);
    search.set_max_width_chars(16);
    search.add_css_class("page-search");
    search.update_property(&[gtk::accessible::Property::Label("Search pages")]);
    rail.append(&search);
    let list = col(3);
    list.add_css_class("destinations");
    let scroll = scrolled(&list);
    rail.append(&scroll);
    let mut nav = Vec::new();
    let mut captions = Vec::new();
    let mut lines = Vec::new();
    for (i, name) in PAGES.iter().copied().enumerate() {
        if i == 2 || i == 7 {
            let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
            list.append(&sep);
            lines.push(sep);
        }
        let line = row(10);
        let glyph = icon(name, 17);
        let tile = row(0);
        tile.set_valign(Align::Center);
        tile.add_css_class("nav-icon");
        tile.add_css_class(&format!("group-{}", i % 3));
        tile.append(&glyph);
        line.append(&tile);
        let caption = label(name, "nav-caption");
        line.append(&caption);
        captions.push(caption);
        let b = button("nav", &line);
        b.update_property(&[gtk::accessible::Property::Label(name)]);
        b.set_tooltip_text(Some(&format!("{name}  ·  Ctrl+{}", i + 1)));
        if i == 0 {
            b.add_css_class("selected");
        }
        navigate(stack, &b, name);
        let entry = search.downgrade();
        b.connect_clicked(move |_| {
            if let Some(e) = entry.upgrade() {
                e.set_text("");
            }
        });
        list.append(&b);
        nav.push(b);
    }
    let empty = label("No matches", "muted");
    empty.set_halign(Align::Center);
    empty.set_margin_top(16);
    empty.set_visible(false);
    list.append(&empty);
    let buttons = nav.clone();
    search.connect_changed(move |s| {
        let text = s.text();
        for sep in &lines {
            sep.set_visible(text.trim().is_empty());
        }
        let mut any = false;
        for (name, b) in PAGES.iter().zip(&buttons) {
            let matched = matches(name, &text);
            b.set_visible(matched);
            any |= matched;
        }
        empty.set_visible(!any);
    });
    let buttons = nav.clone();
    search.connect_activate(move |s| {
        if let Some(b) = buttons.iter().find(|b| b.get_visible()) {
            b.emit_clicked();
            s.set_text("");
            b.grab_focus();
        }
    });
    search.connect_stop_search(|s| s.set_text(""));
    let footer = row(8);
    footer.add_css_class("sidebar-footer");
    footer.append(&art("Pomeveil", 24));
    footer.append(&label("Pomeveil", "brand-name"));
    rail.append(&footer);

    let detail = col(0);
    detail.set_hexpand(true);
    detail.add_css_class("detail");
    let bar = row(12);
    bar.add_css_class("bar");
    bar.append(&page_controls(stack));
    let title = label(PAGES[0], "title");
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    bar.append(&title);
    bar.append(&spacer());
    bar.append(&crate::quick::menu(win));
    bar.append(connect);
    bar.append(&themes());
    detail.append(&handle(&bar));
    detail.append(stack);
    root.append(&detail);
    if gtk::Settings::default()
        .unwrap()
        .gtk_interface_color_scheme()
        == gtk::InterfaceColorScheme::Dark
    {
        win.add_css_class("dark");
    }
    let entry = search.downgrade();
    stack.connect_visible_child_name_notify(move |s| {
        if let Some(name) = s.visible_child_name() {
            title.set_text(&name);
            if let Some(e) = entry.upgrade() {
                e.set_text("");
            }
            if let Some(sc) = s.visible_child().and_downcast::<gtk::ScrolledWindow>() {
                glib::idle_add_local_once(move || sc.vadjustment().set_value(0.));
            }
            for (page, b) in PAGES.iter().zip(&nav) {
                let active = *page == name.as_str();
                if active {
                    b.add_css_class("selected")
                } else {
                    b.remove_css_class("selected")
                }
                b.update_state(&[gtk::accessible::State::Selected(Some(active))]);
            }
        }
    });
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = stack.downgrade();
    let entry = search.downgrade();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if mods.contains(gdk::ModifierType::CONTROL_MASK) {
            if key == gdk::Key::k
                && let Some(e) = entry.upgrade()
                && e.is_mapped()
            {
                e.grab_focus();
                e.select_region(0, -1);
                return glib::Propagation::Stop;
            }
            if let Some(i) = key.to_unicode().and_then(|c| c.to_digit(10))
                && (1..=PAGES.len() as u32).contains(&i)
                && let Some(s) = weak.upgrade()
            {
                s.set_visible_child_name(PAGES[i as usize - 1]);
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    win.add_controller(keys);
    win.connect_realize(move |w| {
        let weak = w.downgrade();
        let (captions, search, footer) = (captions.clone(), search.clone(), footer.clone());
        if let Some(surface) = w.surface() {
            surface.connect_layout(move |_, width, height| {
                let Some(w) = weak.upgrade() else { return };
                let compact = width < 1010;
                for (class, active) in [
                    ("short", height < 710),
                    ("narrow", compact),
                    ("wide", width > 1250 && height > 815),
                ] {
                    if active {
                        w.add_css_class(class)
                    } else {
                        w.remove_css_class(class)
                    }
                }
                if compact && !search.text().is_empty() {
                    search.set_text("");
                }
                search.set_visible(!compact);
                footer.set_visible(!compact);
                for caption in &captions {
                    caption.set_visible(!compact);
                    if let Some(line) = caption.parent() {
                        line.set_halign(if compact { Align::Center } else { Align::Fill });
                    }
                }
            });
        }
    });
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_pages() {
        for page in PAGES {
            assert!(matches(page, page));
            assert!(matches(page, ""));
        }
        assert!(matches("Safari", "QR links"));
        assert!(matches("Settings", "ISLAND"));
        assert!(!matches("Safari", "icloud"));
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires GTK and isolated test profile"]
fn layout_check() {
    gtk::init().unwrap();
    assert!(gtk::glib::user_data_dir().starts_with(env!("CARGO_MANIFEST_DIR")));
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    gtk::Settings::default()
        .unwrap()
        .set_gtk_enable_animations(false);
    let win = gtk::ApplicationWindow::builder()
        .title("Layout test")
        .build();
    win.add_css_class("pomeveil");
    assert!(crate::save("accent", "graphite"));
    let (body, stack) = crate::workspace(&win);
    win.set_child(Some(&body));
    gtk::prelude::WidgetExt::realize(&win);
    gtk::prelude::WidgetExt::map(&body);
    let search = body
        .first_child()
        .unwrap()
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .downcast::<gtk::SearchEntry>()
        .unwrap();
    for cmd in crate::quick::COMMANDS {
        assert!(win.lookup_action(cmd.id).is_some());
    }
    for (id, page) in [
        ("music", "Now Playing"),
        ("draft", "Notes & Clipboard"),
        ("link", "Safari"),
    ] {
        gtk::gio::prelude::ActionGroupExt::activate_action(&win, id, None);
        assert_eq!(stack.visible_child_name().as_deref(), Some(page));
    }
    search.set_text("link");
    search.emit_activate();
    assert_eq!(stack.visible_child_name().as_deref(), Some("Safari"));
    for (name, theme, width, height, accent) in [
        ("Safari", "light", 1100, 758, "pink"),
        ("Settings", "dark", 1100, 758, "purple"),
        ("Overview", "light", 1100, 758, "purple"),
        ("Notes & Clipboard", "dark", 980, 700, "orange"),
        ("iCloud", "light", 980, 700, "orange"),
        ("Settings", "light", 810, 670, "pink"),
        ("Overview", "dark", 800, 675, "graphite"),
        ("Safari", "dark", 1100, 758, "graphite"),
        ("History", "light", 1100, 758, "orange"),
        ("My Devices", "dark", 1100, 758, "pink"),
        ("Settings", "light", 1100, 758, "purple"),
        ("AirPods", "light", 800, 675, "orange"),
        ("File Sharing", "dark", 800, 675, "pink"),
        ("Now Playing", "dark", 800, 675, "purple"),
        ("My Devices", "light", 800, 675, "orange"),
        ("Refresh", "dark", 800, 675, "purple"),
        ("iCloud", "dark", 800, 675, "purple"),
        ("Safari", "light", 800, 675, "orange"),
        ("History", "dark", 800, 675, "pink"),
        ("Notes & Clipboard", "light", 800, 675, "purple"),
    ] {
        fn find(w: &gtk::Widget, css: &str) -> Option<gtk::Widget> {
            if w.has_css_class(css) {
                return Some(w.clone());
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                if let Some(button) = find(&c, css) {
                    return Some(button);
                }
                child = c.next_sibling();
            }
            None
        }
        let swatch = find(body.upcast_ref(), &format!("swatch-{accent}"))
            .unwrap()
            .downcast::<gtk::ToggleButton>()
            .unwrap();
        swatch.set_active(true);
        assert!(win.has_css_class(accent));
        assert_eq!(crate::read("accent").as_deref(), Some(accent));
        let modes = body
            .last_child()
            .unwrap()
            .first_child()
            .unwrap()
            .first_child()
            .unwrap()
            .last_child()
            .unwrap();
        let toggle = if theme == "dark" {
            modes.last_child()
        } else {
            modes.first_child()
        }
        .unwrap()
        .downcast::<gtk::ToggleButton>()
        .unwrap();
        toggle.set_active(true);
        assert_eq!(win.has_css_class("dark"), theme == "dark");
        win.surface()
            .unwrap()
            .emit_by_name::<()>("layout", &[&width, &height]);
        assert_eq!(search.get_visible(), width >= 1010);
        gtk::prelude::GtkWindowExt::set_focus(&win, None::<&gtk::Widget>);
        if name == "Notes & Clipboard" {
            gtk::gio::prelude::ActionGroupExt::activate_action(&win, "draft", None);
        }
        if name == "Refresh" {
            gtk::gio::prelude::ActionGroupExt::activate_action(&win, "refresh", None);
            assert_eq!(stack.visible_child_name().as_deref(), Some("My Devices"));
        } else if name == "History" {
            gtk::gio::prelude::ActionGroupExt::activate_action(&win, "history", None);
            assert_eq!(
                stack.visible_child_name().as_deref(),
                Some("Notes & Clipboard")
            );
        } else {
            stack.set_visible_child_name(name);
        }
        for _ in 0..8 {
            fn refresh(w: &gtk::Widget) {
                w.queue_draw();
                let mut child = w.first_child();
                while let Some(el) = child {
                    refresh(&el);
                    child = el.next_sibling();
                }
            }
            refresh(body.upcast_ref());
            body.allocate(width, height, -1, None);
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(std::time::Duration::from_millis(14));
        }
        body.allocate(width, height, -1, None);
        let scroll = stack
            .visible_child()
            .and_downcast::<gtk::ScrolledWindow>()
            .unwrap();
        if name == "Refresh" {
            assert!(scroll.vadjustment().value() > 0.);
        }
        let adjust = scroll.hadjustment();
        assert!(
            adjust.upper() <= adjust.page_size() + 1.,
            "Horizontal overflow on {name} at {width}"
        );
        let snap = gtk::Snapshot::new();
        win.snapshot_child(&body, &snap);
        let img = win
            .renderer()
            .unwrap()
            .render_texture(snap.to_node().unwrap(), None);
        img.save_to_png(format!("target/layout/{name}-{theme}-{accent}.png"))
            .unwrap();
    }
}

fn page_controls(stack: &gtk::Stack) -> Row {
    use std::{cell::RefCell, rc::Rc};
    let controls = row(2);
    let trail = Rc::new(RefCell::new((Vec::<String>::new(), 0usize)));
    let back = button("nav-step", &icon("previous", 16));
    let forward = button("nav-step", &icon("next", 16));
    for (b, delta, title) in [(&back, -1isize, "Back"), (&forward, 1, "Forward")] {
        b.set_sensitive(false);
        b.set_tooltip_text(Some(title));
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        let history = trail.clone();
        let view = stack.downgrade();
        b.connect_clicked(move |_| {
            let Some(s) = view.upgrade() else { return };
            let page = {
                let mut data = history.borrow_mut();
                let Some(next) = data.1.checked_add_signed(delta) else {
                    return;
                };
                let Some(name) = data.0.get(next).cloned() else {
                    return;
                };
                data.1 = next;
                name
            };
            s.set_visible_child_name(&page);
        });
        controls.append(b);
    }
    stack.connect_visible_child_name_notify(move |s| {
        let Some(name) = s.visible_child_name() else {
            return;
        };
        let mut data = trail.borrow_mut();
        let (pages, at) = &mut *data;
        if pages.get(*at).map(String::as_str) != Some(name.as_str()) {
            pages.truncate(*at + 1);
            if pages.len() >= 64 {
                pages.remove(0);
            }
            pages.push(name.to_string());
            *at = pages.len() - 1;
        }
        back.set_sensitive(*at > 0);
        forward.set_sensitive(*at + 1 < pages.len());
    });
    controls
}
