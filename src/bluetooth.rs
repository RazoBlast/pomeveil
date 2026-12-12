use super::{Device, Scan};
use crate::backend::Kind;
use gtk::{
    gio,
    glib::{Variant, variant::ObjectPath},
};
use std::collections::BTreeMap;

type Properties = BTreeMap<String, Variant>;
type Interfaces = BTreeMap<String, Properties>;
type Objects = BTreeMap<ObjectPath, Interfaces>;
const ANCS_UUID: &str = "7905f431-b5ce-4e99-a40f-4b1e122d00d0";
const REPLY: &str = "(a{oa{sa{sv}}})";

pub fn scan() -> Scan {
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .map_err(|_| "Cannot reach the system D-Bus.")?;
    let response = bus
        .call_sync(
            Some("org.bluez"),
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            Some(gtk::glib::VariantTy::new(REPLY).unwrap()),
            gio::DBusCallFlags::NO_AUTO_START,
            2500,
            gio::Cancellable::NONE,
        )
        .map_err(|_| "BlueZ is unavailable. Check the Bluetooth service.")?;
    parse(&response)
}

fn parse(reply: &Variant) -> Scan {
    if reply.type_().as_str() != REPLY {
        return Err("Unexpected Bluetooth reply.".into());
    }
    let (objects,) = reply.get::<(Objects,)>().ok_or("Invalid Bluetooth data.")?;
    let mut adapters = objects
        .iter()
        .filter_map(|(path, ifaces)| ifaces.get("org.bluez.Adapter1").map(|props| (path, props)))
        .peekable();
    if adapters.peek().is_none() {
        return Err("No Bluetooth adapter found.".into());
    }
    let powered: Vec<_> = adapters
        .filter(|(_, props)| props.get("Powered").and_then(Variant::get::<bool>) == Some(true))
        .map(|(path, _)| format!("{}/", path.as_str()))
        .collect();
    if powered.is_empty() {
        return Err("Bluetooth is turned off.".into());
    }
    Ok(objects
        .iter()
        .filter(|(path, _)| {
            powered
                .iter()
                .any(|prefix| path.as_str().starts_with(prefix))
        })
        .filter_map(|(_, ifaces)| connected_device(ifaces))
        .collect())
}

fn phone_class(props: &Properties) -> Option<bool> {
    let major = props
        .get("Class")
        .and_then(Variant::get::<u32>)
        .map(|class| (class >> 8) & 0x1f);
    match major {
        Some(0 | 0x1f) | None => props.get("Icon")?.str().map(|icon| icon == "phone"),
        Some(class) => Some(class == 0x02),
    }
}

fn has_ancs(props: &Properties) -> bool {
    props
        .get("UUIDs")
        .and_then(Variant::get::<Vec<String>>)
        .is_some_and(|ids| ids.iter().any(|id| id.eq_ignore_ascii_case(ANCS_UUID)))
}

fn connected_device(ifaces: &Interfaces) -> Option<Device> {
    let props = ifaces.get("org.bluez.Device1")?;
    if !props.get("Connected")?.get::<bool>()? {
        return None;
    }
    let mut names = ["Alias", "Name"]
        .into_iter()
        .filter_map(|key| props.get(key)?.str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let named = |needle: &str| {
        names
            .clone()
            .any(|s| s.to_ascii_lowercase().contains(needle))
    };
    let apple = props
        .get("Modalias")
        .and_then(Variant::str)
        .filter(|id| !id.is_empty())
        .map(|id| {
            let id = id.to_ascii_lowercase();
            id.starts_with("bluetooth:v004cp") || id.starts_with("usb:v05acp")
        });
    let phone = phone_class(props);
    let kind = if phone == Some(true) && apple.unwrap_or_else(|| has_ancs(props)) {
        Kind::IPhone
    } else if named("airpods") {
        Kind::AirPods
    } else if named("iphone") && apple != Some(false) && phone != Some(false) {
        Kind::IPhone
    } else {
        return None;
    };
    let name = names
        .find(|s| !s.eq_ignore_ascii_case("unknown"))
        .unwrap_or(kind.label());
    let battery = ifaces
        .get("org.bluez.Battery1")
        .and_then(|p| p.get("Percentage"))
        .and_then(Variant::get::<u8>);
    Some(Device {
        name: name.chars().filter(|c| !c.is_control()).take(80).collect(),
        model: kind.label().into(),
        kind,
        os: None,
        battery: battery.filter(|p| *p <= 100),
        charging: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::glib::variant::ToVariant;
    fn fixture(powered: bool) -> Objects {
        BTreeMap::from([(
            ObjectPath::try_from("/org/bluez/hci0").unwrap(),
            BTreeMap::from([(
                "org.bluez.Adapter1".into(),
                BTreeMap::from([("Powered".into(), powered.to_variant())]),
            )]),
        )])
    }
    fn add(objects: &mut Objects, n: u8, name: &str, connected: bool, battery: Option<u8>) {
        let path = ObjectPath::try_from(format!("/org/bluez/hci0/dev_{n}")).unwrap();
        let mut interfaces = Interfaces::from([(
            "org.bluez.Device1".into(),
            Properties::from([
                ("Name".into(), name.to_variant()),
                ("Alias".into(), "Headphones".to_variant()),
                ("Connected".into(), connected.to_variant()),
            ]),
        )]);
        if let Some(p) = battery {
            interfaces.insert(
                "org.bluez.Battery1".into(),
                Properties::from([("Percentage".into(), p.to_variant())]),
            );
        }
        objects.insert(path, interfaces);
    }
    #[test]
    fn matching_alias_does_not_merge_separate_pairs() {
        let mut data = fixture(true);
        add(&mut data, 1, "AirPods Pro", true, Some(0));
        add(&mut data, 2, "airpods", true, None);
        add(&mut data, 3, "AirPods", false, Some(80));
        add(&mut data, 4, "Keyboard", true, None);
        let devices = parse(&(data,).to_variant()).unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].battery, Some(0));
        assert_eq!(devices[1].battery, None);
        assert_eq!(devices[1].name, "Headphones");
    }
    #[test]
    fn renamed_apple_phone_alongside_airpods() {
        let mut data = fixture(true);
        add(&mut data, 1, "Pocket", true, Some(60));
        add(&mut data, 2, "AirPods Pro", true, Some(33));
        let phone = data
            .get_mut(&ObjectPath::try_from("/org/bluez/hci0/dev_1").unwrap())
            .unwrap()
            .get_mut("org.bluez.Device1")
            .unwrap();
        phone.insert("Alias".into(), "Pocket".to_variant());
        phone.insert("Modalias".into(), "bluetooth:v004Cp761Cd1B00".to_variant());
        phone.insert("Class".into(), 0x7a020cu32.to_variant());
        let devices = parse(&(data,).to_variant()).unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].kind, Kind::IPhone);
        assert_eq!(devices[0].name, "Pocket");
        assert_eq!(devices[0].battery, Some(60));
        assert_eq!(devices[0].os, None);
        assert_eq!(devices[1].kind, Kind::AirPods);
    }

    #[test]
    fn renamed_le_phone_without_modalias_uses_ancs() {
        let mut data = fixture(true);
        add(&mut data, 1, "Pocket", true, Some(47));
        let props = data
            .get_mut(&ObjectPath::try_from("/org/bluez/hci0/dev_1").unwrap())
            .unwrap()
            .get_mut("org.bluez.Device1")
            .unwrap();
        props.insert("Alias".into(), "Pocket".to_variant());
        props.insert("Class".into(), 0x7a020cu32.to_variant());
        props.insert(
            "UUIDs".into(),
            vec![
                "0000180f-0000-1000-8000-00805f9b34fb",
                "7905F431-B5CE-4E99-A40F-4B1E122D00D0",
            ]
            .to_variant(),
        );
        let devices = parse(&(data,).to_variant()).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].kind, Kind::IPhone);
        assert_eq!(devices[0].name, "Pocket");
        assert_eq!(devices[0].battery, Some(47));
    }

    #[test]
    fn ancs_fallback_requires_a_connected_phone_without_conflicting_metadata() {
        let mut props = Properties::from([
            ("Connected".into(), true.to_variant()),
            ("UUIDs".into(), vec![ANCS_UUID].to_variant()),
            ("Icon".into(), "phone".to_variant()),
        ]);
        let detect = |p: &Properties| {
            connected_device(&Interfaces::from([("org.bluez.Device1".into(), p.clone())]))
        };
        assert_eq!(detect(&props).unwrap().kind, Kind::IPhone);
        for (key, value) in [
            ("Connected", false.to_variant()),
            ("Modalias", "bluetooth:v1234p0001d0100".to_variant()),
            ("Class", 0x010cu32.to_variant()),
            (
                "UUIDs",
                vec!["0000180f-0000-1000-8000-00805f9b34fb"].to_variant(),
            ),
            ("UUIDs", ANCS_UUID.to_variant()),
        ] {
            let mut changed = props.clone();
            changed.insert(key.into(), value);
            assert!(detect(&changed).is_none(), "{key}");
        }
        props.remove("Icon");
        assert!(detect(&props).is_none());
    }

    #[test]
    fn phone_identification_respects_device_metadata_and_connection() {
        let mut props = Properties::from([
            ("Connected".into(), true.to_variant()),
            ("Name".into(), "iPhone".to_variant()),
        ]);
        let detect = |props: &Properties| {
            connected_device(&Interfaces::from([(
                "org.bluez.Device1".into(),
                props.clone(),
            )]))
        };
        let phone = detect(&props).unwrap();
        assert_eq!(phone.kind, Kind::IPhone);
        assert_eq!(phone.battery, None);
        props.insert("Icon".into(), "phone".to_variant());
        props.insert("Modalias".into(), "bluetooth:v1234p0001d0100".to_variant());
        assert!(detect(&props).is_none());
        props.insert("Name".into(), "Pocket".to_variant());
        props.insert("Modalias".into(), "usb:v05ACp0001d0100".to_variant());
        assert_eq!(detect(&props).unwrap().kind, Kind::IPhone);
        props.insert("Icon".into(), "computer".to_variant());
        assert!(detect(&props).is_none());
        props.insert("Icon".into(), "phone".to_variant());
        props.insert("Paired".into(), true.to_variant());
        props.insert("Connected".into(), false.to_variant());
        assert!(detect(&props).is_none());
    }

    #[test]
    fn distinguish_idle_disabled_and_invalid_data() {
        assert_eq!(parse(&(fixture(true),).to_variant()), Ok(vec![]));
        assert!(parse(&(fixture(false),).to_variant()).is_err());
        assert!(parse(&(Objects::new(),).to_variant()).is_err());
        assert!(parse(&true.to_variant()).is_err());
        let mut data = fixture(true);
        add(&mut data, 1, "AirPods", true, Some(101));
        assert_eq!(parse(&(data,).to_variant()).unwrap()[0].battery, None);
    }
}
