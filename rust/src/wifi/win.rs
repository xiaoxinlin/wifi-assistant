//! Wi-Fi through the Native Wi-Fi API (wlanapi). Every call here works
//! without elevation, including reading the plaintext key of a saved
//! profile.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_any, dot11_phy_type_eht, dot11_phy_type_erp, dot11_phy_type_he,
    dot11_phy_type_hrdsss, dot11_phy_type_ht, dot11_phy_type_ofdm, dot11_phy_type_vht,
    wlan_connection_mode_profile, wlan_interface_state_connected, wlan_intf_opcode_channel_number,
    wlan_intf_opcode_current_connection, WlanCloseHandle, WlanConnect, WlanDeleteProfile,
    WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanGetNetworkBssList,
    WlanGetProfile, WlanGetProfileList, WlanOpenHandle, WlanQueryInterface, WlanScan,
    WlanSetProfile, DOT11_AUTH_ALGORITHM, DOT11_AUTH_ALGO_80211_OPEN,
    DOT11_AUTH_ALGO_80211_SHARED_KEY, DOT11_AUTH_ALGO_OWE, DOT11_AUTH_ALGO_RSNA,
    DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3, DOT11_AUTH_ALGO_WPA3_ENT,
    DOT11_AUTH_ALGO_WPA3_ENT_192, DOT11_AUTH_ALGO_WPA3_SAE, DOT11_AUTH_ALGO_WPA_PSK,
    DOT11_CIPHER_ALGORITHM, DOT11_CIPHER_ALGO_CCMP, DOT11_CIPHER_ALGO_CCMP_256,
    DOT11_CIPHER_ALGO_GCMP, DOT11_CIPHER_ALGO_GCMP_256, DOT11_CIPHER_ALGO_NONE,
    DOT11_CIPHER_ALGO_TKIP, DOT11_CIPHER_ALGO_WEP, DOT11_CIPHER_ALGO_WEP104,
    DOT11_CIPHER_ALGO_WEP40, DOT11_PHY_TYPE, DOT11_SSID, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_BSS_LIST, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE,
    WLAN_PROFILE_GET_PLAINTEXT_KEY, WLAN_PROFILE_INFO_LIST, WLAN_PROFILE_USER,
};

use crate::api::model::{SavedProfile, ScanResult, SignalSample, WifiConnection, WlanNetwork};
use crate::lan::now_ms;
use crate::sys::format_mac;

use super::{channels, profile};

/// An access point as the BSS list reports it.
struct RawBss {
    ssid: String,
    bssid: [u8; 6],
    rssi: i32,
    quality: u32,
    freq_khz: u32,
    phy: DOT11_PHY_TYPE,
}

/// What the available-network list knows about one SSID.
struct NetInfo {
    auth: &'static str,
    cipher: &'static str,
    secured: bool,
    has_profile: bool,
}

/// Why a WLAN call failed, in words.
fn wlan_error(rc: u32) -> String {
    match rc {
        5 => "系统拒绝了访问".to_owned(),
        1062 => "WLAN AutoConfig 服务没有运行".to_owned(),
        1168 => "没有找到无线网络".to_owned(),
        other => format!("WLAN 调用失败（错误 {other}）"),
    }
}

fn ssid(s: &DOT11_SSID) -> String {
    let len = (s.uSSIDLength as usize).min(32);
    String::from_utf8_lossy(&s.ucSSID[..len]).into_owned()
}

/// A NUL-terminated UTF-16 buffer, cut at the first NUL (buffers the API
/// leaves unwritten contain garbage after it).
fn wide(units: &[u16]) -> String {
    let taken: Vec<u16> = units.iter().copied().take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&taken)
}

fn phy_label(phy: DOT11_PHY_TYPE) -> &'static str {
    let v = phy.0;
    if v == dot11_phy_type_ofdm.0 {
        "a"
    } else if v == dot11_phy_type_hrdsss.0 {
        "b"
    } else if v == dot11_phy_type_erp.0 {
        "g"
    } else if v == dot11_phy_type_ht.0 {
        "n"
    } else if v == dot11_phy_type_vht.0 {
        "ac"
    } else if v == dot11_phy_type_he.0 {
        "ax"
    } else if v == dot11_phy_type_eht.0 {
        "be"
    } else {
        ""
    }
}

/// Authentication method in the spelling of profile documents.
fn auth_raw(auth: DOT11_AUTH_ALGORITHM) -> &'static str {
    let v = auth.0;
    if v == DOT11_AUTH_ALGO_80211_OPEN.0 {
        "open"
    } else if v == DOT11_AUTH_ALGO_80211_SHARED_KEY.0 {
        "sharedKey"
    } else if v == DOT11_AUTH_ALGO_WPA_PSK.0 {
        "WPAPSK"
    } else if v == DOT11_AUTH_ALGO_WPA.0 {
        "WPA"
    } else if v == DOT11_AUTH_ALGO_RSNA_PSK.0 {
        "WPA2PSK"
    } else if v == DOT11_AUTH_ALGO_RSNA.0 {
        "WPA2"
    } else if v == DOT11_AUTH_ALGO_WPA3_SAE.0 || v == DOT11_AUTH_ALGO_WPA3.0 {
        "WPA3SAE"
    } else if v == DOT11_AUTH_ALGO_OWE.0 {
        "owe"
    } else if v == DOT11_AUTH_ALGO_WPA3_ENT.0 || v == DOT11_AUTH_ALGO_WPA3_ENT_192.0 {
        "WPA3"
    } else {
        "unknown"
    }
}

/// Cipher in the spelling of profile documents.
fn cipher_raw(cipher: DOT11_CIPHER_ALGORITHM) -> &'static str {
    let v = cipher.0;
    if v == DOT11_CIPHER_ALGO_NONE.0 {
        "none"
    } else if v == DOT11_CIPHER_ALGO_WEP.0
        || v == DOT11_CIPHER_ALGO_WEP40.0
        || v == DOT11_CIPHER_ALGO_WEP104.0
    {
        "WEP"
    } else if v == DOT11_CIPHER_ALGO_TKIP.0 {
        "TKIP"
    } else if v == DOT11_CIPHER_ALGO_CCMP.0 {
        "AES"
    } else if v == DOT11_CIPHER_ALGO_CCMP_256.0 {
        "CCMP256"
    } else if v == DOT11_CIPHER_ALGO_GCMP.0 {
        "GCMP"
    } else if v == DOT11_CIPHER_ALGO_GCMP_256.0 {
        "GCMP256"
    } else {
        "unknown"
    }
}

/// A handle to the WLAN service. It closes on drop; whatever the service
/// hands back through it is freed by the code that asked for it.
struct Wlan(HANDLE);

impl Wlan {
    fn open() -> Result<Self, String> {
        // SAFETY: plain out-parameters.
        unsafe {
            let mut negotiated = 0u32;
            let mut handle = HANDLE::default();
            let rc = WlanOpenHandle(2, None, &mut negotiated, &mut handle);
            if rc != 0 {
                return Err(wlan_error(rc));
            }
            Ok(Self(handle))
        }
    }

    /// Every wireless adapter: (GUID, description, state).
    fn interfaces(&self) -> Result<Vec<(GUID, String, u32)>, String> {
        // SAFETY: the list is owned by the service and freed below.
        unsafe {
            let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
            let rc = WlanEnumInterfaces(self.0, None, &mut list);
            if rc != 0 || list.is_null() {
                return Err(wlan_error(rc));
            }
            let l = &*list;
            let out = (0..l.dwNumberOfItems as usize)
                .map(|i| {
                    let info = &*l.InterfaceInfo.as_ptr().add(i);
                    (
                        info.InterfaceGuid,
                        wide(&info.strInterfaceDescription),
                        info.isState.0 as u32,
                    )
                })
                .collect();
            WlanFreeMemory(list as *const c_void);
            Ok(out)
        }
    }

    /// The adapter to ask: the connected one, else the first.
    fn adapter(&self) -> Result<(GUID, String), String> {
        let interfaces = self.interfaces()?;
        interfaces
            .iter()
            .find(|(_, _, state)| *state == wlan_interface_state_connected.0 as u32)
            .or_else(|| interfaces.first())
            .map(|(guid, name, _)| (*guid, name.clone()))
            .ok_or_else(|| "这台电脑没有无线网卡".to_owned())
    }

    /// SAFETY: the caller frees the returned memory.
    unsafe fn query<T>(&self, guid: &GUID, opcode: WLAN_INTF_OPCODE) -> Result<*mut T, u32> {
        let mut size = 0u32;
        let mut data: *mut c_void = null_mut();
        let rc = WlanQueryInterface(self.0, guid, opcode, None, &mut size, &mut data, None);
        if rc != 0 {
            return Err(rc);
        }
        Ok(data as *mut T)
    }

    unsafe fn channel(&self, guid: &GUID) -> u32 {
        match self.query::<u32>(guid, wlan_intf_opcode_channel_number) {
            Ok(value) => {
                let channel = *value;
                WlanFreeMemory(value as *const c_void);
                channel
            }
            Err(_) => 0,
        }
    }

    unsafe fn bss_raw(&self, guid: &GUID) -> Result<Vec<RawBss>, u32> {
        let mut list: *mut WLAN_BSS_LIST = null_mut();
        let rc = WlanGetNetworkBssList(
            self.0,
            guid,
            None,
            dot11_BSS_type_any,
            false,
            None,
            &mut list,
        );
        if rc != 0 {
            return Err(rc);
        }
        let l = &*list;
        let base = l.wlanBssEntries.as_ptr();
        let out = (0..l.dwNumberOfItems as usize)
            .map(|i| {
                let e = &*base.add(i);
                RawBss {
                    ssid: ssid(&e.dot11Ssid),
                    bssid: e.dot11Bssid,
                    rssi: e.lRssi,
                    quality: e.uLinkQuality,
                    freq_khz: e.ulChCenterFrequency,
                    phy: e.dot11BssPhyType,
                }
            })
            .collect();
        WlanFreeMemory(list as *const c_void);
        Ok(out)
    }

    /// The facts a scan summary adds per SSID: security and whether a
    /// profile exists.
    unsafe fn available(&self, guid: &GUID) -> HashMap<String, NetInfo> {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
        let rc = WlanGetAvailableNetworkList(self.0, guid, 0, None, &mut list);
        if rc != 0 || list.is_null() {
            return HashMap::new();
        }
        let l = &*list;
        let nets = l.Network.as_ptr();
        let map = (0..l.dwNumberOfItems as usize)
            .map(|i| {
                let n = &*nets.add(i);
                (
                    ssid(&n.dot11Ssid),
                    NetInfo {
                        auth: auth_raw(n.dot11DefaultAuthAlgorithm),
                        cipher: cipher_raw(n.dot11DefaultCipherAlgorithm),
                        secured: n.bSecurityEnabled.as_bool(),
                        has_profile: n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0,
                    },
                )
            })
            .collect();
        WlanFreeMemory(list as *const c_void);
        map
    }

    unsafe fn profile_names(&self, guid: &GUID) -> Vec<String> {
        let mut list: *mut WLAN_PROFILE_INFO_LIST = null_mut();
        let rc = WlanGetProfileList(self.0, guid, None, &mut list);
        if rc != 0 || list.is_null() {
            return Vec::new();
        }
        let l = &*list;
        let names = (0..l.dwNumberOfItems as usize)
            .map(|i| wide(&(*l.ProfileInfo.as_ptr().add(i)).strProfileName))
            .collect();
        WlanFreeMemory(list as *const c_void);
        names
    }

    /// The XML document of one profile, with the key in plaintext.
    unsafe fn profile_xml(&self, guid: &GUID, name: &str) -> Option<String> {
        let wide_name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut flags: u32 = WLAN_PROFILE_GET_PLAINTEXT_KEY;
        let mut granted = 0u32;
        let mut xml = PWSTR::null();
        let rc = WlanGetProfile(
            self.0,
            guid,
            PCWSTR(wide_name.as_ptr()),
            None,
            &mut xml,
            Some(&mut flags),
            Some(&mut granted),
        );
        if rc != 0 {
            return None;
        }
        let text = xml.to_string().unwrap_or_default();
        if !xml.is_null() {
            WlanFreeMemory(xml.0 as *const c_void);
        }
        Some(text)
    }

    /// The network the adapter is on; `None` while it is on none.
    unsafe fn current_ssid(&self, guid: &GUID) -> Option<String> {
        let attrs: *mut WLAN_CONNECTION_ATTRIBUTES =
            self.query(guid, wlan_intf_opcode_current_connection).ok()?;
        let c = &*attrs;
        let on = c.isState.0 == wlan_interface_state_connected.0;
        let name = on.then(|| ssid(&c.wlanAssociationAttributes.dot11Ssid));
        WlanFreeMemory(attrs as *const c_void);
        name
    }

    /// Saves `xml` as a profile, over one of the same name. A standard user
    /// may be refused a profile for every account, and then keeps it to
    /// their own.
    unsafe fn save_profile(&self, guid: &GUID, xml: &str) -> Result<(), String> {
        let units: Vec<u16> = xml.encode_utf16().chain(std::iter::once(0)).collect();
        let mut reason = 0u32;
        let mut rc = WlanSetProfile(
            self.0,
            guid,
            0,
            PCWSTR(units.as_ptr()),
            PCWSTR::null(),
            true,
            None,
            &mut reason,
        );
        if rc == ERROR_ACCESS_DENIED.0 {
            reason = 0;
            rc = WlanSetProfile(
                self.0,
                guid,
                WLAN_PROFILE_USER,
                PCWSTR(units.as_ptr()),
                PCWSTR::null(),
                true,
                None,
                &mut reason,
            );
        }
        if rc == 0 {
            Ok(())
        } else if reason != 0 {
            Err(format!("系统不接受这份网络配置（原因 {reason:#x}）"))
        } else {
            Err(wlan_error(rc))
        }
    }

    /// Asks the service to join the network of the profile called `name`.
    unsafe fn connect(&self, guid: &GUID, name: &str) -> Result<(), String> {
        let units: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let parameters = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(units.as_ptr()),
            pDot11Ssid: null_mut(),
            pDesiredBssidList: null_mut(),
            dot11BssType: dot11_BSS_type_any,
            dwFlags: 0,
        };
        let rc = WlanConnect(self.0, guid, &parameters, None);
        if rc == 0 {
            Ok(())
        } else {
            Err(wlan_error(rc))
        }
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            let _ = WlanCloseHandle(self.0, None);
        }
    }
}

pub fn connection() -> Result<WifiConnection, String> {
    let wlan = Wlan::open()?;
    let (guid, name) = wlan.adapter()?;
    // SAFETY: every pointer below is checked and freed.
    unsafe {
        let attrs: *mut WLAN_CONNECTION_ATTRIBUTES = wlan
            .query(&guid, wlan_intf_opcode_current_connection)
            .map_err(|_| "Wi-Fi 没有连接到网络".to_owned())?;
        let c = &*attrs;
        let assoc = &c.wlanAssociationAttributes;
        let sec = &c.wlanSecurityAttributes;
        let channel = wlan.channel(&guid);
        let (bssid, ssid, profile_name) = (
            assoc.dot11Bssid,
            ssid(&assoc.dot11Ssid),
            wide(&c.strProfileName),
        );
        let mut conn = WifiConnection {
            interface_name: name,
            ssid,
            bssid: format_mac(&bssid),
            signal: assoc.wlanSignalQuality,
            rssi: channels::rssi_from_quality(assoc.wlanSignalQuality),
            channel,
            frequency_khz: channels::channel_to_khz(
                if channel <= 14 { "2.4G" } else { "5G" },
                channel,
            ),
            band: if channel <= 14 { "2.4G" } else { "5G" }.to_owned(),
            phy: phy_label(assoc.dot11PhyType).to_owned(),
            rx_rate_kbps: assoc.ulRxRate,
            tx_rate_kbps: assoc.ulTxRate,
            auth: profile::auth_label(auth_raw(sec.dot11AuthAlgorithm)),
            cipher: profile::cipher_label(cipher_raw(sec.dot11CipherAlgorithm)),
            profile: profile_name,
        };
        WlanFreeMemory(attrs as *const c_void);
        // The BSS list knows the real strength and centre frequency.
        if let Ok(raw) = wlan.bss_raw(&guid) {
            if let Some(e) = raw.into_iter().find(|e| e.bssid == bssid) {
                conn.rssi = e.rssi;
                conn.frequency_khz = e.freq_khz;
                let band = channels::band_of_khz(e.freq_khz);
                if !band.is_empty() {
                    conn.band = band.to_owned();
                }
            }
        }
        Ok(conn)
    }
}

pub fn sample() -> SignalSample {
    let now = now_ms();
    let disconnected = SignalSample {
        at_ms: now,
        connected: false,
        signal: 0,
        rssi: 0,
        rx_rate_kbps: 0,
        tx_rate_kbps: 0,
    };
    let Ok(wlan) = Wlan::open() else {
        return disconnected;
    };
    let Ok((guid, _)) = wlan.adapter() else {
        return disconnected;
    };
    // SAFETY: the attributes are read, then freed.
    unsafe {
        match wlan.query::<WLAN_CONNECTION_ATTRIBUTES>(&guid, wlan_intf_opcode_current_connection) {
            Ok(attrs) => {
                let assoc = &(*attrs).wlanAssociationAttributes;
                let sample = SignalSample {
                    at_ms: now,
                    connected: true,
                    signal: assoc.wlanSignalQuality,
                    rssi: channels::rssi_from_quality(assoc.wlanSignalQuality),
                    rx_rate_kbps: assoc.ulRxRate,
                    tx_rate_kbps: assoc.ulTxRate,
                };
                WlanFreeMemory(attrs as *const c_void);
                sample
            }
            Err(_) => disconnected,
        }
    }
}

pub fn scan() -> Result<ScanResult, String> {
    let started = Instant::now();
    let wlan = Wlan::open()?;
    let (guid, _) = wlan.adapter()?;
    // SAFETY: scan results are copied out and freed by the helpers.
    unsafe {
        let rc = WlanScan(wlan.0, &guid, None, None, None);
        if rc != 0 {
            return Err(wlan_error(rc));
        }
        // Sweeping both bands takes a few seconds: wait until the list stops
        // growing, within a fixed budget.
        thread::sleep(Duration::from_millis(1500));
        let mut last = wlan.bss_raw(&guid).map_or(0, |v| v.len());
        for _ in 0..6 {
            thread::sleep(Duration::from_millis(500));
            let count = wlan.bss_raw(&guid).map_or(0, |v| v.len());
            if count == last {
                break;
            }
            last = count;
        }
        let raw = wlan.bss_raw(&guid).map_err(wlan_error)?;
        let info = wlan.available(&guid);
        let mut networks: Vec<WlanNetwork> = raw
            .into_iter()
            .map(|e| {
                let known = info.get(&e.ssid);
                WlanNetwork {
                    ssid: e.ssid,
                    bssid: format_mac(&e.bssid),
                    signal: if e.quality > 0 {
                        e.quality.min(100)
                    } else {
                        channels::quality_from_rssi(e.rssi)
                    },
                    rssi: e.rssi,
                    channel: channels::channel_from_khz(e.freq_khz),
                    frequency_khz: e.freq_khz,
                    band: channels::band_of_khz(e.freq_khz).to_owned(),
                    phy: phy_label(e.phy).to_owned(),
                    auth: known.map_or_else(String::new, |k| profile::auth_label(k.auth)),
                    cipher: known.map_or_else(String::new, |k| profile::cipher_label(k.cipher)),
                    secured: known.is_none_or(|k| k.secured),
                    has_profile: known.is_some_and(|k| k.has_profile),
                }
            })
            .collect();
        networks.sort_by(|a, b| {
            b.signal
                .cmp(&a.signal)
                .then(a.channel.cmp(&b.channel))
                .then(a.bssid.cmp(&b.bssid))
        });
        let plans = channels::plan(&networks);
        Ok(ScanResult {
            networks,
            plans,
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        })
    }
}

pub fn saved_profiles() -> Result<Vec<SavedProfile>, String> {
    let wlan = Wlan::open()?;
    let mut out = Vec::new();
    for (guid, _, _) in wlan.interfaces()? {
        // SAFETY: each document is copied into a String and freed.
        for ssid in unsafe { wlan.profile_names(&guid) } {
            let Some(xml) = (unsafe { wlan.profile_xml(&guid, &ssid) }) else {
                continue;
            };
            let p = profile::parse(&xml);
            let shareable = !p.enterprise;
            let qr = if shareable {
                profile::qr_payload(&ssid, p.key.as_deref(), &p.auth, p.hidden)
            } else {
                None
            };
            out.push(SavedProfile {
                ssid,
                auth: profile::auth_label(&p.auth),
                cipher: profile::cipher_label(&p.cipher),
                open: p.auth.eq_ignore_ascii_case("open"),
                hidden: p.hidden,
                key: if shareable { p.key } else { None },
                qr_payload: qr,
            });
        }
    }
    Ok(out)
}

/// Joins `ssid`: saves a profile with the key, unless the system already
/// keeps one that says the same, then connects. Returns once the adapter is
/// on the network, or says why not. Blocking: the service takes a few
/// seconds.
pub fn join(ssid: &str, password: &str, hidden: bool) -> Result<(), String> {
    let xml = profile::join_xml(ssid, password, hidden)?;
    let wlan = Wlan::open()?;
    let (guid, _) = wlan.adapter()?;
    // SAFETY: the calls only use what lives as long as this function.
    unsafe {
        // A saved profile with this key knows better than the document
        // written here: it may say WPA3 where this one would say WPA2.
        let saved = wlan.profile_xml(&guid, ssid);
        let kept = saved.is_some_and(|saved| says_the_same(&saved, password));
        if !kept {
            wlan.save_profile(&guid, &xml)?;
        }
        if wlan.current_ssid(&guid).as_deref() != Some(ssid) {
            wlan.connect(&guid, ssid)?;
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if wlan.current_ssid(&guid).as_deref() == Some(ssid) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(400));
        }
    }
    Err("20 秒内没有连上：请确认密码正确、信号可用".to_owned())
}

/// Whether the saved profile document joins the network with this password.
fn says_the_same(saved: &str, password: &str) -> bool {
    let p = profile::parse(saved);
    match p.key {
        // Open on both sides.
        None => password.is_empty(),
        Some(key) => key == password,
    }
}

/// Makes the system forget `ssid`. `Err` when there was nothing to forget.
pub fn forget(ssid: &str) -> Result<(), String> {
    let wlan = Wlan::open()?;
    let (guid, _) = wlan.adapter()?;
    let units: Vec<u16> = ssid.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: plain out-parameters.
    unsafe {
        let rc = WlanDeleteProfile(wlan.0, &guid, PCWSTR(units.as_ptr()), None);
        if rc == 0 {
            Ok(())
        } else {
            Err(wlan_error(rc))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::says_the_same;

    #[test]
    fn a_saved_profile_is_kept_only_when_it_says_the_same() {
        let saved = |auth: &str, key: &str| {
            format!(
                "<authEncryption><authentication>{auth}</authentication><useOneX>false</useOneX></authEncryption>\
                 <sharedKey><keyMaterial>{key}</keyMaterial></sharedKey>"
            )
        };
        assert!(says_the_same(&saved("WPA2PSK", "secret12"), "secret12"));
        assert!(!says_the_same(&saved("WPA2PSK", "secret12"), "other-key"));
        assert!(!says_the_same(&saved("WPA2PSK", "secret12"), ""));
        // An open network has no key to compare.
        let open = "<authentication>open</authentication><encryption>none</encryption>";
        assert!(says_the_same(open, ""));
        assert!(!says_the_same(open, "secret12"));
    }
}
