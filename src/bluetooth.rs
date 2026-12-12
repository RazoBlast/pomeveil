use super::{Device, Scan};
use gtk::{
    gio,
    glib::{Variant, variant::ObjectPath},
};
use std::collections::BTreeMap;

type Properties = BTreeMap<String, Variant>;
type Interfaces = BTreeMap<String, Properties>;
type Objects = BTreeMap<ObjectPath, Interfaces>;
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
        .filter_map(|(_, ifaces)| airpods(ifaces))
        .collect())
}

fn airpods(ifaces: &Interfaces) -> Option<Device> {
    let props = ifaces.get("org.bluez.Device1")?;
    if !props.get("Connected")?.get::<bool>()? {
        return None;
    }
    let mut names = ["Alias", "Name"]
        .into_iter()
        .filter_map(|key| props.get(key)?.str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let model = names
        .clone()
        .find(|s| s.to_ascii_lowercase().contains("airpods"))?;
    let name = names
        .next()
        .filter(|s| !s.eq_ignore_ascii_case("unknown"))
        .unwrap_or(model);
    let battery = ifaces
        .get("org.bluez.Battery1")
        .and_then(|p| p.get("Percentage"))
        .and_then(Variant::get::<u8>);
    Some(Device {
        name: name.chars().filter(|c| !c.is_control()).take(80).collect(),
        model: "AirPods".into(),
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
