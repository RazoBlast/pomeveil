use crate::{read, save, ui::*};
use gtk::{Align, Box as Row, gio, prelude::*};
use std::sync::atomic::{AtomicBool, Ordering};

thread_local! {
    static FONTS:gtk::CssProvider = gtk::CssProvider::new();
}
static CAT: AtomicBool = AtomicBool::new(false);
pub fn cat() -> bool {
    CAT.load(Ordering::Relaxed)
}
pub fn font() -> &'static str {
    if cat() {
        "JetBrains Mono, monospace"
    } else {
        "SF Pro Display, Inter, sans-serif"
    }
}

pub fn command(entry: &gtk::SearchEntry) -> bool {
    if entry.text().trim() != "/cat" {
        return false;
    }
    if entry.activate_action("win.cat-theme", None).is_err() {
        return false;
    }
    entry.set_text("");
    true
}

// The toolbar and Appearance share one selection and one unlock flag.
pub fn controls(win: &gtk::ApplicationWindow) -> (Row, gtk::DropDown) {
    let switches = row(2);
    switches.add_css_class("switches");
    switches.set_valign(Align::Center);
    let settings = gtk::Settings::default().unwrap();
    let initial = match read("theme").as_deref() {
        Some("catppuccin") => 2,
        Some("dark") => 1,
        Some("light") => 0,
        _ => u32::from(settings.gtk_interface_color_scheme() == gtk::InterfaceColorScheme::Dark),
    };
    let unlocked = initial == 2 || read("catppuccin-unlocked").as_deref() == Some("yes");
    let names = gtk::StringList::new(&["Light", "Dark"]);
    if unlocked {
        names.append("Catppuccin");
    }
    let picker = gtk::DropDown::new(Some(names.clone()), None::<gtk::Expression>);
    picker.update_property(&[gtk::accessible::Property::Label("Theme")]);
    picker.set_selected(initial);
    let mut group = None;
    let mut buttons = Vec::new();
    for (i, symbol, caption) in [
        (0, "sun", "Light mode"),
        (2, "cat", "Catppuccin"),
        (1, "moon", "Dark mode"),
    ] {
        let b = gtk::ToggleButton::new();
        b.set_tooltip_text(Some(caption));
        b.update_property(&[gtk::accessible::Property::Label(caption)]);
        b.set_child(Some(&icon(symbol, 17)));
        b.add_css_class("mode");
        b.set_cursor_from_name(Some("pointer"));
        if let Some(other) = &group {
            b.set_group(Some(other))
        } else {
            group = Some(b.clone())
        }
        b.set_visible(i != 2 || unlocked);
        let weak = picker.downgrade();
        b.connect_toggled(move |b| {
            if b.is_active()
                && let Some(p) = weak.upgrade()
            {
                p.set_selected(i)
            }
        });
        switches.append(&b);
        buttons.push((i, b));
    }
    let cat_button = buttons[1].1.clone();
    let action = gio::SimpleAction::new("cat-theme", None);
    let weak = picker.downgrade();
    action.connect_activate(move |_, _| {
        if let Some(p) = weak.upgrade() {
            if !save("catppuccin-unlocked", "yes") {
                eprintln!("Could not save Catppuccin unlock");
            }
            if names.n_items() == 2 {
                names.append("Catppuccin");
            }
            cat_button.set_visible(true);
            p.set_selected(2);
        }
    });
    win.add_action(&action);
    let weak = win.downgrade();
    let apply = move |p: &gtk::DropDown| {
        let i = p.selected();
        let Some(w) = weak.upgrade() else { return };
        // Cover separate GTK windows, menus and popovers in this process.
        if CAT.swap(i == 2, Ordering::Relaxed) != (i == 2) {
            let display = gtk::prelude::WidgetExt::display(&w);
            FONTS.with(|provider| {
                if i == 2 {
                    provider.load_from_string(r#"* {font-family: "JetBrains Mono", monospace;}"#);
                    gtk::style_context_add_provider_for_display(
                        &display,
                        provider,
                        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
                    );
                } else {
                    gtk::style_context_remove_provider_for_display(&display, provider);
                }
            });
        }
        settings.set_gtk_interface_color_scheme(if i != 0 {
            gtk::InterfaceColorScheme::Dark
        } else {
            gtk::InterfaceColorScheme::Light
        });
        for (class, on) in [("dark", i != 0), ("catppuccin", i == 2)] {
            if on {
                w.add_css_class(class)
            } else {
                w.remove_css_class(class)
            }
        }
        for (index, b) in &buttons {
            if *index == i {
                b.set_active(true);
            }
        }
    };
    apply(&picker);
    picker.connect_selected_notify(move |p| {
        apply(p);
        save(
            "theme",
            ["light", "dark", "catppuccin"][p.selected() as usize],
        );
    });
    (switches, picker)
}

#[cfg(test)]
#[test]
#[ignore = "requires GTK and isolated user data"]
fn switch_test() {
    gtk::init().unwrap();
    assert!(gtk::glib::user_data_dir().starts_with(env!("CARGO_MANIFEST_DIR")));
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let win = gtk::ApplicationWindow::builder()
        .title("Pomeveil · Theme check")
        .build();
    win.add_css_class("pomeveil");
    let (toolbar, picker) = controls(&win);
    let content = col(12);
    let entry = gtk::SearchEntry::new();
    let title = label("Pomeveil", "title");
    content.append(&toolbar);
    content.append(&picker);
    content.append(&title);
    content.append(&entry);
    win.set_child(Some(&content));
    win.present();
    let settle = || {
        gtk::glib::MainContext::default().block_on(gtk::glib::timeout_future(
            std::time::Duration::from_millis(300),
        ));
        title
            .pango_context()
            .font_description()
            .unwrap()
            .to_string()
    };
    picker.set_selected(0);
    let normal = settle();
    entry.set_text("/cat");
    assert!(command(&entry));
    let cat_font = settle();
    assert!(
        cat_font.contains("JetBrains Mono"),
        "{normal} -> {cat_font}"
    );
    picker.set_selected(0);
    assert_eq!(normal, settle());
    assert_eq!(read("catppuccin-unlocked").as_deref(), Some("yes"));
    assert_eq!(picker.model().unwrap().n_items(), 3);
    win.close();
}
