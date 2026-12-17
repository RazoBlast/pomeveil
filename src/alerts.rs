use crate::{
    backend::{Device, Kind},
    ui::*,
};
use gtk::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Rules {
    pub enabled: bool,
    low: u8,
    target: u8,
    charging: bool,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            enabled: true,
            low: 20,
            target: 100,
            charging: true,
        }
    }
}
impl Rules {
    pub fn for_stream(mut self, low: Option<u8>, target: Option<u8>) -> Self {
        self.enabled = true;
        self.low = low.unwrap_or(self.low).clamp(10, 50);
        self.target = target.unwrap_or(self.target).clamp(60, 100);
        self
    }
    pub fn load() -> Self {
        let mut r = crate::read("battery-alerts.json")
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default();
        r.low = r.low.clamp(10, 50);
        r.target = r.target.clamp(60, 100);
        r
    }
}
#[derive(Default)]
struct State {
    low: [bool; 3],
    target: bool,
    level: Option<u8>,
    charging: Option<bool>,
}
impl State {
    fn sample(&mut self, d: &Device, r: Rules) -> Option<&'static str> {
        let charging = d.charging.or(self.charging);
        let mut message = None;
        if r.charging && self.charging.is_some() && charging != self.charging {
            message = Some(if charging == Some(true) {
                "Charging"
            } else {
                "Charging stopped"
            });
        }
        self.charging = charging;
        if let Some(level) = d.battery {
            if level >= r.target && !self.target {
                if self.level.is_some_and(|v| v < r.target) {
                    message = Some(if r.target == 100 {
                        "Fully charged"
                    } else {
                        "Charge target reached"
                    });
                }
                self.target = true;
            } else if level <= r.target - 3 {
                self.target = false;
            }
            for (sent, n) in self.low.iter_mut().zip([r.low, 10, 5]) {
                if level >= n + 3 || charging == Some(true) {
                    *sent = false;
                }
                if level <= n && charging != Some(true) && !*sent {
                    *sent = true;
                    message = Some(if level <= 10 {
                        "Critical battery"
                    } else {
                        "Low battery"
                    });
                }
            }
            self.level = Some(level);
        }
        message.filter(|_| r.enabled)
    }
}

#[derive(Default)]
pub struct Tracker(Vec<(Kind, String, State)>);
impl Tracker {
    pub fn update<'a>(
        &mut self,
        devices: &'a [Device],
        rules: Rules,
    ) -> Vec<(&'a Device, &'static str)> {
        let mut events = vec![];
        let mut old = std::mem::take(&mut self.0);
        for d in devices {
            let mut state = old
                .iter()
                .position(|(k, n, _)| *k == d.kind && *n == d.name)
                .map(|i| old.remove(i).2)
                .unwrap_or_default();
            if let Some(msg) = state.sample(d, rules) {
                events.push((d, msg));
            }
            self.0.push((d.kind.clone(), d.name.clone(), state));
        }
        events
    }
}

pub fn settings() -> gtk::Box {
    let p = panel();
    let header = section("Battery notifications");
    let on = gtk::Switch::new();
    on.update_property(&[gtk::accessible::Property::Label("Battery notifications")]);
    let rules = crate::island::battery_rules();
    on.set_active(rules.enabled);
    header.append(&on);
    p.append(&header);
    let options = col(10);
    let low = gtk::SpinButton::with_range(10., 50., 1.);
    let target = gtk::SpinButton::with_range(60., 100., 1.);
    let charging = gtk::Switch::new();
    low.set_value(rules.low.into());
    target.set_value(rules.target.into());
    charging.set_active(rules.charging);
    for (title, w) in [
        ("Low battery (%)", low.upcast_ref::<gtk::Widget>()),
        ("Charge target (%)", target.upcast_ref()),
        ("Charging started or stopped", charging.upcast_ref()),
    ] {
        let line = row(8);
        line.append(&label(title, "card-title"));
        line.append(&spacer());
        w.update_property(&[gtk::accessible::Property::Label(title)]);
        line.append(w);
        options.append(&line);
    }
    options.append(&copy("Also warn at 10% and 5%. Alerts appear on the island or as a banner when it’s off. Charging status depends on the connection."));
    on.bind_property("active", &options, "sensitive")
        .sync_create()
        .build();
    p.append(&options);
    let error = copy("Couldn’t save battery preferences.");
    error.set_visible(false);
    p.append(&error);
    let update = move |change: &dyn Fn(&mut Rules)| {
        let mut r = crate::island::battery_rules();
        change(&mut r);
        crate::island::set_battery_rules(r);
        error.set_visible(!crate::save(
            "battery-alerts.json",
            &serde_json::to_string(&r).unwrap(),
        ));
    };
    let f = update.clone();
    on.connect_active_notify(move |s| f(&|r| r.enabled = s.is_active()));
    let f = update.clone();
    charging.connect_active_notify(move |s| f(&|r| r.charging = s.is_active()));
    let f = update.clone();
    low.connect_value_changed(move |s| f(&|r| r.low = s.value_as_int() as u8));
    target.connect_value_changed(move |s| update(&|r| r.target = s.value_as_int() as u8));
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    fn device(battery: Option<u8>, charging: Option<bool>) -> Device {
        Device {
            kind: Kind::IPhone,
            name: "Phone".into(),
            model: "iPhone".into(),
            os: None,
            battery,
            charging,
        }
    }
    #[test]
    fn threshold_hysteresis_and_missing_samples() {
        let mut state = State::default();
        let mut step = |n| state.sample(&device(n, None), Rules::default());
        assert_eq!(step(None), None);
        assert_eq!(step(Some(20)), Some("Low battery"));
        for n in [None, Some(19), Some(21), Some(20)] {
            assert_eq!(step(n), None);
        }
        assert_eq!(step(Some(9)), Some("Critical battery"));
        assert_eq!(step(Some(5)), Some("Critical battery"));
        assert_eq!(step(Some(5)), None);
        assert_eq!(step(Some(25)), None);
        assert_eq!(step(Some(19)), Some("Low battery"));
    }
    #[test]
    fn charging_and_custom_target() {
        let r = Rules {
            target: 80,
            ..Rules::default()
        };
        let mut s = State::default();
        assert_eq!(s.sample(&device(Some(8), Some(true)), r), None);
        assert_eq!(
            s.sample(&device(Some(80), Some(true)), r),
            Some("Charge target reached")
        );
        assert_eq!(s.sample(&device(Some(81), None), r), None);
        assert_eq!(
            s.sample(&device(Some(81), Some(false)), r),
            Some("Charging stopped")
        );
        assert_eq!(
            s.sample(
                &device(Some(3), Some(false)),
                Rules {
                    enabled: false,
                    ..r
                }
            ),
            None
        );
    }
    #[test]
    fn duplicate_names_and_reconnect() {
        let mut t = Tracker::default();
        let d = [device(Some(14), None), device(Some(41), None)];
        let r = Rules::default();
        assert_eq!(t.update(&d, r).len(), 1);
        assert!(t.update(&d, r).is_empty());
        t.update(&[], r);
        assert_eq!(t.update(&d, r).len(), 1);
    }
}
