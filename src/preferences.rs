use crate::*;
fn appearance(
    win: &gtk::ApplicationWindow,
    percentage: &gtk::Switch,
    theme: &gtk::DropDown,
) -> Row {
    let area = panel();
    let appearance = col(9);
    appearance.append(&label("Appearance", "group-heading"));
    area.add_css_class("preference-list");
    area.set_spacing(0);
    let mode = row(8);
    mode.add_css_class("preference-row");
    mode.append(&label("Theme", "card-title"));
    mode.append(&spacer());
    mode.append(theme);
    area.append(&mode);
    let colors = accent::picker(win);
    colors.set_visible(!crate::theme::cat());
    let weak = colors.downgrade();
    theme.connect_selected_notify(move |p| {
        if let Some(c) = weak.upgrade() {
            c.set_visible(p.selected() != 2)
        }
    });
    area.append(&colors);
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
    appearance
}
fn about() -> Row {
    let about = panel();
    about.append(&art("Pomeveil", 66));
    let title = label("Pomeveil", "section");
    title.set_halign(Align::Center);
    about.append(&title);
    about.append(&copy(concat!("Version ",env!("CARGO_PKG_VERSION")," · Local USB and Bluetooth discovery. Profiles and notes stay on this computer. Use Connect to share tabs, text and files over Wi-Fi.")));
    about
}

// Collect control captions once, excluding editable values, live transcripts and device data.
fn captions(w: &gtk::Widget, index: &mut String) {
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        if ["section", "group-heading", "card-title", "button-text"]
            .iter()
            .any(|c| l.has_css_class(c))
        {
            index.push(' ');
            index.push_str(&l.text().to_lowercase());
        }
    } else if w.is::<Row>() || w.is::<gtk::Button>() {
        let mut child = w.first_child();
        while let Some(c) = child {
            captions(&c, index);
            child = c.next_sibling();
        }
    }
}
// Keep neighboring controls visible for context, and mark the matching rows.
fn index_rows(w: &gtk::Widget, rows: &mut Vec<(gtk::Widget, String)>) {
    if !w.is::<Row>() {
        return;
    }
    if w.has_css_class("preference-row") {
        let mut words = String::new();
        captions(w, &mut words);
        rows.push((w.clone(), words));
        return;
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        index_rows(&c, rows);
        child = c.next_sibling();
    }
}

fn matches(index: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| index.contains(word))
}

pub fn view(win: &gtk::ApplicationWindow, percentage: &gtk::Switch, theme: &gtk::DropDown) -> Row {
    use std::{cell::Cell, rc::Rc};
    let page = page();
    page.add_css_class("preferences");
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search settings")
        .build();
    search.add_css_class("settings-search");
    search.update_property(&[gtk::accessible::Property::Label("Search settings")]);
    search.connect_stop_search(|s| s.set_text(""));
    page.append(&search);
    let tabs = row(2);
    tabs.add_css_class("switches");
    tabs.add_css_class("settings-tabs");
    tabs.set_homogeneous(true);
    page.append(&tabs);
    let island = island::settings();
    let (assistant, folds) = aria::settings();
    let mut aria_index = String::from("aria assistant ask listen stop");
    let mut details = Vec::new();
    for (fold, keys) in folds {
        let mut index = format!(
            "aria {keys} {}",
            fold.label().unwrap_or_default().to_lowercase()
        );
        captions(&fold.child().unwrap(), &mut index);
        aria_index.push(' ');
        aria_index.push_str(&index);
        details.push((fold, index, Cell::new(None)));
    }
    let mut groups = Vec::new();
    let mut rows = Vec::new();
    for (tab, keys, body) in [
        (
            0,
            "appearance theme light dark font accent colour colors blue pink purple graphite orange razoblast startup splash motion percentage",
            appearance(win, percentage, theme),
        ),
        (
            0,
            "appearance liquid glass transparency blur refraction backdrop wallpaper picture ribbons saturation specular tint clear regular frosted",
            glass::settings::view(),
        ),
        (
            1,
            "dynamic island position monitor offset duration compact idle display expand fullscreen media",
            island,
        ),
        (2, aria_index.as_str(), assistant),
        (
            3,
            "devices battery alerts charging percentage low threshold",
            alerts::settings(),
        ),
        (
            3,
            "devices iphone notifications bluetooth ancs messages",
            ancs::settings(),
        ),
        (
            3,
            "devices proximity lock bluetooth hyprlock privacy",
            desktop::proximity(),
        ),
        (
            3,
            "devices now playing media music playback album art covers mpris",
            media::settings(),
        ),
        (4, "about pomeveil version local data", about()),
    ] {
        let mut index = keys.to_owned();
        captions(body.upcast_ref(), &mut index);
        index_rows(body.upcast_ref(), &mut rows);
        page.append(&body);
        groups.push((tab, index, body));
    }
    let empty = copy("No matching settings. Try a shorter search.");
    empty.set_halign(Align::Center);
    page.append(&empty);
    let current = Rc::new(Cell::new(0));
    let selected = current.clone();
    let weak = tabs.downgrade();
    let themes = theme.model().unwrap();
    let filter = Rc::new(move |s: &gtk::SearchEntry| {
        let query = s.text().trim().to_lowercase();
        let searching = !query.is_empty();
        if let Some(t) = weak.upgrade() {
            t.set_visible(!searching)
        }
        let mut count = 0;
        for (tab, index, body) in &groups {
            let visible = if searching {
                matches(index, &query)
                    || (*tab == 0
                        && index.contains("theme")
                        && themes.n_items() == 3
                        && matches("catppuccin theme jetbrains mono mocha", &query))
            } else {
                *tab == selected.get()
            };
            body.set_visible(visible);
            count += usize::from(visible);
        }
        empty.set_visible(count == 0);
        for (row, index) in &rows {
            if searching && matches(index, &query) {
                row.add_css_class("search-hit");
            } else {
                row.remove_css_class("search-hit");
            }
        }
        let filter_details =
            searching && query != "aria" && details.iter().any(|(_, i, _)| matches(i, &query));
        for (fold, index, old) in &details {
            if filter_details {
                if old.get().is_none() {
                    old.set(Some(fold.is_expanded()));
                }
                let hit = matches(index, &query);
                fold.set_visible(hit);
                fold.set_expanded(hit);
            } else {
                fold.set_visible(true);
                if let Some(v) = old.take() {
                    fold.set_expanded(v)
                }
            }
        }
    });
    let mut first = None;
    for (i, name) in ["General", "Island", "Aria", "Devices", "About"]
        .iter()
        .enumerate()
    {
        let b = gtk::ToggleButton::with_label(name);
        b.add_css_class("segment");
        b.set_cursor_from_name(Some("pointer"));
        if let Some(f) = &first {
            b.set_group(Some(f))
        } else {
            first = Some(b.clone())
        }
        let (weak, selected, filter) = (search.downgrade(), current.clone(), filter.clone());
        b.connect_toggled(move |b| {
            if b.is_active()
                && let Some(s) = weak.upgrade()
            {
                selected.set(i);
                filter(&s)
            }
        });
        tabs.append(&b);
        b.set_active(i == 0);
    }
    search.connect_changed(move |s| {
        if !crate::theme::command(s) {
            filter(s)
        }
    });
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = search.downgrade();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if key == gdk::Key::f
            && mods.contains(gdk::ModifierType::CONTROL_MASK)
            && let Some(s) = weak.upgrade()
            && s.is_mapped()
        {
            if let Some(sc) = s
                .ancestor(gtk::ScrolledWindow::static_type())
                .and_downcast::<gtk::ScrolledWindow>()
            {
                sc.vadjustment().set_value(0.)
            }
            s.grab_focus();
            s.select_region(0, -1);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(keys);
    page
}
