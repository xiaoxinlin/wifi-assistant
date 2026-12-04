//! Device-type inference from everything one sweep learned about a device.
//! Heuristics, ordered from most to least trustworthy; a wrong guess only
//! costs an icon, and the user can override it.

use crate::api::model::DeviceType;

/// What is known about one device when its type is decided.
#[derive(Debug, Clone, Copy, Default)]
pub struct Evidence<'a> {
    pub is_gateway: bool,
    pub vendor: Option<&'a str>,
    pub hostname: Option<&'a str>,
    pub model: Option<&'a str>,
    pub manufacturer: Option<&'a str>,
    pub labels: &'a [String],
    pub upnp_types: &'a [String],
    pub advertised_models: &'a [String],
    pub ports: &'a [u16],
}

/// `(substrings, type)` rules; the first matching rule wins. Substrings are
/// matched against the lowercased text.
type Rules = &'static [(&'static [&'static str], DeviceType)];

const NAME_RULES: Rules = &[
    // Phones name themselves after their model; be specific to avoid
    // catching TVs and laptops of the same brands.
    (
        &[
            "iphone",
            "ipad",
            "galaxy-",
            "galaxy_",
            "sm-g",
            "sm-a",
            "sm-s",
            "redmi",
            "poco ",
            "mi-1",
            "mi 1",
            "huawei",
            "honor",
            "oppo",
            "vivo",
            "oneplus",
            "realme",
            "meizu",
            "pixel",
            "moto g",
            "moto e",
            "motorola",
            "iqoo",
            "nubia",
            "redmagic",
            "rog phone",
            "zenfone",
            "nothing phone",
        ],
        DeviceType::Phone,
    ),
    (
        &[
            "macbook",
            "imac",
            "mac-mini",
            "macmini",
            "mac-pro",
            "macpro",
            "thinkpad",
            "thinkbook",
            "lenovo",
            "legion",
            "pavilion",
            "inspiron",
            "xps",
            "surface",
            "alienware",
            "spectre",
            "elitebook",
            "probook",
            "latitude",
            "ideapad",
            "yoga",
            "aspire",
            "predator",
            "zenbook",
            "vivobook",
            "desktop",
            "laptop",
            "notebook",
            "workstation",
            "computer",
            "windows-pc",
            "msi",
        ],
        DeviceType::Computer,
    ),
    (
        &[
            "appletv",
            "apple tv",
            "android tv",
            "smart tv",
            "mi tv",
            "mitv",
            "tv box",
            "tvbox",
            "mibox",
            "mi box",
            "fire tv",
            "chromecast",
            "androidtv",
            "hisense",
            "skyworth",
            "konka",
            "changhong",
        ],
        DeviceType::Tv,
    ),
    (
        &[
            "printer",
            "mfp",
            "deskjet",
            "laserjet",
            "officejet",
            "photosmart",
            "epson",
            "canon",
            "brother",
            "ricoh",
            "kyocera",
            "xerox",
            "lexmark",
            "pixma",
            "ecotank",
        ],
        DeviceType::Printer,
    ),
    (
        &[
            "camera",
            "ipcam",
            "ipc-",
            "webcam",
            "hikvision",
            "dahua",
            "ezviz",
            "imou",
            "doorbell",
            "uniview",
            "tiandy",
        ],
        DeviceType::Camera,
    ),
    (
        &[
            "synology",
            "diskstation",
            "qnap",
            "truenas",
            "readynas",
            "asustor",
            "terramaster",
            "mycloud",
            "my cloud",
            "-nas",
            "nas-",
        ],
        DeviceType::Nas,
    ),
    (
        &[
            "playstation",
            "ps4",
            "ps5",
            "xbox",
            "nintendo",
            "steam deck",
        ],
        DeviceType::Console,
    ),
    (
        &[
            "homepod",
            "echo",
            "alexa",
            "sonos",
            "speaker",
            "soundbar",
            "小爱",
            "小度",
            "天猫精灵",
        ],
        DeviceType::Speaker,
    ),
    (
        &[
            "roborock",
            "dreame",
            "yeelight",
            "aqara",
            "tuya",
            "espressif",
            "esp32",
            "esp8266",
            "raspberry",
            "home assistant",
            "zigbee",
            "purifier",
            "humidifier",
            "air conditioner",
            "robot vacuum",
            "-plug",
            "smart-plug",
            "-bulb",
            "-lamp",
            "-light",
        ],
        DeviceType::IoT,
    ),
];

/// Vendor substrings that are unambiguous enough to decide a type on their
/// own. Brands that make several kinds of device are deliberately absent.
const VENDOR_RULES: Rules = &[
    (
        &[
            "hewlett packard",
            "hewlett-packard",
            "hp inc",
            "canon",
            "epson",
            "brother industries",
            "ricoh",
            "lexmark",
            "xerox",
            "kyocera",
            "konica minolta",
        ],
        DeviceType::Printer,
    ),
    (
        &[
            "hikvision",
            "dahua",
            "ezviz",
            "uniview",
            "axis communications",
            "imou",
            "tiandy",
            "hanwha",
            "vivotek",
        ],
        DeviceType::Camera,
    ),
    (
        &[
            "synology",
            "qnap",
            "asustor",
            "terramaster",
            "netgear ready",
        ],
        DeviceType::Nas,
    ),
    (&["sony interactive", "nintendo"], DeviceType::Console),
    (
        &["sonos", "bang & olufsen", "bose", "denon", "yamaha"],
        DeviceType::Speaker,
    ),
    (
        &[
            "xiaomi communications",
            "huawei technologies",
            "honor device",
            "oppo",
            "vivo mobile",
            "oneplus",
            "realme",
            "meizu",
            "samsung electronics",
            "google",
            "apple",
            "motorola",
            "hmd global",
            "nothing technology",
            "infinix",
            "tecno mobile",
        ],
        DeviceType::Phone,
    ),
    (
        &[
            "dell ",
            "dell technologies",
            "lenovo",
            "acer",
            "asustek",
            "micro-star",
            "gigabyte",
            "intel corporate",
            "intel corporate",
        ],
        DeviceType::Computer,
    ),
    (
        &[
            "tuya",
            "broadlink",
            "espressif",
            "yeelight",
            "lumi",
            "roborock",
            "dreame",
            "ecovacs",
            "signify",
            "philips lighting",
            "ledvance",
        ],
        DeviceType::IoT,
    ),
    (
        &[
            "hisense",
            "skyworth",
            "konka",
            "changhong",
            "vestel",
            "funai",
        ],
        DeviceType::Tv,
    ),
];

fn matches_rules(text: &str, rules: Rules) -> Option<DeviceType> {
    let text = text.to_lowercase();
    rules
        .iter()
        .find(|(needles, _)| needles.iter().any(|n| text.contains(n)))
        .map(|(_, t)| *t)
}

/// Guess from a hostname, model or friendly name.
pub fn guess_from_name(name: &str) -> Option<DeviceType> {
    matches_rules(name, NAME_RULES)
}

/// Guess from an IEEE OUI organisation name.
pub fn guess_from_vendor(vendor: &str) -> Option<DeviceType> {
    matches_rules(vendor, VENDOR_RULES)
}

pub fn classify(ev: &Evidence) -> DeviceType {
    if ev.is_gateway {
        return DeviceType::Router;
    }
    let has_port = |port: u16| ev.ports.contains(&port);
    let has_label = |label: &str| ev.labels.iter().any(|l| l == label);
    let lower = |s: &str| s.to_lowercase();

    // 1. UPnP device descriptions.
    for t in ev.upnp_types {
        let t = lower(t);
        if t.contains("internetgateway") || t.contains("wandevice") || t.contains("wanconnection") {
            return DeviceType::Router;
        }
        if t.contains("mediarenderer") {
            return DeviceType::Tv;
        }
        if t.contains("printer") {
            return DeviceType::Printer;
        }
        if t.contains("camera") || t.contains("babymonitor") {
            return DeviceType::Camera;
        }
    }

    // 2. mDNS service labels, with advertised models to split TVs from speakers.
    if has_label("Chromecast") {
        return if is_speaker_model(ev.advertised_models) {
            DeviceType::Speaker
        } else {
            DeviceType::Tv
        };
    }
    if has_label("Android TV") || has_label("webOS TV") {
        return DeviceType::Tv;
    }
    if has_label("AirPlay") {
        let models: Vec<String> = ev.advertised_models.iter().map(|m| lower(m)).collect();
        if models.iter().any(|m| m.contains("appletv")) {
            return DeviceType::Tv;
        }
        if is_speaker_model(ev.advertised_models) {
            return DeviceType::Speaker;
        }
    }
    if [
        "Philips Hue",
        "HomeKit",
        "Matter",
        "SmartThings",
        "HomeBridge",
    ]
    .iter()
    .any(|l| has_label(l))
    {
        return DeviceType::IoT;
    }
    if ["Sonos", "Spotify Connect", "OpenHome"]
        .iter()
        .any(|l| has_label(l))
    {
        return DeviceType::Speaker;
    }
    if ["IPP 打印", "打印机", "扫描仪"]
        .iter()
        .any(|l| has_label(l))
    {
        return DeviceType::Printer;
    }

    // 3. Open ports: 62078 is iOS lockdownd, 5555 the Android debug bridge.
    if has_port(62078) || has_port(5555) || has_label("ADB") || has_label("iOS 远程") {
        return DeviceType::Phone;
    }
    if has_port(9100) || has_port(631) {
        return DeviceType::Printer;
    }
    if has_port(7547) {
        return DeviceType::Router;
    }
    if has_port(3389) || (has_port(445) && has_port(135)) {
        return DeviceType::Computer;
    }
    if has_port(554) && !has_port(445) {
        return DeviceType::Camera;
    }
    if [
        "SMB",
        "AFP",
        "Workstation",
        "SSH",
        "SFTP",
        "远程桌面",
        "VNC",
        "NFS",
        "WebDAV",
    ]
    .iter()
    .any(|l| has_label(l))
    {
        return DeviceType::Computer;
    }
    if has_port(1883) || has_port(2323) || has_port(23) {
        return DeviceType::IoT;
    }

    // 4. Names, then the OUI vendor.
    ev.hostname
        .and_then(guess_from_name)
        .or_else(|| ev.model.and_then(guess_from_name))
        .or_else(|| ev.manufacturer.and_then(guess_from_name))
        .or_else(|| ev.vendor.and_then(guess_from_vendor))
        .unwrap_or_default()
}

fn is_speaker_model(models: &[String]) -> bool {
    models.iter().any(|m| {
        let m = m.to_lowercase();
        m.contains("speaker")
            || m.contains("google home")
            || m.contains("nest")
            || m.contains("audioaccessory")
            || m.contains("homepod")
            || (m.contains("home") && m.contains("mini"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev<'a>(
        vendor: Option<&'a str>,
        hostname: Option<&'a str>,
        labels: &'a [String],
        ports: &'a [u16],
    ) -> Evidence<'a> {
        Evidence {
            is_gateway: false,
            vendor,
            hostname,
            model: None,
            manufacturer: None,
            labels,
            upnp_types: &[],
            advertised_models: &[],
            ports,
        }
    }

    fn labels(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn gateway_is_a_router() {
        let e = Evidence {
            is_gateway: true,
            ..Evidence::default()
        };
        assert_eq!(classify(&e), DeviceType::Router);
    }

    #[test]
    fn ports_fingerprint_common_devices() {
        assert_eq!(
            classify(&ev(None, None, &[], &[22, 62078])),
            DeviceType::Phone
        );
        assert_eq!(classify(&ev(None, None, &[], &[5555])), DeviceType::Phone);
        assert_eq!(
            classify(&ev(None, None, &[], &[80, 9100, 631])),
            DeviceType::Printer
        );
        assert_eq!(
            classify(&ev(None, None, &[], &[135, 139, 445, 3389])),
            DeviceType::Computer
        );
        assert_eq!(
            classify(&ev(None, None, &[], &[80, 554])),
            DeviceType::Camera
        );
        assert_eq!(classify(&ev(None, None, &[], &[1883])), DeviceType::IoT);
        assert_eq!(classify(&ev(None, None, &[], &[443])), DeviceType::Unknown);
    }

    #[test]
    fn advertised_models_split_cast_devices() {
        let chromecast = labels(&["Chromecast", "HTTP"]);
        let tv_models = vec!["Chromecast".to_owned()];
        let tv = Evidence {
            advertised_models: &tv_models,
            ..ev(None, None, &chromecast, &[8009])
        };
        assert_eq!(classify(&tv), DeviceType::Tv);
        let speaker_models = vec!["Google Home Mini".to_owned()];
        let speaker = Evidence {
            advertised_models: &speaker_models,
            ..ev(None, None, &chromecast, &[])
        };
        assert_eq!(classify(&speaker), DeviceType::Speaker);
    }

    #[test]
    fn services_decide() {
        let hue = labels(&["Philips Hue", "HTTP"]);
        assert_eq!(classify(&ev(None, None, &hue, &[])), DeviceType::IoT);
        let smb = labels(&["SMB", "Workstation"]);
        assert_eq!(classify(&ev(None, None, &smb, &[])), DeviceType::Computer);
        let atv = labels(&["AirPlay", "Apple 设备"]);
        let atv_models = vec!["AppleTV6,2".to_owned()];
        let e = Evidence {
            advertised_models: &atv_models,
            ..ev(None, None, &atv, &[])
        };
        assert_eq!(classify(&e), DeviceType::Tv);
    }

    #[test]
    fn upnp_descriptions_decide() {
        let mut e = ev(None, None, &[], &[]);
        let types = vec!["urn:schemas-upnp-org:device:InternetGatewayDevice:1".to_owned()];
        e.upnp_types = &types;
        assert_eq!(classify(&e), DeviceType::Router);
    }

    #[test]
    fn names_and_vendors_fall_back_in_order() {
        assert_eq!(guess_from_name("Xiaomi-14-Pro"), Some(DeviceType::Phone));
        assert_eq!(guess_from_name("ABC123"), None, "a bare name says nothing");
        assert_eq!(
            guess_from_name("DESKTOP-ABC123"),
            Some(DeviceType::Computer),
            "the default Windows naming scheme"
        );
        assert_eq!(
            guess_from_name("客厅的小米电视 Pro"),
            None,
            "Chinese names are left alone"
        );
        assert_eq!(
            guess_from_name("Living Room Apple TV"),
            Some(DeviceType::Tv)
        );
        assert_eq!(guess_from_vendor("Apple"), Some(DeviceType::Phone));
        assert_eq!(guess_from_vendor("Cisco Systems"), None);
        assert_eq!(
            guess_from_vendor("TP-LINK TECHNOLOGIES CO"),
            None,
            "makes routers and plugs alike"
        );
        assert_eq!(
            guess_from_vendor("Hikvision Digital Technology"),
            Some(DeviceType::Camera)
        );
        let e = ev(Some("Intel Corporate"), Some("LAPTOP-7Q2K"), &[], &[]);
        assert_eq!(classify(&e), DeviceType::Computer);
    }

    #[test]
    fn nothing_known_is_unknown() {
        assert_eq!(classify(&Evidence::default()), DeviceType::Unknown);
    }
}
