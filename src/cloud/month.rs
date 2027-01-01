use crate::ui::*;
use gtk::{gio, glib, prelude::*};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::Command,
    rc::Rc,
};

fn today() -> glib::DateTime {
    glib::DateTime::now_local().unwrap()
}
fn format(d: &glib::DateTime, pattern: &str) -> String {
    d.format(pattern).unwrap().to_string()
}
fn load(folder: PathBuf, year: i32, month: i32) -> Option<Value> {
    let out = Command::new(super::PYTHON)
        .args(["-I", "-B", "-c", include_str!("month.py")])
        .arg(folder)
        .arg(year.to_string())
        .arg(month.to_string())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

pub(super) struct Month {
    pub widget: gtk::Box,
    heading: gtk::Label,
    grid: gtk::Grid,
    agenda: gtk::Box,
    note: gtk::Label,
    date: RefCell<glib::DateTime>,
    root: RefCell<Option<PathBuf>>,
    events: RefCell<Value>,
    generation: Cell<u64>,
    loading: Cell<bool>,
}
impl Month {
    pub fn new() -> Rc<Self> {
        let widget = col(18);
        let header = row(6);
        let heading = label("", "month-heading");
        header.append(&heading);
        header.append(&spacer());
        let step_button = |name: &str, title: &str| {
            let arrow = icon(name, 18);
            arrow.set_halign(gtk::Align::Center);
            arrow.set_valign(gtk::Align::Center);
            let step = button("month-step", &arrow);
            step.set_valign(gtk::Align::Center);
            step.set_tooltip_text(Some(title));
            step.update_property(&[gtk::accessible::Property::Label(title)]);
            step
        };
        let previous = step_button("previous", "Previous month");
        let next = step_button("next", "Next month");
        let reset = action("Today", "soft");
        reset.set_valign(gtk::Align::Center);
        for button in [&previous, &reset, &next] {
            header.append(button);
        }
        widget.append(&header);
        let split = row(18);
        let grid = gtk::Grid::builder()
            .column_homogeneous(true)
            .column_spacing(3)
            .row_spacing(4)
            .hexpand(true)
            .valign(gtk::Align::Start)
            .build();
        split.append(&grid);
        let agenda = col(14);
        agenda.add_css_class("day-agenda");
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(238)
            .min_content_height(290)
            .child(&agenda)
            .build();
        split.append(&scroll);
        widget.append(&split);
        let note = copy("");
        note.set_visible(false);
        widget.append(&note);
        let view = Rc::new(Self {
            widget,
            heading,
            grid,
            agenda,
            note,
            date: RefCell::new(today()),
            root: RefCell::new(None),
            events: RefCell::new(Value::Null),
            generation: Cell::new(0),
            loading: Cell::new(false),
        });
        for (btn, step) in [(previous, -1), (reset, 0), (next, 1)] {
            let weak = Rc::downgrade(&view);
            btn.connect_clicked(move |_| {
                let Some(view) = weak.upgrade() else { return };
                let date = if step == 0 {
                    today()
                } else {
                    let old = view.date.borrow();
                    let Ok(date) = old
                        .add_days(1 - old.day_of_month())
                        .and_then(|d| d.add_months(step))
                    else {
                        return;
                    };
                    if !(2..=9998).contains(&date.year()) {
                        return;
                    }
                    date
                };
                view.date.replace(date);
                view.refresh();
            });
        }
        view
    }

    pub fn set_root(self: &Rc<Self>, root: Option<PathBuf>) {
        watch_root(root.clone());
        if self.root.borrow().as_ref() != root.as_ref() {
            self.date.replace(today());
        }
        self.root.replace(root);
        self.refresh();
    }

    fn refresh(self: &Rc<Self>) {
        let id = self.generation.get() + 1;
        self.generation.set(id);
        self.events.replace(Value::Null);
        self.loading.set(self.root.borrow().is_some());
        self.note.set_visible(false);
        self.draw();
        let Some(root) = self.root.borrow().clone() else {
            return;
        };
        let date = self.date.borrow();
        let (year, month) = (date.year(), date.month());
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result =
                gio::spawn_blocking(move || load(root.join("calendar"), year, month)).await;
            let Some(view) = weak.upgrade().filter(|v| v.generation.get() == id) else {
                return;
            };
            view.loading.set(false);
            if let Ok(Some(events)) = result {
                if events["skipped"].as_u64().unwrap_or_default() > 0 {
                    view.note
                        .set_text("Some calendar files couldn’t be displayed.");
                    view.note.set_visible(true);
                }
                view.events.replace(events);
            }
            view.draw();
        });
    }

    fn draw(self: &Rc<Self>) {
        while let Some(w) = self.grid.first_child() {
            self.grid.remove(&w);
        }
        let date = self.date.borrow();
        let first = date.add_days(1 - date.day_of_month()).unwrap();
        let now = today();
        let offset = first.day_of_week() - 1;
        let days = first
            .add_months(1)
            .unwrap()
            .add_days(-1)
            .unwrap()
            .day_of_month();
        self.heading.set_text(&format(&first, "%B %Y"));
        let events = self.events.borrow();
        for (i, caption) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            .iter()
            .enumerate()
        {
            let weekday = label(caption, "weekday");
            weekday.set_halign(gtk::Align::Center);
            self.grid.attach(&weekday, i as i32, 0, 1, 1);
        }
        for n in 1..=days {
            let pos = offset + n - 1;
            let day = first.add_days(n - 1).unwrap();
            let rows = events["days"][n.to_string()].as_array();
            let count = rows.map_or(0, Vec::len);
            let line = col(0);
            let number = label(&n.to_string(), "day-number");
            number.set_halign(gtk::Align::Center);
            let dots = label(&"●".repeat(count.min(3)), "event-dots");
            dots.set_halign(gtk::Align::Center);
            line.append(&number);
            line.append(&dots);
            let cell = button("day-cell", &line);
            let caption = format!("{} · {count} events", format(&day, "%A, %e %B"));
            cell.update_property(&[gtk::accessible::Property::Label(&caption)]);
            if (day.year(), day.day_of_year()) == (now.year(), now.day_of_year()) {
                cell.add_css_class("today");
            }
            if n == date.day_of_month() {
                cell.add_css_class("chosen");
            }
            let weak = Rc::downgrade(self);
            cell.connect_clicked(move |b| {
                let Some(view) = weak.upgrade() else { return };
                if let Some(old) = view.grid.child_at(
                    (offset + view.date.borrow().day_of_month() - 1) % 7,
                    1 + (offset + view.date.borrow().day_of_month() - 1) / 7,
                ) {
                    old.remove_css_class("chosen");
                }
                b.add_css_class("chosen");
                view.date.replace(day.clone());
                view.day();
            });
            self.grid.attach(&cell, pos % 7, 1 + pos / 7, 1, 1);
        }
        self.day();
    }

    fn day(&self) {
        clear(&self.agenda);
        let date = self.date.borrow();
        self.agenda
            .append(&label(&format(&date, "%A, %e %b"), "card-title"));
        let events = self.events.borrow();
        let Some(rows) = events["days"][date.day_of_month().to_string()].as_array() else {
            self.agenda.append(&copy(if self.loading.get() {
                "Loading events…"
            } else if events.is_null() {
                "Couldn’t load this month."
            } else {
                "No events scheduled."
            }));
            return;
        };
        for event in rows {
            let item = col(4);
            item.add_css_class("appointment");
            for (key, class) in [
                ("time", "muted"),
                ("title", "card-title"),
                ("location", "secondary"),
            ] {
                if let Some(value) = event[key].as_str().filter(|v| !v.is_empty()) {
                    let text = label(value, class);
                    text.set_wrap(true);
                    text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                    text.set_max_width_chars(22);
                    text.set_selectable(true);
                    item.append(&text);
                }
            }
            self.agenda.append(&item);
        }
    }
}

#[cfg(test)]
pub fn check_grid() {
    let view = Month::new();
    view.date
        .replace(glib::DateTime::from_local(2024, 2, 1, 12, 0, 0.).unwrap());
    view.events.replace(serde_json::json!({"days":{"29":[{"title":"Leap day","time":"All day","location":"Test"}]}}));
    view.draw();
    assert!(view.grid.child_at(4, 5).is_none());
    let day = view
        .grid
        .child_at(3, 5)
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    day.emit_clicked();
    assert!(day.has_css_class("chosen"));
    assert_eq!(view.date.borrow().day_of_month(), 29);
    let title = view
        .agenda
        .last_child()
        .unwrap()
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .downcast::<gtk::Label>()
        .unwrap();
    assert_eq!(title.text(), "Leap day");
    let header = view.widget.first_child().unwrap();
    header.allocate(580, 48, -1, None);
    let next = header
        .last_child()
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    let reset = next
        .prev_sibling()
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    let previous = reset
        .prev_sibling()
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    for step in [&previous, &next] {
        let icon = step.first_child().unwrap();
        let bounds = icon.compute_bounds(step).unwrap();
        assert!((2. * bounds.x() + bounds.width() - step.width() as f32).abs() <= 1.);
        assert!((2. * bounds.y() + bounds.height() - step.height() as f32).abs() <= 1.);
    }
    next.emit_clicked();
    assert_eq!(view.date.borrow().month(), 3);
    assert_eq!(view.date.borrow().day_of_month(), 1);
    previous.emit_clicked();
    assert_eq!(view.date.borrow().month(), 2);
    reset.emit_clicked();
    assert_eq!(view.date.borrow().day_of_year(), today().day_of_year());
}
thread_local! {
    static ACTIVE: RefCell<Option<PathBuf>>=const{RefCell::new(None)};
}
fn watch_root(root: Option<PathBuf>) {
    ACTIVE.with(|p| p.replace(root));
}

pub(super) fn watch_events(root: Option<PathBuf>) {
    watch_root(root);
    glib::spawn_future_local(async move {
        let mut seen = std::collections::HashSet::<(i64, String)>::new();
        loop {
            glib::timeout_future(std::time::Duration::from_secs(10)).await;
            let Some(root) = ACTIVE
                .with_borrow(Clone::clone)
                .filter(|_| crate::island::enabled())
            else {
                continue;
            };
            let now = today();
            let Ok(end) = now.add_minutes(10) else {
                continue;
            };
            let mut months = vec![(now.year(), now.month())];
            if end.month() != now.month() {
                months.push((end.year(), end.month()));
            }
            for (year, month) in months {
                let path = root.join("calendar");
                let Ok(Some(data)) = gio::spawn_blocking(move || load(path, year, month)).await
                else {
                    continue;
                };
                if !ACTIVE.with_borrow(|v| v.as_ref() == Some(&root)) {
                    break;
                }
                let zone = glib::TimeZone::local();
                let now = today().to_unix();
                seen.retain(|(t, _)| *t > now);
                for event in data["days"]
                    .as_object()
                    .into_iter()
                    .flat_map(|ds| ds.values())
                    .filter_map(Value::as_array)
                    .flatten()
                {
                    let Some(start) = event["sort"]
                        .as_str()
                        .filter(|v| !v.is_empty())
                        .and_then(|s| glib::DateTime::from_iso8601(s, Some(&zone)).ok())
                    else {
                        continue;
                    };
                    let time = start.to_unix();
                    let title = event["title"].as_str().unwrap_or("Calendar event");
                    if (1..=600).contains(&(time - now)) && seen.insert((time, title.into())) {
                        crate::island::calendar(
                            title.into(),
                            format!("Calendar · {}", format(&start, "%H:%M")),
                        );
                    }
                }
            }
            glib::timeout_future(std::time::Duration::from_secs(110)).await;
        }
    });
}

pub(crate) async fn agenda(tomorrow: bool) -> String {
    let Some(root) = ACTIVE.with_borrow(Clone::clone) else {
        return "Select a synced calendar first.".into();
    };
    let Some(day) = today().add_days(i32::from(tomorrow)).ok() else {
        return "Calendar date unavailable.".into();
    };
    let folder = root.join("calendar");
    let (year, month) = (day.year(), day.month());
    let Ok(Some(data)) = gio::spawn_blocking(move || load(folder, year, month)).await else {
        return "Couldn’t read your calendar.".into();
    };
    if !ACTIVE.with_borrow(|active| active.as_ref() == Some(&root)) {
        return "Calendar selection changed.".into();
    }
    let Some(events) = data["days"][day.day_of_month().to_string()]
        .as_array()
        .filter(|v| !v.is_empty())
    else {
        return "No events scheduled for that day.".into();
    };
    let first = events
        .iter()
        .take(3)
        .map(|e| {
            format!(
                "{} {}",
                e["time"].as_str().unwrap_or(""),
                e["title"].as_str().unwrap_or("Event")
            )
        })
        .collect::<Vec<_>>()
        .join(". ");
    format!(
        "{} on {}. {}",
        if events.len() == 1 {
            "One event".to_owned()
        } else {
            format!("{} events", events.len())
        },
        format(&day, "%A"),
        first
    )
}
