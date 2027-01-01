use super::*;
use gtk::glib;
use std::time::{Duration, Instant};

const AD: &str = "/io/pomeveil/Desktop/BatteryRequest";
const MANAGER: &str = "org.bluez.LEAdvertisingManager1";
const LE: &str = "org.bluez.Bearer.LE1";
const ADV: &str = "org.bluez.LEAdvertisement1";
const XML: &str = r#"<node><interface name="org.bluez.LEAdvertisement1">
<method name="Release"/>
<property name="Type" type="s" access="read"/>
<property name="LocalName" type="s" access="read"/>
<property name="SolicitUUIDs" type="as" access="read"/>
<property name="Timeout" type="q" access="read"/>
</interface></node>"#;

fn target(objects: &Objects) -> Option<(ObjectPath, String, String)> {
    let mut candidates = objects.iter().filter_map(|(path, ifaces)| {
        let phone = connected_device(ifaces)?;
        let dev = ifaces.get("org.bluez.Device1")?;
        if phone.kind != Kind::IPhone
            || le_connected(ifaces)
            || dev.get("Bonded")?.get::<bool>() != Some(true)
            || !has_ancs(dev)
        {
            return None;
        }
        let adapter = path.as_str().rsplit_once('/')?.0;
        let adapter_props = objects.get(&ObjectPath::try_from(adapter).ok()?)?;
        adapter_props.get(MANAGER)?;
        let name = adapter_props
            .get("org.bluez.Adapter1")?
            .get("Alias")?
            .str()?;
        Some((
            path.clone(),
            adapter.to_owned(),
            name.chars().take(8).collect(),
        ))
    });
    let one = candidates.next()?;
    candidates.next().is_none().then_some(one)
}
fn le_connected(ifaces: &Interfaces) -> bool {
    ifaces
        .get(LE)
        .and_then(|le| le.get("Connected"))
        .and_then(Variant::get::<bool>)
        == Some(true)
}

fn can_connect(ifaces: &Interfaces) -> bool {
    ifaces.get(LE).is_some_and(|le| {
        le.get("Bonded").and_then(Variant::get::<bool>) == Some(true)
            && le.get("Connected").and_then(Variant::get::<bool>) == Some(false)
    })
}
async fn call(
    bus: &gio::DBusConnection,
    path: &str,
    interface: &str,
    method: &str,
    args: Option<&Variant>,
) -> bool {
    bus.call_future(
        Some("org.bluez"),
        path,
        interface,
        method,
        args,
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        3500,
    )
    .await
    .is_ok()
}
async fn objects() -> Option<Objects> {
    gio::spawn_blocking(|| snapshot().ok()?.1.get::<(Objects,)>().map(|(o,)| o))
        .await
        .ok()
        .flatten()
}
pub(crate) async fn request() -> &'static str {
    let Some(initial) = objects().await else {
        return "BlueZ is unavailable.";
    };
    let Some((phone, adapter, name)) = target(&initial) else {
        return "Connect one bonded iPhone with notification sharing enabled.";
    };
    let Ok(bus) = gio::bus_get_future(gio::BusType::System).await else {
        return "BlueZ is unavailable.";
    };
    let xml = gio::DBusNodeInfo::for_xml(XML).unwrap();
    let info = xml.lookup_interface(ADV).unwrap();
    let Ok(id) = bus
        .register_object(AD, &info)
        .property(move |_, _, _, _, key| match key {
            "Type" => "peripheral".to_variant(),
            "LocalName" => name.to_variant(),
            "SolicitUUIDs" => vec![ANCS_UUID].to_variant(),
            "Timeout" => 60u16.to_variant(),
            _ => false.to_variant(),
        })
        .method_call(|_, _, _, _, _, _, reply| reply.return_value(None))
        .build()
    else {
        return "Another request is active.";
    };
    let path = ObjectPath::try_from(AD).unwrap();
    let args = (path.clone(), Properties::new()).to_variant();
    let active = call(
        &bus,
        &adapter,
        MANAGER,
        "RegisterAdvertisement",
        Some(&args),
    )
    .await;
    let mut status = "Low Energy did not connect. Open Bluetooth settings on the iPhone and check Share System Notifications.";
    if active {
        let deadline = Instant::now() + Duration::from_secs(58);
        let mut requested = false;
        while Instant::now() < deadline {
            let Some(current) = objects().await else {
                status = "BlueZ is unavailable.";
                break;
            };
            let Some(ifaces) = current.get(&phone) else {
                break;
            };
            if ifaces
                .get("org.bluez.Device1")
                .and_then(|d| d.get("Bonded"))
                .and_then(Variant::get::<bool>)
                != Some(true)
            {
                break;
            }
            if can_connect(ifaces) && !requested {
                requested = true;
                call(&bus, phone.as_str(), LE, "Connect", None).await;
            }
            if le_connected(ifaces)
                || (!ifaces.contains_key(LE)
                    && !initial[&phone].contains_key("org.bluez.Battery1")
                    && ifaces.contains_key("org.bluez.Battery1"))
            {
                status =
                    "Low Energy connected. Refreshing the iPhone battery and notification status.";
                break;
            }
            glib::timeout_future(Duration::from_secs(1)).await;
        }
    } else {
        status = "BlueZ could not start a temporary battery request.";
    }
    call(
        &bus,
        &adapter,
        MANAGER,
        "UnregisterAdvertisement",
        Some(&(path,).to_variant()),
    )
    .await;
    let _ = bus.unregister_object(id);
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "reads BlueZ properties without sending a connection request"]
    fn probe_target() {
        let objects = snapshot().unwrap().1.get::<(Objects,)>().unwrap().0;
        assert!(target(&objects).is_some());
    }
    #[test]
    fn cached_percentage_does_not_imply_low_energy() {
        let mut phone = Interfaces::from([
            (
                "org.bluez.Battery1".into(),
                Properties::from([("Percentage".into(), 80u8.to_variant())]),
            ),
            (
                "org.bluez.Bearer.BREDR1".into(),
                Properties::from([("Connected".into(), true.to_variant())]),
            ),
        ]);
        assert!(!le_connected(&phone));
        phone.insert(
            LE.into(),
            Properties::from([("Connected".into(), true.to_variant())]),
        );
        assert!(le_connected(&phone));
    }
    #[test]
    fn never_dial_an_unbonded_or_connected_bearer() {
        assert!(!can_connect(&Interfaces::new()));
        for (bonded, connected, expected) in [
            (false, false, false),
            (false, true, false),
            (true, true, false),
            (true, false, true),
        ] {
            let props = Properties::from([
                ("Bonded".into(), bonded.to_variant()),
                ("Connected".into(), connected.to_variant()),
            ]);
            assert_eq!(
                can_connect(&Interfaces::from([(LE.into(), props)])),
                expected
            );
        }
        let xml = gio::DBusNodeInfo::for_xml(XML).unwrap();
        assert!(xml.lookup_interface(ADV).is_some());
    }
}
