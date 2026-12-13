use crate::bluetooth::{ANCS_UUID, CHARACTERISTIC, Objects, Properties, phone_class};
use gtk::{
    gio,
    glib::{
        Variant,
        variant::{ObjectPath, ToVariant},
    },
};
use std::sync::mpsc::{self, Receiver};

const DEVICE: &str = "org.bluez.Device1";
const SOURCE: &str = "9fbf120d-6301-42d9-8c58-25e699a21dbd";
const DATA: &str = "22eac6e9-24d6-4bb5-be44-b36ace7c7bfb";
const CONTROL: &str = "69d1d8f3-45e1-49a8-9821-9bbdfdaad9d9";

pub enum Input {
    Source(Vec<u8>),
    Data(Vec<u8>),
    Lost,
}
#[derive(PartialEq)]
struct Paths {
    device: String,
    source: String,
    data: String,
    control: String,
}
fn find(objects: &Objects) -> Result<Paths, &'static str> {
    let mut phones = objects.iter().filter_map(|(path, ifaces)| {
        let service = ifaces.get("org.bluez.GattService1")?;
        if !service.get("UUID")?.str()?.eq_ignore_ascii_case(ANCS_UUID) {
            return None;
        }
        let device = service.get("Device")?.get::<ObjectPath>()?;
        let props = objects.get(&device)?.get(DEVICE)?;
        if !props.get("Connected")?.get::<bool>()?
            || !props.get("Bonded")?.get::<bool>()?
            || phone_class(props) != Some(true)
        {
            return None;
        }
        let characteristic = |uuid: &str| {
            objects.iter().find_map(|(key, interfaces)| {
                let ch = interfaces.get(CHARACTERISTIC)?;
                (ch.get("Service")?.str()? == path.as_str()
                    && ch.get("UUID")?.str()?.eq_ignore_ascii_case(uuid))
                .then(|| key.as_str().to_owned())
            })
        };
        Some(Paths {
            device: device.as_str().into(),
            source: characteristic(SOURCE)?,
            data: characteristic(DATA)?,
            control: characteristic(CONTROL)?,
        })
    });
    let phone = phones
        .next()
        .ok_or("Waiting for a paired iPhone with Bluetooth notification sharing.")?;
    if phones.next().is_some() {
        return Err("More than one iPhone is connected. Connect only the one you want to use.");
    }
    Ok(phone)
}
async fn discover(bus: &gio::DBusConnection) -> Result<Paths, &'static str> {
    let reply = bus
        .call_future(
            Some("org.bluez"),
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            3000,
        )
        .await
        .map_err(|_| "Cannot reach BlueZ. Check Bluetooth.")?;
    let (objects,) = reply
        .get::<(Objects,)>()
        .ok_or("Invalid Bluetooth device list.")?;
    find(&objects)
}

pub struct Link {
    bus: gio::DBusConnection,
    paths: Paths,
    _subscriptions: Vec<gio::SignalSubscription>,
    pub input: Receiver<Input>,
}
impl Link {
    pub async fn open() -> Result<Self, &'static str> {
        let bus = gio::bus_get_future(gio::BusType::System)
            .await
            .map_err(|_| "Cannot reach the system bus.")?;
        let paths = discover(&bus).await?;
        let (tx, input) = mpsc::channel();
        let mut subscriptions = Vec::new();
        for (path, interface, kind) in [
            (
                &paths.source,
                CHARACTERISTIC,
                Some(Input::Source as fn(Vec<u8>) -> Input),
            ),
            (&paths.data, CHARACTERISTIC, Some(Input::Data)),
            (&paths.device, DEVICE, None),
        ] {
            let sender = tx.clone();
            subscriptions.push(bus.subscribe_to_signal(
                Some("org.bluez"),
                Some("org.freedesktop.DBus.Properties"),
                Some("PropertiesChanged"),
                Some(path),
                Some(interface),
                gio::DBusSignalFlags::NONE,
                move |signal| {
                    let Some(props) = signal.parameters.child_value(1).get::<Properties>() else {
                        return;
                    };
                    if ["Connected", "Bonded", "Notifying", "ServicesResolved"]
                        .iter()
                        .any(|k| props.get(*k).and_then(Variant::get::<bool>) == Some(false))
                    {
                        let _ = sender.send(Input::Lost);
                    } else if let Some(kind) = kind
                        && let Some(data) = props.get("Value").and_then(Variant::get::<Vec<u8>>)
                    {
                        let _ = sender.send(kind(data));
                    }
                },
            ));
        }
        let link = Self {
            bus,
            paths,
            _subscriptions: subscriptions,
            input,
        };
        let advice = "Cannot subscribe. Check Share System Notifications on the iPhone.";
        link.call(&link.paths.data, "StartNotify", None)
            .await
            .map_err(|_| advice)?;
        if link
            .call(&link.paths.source, "StartNotify", None)
            .await
            .is_err()
        {
            let _ = link.call(&link.paths.data, "StopNotify", None).await;
            return Err(advice);
        }
        Ok(link)
    }
    async fn call(
        &self,
        path: &str,
        method: &str,
        args: Option<&Variant>,
    ) -> Result<Variant, gtk::glib::Error> {
        self.bus
            .call_future(
                Some("org.bluez"),
                path,
                CHARACTERISTIC,
                method,
                args,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                5000,
            )
            .await
    }
    pub async fn write(&self, bytes: Vec<u8>) -> bool {
        let options = Properties::from([("type".into(), "request".to_variant())]);
        self.call(
            &self.paths.control,
            "WriteValue",
            Some(&(bytes, options).to_variant()),
        )
        .await
        .is_ok()
    }
    pub async fn current(&self) -> bool {
        discover(&self.bus).await.is_ok_and(|p| p == self.paths)
    }
    pub async fn stop(self) {
        for path in [&self.paths.source, &self.paths.data] {
            let _ = self.call(path, "StopNotify", None).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bluetooth::Interfaces;

    fn path(value: &str) -> ObjectPath {
        ObjectPath::try_from(value).unwrap()
    }
    fn add_phone(objects: &mut Objects, name: &str, bonded: bool) {
        let phone = path(name);
        let service = path(&format!("{name}/service"));
        objects.insert(
            phone.clone(),
            Interfaces::from([(
                DEVICE.into(),
                Properties::from([
                    ("Icon".into(), "phone".to_variant()),
                    ("Connected".into(), true.to_variant()),
                    ("Bonded".into(), bonded.to_variant()),
                ]),
            )]),
        );
        objects.insert(
            service.clone(),
            Interfaces::from([(
                "org.bluez.GattService1".into(),
                Properties::from([
                    ("Device".into(), phone.to_variant()),
                    ("UUID".into(), ANCS_UUID.to_variant()),
                ]),
            )]),
        );
        for (i, uuid) in [SOURCE, DATA, CONTROL].into_iter().enumerate() {
            objects.insert(
                path(&format!("{name}/service/ch{i}")),
                Interfaces::from([(
                    CHARACTERISTIC.into(),
                    Properties::from([
                        ("Service".into(), service.to_variant()),
                        ("UUID".into(), uuid.to_variant()),
                    ]),
                )]),
            );
        }
    }
    #[test]
    fn only_one_bonded_phone_with_its_own_characteristics() {
        let mut objects = Objects::new();
        add_phone(&mut objects, "/a", false);
        assert!(find(&objects).is_err());
        add_phone(&mut objects, "/b", true);
        assert_eq!(find(&objects).unwrap().control, "/b/service/ch2");
        objects.remove(&path("/b/service/ch1"));
        assert!(find(&objects).is_err());
        add_phone(&mut objects, "/b", true);
        add_phone(&mut objects, "/c", true);
        assert!(find(&objects).is_err());
    }
}
