//! Windows capability probe.
//!
//! Answers, on the real machine and without elevation, the questions the
//! feature design depends on:
//!   1. which adapters carry an IPv4 address, and what the default gateway is
//!   2. whether the neighbour (ARP) table and `SendARP` give MACs unelevated
//!   3. whether `IcmpSendEcho` works unelevated
//!   4. whether a raw ICMP socket can be opened unelevated (traceroute needs
//!      it to receive time-exceeded messages)
//!   5. WLAN scan results, the current connection, and whether saved profile
//!      keys can be read unelevated
//!
//! Run with: cargo run --example probe_win --release
//! It never prints a saved Wi-Fi key, only whether one was returned.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    unsafe { run() }
}

#[cfg(windows)]
mod probe {
    use std::ffi::c_void;
    use std::net::Ipv4Addr;
    use std::ptr::null_mut;
    use std::thread;
    use std::time::Duration;

    use windows::core::{GUID, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, HANDLE};
    use windows::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetAdaptersAddresses, GetIpForwardTable2, GetIpNetTable2, IcmpCloseHandle,
        IcmpCreateFile, IcmpSendEcho, SendARP, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, ICMP_ECHO_REPLY, IP_ADAPTER_ADDRESSES_LH, IP_OPTION_INFORMATION,
        MIB_IPFORWARD_TABLE2, MIB_IPNET_TABLE2,
    };
    use windows::Win32::NetworkManagement::WiFi::{
        dot11_BSS_type_any, WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList,
        WlanGetNetworkBssList, WlanGetProfile, WlanGetProfileList, WlanOpenHandle,
        WlanQueryInterface, DOT11_SSID, WLAN_AVAILABLE_NETWORK_LIST, WLAN_BSS_LIST,
        WLAN_INTERFACE_INFO_LIST, WLAN_PROFILE_GET_PLAINTEXT_KEY, WLAN_PROFILE_INFO_LIST,
    };
    use windows::Win32::Networking::WinSock::{
        WSASocketW, WSAStartup, AF_INET, AF_UNSPEC, IPPROTO_ICMP, SOCKADDR_IN, SOCK_RAW, WSADATA,
    };

    pub struct Adapter {
        pub name: String,
        pub mac: String,
        pub if_type: u32,
        pub ipv4: Option<(Ipv4Addr, u8)>,
    }

    pub fn mac(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    }

    /// Network-order `IPAddr` value the IP Helper API expects for `Ipv4Addr`.
    pub fn ipaddr_u32(ip: Ipv4Addr) -> u32 {
        u32::from_ne_bytes(ip.octets())
    }

    pub unsafe fn adapters() -> Vec<Adapter> {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size: u32 = 0;
        let mut err = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, None, &mut size);
        for _ in 0..3 {
            if err != ERROR_BUFFER_OVERFLOW.0 {
                break;
            }
            let mut buf = vec![0u8; size as usize + 512];
            let head = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            err = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(head), &mut size);
            if err == 0 {
                let mut out = Vec::new();
                let mut cur = head;
                while !cur.is_null() {
                    let a = &*cur;
                    let mut ipv4 = None;
                    let mut ua = a.FirstUnicastAddress;
                    while !ua.is_null() {
                        let u = &*ua;
                        let sa = u.Address;
                        if !sa.lpSockaddr.is_null() && (*sa.lpSockaddr).sa_family == AF_INET {
                            let sin = &*(sa.lpSockaddr as *const SOCKADDR_IN);
                            ipv4 = Some((
                                Ipv4Addr::from(sin.sin_addr.S_un.S_addr.to_ne_bytes()),
                                u.OnLinkPrefixLength,
                            ));
                        }
                        ua = u.Next;
                    }
                    out.push(Adapter {
                        name: a.FriendlyName.to_string().unwrap_or_default(),
                        mac: mac(&a.PhysicalAddress[..a.PhysicalAddressLength as usize]),
                        if_type: a.IfType,
                        ipv4,
                    });
                    cur = a.Next;
                }
                return out;
            }
        }
        eprintln!("GetAdaptersAddresses failed with error {err}");
        Vec::new()
    }

    /// `(interface index, next hop)` of every IPv4 default route.
    pub unsafe fn default_routes() -> Vec<Ipv4Addr> {
        let mut table: *mut MIB_IPFORWARD_TABLE2 = null_mut();
        let err = GetIpForwardTable2(AF_INET, &mut table);
        if err.is_err() || table.is_null() {
            eprintln!("GetIpForwardTable2 failed: {err:?}");
            return Vec::new();
        }
        let t = &*table;
        let rows = t.Table.as_ptr();
        let mut out = Vec::new();
        for i in 0..t.NumEntries as usize {
            let row = &*rows.add(i);
            let dest = u32::from_ne_bytes(
                row.DestinationPrefix
                    .Prefix
                    .Ipv4
                    .sin_addr
                    .S_un
                    .S_addr
                    .to_ne_bytes(),
            );
            let hop = u32::from_ne_bytes(row.NextHop.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
            if dest == 0 && hop != 0 {
                out.push(Ipv4Addr::from(hop.to_ne_bytes()));
            }
        }
        FreeMibTable(table as *const c_void);
        out
    }

    pub unsafe fn neighbor_table() {
        let mut table: *mut MIB_IPNET_TABLE2 = null_mut();
        let err = GetIpNetTable2(AF_INET, &mut table);
        if err.is_err() || table.is_null() {
            eprintln!("GetIpNetTable2 failed: {err:?}");
            return;
        }
        let t = &*table;
        let rows = t.Table.as_ptr();
        let mut shown = 0;
        let mut failed = 0;
        for i in 0..t.NumEntries as usize {
            let row = &*rows.add(i);
            let ip = Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
            let first = ip.octets()[0];
            // Skip multicast/broadcast mappings and ARP attempts that failed
            // (state 0 = unreachable, all-zero MAC).
            if (224..=255).contains(&first) {
                continue;
            }
            if row.State.0 == 0 {
                failed += 1;
                continue;
            }
            let phys = mac(&row.PhysicalAddress[..row.PhysicalAddressLength as usize]);
            println!(
                "  {ip:<15} if={} state={} mac={phys}",
                row.InterfaceIndex, row.State.0
            );
            shown += 1;
        }
        println!(
            "  total={} shown={shown} failed_arp_attempts={failed}",
            t.NumEntries
        );
        FreeMibTable(table as *const c_void);
    }

    pub unsafe fn icmp_echo(ip: Ipv4Addr, ttl: u8, timeout_ms: u32) -> (u32, u32, u8) {
        let Ok(handle) = IcmpCreateFile() else {
            return (u32::MAX, 0, 0);
        };
        let data = [0xABu8; 32];
        let opts = IP_OPTION_INFORMATION {
            Ttl: ttl,
            Tos: 0,
            Flags: 0,
            OptionsSize: 0,
            OptionsData: null_mut(),
        };
        // One reply slot is sizeof(ICMP_ECHO_REPLY) + 8 bytes of ICMP data.
        let slot = std::mem::size_of::<ICMP_ECHO_REPLY>() + 8;
        let mut buf = vec![0u8; slot * 2 + data.len()];
        let sent = std::time::Instant::now();
        let n = IcmpSendEcho(
            handle,
            ipaddr_u32(ip),
            data.as_ptr() as *const c_void,
            data.len() as u16,
            Some(&opts),
            buf.as_mut_ptr() as *mut c_void,
            buf.len() as u32,
            timeout_ms,
        );
        let elapsed = sent.elapsed().as_millis() as u32;
        let _ = IcmpCloseHandle(handle);
        if n == 0 {
            return (u32::MAX - 1, elapsed, 0);
        }
        let reply = &*(buf.as_ptr() as *const ICMP_ECHO_REPLY);
        (reply.Status, reply.RoundTripTime, reply.Options.Ttl)
    }

    pub unsafe fn send_arp(ip: Ipv4Addr) -> Result<String, u32> {
        let mut phys = [0u8; 8];
        let mut len = phys.len() as u32;
        let rc = SendARP(
            ipaddr_u32(ip),
            0,
            phys.as_mut_ptr() as *mut c_void,
            &mut len,
        );
        if rc == 0 {
            Ok(mac(&phys[..len.min(8) as usize]))
        } else {
            Err(rc)
        }
    }

    pub unsafe fn raw_icmp_socket() -> Result<usize, u32> {
        // WSASocketW needs Winsock initialised once in the process.
        let mut data: WSADATA = std::mem::zeroed();
        let rc = WSAStartup(0x0202, &mut data);
        if rc != 0 {
            return Err(rc as u32);
        }
        match WSASocketW(
            AF_INET.0 as i32,
            SOCK_RAW.0,
            IPPROTO_ICMP.0,
            None,
            0,
            0,
        ) {
            Ok(s) => Ok(s.0),
            Err(e) => Err(e.code().0 as u32),
        }
    }

    pub unsafe fn wlan_handle() -> Option<HANDLE> {
        let mut negotiated = 0u32;
        let mut handle = HANDLE::default();
        let rc = WlanOpenHandle(2, None, &mut negotiated, &mut handle);
        if rc != 0 {
            eprintln!("WlanOpenHandle failed: {rc}");
            return None;
        }
        Some(handle)
    }

    pub unsafe fn wlan_interfaces(handle: HANDLE) -> Vec<(GUID, String, i32)> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        let rc = WlanEnumInterfaces(handle, None, &mut list);
        if rc != 0 || list.is_null() {
            eprintln!("WlanEnumInterfaces failed: {rc}");
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..(*list).dwNumberOfItems as usize {
            let info = &*(*list).InterfaceInfo.as_ptr().add(i);
            out.push((
                info.InterfaceGuid,
                String::from_utf16_lossy(&info.strInterfaceDescription)
                    .trim_end_matches('\0')
                    .to_owned(),
                info.isState.0,
            ));
        }
        WlanFreeMemory(list as *const c_void);
        out
    }

    pub unsafe fn wlan_query<T>(
        handle: HANDLE,
        guid: &GUID,
        opcode: windows::Win32::NetworkManagement::WiFi::WLAN_INTF_OPCODE,
    ) -> Result<*mut T, u32> {
        let mut size = 0u32;
        let mut data: *mut c_void = null_mut();
        let rc = WlanQueryInterface(handle, guid, opcode, None, &mut size, &mut data, None);
        if rc != 0 {
            return Err(rc);
        }
        Ok(data as *mut T)
    }

    pub fn ssid(s: &DOT11_SSID) -> String {
        let len = (s.uSSIDLength as usize).min(32);
        String::from_utf8_lossy(&s.ucSSID[..len]).into_owned()
    }

    /// `ulChCenterFrequency` is in kHz; returns the IEEE channel number, 0 when
    /// the frequency does not map to one.
    pub fn channel_from_khz(khz: u32) -> u32 {
        if (2_412_000..=2_484_000).contains(&khz) {
            if khz == 2_484_000 {
                14
            } else {
                (khz - 2_407_000) / 5_000
            }
        } else if khz >= 5_000_000 {
            (khz - 5_000_000) / 5_000
        } else {
            0
        }
    }

    pub unsafe fn wlan_bss_list(
        handle: HANDLE,
        guid: &GUID,
    ) -> Result<(*mut WLAN_BSS_LIST, u32), u32> {
        let mut list: *mut WLAN_BSS_LIST = null_mut();
        let rc = WlanGetNetworkBssList(
            handle,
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
        let n = (*list).dwNumberOfItems;
        Ok((list, n))
    }

    pub unsafe fn wlan_available_networks(
        handle: HANDLE,
        guid: &GUID,
    ) -> Result<(*mut WLAN_AVAILABLE_NETWORK_LIST, u32), u32> {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
        let rc = WlanGetAvailableNetworkList(handle, guid, 0, None, &mut list);
        if rc != 0 {
            return Err(rc);
        }
        let n = (*list).dwNumberOfItems;
        Ok((list, n))
    }

    pub unsafe fn wlan_profiles(handle: HANDLE, guid: &GUID) -> Vec<String> {
        let mut list: *mut WLAN_PROFILE_INFO_LIST = null_mut();
        let rc = WlanGetProfileList(handle, guid, None, &mut list);
        if rc != 0 || list.is_null() {
            eprintln!("WlanGetProfileList failed: {rc}");
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..(*list).dwNumberOfItems as usize {
            let info = &*(*list).ProfileInfo.as_ptr().add(i);
            out.push(
                String::from_utf16_lossy(&info.strProfileName)
                    .trim_end_matches('\0')
                    .to_owned(),
            );
        }
        WlanFreeMemory(list as *const c_void);
        out
    }

    /// Returns `(error code, has_key, key_length)`. The key itself is dropped.
    pub unsafe fn wlan_profile_key(handle: HANDLE, guid: &GUID, name: &str) -> (u32, bool, usize) {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut flags: u32 = WLAN_PROFILE_GET_PLAINTEXT_KEY;
        let mut granted = 0u32;
        let mut xml = PWSTR::null();
        let rc = WlanGetProfile(
            handle,
            guid,
            PCWSTR(wide.as_ptr()),
            None,
            &mut xml,
            Some(&mut flags),
            Some(&mut granted),
        );
        if rc != 0 {
            return (rc, false, 0);
        }
        let text = xml.to_string().unwrap_or_default();
        WlanFreeMemory(xml.0 as *const c_void);
        let (has, len) = match (text.find("<keyMaterial>"), text.find("</keyMaterial>")) {
            (Some(a), Some(b)) if b > a => (true, b - (a + 13)),
            _ => (false, 0),
        };
        println!("  granted access: {granted:#x}");
        (0, has, len)
    }

    pub fn sleep(ms: u64) {
        thread::sleep(Duration::from_millis(ms));
    }
}

#[cfg(windows)]
unsafe fn run() {
    use std::ffi::c_void;
    use std::net::Ipv4Addr;

    use windows::Win32::NetworkManagement::WiFi::{
        wlan_intf_opcode_channel_number, wlan_intf_opcode_current_connection, WlanCloseHandle,
        WlanFreeMemory, WlanScan, WLAN_CONNECTION_ATTRIBUTES,
    };

    use probe::*;

    println!("== 1. adapters with an IPv4 address ==");
    let all = adapters();
    for a in &all {
        if let Some((ip, prefix)) = a.ipv4 {
            println!(
                "  {:<28} type={:<2} mac={:<17} {ip}/{prefix}",
                a.name, a.if_type, a.mac
            );
        }
    }
    println!("  all adapters: {}", all.len());
    println!(
        "  adapter types: {:?}",
        all.iter().map(|a| a.if_type).collect::<Vec<_>>()
    );

    println!("== 2. default gateway ==");
    let gateways = default_routes();
    for g in &gateways {
        println!("  gateway {g}");
    }

    println!("== 3. neighbour table (unelevated) ==");
    neighbor_table();

    println!("== 4. SendARP (unelevated) ==");
    for g in &gateways {
        match send_arp(*g) {
            Ok(m) => println!("  {g} -> {m}"),
            Err(rc) => println!("  {g} -> error {rc}"),
        }
    }

    println!("== 5. IcmpSendEcho (unelevated) ==");
    let mut targets: Vec<Ipv4Addr> = gateways.clone();
    targets.push(Ipv4Addr::new(223, 5, 5, 5));
    for t in &targets {
        let (status, rtt, ttl) = icmp_echo(*t, 64, 1500);
        println!("  {t:<15} status={status} rtt={rtt}ms ttl={ttl}");
    }

    println!("== 6. raw ICMP socket (unelevated) ==");
    match raw_icmp_socket() {
        Ok(s) => println!("  opened OK (socket {s}); traceroute can use it"),
        Err(e) => println!("  denied, WSA error {e} (10013 = WSAEACCES); fall back to tracert.exe"),
    }

    println!("== 7. WLAN ==");
    if let Some(handle) = wlan_handle() {
        for (guid, desc, state) in wlan_interfaces(handle) {
            println!("  interface {desc} state={state} (1 = connected, 4 = disconnected)");
            if let Ok(conn) = wlan_query::<WLAN_CONNECTION_ATTRIBUTES>(
                handle,
                &guid,
                wlan_intf_opcode_current_connection,
            ) {
                let c = &*conn;
                println!(
                    "    connected ssid={} bssid={} signal={} phy={} rx={} tx={} auth={} cipher={}",
                    ssid(&c.wlanAssociationAttributes.dot11Ssid),
                    mac(&c.wlanAssociationAttributes.dot11Bssid),
                    c.wlanAssociationAttributes.wlanSignalQuality,
                    c.wlanAssociationAttributes.dot11PhyType.0,
                    c.wlanAssociationAttributes.ulRxRate,
                    c.wlanAssociationAttributes.ulTxRate,
                    c.wlanSecurityAttributes.dot11AuthAlgorithm.0,
                    c.wlanSecurityAttributes.dot11CipherAlgorithm.0,
                );
                WlanFreeMemory(conn as *const c_void);
            } else {
                println!("    current connection: not available (disconnected)");
            }
            match wlan_query::<u32>(handle, &guid, wlan_intf_opcode_channel_number) {
                Ok(ch) => {
                    println!("    channel number: {}", *ch);
                    WlanFreeMemory(ch as *const c_void);
                }
                Err(rc) => println!("    channel number: error {rc}"),
            }

            let rc = WlanScan(handle, &guid, None, None, None);
            println!("    WlanScan rc={rc}");
            sleep(4000);
            match wlan_bss_list(handle, &guid) {
                Ok((list, n)) => {
                    println!("    BSS entries: {n}");
                    let entries = (*list).wlanBssEntries.as_ptr();
                    for i in 0..n.min(40) as usize {
                        let e = &*entries.add(i);
                        println!(
                            "      {:<24} bssid={} rssi={} ch={} khz={} phy={}",
                            ssid(&e.dot11Ssid),
                            mac(&e.dot11Bssid),
                            e.lRssi,
                            channel_from_khz(e.ulChCenterFrequency),
                            e.ulChCenterFrequency,
                            e.dot11BssPhyType.0,
                        );
                    }
                    WlanFreeMemory(list as *const c_void);
                }
                Err(rc) => println!("    WlanGetNetworkBssList error {rc}"),
            }
            match wlan_available_networks(handle, &guid) {
                Ok((list, n)) => {
                    println!("    available networks: {n}");
                    let nets = (*list).Network.as_ptr();
                    for i in 0..n.min(40) as usize {
                        let e = &*nets.add(i);
                        // strProfileName is only meaningful when a profile
                        // exists for the network; otherwise it is uninitialised
                        // memory, so cut at the first NUL or drop it.
                        let profile = {
                            let units: Vec<u16> = e
                                .strProfileName
                                .iter()
                                .copied()
                                .take_while(|&u| u != 0)
                                .collect();
                            String::from_utf16_lossy(&units)
                        };
                        println!(
                            "      {:<24} profile={:<16} bssids={} quality={} secured={} auth={} cipher={}",
                            ssid(&e.dot11Ssid),
                            profile,
                            e.uNumberOfBssids,
                            e.wlanSignalQuality,
                            e.bSecurityEnabled.as_bool(),
                            e.dot11DefaultAuthAlgorithm.0,
                            e.dot11DefaultCipherAlgorithm.0,
                        );
                    }
                    WlanFreeMemory(list as *const c_void);
                }
                Err(rc) => println!("    WlanGetAvailableNetworkList error {rc}"),
            }

            let profiles = wlan_profiles(handle, &guid);
            println!("    saved profiles: {profiles:?}");
            for name in &profiles {
                let (rc, has_key, len) = wlan_profile_key(handle, &guid, name);
                println!(
                    "    profile {name}: rc={rc} plaintext_key_returned={has_key} key_length={len}"
                );
            }
        }
        let _ = WlanCloseHandle(handle, None);
    }
    println!("== done ==");
}
