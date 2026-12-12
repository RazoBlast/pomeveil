use super::{Device, Scan};
use std::{
    fs,
    io::ErrorKind,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const IDEVICE_ID: &str = "/usr/bin/idevice_id";
const IDEVICE_INFO: &str = "/usr/bin/ideviceinfo";
const IDEVICE_PAIR: &str = "/usr/bin/idevicepair";
const BATTERY_DOMAIN: &str = "com.apple.mobile.battery";
const USBMUXD_SOCKET: &str = "/var/run/usbmuxd";

struct UsbPhone {
    id: Option<String>,
    model: String,
}

pub fn scan() -> Scan {
    let descriptors = usb_iphones();
    reconcile(descriptors, list_devices())
}

fn reconcile(phones: Vec<UsbPhone>, result: Result<String, String>) -> Scan {
    match result {
        Ok(listing) => collect(&listing, phones, query_text),
        Err(problem) if phones.is_empty() => Err(problem),
        Err(_) => Ok(phones.iter().map(UsbPhone::device).collect()),
    }
}

fn list_devices() -> Result<String, String> {
    for tool in [IDEVICE_ID, IDEVICE_INFO] {
        match fs::metadata(tool) {
            Err(err) if err.kind() == ErrorKind::NotFound => {
                return Err("Install libimobiledevice to detect iPhones over USB.".into());
            }
            Ok(metadata) if metadata.is_file() => {}
            _ => return Err("Could not access the iPhone USB tools.".into()),
        }
    }

    if matches!(Path::new(USBMUXD_SOCKET).try_exists(), Ok(false)) {
        return Ok(String::new());
    }
    let listed = run(IDEVICE_ID, &["-l"])?;
    if !listed.status.success() {
        return Err("Could not list USB devices. Check the usbmuxd service.".into());
    }

    String::from_utf8(listed.stdout)
        .map_err(|_| "The iPhone USB tools returned an unreadable device list.".into())
}

fn collect(
    listing: &str,
    mut usb_phones: Vec<UsbPhone>,
    query: impl Fn(&str, &[&str]) -> Option<String>,
) -> Scan {
    let mut unmatched = 0;
    let mut phones = Vec::new();
    let mut unidentified = false;
    for udid in device_ids(listing)? {
        let serial = normalized_id(udid);
        let usb_phone = usb_phones
            .iter()
            .position(|phone| phone.id.is_some() && phone.id == serial)
            .map(|index| usb_phones.remove(index));

        let info_result = query(IDEVICE_INFO, &["-s", "-u", udid]);
        let info = info_result.as_deref().unwrap_or_default();
        let product = field(info, "ProductType");
        let class = field(info, "DeviceClass");
        let mut identified = phone_kind(product, class);
        if identified.is_none() && usb_phone.is_none() && info_result.is_some() {
            let class =
                query(IDEVICE_INFO, &["-s", "-u", udid, "-k", "DeviceClass"]).unwrap_or_default();
            identified = phone_kind(None, Some(class.trim()));
        }
        match identified {
            Some(false) => continue,
            None if usb_phone.is_none() => {
                unidentified = true;
                continue;
            }
            _ => {}
        }

        let battery = read_battery(udid, field(info, "ProductVersion"), &query);
        let fallback_model = usb_phone.as_ref().map(|phone| phone.model.as_str());
        if usb_phone.is_none() {
            unmatched += 1;
        }
        phones.push(device(info, &battery, fallback_model));
    }
    for phone in &usb_phones {
        if phone.id.is_none() && unmatched > 0 {
            unmatched -= 1;
        } else {
            phones.push(phone.device());
        }
    }
    if phones.is_empty() && unidentified {
        return Err("A USB device is connected, but its type could not be read.".into());
    }
    Ok(phones)
}

fn run(tool: &str, args: &[&str]) -> Result<Output, &'static str> {
    let output = Command::new("/usr/bin/timeout")
        .args(["--kill-after=0.25s", "2s", tool])
        .args(args)
        .env("LC_ALL", "C")
        .env_remove("USBMUXD_SOCKET_ADDRESS")
        .output()
        .map_err(|_| "Could not start the iPhone USB tools.")?;
    match output.status.code() {
        Some(124 | 137) => Err("The iPhone USB query timed out."),
        Some(125..=127) => Err("Could not run the iPhone USB tools."),
        None if output.status.signal() == Some(9) => Err("The iPhone USB query timed out."),
        _ => Ok(output),
    }
}

fn read_battery(
    udid: &str,
    version: Option<&str>,
    query: impl Fn(&str, &[&str]) -> Option<String>,
) -> String {
    // The standard handshake can initiate pairing without a record or on pre-iOS 7 devices.
    let modern = version
        .and_then(|s| s.split('.').next()?.parse::<u32>().ok())
        .is_some_and(|major| major >= 7);
    if modern
        && query(IDEVICE_PAIR, &["list"]).is_some_and(|ids| ids.lines().any(|id| id == udid))
        && let Some(values) = query(IDEVICE_INFO, &["-u", udid, "-q", BATTERY_DOMAIN])
        && (field(&values, "BatteryCurrentCapacity").is_some()
            || field(&values, "BatteryIsCharging").is_some())
    {
        return values;
    }
    query(IDEVICE_INFO, &["-s", "-u", udid, "-q", BATTERY_DOMAIN]).unwrap_or_default()
}

fn query_text(tool: &str, args: &[&str]) -> Option<String> {
    let output = run(tool, args).ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn normalized_id(id: &str) -> Option<String> {
    let digits = match id.len() {
        24 | 40 => id.to_owned(),
        25 if id.as_bytes().get(8) == Some(&b'-') => id.replacen('-', "", 1),
        _ => return None,
    };
    digits
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then(|| digits.to_ascii_lowercase())
}

fn device_ids(listing: &str) -> Result<Vec<&str>, &'static str> {
    let mut ids: Vec<_> = listing
        .lines()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .collect();
    if ids.iter().any(|id| normalized_id(id).is_none()) {
        return Err("The iPhone USB tools returned an unreadable device list.");
    }
    ids.sort_by_cached_key(|id| normalized_id(id));
    ids.dedup_by_key(|id| normalized_id(id));
    Ok(ids)
}

fn usb_iphones() -> Vec<UsbPhone> {
    let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort_unstable();
    paths.iter().filter_map(|path| usb_phone(path)).collect()
}

fn usb_phone(path: &Path) -> Option<UsbPhone> {
    if fs::read_to_string(path.join("idVendor")).ok()?.trim() != "05ac" {
        return None;
    }
    let product = fs::read_to_string(path.join("idProduct")).ok()?;
    let pid = u16::from_str_radix(product.trim(), 16).ok()?;
    if !(0x1290..=0x12af).contains(&pid) {
        return None;
    }

    let descriptor = fs::read_to_string(path.join("product")).unwrap_or_default();
    let model = match descriptor.trim() {
        "iPhone" if pid == 0x12a0 => "iPhone 4s",
        "iPhone" => "iPhone",
        name if name.starts_with("iPhone ") && !name.contains(char::is_control) => name,
        _ => return None,
    };
    let id = fs::read_to_string(path.join("serial"))
        .ok()
        .and_then(|id| normalized_id(id.trim()));
    Some(UsbPhone {
        id,
        model: model.into(),
    })
}

impl UsbPhone {
    fn device(&self) -> Device {
        device("", "", Some(&self.model))
    }
}

fn field<'a>(output: &'a str, key: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        let value = value.trim();
        (name == key && !value.is_empty() && !value.contains(char::is_control)).then_some(value)
    })
}

fn iphone_identifier(value: &str) -> Option<&str> {
    let (major, minor) = value.strip_prefix("iPhone")?.split_once(',')?;
    (!major.is_empty()
        && !minor.is_empty()
        && major.bytes().all(|byte| byte.is_ascii_digit())
        && minor.bytes().all(|byte| byte.is_ascii_digit()))
    .then_some(value)
}

fn phone_kind(product: Option<&str>, class: Option<&str>) -> Option<bool> {
    if product.and_then(iphone_identifier).is_some() {
        return Some(true);
    }
    if let Some(class) = class.filter(|class| !class.is_empty()) {
        return Some(class == "iPhone");
    }
    product
        .filter(|product| {
            ["iPad", "iPod", "AppleTV", "Watch", "RealityDevice"]
                .iter()
                .any(|prefix| product.starts_with(prefix))
        })
        .map(|_| false)
}

fn device(info: &str, battery: &str, fallback_model: Option<&str>) -> Device {
    let identifier = field(info, "ProductType").and_then(iphone_identifier);
    let model = identifier
        .map(model_name)
        .or(fallback_model)
        .unwrap_or("iPhone");
    let version = field(info, "ProductVersion");
    let build = field(info, "BuildVersion");
    let os = match (version, build) {
        (Some(version), Some(build)) => Some(format!("iOS {version} ({build})")),
        (Some(version), None) => Some(format!("iOS {version}")),
        (None, Some(build)) => Some(format!("Build {build}")),
        (None, None) => None,
    };
    Device {
        kind: crate::backend::Kind::IPhone,
        name: field(info, "DeviceName")
            .unwrap_or(model)
            .chars()
            .take(80)
            .collect(),
        model: model.into(),
        os,
        battery: field(battery, "BatteryCurrentCapacity")
            .and_then(|percent| percent.parse::<u8>().ok())
            .filter(|percent| *percent <= 100),
        charging: match field(battery, "BatteryIsCharging") {
            Some("true" | "1") => Some(true),
            Some("false" | "0") => Some(false),
            _ => None,
        },
    }
}

fn model_name(product: &str) -> &str {
    match product {
        "iPhone4,1" => "iPhone 4s",
        "iPhone7,2" => "iPhone 6",
        "iPhone8,1" => "iPhone 6s",
        "iPhone10,1" | "iPhone10,4" => "iPhone 8",
        "iPhone15,4" => "iPhone 15",
        "iPhone10,2" | "iPhone10,5" => "iPhone 8 Plus",
        "iPhone15,5" => "iPhone 15 Plus",
        "iPhone18,2" => "iPhone 17 Pro Max",
        "iPhone19,3" | "iPhone19,7" => "iPhone 18 Pro Max",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_distinct_usb_devices_and_rejects_unexpected_output() {
        let old = "00112233445566778899aabbccddeeff00112233";
        let modern = "00008030-0123456789abcdef";
        let listing = format!("{old}\n{modern}\n{old}\n");
        assert_eq!(device_ids(&listing).unwrap(), [modern, old]);
        assert!(device_ids("\n").unwrap().is_empty());
        assert!(device_ids("unexpected\n").is_err());
        assert_eq!(
            normalized_id(modern),
            normalized_id("000080300123456789ABCDEF")
        );
    }

    #[test]
    fn reads_reported_phone_metadata() {
        let info = "DeviceClass: iPhone\nDeviceName: Mika’s iPhone: Personal\nProductType: iPhone19,7\nProductVersion: 27.2.1\nBuildVersion: 24B156\n";
        let battery = "BatteryCurrentCapacity: 87\nBatteryIsCharging: true\n";
        assert_eq!(
            phone_kind(field(info, "ProductType"), field(info, "DeviceClass")),
            Some(true)
        );
        let phone = device(info, battery, None);
        assert_eq!(phone.name, "Mika’s iPhone: Personal");
        assert_eq!(phone.model, "iPhone 18 Pro Max");
        assert_eq!(phone.os.as_deref(), Some("iOS 27.2.1 (24B156)"));
        assert_eq!(phone.battery, Some(87));
        assert_eq!(phone.charging, Some(true));
    }

    #[test]
    fn keeps_unknown_and_negative_readings_distinct() {
        let phone = device(
            "",
            "BatteryCurrentCapacity: 101\nExternalConnected: true\n",
            None,
        );
        assert_eq!(phone.name, "iPhone");
        assert_eq!(phone.model, "iPhone");
        assert!(phone.os.is_none());
        assert!(phone.battery.is_none());
        assert!(phone.charging.is_none());

        let phone = device(
            "ProductType: iPhone90,1\nBuildVersion: 24B156\n",
            "BatteryCurrentCapacity: 0\nBatteryIsCharging: false\n",
            None,
        );
        assert_eq!(phone.model, "iPhone90,1");
        assert_eq!(phone.os.as_deref(), Some("Build 24B156"));
        assert_eq!(phone.battery, Some(0));
        assert_eq!(phone.charging, Some(false));
    }

    #[test]
    fn distinguishes_other_products_and_unidentified_devices() {
        assert_eq!(phone_kind(Some("iPad14,1"), None), Some(false));
        assert_eq!(phone_kind(None, Some("iPhone")), Some(true));
        assert_eq!(phone_kind(None, None), None);
        assert_eq!(phone_kind(Some("iPhone-ish"), None), None);
        assert_eq!(
            field("Parent:\n  ProductType: iPhone15,5\n", "ProductType"),
            None
        );
    }

    #[test]
    fn reconcile_descriptors_with_lockdown_and_disconnect() {
        let id = "00008030-0123456789abcdef";
        let descriptor = |id| UsbPhone {
            id,
            model: "iPhone".into(),
        };
        let query = |tool: &str, args: &[&str]| match (tool, args) {
            (IDEVICE_INFO, ["-s", "-u", _]) => {
                Some("ProductType: iPhone15,5\nProductVersion: 18.1".into())
            }
            (IDEVICE_PAIR, ["list"]) => Some(String::new()),
            (IDEVICE_INFO, ["-s", "-u", _, "-q", BATTERY_DOMAIN]) => {
                Some("BatteryCurrentCapacity: 60".into())
            }
            _ => panic!("unexpected query"),
        };
        for serial in [normalized_id(id), None] {
            let live = collect(id, vec![descriptor(serial)], query).unwrap();
            assert_eq!(live.len(), 1);
            assert_eq!(live[0].model, "iPhone 15 Plus");
            assert_eq!(live[0].battery, Some(60));
        }
        let restricted = collect(id, vec![descriptor(normalized_id(id))], |_, _| None).unwrap();
        assert_eq!(restricted.len(), 1);
        assert_eq!(restricted[0].battery, None);
        assert!(collect("", vec![], query).unwrap().is_empty());
        assert!(
            collect(id, vec![], |_, _| Some("ProductType: iPad8,2".into()))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn helper_failure_preserves_positive_usb_evidence() {
        let phone = UsbPhone {
            id: None,
            model: "iPhone".into(),
        };
        let devices = reconcile(vec![phone], Err("timeout".into())).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].level(), "Battery unavailable");
        assert!(reconcile(vec![], Err("timeout".into())).is_err());
    }

    #[test]
    fn only_the_paired_phone_uses_a_session_and_only_for_battery() {
        let paired = "00008030-0123456789abcdef";
        let other = "00008030-0123456789abcdee";
        let query = |tool: &str, args: &[&str]| match (tool, args) {
            (IDEVICE_INFO, ["-s", "-u", _]) => {
                Some("ProductType: iPhone15,5\nProductVersion: 27.0.1".into())
            }
            (IDEVICE_PAIR, ["list"]) => Some(format!("{paired}\n")),
            (IDEVICE_INFO, ["-u", id, "-q", BATTERY_DOMAIN]) if *id == paired => {
                Some("BatteryCurrentCapacity: 30\nBatteryIsCharging: true".into())
            }
            (IDEVICE_INFO, ["-s", "-u", id, "-q", BATTERY_DOMAIN]) if *id == other => None,
            _ => panic!("unexpected USB request"),
        };
        let phones = collect(&format!("{paired}\n{other}"), vec![], query).unwrap();
        assert_eq!(phones.len(), 2);
        assert_eq!(phones[0].level(), "Battery unavailable");
        assert_eq!(phones[1].level(), "30% · Charging");
    }

    #[test]
    fn failed_or_empty_session_retries_in_simple_mode() {
        let id = "00008030-0123456789abcdef";
        for result in [None, Some(""), Some("ExternalConnected: true")] {
            let values = read_battery(id, Some("27.0.1"), |tool, args| match (tool, args) {
                (IDEVICE_PAIR, ["list"]) => Some(id.to_string()),
                (IDEVICE_INFO, ["-u", _, "-q", BATTERY_DOMAIN]) => result.map(str::to_owned),
                (IDEVICE_INFO, ["-s", "-u", _, "-q", BATTERY_DOMAIN]) => {
                    Some("BatteryCurrentCapacity: 0".into())
                }
                _ => panic!("unexpected USB request"),
            });
            assert_eq!(device("", &values, None).battery, Some(0));
        }
    }

    #[test]
    fn no_session_for_legacy_or_unknown_phones_or_missing_pair_tool() {
        for version in [None, Some("6.1.3"), Some("unknown"), Some("27.0.1")] {
            let values = read_battery("00008030-0123456789abcdef", version, |tool, args| {
                match (tool, args) {
                    (IDEVICE_PAIR, ["list"]) if version == Some("27.0.1") => None,
                    (IDEVICE_INFO, ["-s", "-u", _, "-q", BATTERY_DOMAIN]) => {
                        Some("BatteryIsCharging: true".into())
                    }
                    _ => panic!("unexpected USB request"),
                }
            });
            assert_eq!(device("", &values, None).charging, Some(true));
        }
    }
}
