use crate::ui::*;
use gtk::{gio, prelude::*};

pub struct Command {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    page: &'static str,
}
pub const COMMANDS: [Command; 9] = [
    Command {
        id: "choose",
        title: "Choose Files…",
        icon: "send",
        page: "File Sharing",
    },
    Command {
        id: "draft",
        title: "Clipboard Draft",
        icon: "Clipboard",
        page: "Notes & Clipboard",
    },
    Command {
        id: "history",
        title: "Clip History",
        icon: "history",
        page: "Notes & Clipboard",
    },
    Command {
        id: "link",
        title: "Open Link",
        icon: "Safari",
        page: "Safari",
    },
    Command {
        id: "music",
        title: "Now Playing",
        icon: "Now Playing",
        page: "Now Playing",
    },
    Command {
        id: "refresh",
        title: "Refresh Devices",
        icon: "refresh",
        page: "My Devices",
    },
    Command {
        id: "connect",
        title: "Connect to Safari…",
        icon: "tabs",
        page: "",
    },
    Command {
        id: "live",
        title: "Aria Live",
        icon: "bolt",
        page: "",
    },
    Command {
        id: "glance",
        title: "Aria Glance",
        icon: "Clipboard",
        page: "",
    },
];

pub fn register(
    win: &gtk::ApplicationWindow,
    stack: &gtk::Stack,
    id: &'static str,
    run: impl Fn() + 'static,
) {
    let page = COMMANDS.iter().find(|cmd| cmd.id == id).unwrap().page;
    let stack = stack.downgrade();
    let action = gio::SimpleAction::new(id, None);
    action.connect_activate(move |_, _| {
        if !page.is_empty()
            && let Some(stack) = stack.upgrade()
        {
            stack.set_visible_child_name(page);
        }
        run();
    });
    win.add_action(&action);
}
pub fn menu(win: &gtk::ApplicationWindow) -> gtk::MenuButton {
    let list = col(2);
    list.add_css_class("quick-menu");
    let heading = label("Quick Actions", "group-heading");
    list.append(&heading);
    let pane = crate::glass::Frost::pane(&list, 18.);
    let pop = gtk::Popover::builder()
        .child(&pane)
        .has_arrow(false)
        .halign(gtk::Align::End)
        .build();
    pop.add_css_class("quick-popover");
    let weak = win.downgrade();
    pop.connect_show(move |_| {
        if let Some(under) = weak.upgrade().and_then(|win| win.child()) {
            pane.look_through(&[&under]);
        }
    });
    for cmd in COMMANDS {
        let line = row(10);
        line.append(&icon(cmd.icon, 16));
        line.append(&label(cmd.title, "button-text"));
        line.append(&spacer());
        if let Some(key) = match cmd.id {
            "history" => Some("Ctrl+Shift+H"),
            "refresh" => Some("Ctrl+R"),
            "music" => Some("Ctrl+5"),
            _ => None,
        } {
            line.append(&label(key, "muted"));
        }
        let b = button("menu-action", &line);
        let close = pop.downgrade();
        let weak = win.downgrade();
        b.connect_clicked(move |_| {
            if let Some(p) = close.upgrade() {
                p.popdown();
            }
            if let Some(win) = weak.upgrade() {
                gio::prelude::ActionGroupExt::activate_action(&win, cmd.id, None);
            }
        });
        list.append(&b);
    }
    let trigger = gtk::MenuButton::builder()
        .child(&icon("bolt", 17))
        .popover(&pop)
        .build();
    trigger.add_css_class("quick-trigger");
    trigger.set_tooltip_text(Some("Quick Actions  ·  Ctrl+Shift+P"));
    trigger.update_property(&[gtk::accessible::Property::Label("Quick Actions")]);
    let weak = trigger.downgrade();
    let action = gio::SimpleAction::new("actions", None);
    action.connect_activate(move |_, _| {
        if let Some(b) = weak.upgrade() {
            b.popup();
        }
    });
    win.add_action(&action);
    trigger
}
