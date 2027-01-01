use super::{Action, Config, Screen, layout, with};
use crate::{ancs::overlay::Overlay, ui::*};
use gtk::{Align, Box as Row, gio, glib, prelude::*};
use std::{cell::Cell, rc::Rc, sync::mpsc::TryRecvError, time::Duration};

fn save() {
    let value = with(|h| serde_json::to_string(&h.config).unwrap());
    if !crate::save("island.json", &value) {
        eprintln!("Couldn’t save Dynamic Island settings");
    }
}
fn field(parent: &Row, title: &str, w: &impl IsA<gtk::Widget>) {
    let line = row(10);
    line.append(&label(title, "card-title"));
    line.append(&spacer());
    w.set_valign(Align::Center);
    w.upcast_ref::<gtk::Widget>()
        .update_property(&[gtk::accessible::Property::Label(title)]);
    line.append(w);
    parent.append(&line);
}
fn switch(parent: &Row, title: &str, key: fn(&mut Config) -> &mut bool) -> gtk::Switch {
    let s = gtk::Switch::new();
    s.set_active(with(|h| *key(&mut h.config)));
    field(parent, title, &s);
    s.connect_active_notify(move |s| {
        with(|h| *key(&mut h.config) = s.is_active());
        save();
    });
    s
}
fn select(parent: &Row, title: &str, labels: &[&str], key: fn(&mut Config) -> &mut usize) {
    let menu = gtk::DropDown::from_strings(labels);
    menu.set_selected(with(|h| *key(&mut h.config)) as u32);
    field(parent, title, &menu);
    menu.connect_selected_notify(move |m| {
        with(|h| *key(&mut h.config) = m.selected() as usize);
        save();
    });
}
fn screen() -> Screen {
    with(|h| {
        h.config.select(&h.screens).cloned().unwrap_or(Screen {
            w: 1920,
            h: 1080,
            ..Default::default()
        })
    })
}
fn point(width: f64, height: f64, i: usize) -> (f64, f64) {
    let (ax, ay) = layout::ANCHORS[i];
    (
        24. + (width - 48.) * ax as f64 / 2.,
        24. + (height - 48.) * ay as f64 / 2.,
    )
}
fn preview() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(270)
        .content_height(164)
        .build();
    area.set_cursor_from_name(Some("crosshair"));
    area.set_tooltip_text(Some(
        "Click an anchor or drag to move. Positions snap to edges and centre lines.",
    ));
    area.add_css_class("island-preview");
    area.set_draw_func(|w, c, width, height| {
        let s = screen();
        let cfg = with(|h| h.config.clone());
        let (width, height) = (width as f64, height as f64);
        let ink = if w.color().red() > 0.5 { 1. } else { 0. };
        c.set_source_rgba(ink, ink, ink, 0.14);
        c.rectangle(0., 0., width, 6.);
        let _ = c.fill();
        let r = cfg.rect(&s, false);
        let origin = Config {
            x: 0,
            y: 0,
            ..cfg.clone()
        }
        .rect(&s, false);
        let (ax, ay) = point(width, height, cfg.anchor);
        let x = (ax + width * (r.x - origin.x) as f64 / s.w as f64).clamp(22., width - 22.);
        let y = (ay + height * (r.y - origin.y) as f64 / s.h as f64).clamp(22., height - 22.);
        c.set_line_cap(gtk::cairo::LineCap::Round);
        c.set_line_width(12.);
        let (dx, dy) = if cfg.vertical() { (0., 14.) } else { (14., 0.) };
        for i in 0..layout::ANCHORS.len() {
            let (px, py) = point(width, height, i);
            if (px - x).abs() < dx + 11. && (py - y).abs() < dy + 11. {
                continue;
            }
            c.set_source_rgba(ink, ink, ink, 0.30);
            c.arc(px, py, 3.5, 0., std::f64::consts::TAU);
            let _ = c.fill();
        }
        c.set_source_rgb(ink, ink, ink);
        c.move_to(x - dx, y - dy);
        c.line_to(x + dx, y + dy);
        let _ = c.stroke();
    });
    let drag = gtk::GestureDrag::new();
    drag.connect_drag_begin(|g, _, _| place(g, 0., 0.));
    drag.connect_drag_update(place);
    drag.connect_drag_end(|g, dx, dy| {
        place(g, dx, dy);
        save();
    });
    area.add_controller(drag);
    area
}
fn place(g: &gtk::GestureDrag, dx: f64, dy: f64) {
    let Some((x, y)) = g.start_point() else {
        return;
    };
    let Some(w) = g.widget() else { return };
    let s = screen();
    let (width, height) = (w.width() as f64, w.height() as f64);
    let (x, y) = (x + dx, y + dy);
    with(|h| {
        let c = &mut h.config;
        for i in 0..layout::ANCHORS.len() {
            let (ax, ay) = point(width, height, i);
            if (x - ax).abs() < 20. && (y - ay).abs() < 20. {
                c.anchor = i;
                c.x = 0;
                c.y = 0;
                return;
            }
        }
        let r = c.rect(&s, false);
        c.place(
            &s,
            (x * s.w as f64 / width) as i32 - r.w / 2,
            (y * s.h as f64 / height) as i32 - r.h / 2,
        );
    });
    w.queue_draw();
}
pub fn settings() -> Row {
    let panel = panel();
    let title = section("Dynamic Island");
    let enabled = gtk::Switch::new();
    enabled.update_property(&[gtk::accessible::Property::Label("Dynamic Island")]);
    enabled.set_active(with(|h| h.config.enabled));
    title.append(&enabled);
    panel.append(&title);
    let status = copy("Checking display layout…");
    panel.append(&status);
    let options = col(16);
    panel.append(&options);
    enabled
        .bind_property("active", &options, "sensitive")
        .sync_create()
        .build();
    let position = row(24);
    options.append(&position);
    let canvas = preview();
    canvas.set_hexpand(true);
    position.append(&canvas);
    let offsets = col(10);
    offsets.set_hexpand(true);
    position.append(&offsets);
    let anchor = gtk::DropDown::from_strings(&[
        "Top left",
        "Top centre",
        "Top right",
        "Left",
        "Right",
        "Bottom left",
        "Bottom centre",
        "Bottom right",
    ]);
    field(&offsets, "Position", &anchor);
    let spin = |name: &str| {
        let input = gtk::SpinButton::with_range(-16384., 16384., 1.);
        input.add_css_class("island-offset");
        input.set_width_chars(6);
        field(&offsets, name, &input);
        input
    };
    let x = spin("Horizontal (px)");
    let y = spin("Vertical (px)");
    let block = Rc::new(Cell::new(false));
    let guard = block.clone();
    anchor.connect_selected_notify(move |a| {
        if guard.get() {
            return;
        }
        with(|h| {
            h.config.anchor = a.selected() as usize;
            h.config.x = 0;
            h.config.y = 0;
        });
        save();
    });
    for (input, horiz) in [(&x, true), (&y, false)] {
        let guard = block.clone();
        input.connect_value_changed(move |v| {
            if guard.get() {
                return;
            }
            with(|h| {
                if horiz {
                    h.config.x = v.value_as_int()
                } else {
                    h.config.y = v.value_as_int()
                }
            });
            save();
        });
    }
    let actions = row(10);
    actions.set_halign(Align::Center);
    let test = action("Preview", "soft");
    let drag = gtk::ToggleButton::with_label("Drag to position");
    drag.add_css_class("soft");
    actions.append(&test);
    actions.append(&drag);
    options.append(&actions);
    let d = drag.clone();
    enabled.connect_active_notify(move |s| {
        d.set_active(false);
        crate::aria::stop();
        with(|h| {
            h.config.enabled = s.is_active();
            h.alerts.clear();
            h.media = None;
            h.preview = None;
            h.expanded = None;
        });
        save();
    });
    drag.connect_toggled(|d| {
        let active = d.is_active();
        d.set_label(if active {
            "Done positioning"
        } else {
            "Drag to position"
        });
        with(|h| {
            h.positioning = active;
            h.expanded = None;
            h.preview = None;
        });
        if !active {
            save();
        }
    });
    let d = drag.clone();
    panel.connect_unmap(move |_| d.set_active(false));
    let d = drag.clone();
    test.connect_clicked(move |_| {
        d.set_active(false);
        with(|h| {
            h.expanded = None;
            h.preview = Some(h.deadline());
        });
    });
    let cols = row(26);
    cols.set_homogeneous(true);
    options.append(&cols);
    let left = col(12);
    let right = col(12);
    left.set_homogeneous(true);
    right.set_homogeneous(true);
    cols.append(&left);
    cols.append(&right);
    let monitor = gtk::DropDown::from_strings(&["Active", "Primary"]);
    field(&left, "Display", &monitor);
    let guard = block.clone();
    monitor.connect_selected_notify(move |m| {
        if !guard.get()
            && let Some(v) = m.selected_item().and_downcast::<gtk::StringObject>()
        {
            with(|h| h.config.monitor = v.string().to_string());
            save();
        }
    });
    select(&left, "Size", &["Compact", "Standard", "Large"], |c| {
        &mut c.size
    });
    select(
        &left,
        "Idle",
        &["Hidden", "Collapsed", "Always visible"],
        |c| &mut c.idle,
    );
    select(
        &left,
        "Expand",
        &["Automatic", "Up", "Down", "Left", "Right"],
        |c| &mut c.direction,
    );
    select(
        &right,
        "Fullscreen",
        &["Hide", "Show", "Critical only"],
        |c| &mut c.fullscreen,
    );
    let time = gtk::SpinButton::with_range(2., 30., 1.);
    time.set_value(with(|h| h.config.seconds) as f64);
    time.connect_value_changed(|s| {
        with(|h| h.config.seconds = s.value_as_int() as u32);
        save();
    });
    field(&right, "Duration (s)", &time);
    switch(&right, "Respect Waybar", |c| &mut c.respect);
    switch(&right, "Animations", |c| &mut c.animate);
    switch(&left, "Island glass", |c| &mut c.translucent);
    switch(&left, "Volume & brightness", |c| &mut c.levels);
    super::levels::start(&panel);
    switch(&right, "Separate notifications", |c| &mut c.separate);
    let sizes = gtk::SizeGroup::new(gtk::SizeGroupMode::Vertical);
    for column in [&left, &right] {
        column.set_valign(Align::Start);
        let mut child = column.first_child();
        while let Some(w) = child {
            sizes.add_widget(&w);
            child = w.next_sibling();
        }
    }
    options.append(&copy("Drag the preview or move the island directly in positioning mode. Critical alerts include calls and battery levels of 10% or less."));
    let overlay = Overlay::start();
    let separate = Overlay::start();
    let mut accessories: Option<[Overlay; 2]> = None;
    let mut previous_launcher = None;
    let mut previous_assistant = None;
    let mut previous_banner = None;
    let mut previous = None;
    let mut last_cfg = None;
    let mut names = Vec::new();
    let mut last_screen = None;
    let prefs = gtk::Settings::default().unwrap();
    let weak = panel.downgrade();
    glib::timeout_add_local(Duration::from_millis(32), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let glass_changed = crate::glass::overlay::refresh();
        if crate::aria::enabled() {
            accessories.get_or_insert_with(|| [Overlay::start(), Overlay::start()]);
        } else {
            accessories = None;
            previous_launcher = None;
            previous_assistant = None;
        }
        for worker in [&overlay, &separate]
            .into_iter()
            .chain(accessories.iter().flatten())
        {
            loop {
                match worker.clicks.try_recv() {
                    Ok(Action::Review(review, choice)) => crate::aria::live::choose(review, choice),
                    Ok(Action::TapAssistant) => crate::aria::live::tap(),
                    Ok(Action::Assistant) => crate::aria::listen(),
                    Ok(Action::Drop) => {
                        drag.set_active(false);
                    }
                    Ok(a) => with(|h| h.action(a)),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        with(|h| h.failed = true);
                        status.set_text("Wayland layer shell is unavailable.");
                        return glib::ControlFlow::Break;
                    }
                }
            }
        }
        let frame = with(|h| {
            h.reduced_motion = !prefs.is_gtk_enable_animations();
            h.frame()
        });
        if let Some([launcher, assistant]) = accessories.as_ref() {
            let button = with(|h| h.launcher(frame.as_ref()));
            if previous_launcher != button || (glass_changed && button.is_some()) {
                let _ = launcher.display.send(button.clone());
                previous_launcher = button;
            }
            let panel = with(|h| h.assistant());
            if previous_assistant != panel || (glass_changed && panel.is_some()) {
                let _ = assistant.display.send(panel.clone());
                previous_assistant = panel;
            }
        }
        let banner = with(|h| h.banner(frame.as_ref()));
        if previous_banner != banner {
            let _ = separate.display.send(banner.clone());
            previous_banner = banner;
        }
        if previous != frame || (glass_changed && frame.is_some()) {
            let _ = overlay.display.send(frame.clone());
            previous = frame;
        }
        if !canvas.is_mapped() {
            return glib::ControlFlow::Continue;
        }
        let cfg = with(|h| h.config.clone());
        let s = screen();
        let mut choices = vec!["Active".to_owned(), "Primary".to_owned()];
        with(|h| choices.extend(h.screens.iter().map(|s| s.name.clone())));
        let available = choices.len() > 2;
        if !choices.contains(&cfg.monitor) {
            choices.push(cfg.monitor.clone());
        }
        if last_cfg.as_ref() != Some(&cfg) || last_screen.as_ref() != Some(&s) || names != choices {
            block.set(true);
            if names != choices {
                names = choices;
                monitor.set_model(Some(&gtk::StringList::new(
                    &names.iter().map(String::as_str).collect::<Vec<_>>(),
                )));
            }
            monitor.set_selected(names.iter().position(|n| n == &cfg.monitor).unwrap_or(0) as u32);
            anchor.set_selected(cfg.anchor as u32);
            x.set_value(cfg.x as f64);
            y.set_value(cfg.y as f64);
            block.set(false);
            status.set_text(&if !cfg.enabled {
                "Off · Standard notification banners".into()
            } else if !available {
                "Waiting for Hyprland · Standard banners active".into()
            } else if s.full && cfg.fullscreen != 1 {
                format!("{} · Fullscreen filtering active", s.name)
            } else {
                format!(
                    "{} · {} × {} · {} px reserved above",
                    s.name, s.w, s.h, s.reserved[1]
                )
            });
            canvas.queue_draw();
            last_cfg = Some(cfg);
            last_screen = Some(s);
        }
        glib::ControlFlow::Continue
    });
    glib::spawn_future_local(async move {
        loop {
            let screens = gio::spawn_blocking(layout::screens).await.ok().flatten();
            if let Some(s) = screens {
                with(|h| h.screens = s);
            }
            glib::timeout_future(Duration::from_millis(900)).await;
        }
    });
    panel
}
