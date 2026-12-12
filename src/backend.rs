use crate::{bluetooth, usb};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    IPhone,
    AirPods,
}

impl Kind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::IPhone => "iPhone",
            Self::AirPods => "AirPods",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub kind: Kind,
    pub name: String,
    pub model: String,
    pub os: Option<String>,
    pub battery: Option<u8>,
    pub charging: Option<bool>,
}

pub type Scan = Result<Vec<Device>, String>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Usb,
    Bluetooth,
}

impl Source {
    pub const ALL: [Self; 2] = [Self::Usb, Self::Bluetooth];
    pub fn scan(self) -> Scan {
        match self {
            Self::Usb => usb::scan(),
            Self::Bluetooth => bluetooth::scan(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Usb => "USB",
            Self::Bluetooth => "Bluetooth",
        }
    }
    pub fn idle(self) -> &'static str {
        match self {
            Self::Usb => "No iPhone connected via USB.",
            Self::Bluetooth => "No iPhone or AirPods connected via Bluetooth.",
        }
    }
}

impl Device {
    pub fn detail(&self) -> String {
        let mut values = vec![];
        if self.name != self.model {
            values.push(self.model.as_str())
        }
        if let Some(os) = &self.os {
            values.push(os)
        }
        values.join(" · ")
    }
    pub fn level(&self) -> String {
        match (self.battery, self.charging) {
            (Some(p), Some(true)) => format!("{p}% · Charging"),
            (Some(p), _) => format!("{p}%"),
            (None, Some(true)) => "Charging".into(),
            (None, _) => "Battery unavailable".into(),
        }
    }
}

pub fn status() -> bool {
    let mut healthy = true;
    for source in Source::ALL {
        let label = source.label();
        match source.scan() {
            Ok(devices) if devices.is_empty() => println!("{label}  {}", source.idle()),
            Ok(devices) => {
                for d in devices {
                    let fields = [d.name.as_str(), &d.detail(), &d.level()]
                        .into_iter()
                        .filter(|v| !v.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    println!("{label}  {fields}");
                }
            }
            Err(problem) => {
                eprintln!("{label}  {problem}");
                healthy = false;
            }
        }
    }
    healthy
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_telemetry_is_not_zero() {
        let mut d = Device {
            kind: Kind::IPhone,
            name: "iPhone".into(),
            model: "iPhone".into(),
            os: None,
            battery: None,
            charging: None,
        };
        assert_eq!(d.level(), "Battery unavailable");
        d.charging = Some(true);
        assert_eq!(d.level(), "Charging");
        d.battery = Some(0);
        assert_eq!(d.level(), "0% · Charging");
        d.charging = None;
        assert_eq!(d.level(), "0%");
    }
}
