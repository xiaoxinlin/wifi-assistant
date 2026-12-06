//! Saved-network profiles: the XML Windows hands out, and the `WIFI:` text
//! QR codes use.

/// Facts read from a profile document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// As the document spells it: "WPA2PSK", "open", "WPA3SAE", ...
    pub auth: String,
    /// As the document spells it: "AES", "TKIP", "none", ...
    pub cipher: String,
    /// Plaintext key, when the document carries one.
    pub key: Option<String>,
    /// The network does not broadcast its name.
    pub hidden: bool,
    /// 802.1X (enterprise) network: the key is not a shared secret.
    pub enterprise: bool,
}

/// Text of the first `<name>…</name>` element, entities resolved. The
/// documents are machine-written and never nest an element inside itself, so
/// plain string search is enough.
fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim())
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Reads the facts out of the XML `WlanGetProfile` returns.
pub fn parse(xml: &str) -> Profile {
    let text = |name: &str| element(xml, name).map(unescape);
    Profile {
        auth: text("authentication").unwrap_or_default(),
        cipher: text("encryption").unwrap_or_default(),
        key: text("keyMaterial").filter(|k| !k.is_empty()),
        hidden: text("nonBroadcast").is_some_and(|v| v.eq_ignore_ascii_case("true")),
        enterprise: text("useOneX").is_some_and(|v| v.eq_ignore_ascii_case("true")),
    }
}

/// Human-readable name of an authentication method as the documents spell it.
pub fn auth_label(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let label = match lower.as_str() {
        "open" => "开放",
        "sharedkey" | "wep" => "WEP",
        "wpapsk" => "WPA-Personal",
        "wpa2psk" => "WPA2-Personal",
        "wpa3sae" => "WPA3-Personal",
        "owe" => "增强开放 (OWE)",
        "wpa" => "WPA-Enterprise",
        "wpa2" => "WPA2-Enterprise",
        "wpa3" | "wpa3ent" | "wpa3ent192" => "WPA3-Enterprise",
        "" => "未知",
        _ => raw,
    };
    label.to_owned()
}

/// Human-readable name of a cipher as the documents spell it.
pub fn cipher_label(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let label = match lower.as_str() {
        "none" => "无",
        "aes" | "ccmp" => "AES",
        "tkip" => "TKIP",
        "wep" => "WEP",
        "ccmp256" => "AES-256",
        "gcmp" => "GCMP",
        "gcmp256" => "GCMP-256",
        "" => "未知",
        _ => raw,
    };
    label.to_owned()
}

/// True for authentication methods that need a pre-shared key or passphrase.
pub fn uses_key(raw: &str) -> bool {
    matches!(
        raw.to_ascii_lowercase().as_str(),
        "wpapsk" | "wpa2psk" | "wpa3sae" | "sharedkey" | "wep"
    )
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `WIFI:` text for a QR code that joins the network (the format phone
/// cameras recognise). `None` when there is no key to put in it.
pub fn qr_payload(ssid: &str, key: Option<&str>, auth: &str, hidden: bool) -> Option<String> {
    let lower = auth.to_ascii_lowercase();
    if lower == "owe" {
        // No phone reads OWE from a QR code.
        return None;
    }
    let kind = match lower.as_str() {
        "open" => "nopass",
        "sharedkey" | "wep" => "WEP",
        _ => "WPA",
    };
    let key = match (kind, key) {
        ("nopass", _) => String::new(),
        (_, Some(key)) => key.to_owned(),
        (_, None) => return None,
    };
    let hidden = if hidden { "H:true;" } else { "" };
    Some(format!(
        "WIFI:T:{kind};S:{};P:{};{hidden};",
        escape(ssid),
        escape(&key)
    ))
}

/// Checks what joining a network takes: a name of at most 32 bytes, and
/// either no password (an open network), a WPA passphrase, or a key given
/// as 64 hex digits.
pub fn check_join(ssid: &str, password: &str) -> Result<(), String> {
    if ssid.is_empty() {
        return Err("网络名不能为空".to_owned());
    }
    if ssid.len() > 32 {
        return Err("网络名最多 32 个字节".to_owned());
    }
    if password.is_empty() {
        return Ok(());
    }
    let passphrase =
        (8..=63).contains(&password.len()) && password.bytes().all(|b| (0x20..=0x7E).contains(&b));
    let raw_key = password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit());
    if passphrase || raw_key {
        Ok(())
    } else {
        Err("密码应是 8 到 63 个字符".to_owned())
    }
}

/// `&`, `<`, `>` and the quotes, as a profile document spells them.
fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// The profile document that joins `ssid` with `password`, as the WLAN
/// service writes it when the password is typed in: WPA2 with AES, or an
/// open network when there is no password. `Err` says what is wrong with
/// the input.
pub fn join_xml(ssid: &str, password: &str, hidden: bool) -> Result<String, String> {
    check_join(ssid, password)?;
    let (auth, cipher, key) = if password.is_empty() {
        ("open", "none", String::new())
    } else {
        (
            "WPA2PSK",
            "AES",
            format!(
                "\n    <sharedKey><keyType>passPhrase</keyType><protected>false</protected>\
                 <keyMaterial>{}</keyMaterial></sharedKey>",
                xml_escape(password)
            ),
        )
    };
    let broadcast = if hidden {
        "<nonBroadcast>true</nonBroadcast>"
    } else {
        ""
    };
    let name = xml_escape(ssid);
    Ok(format!(
        "\
<?xml version=\"1.0\"?>
<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">
  <name>{name}</name>
  <SSIDConfig><SSID><name>{name}</name></SSID>{broadcast}</SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM><security>
    <authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>{key}
  </security></MSM>
</WLANProfile>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERSONAL: &str = "\
<?xml version=\"1.0\"?>
<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">
  <name>xiaonan</name>
  <SSIDConfig><SSID><name>xiaonan</name></SSID><nonBroadcast>false</nonBroadcast></SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM><security>
    <authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption>
    <sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>p&lt;w&gt;&amp;s&quot;s</keyMaterial></sharedKey>
  </security></MSM>
</WLANProfile>";

    const ENTERPRISE: &str = "\
<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">
  <name>Campus</name>
  <SSIDConfig><SSID><name>Campus</name></SSID></SSIDConfig>
  <MSM><security>
    <authEncryption><authentication>WPA2</authentication><encryption>AES</encryption><useOneX>true</useOneX></authEncryption>
  </security></MSM>
</WLANProfile>";

    const OPEN: &str = "\
<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">
  <name>Guest</name>
  <SSIDConfig><SSID><name>Guest</name><nonBroadcast>true</nonBroadcast></SSIDConfig>
  <MSM><security>
    <authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>
  </security></MSM>
</WLANProfile>";

    #[test]
    fn reads_a_personal_profile_with_its_key() {
        let p = parse(PERSONAL);
        assert_eq!(p.auth, "WPA2PSK");
        assert_eq!(p.cipher, "AES");
        assert_eq!(p.key.as_deref(), Some("p<w>&s\"s"), "entities are resolved");
        assert!(!p.hidden);
        assert!(!p.enterprise);
    }

    #[test]
    fn enterprise_profiles_have_no_key() {
        let p = parse(ENTERPRISE);
        assert!(p.enterprise);
        assert_eq!(p.key, None);
    }

    #[test]
    fn open_profiles_may_be_hidden() {
        let p = parse(OPEN);
        assert!(p.hidden);
        assert_eq!(p.key, None);
    }

    #[test]
    fn labels_follow_the_document_spelling() {
        assert_eq!(auth_label("WPA2PSK"), "WPA2-Personal");
        assert_eq!(auth_label("WPA3SAE"), "WPA3-Personal");
        assert_eq!(auth_label("open"), "开放");
        assert_eq!(auth_label("WPA2"), "WPA2-Enterprise");
        assert_eq!(auth_label(""), "未知");
        assert_eq!(auth_label("WEIRD"), "WEIRD");
        assert_eq!(cipher_label("AES"), "AES");
        assert_eq!(cipher_label("none"), "无");
        assert_eq!(cipher_label("TKIP"), "TKIP");
        assert!(uses_key("wpa2psk"));
        assert!(!uses_key("open"));
        assert!(!uses_key("wpa2"));
    }

    #[test]
    fn qr_text_escapes_special_characters() {
        assert_eq!(
            qr_payload("my:ssid;1", Some(r#"p\ass;word"#), "WPA2PSK", false).unwrap(),
            r#"WIFI:T:WPA;S:my\:ssid\;1;P:p\\ass\;word;;"#,
            "the format ends with a trailing ;"
        );
        assert_eq!(
            qr_payload("Guest", None, "open", true).unwrap(),
            "WIFI:T:nopass;S:Guest;P:;H:true;;"
        );
        assert_eq!(qr_payload("x", None, "WPA2PSK", false), None);
        assert_eq!(
            qr_payload("old", Some("12345"), "sharedKey", false).unwrap(),
            "WIFI:T:WEP;S:old;P:12345;;"
        );
    }

    #[test]
    fn a_joined_network_is_written_like_a_typed_in_one() {
        let xml = join_xml("Guest", "", false).unwrap();
        let open = parse(&xml);
        assert_eq!((open.auth.as_str(), open.cipher.as_str()), ("open", "none"));
        assert!(open.key.is_none() && !open.hidden && !open.enterprise);
        assert!(xml.contains("<name>Guest</name>"));

        let xml = join_xml("a&b <c>", "p<w>&s\"s", true).unwrap();
        let secured = parse(&xml);
        assert_eq!(secured.key.as_deref(), Some(r#"p<w>&s"s"#));
        assert_eq!(secured.auth, "WPA2PSK");
        assert!(secured.hidden);
        assert_eq!(element(&xml, "name"), Some("a&amp;b &lt;c&gt;"));
    }

    #[test]
    fn what_cannot_be_joined_says_why() {
        assert!(join_xml("", "password", false)
            .unwrap_err()
            .contains("网络名"));
        assert!(join_xml(&"n".repeat(33), "", false).is_err());
        assert!(join_xml("n".repeat(32).as_str(), "", false).is_ok());
        let short = join_xml("Guest", "short", false).unwrap_err();
        assert!(short.contains("8 到 63"), "{short}");
        assert!(join_xml("Guest", "密 码 1234", false).is_err(), "not ASCII");
        assert!(join_xml("Guest", &"g".repeat(64), false).is_err());
        assert!(
            join_xml("Guest", &"f".repeat(64), false).is_ok(),
            "a raw key"
        );
    }
}
