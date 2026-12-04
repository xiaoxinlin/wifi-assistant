//! mDNS / DNS-SD browsing through the `mdns-sd` crate. The crate runs its own
//! thread; the browsing loop below is blocking and is meant for
//! `spawn_blocking`.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use mdns_sd::{Receiver, ServiceDaemon, ServiceEvent};

/// A service type worth browsing for and the label it earns on a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownService {
    pub ty: &'static str,
    pub label: &'static str,
}

pub const SERVICES: &[KnownService] = &[
    KnownService {
        ty: "_googlecast._tcp",
        label: "Chromecast",
    },
    KnownService {
        ty: "_airplay._tcp",
        label: "AirPlay",
    },
    KnownService {
        ty: "_raop._tcp",
        label: "AirPlay",
    },
    KnownService {
        ty: "_companion-link._tcp",
        label: "Apple 设备",
    },
    KnownService {
        ty: "_androidtvremote2._tcp",
        label: "Android TV",
    },
    KnownService {
        ty: "_lgwebostv._tcp",
        label: "webOS TV",
    },
    KnownService {
        ty: "_spotify-connect._tcp",
        label: "Spotify Connect",
    },
    KnownService {
        ty: "_sonos._tcp",
        label: "Sonos",
    },
    KnownService {
        ty: "_openhome._tcp",
        label: "OpenHome",
    },
    KnownService {
        ty: "_ipp._tcp",
        label: "IPP 打印",
    },
    KnownService {
        ty: "_ipps._tcp",
        label: "IPP 打印",
    },
    KnownService {
        ty: "_printer._tcp",
        label: "打印机",
    },
    KnownService {
        ty: "_pdl-datastream._tcp",
        label: "打印机",
    },
    KnownService {
        ty: "_scanner._tcp",
        label: "扫描仪",
    },
    KnownService {
        ty: "_uscan._tcp",
        label: "扫描仪",
    },
    KnownService {
        ty: "_smb._tcp",
        label: "SMB",
    },
    KnownService {
        ty: "_cifs._tcp",
        label: "SMB",
    },
    KnownService {
        ty: "_afpovertcp._tcp",
        label: "AFP",
    },
    KnownService {
        ty: "_adisk._tcp",
        label: "AFP",
    },
    KnownService {
        ty: "_nfs._tcp",
        label: "NFS",
    },
    KnownService {
        ty: "_ssh._tcp",
        label: "SSH",
    },
    KnownService {
        ty: "_sftp-ssh._tcp",
        label: "SFTP",
    },
    KnownService {
        ty: "_workstation._tcp",
        label: "Workstation",
    },
    KnownService {
        ty: "_rdp._tcp",
        label: "远程桌面",
    },
    KnownService {
        ty: "_rfb._tcp",
        label: "VNC",
    },
    KnownService {
        ty: "_vnc._tcp",
        label: "VNC",
    },
    KnownService {
        ty: "_adb._tcp",
        label: "ADB",
    },
    KnownService {
        ty: "_adb-tls-connect._tcp",
        label: "ADB",
    },
    KnownService {
        ty: "_http._tcp",
        label: "HTTP",
    },
    KnownService {
        ty: "_https._tcp",
        label: "HTTPS",
    },
    KnownService {
        ty: "_webdav._tcp",
        label: "WebDAV",
    },
    KnownService {
        ty: "_hap._tcp",
        label: "HomeKit",
    },
    KnownService {
        ty: "_matter._tcp",
        label: "Matter",
    },
    KnownService {
        ty: "_matterc._udp",
        label: "Matter",
    },
    KnownService {
        ty: "_hue._tcp",
        label: "Philips Hue",
    },
    KnownService {
        ty: "_smartthings._tcp",
        label: "SmartThings",
    },
    KnownService {
        ty: "_homebridge._tcp",
        label: "HomeBridge",
    },
    KnownService {
        ty: "_mqtt._tcp",
        label: "MQTT",
    },
    KnownService {
        ty: "_daap._tcp",
        label: "iTunes 共享",
    },
    KnownService {
        ty: "_touch-able._tcp",
        label: "iOS 远程",
    },
    KnownService {
        ty: "_sleep-proxy._udp",
        label: "Apple 休眠代理",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsHit {
    pub ip: Ipv4Addr,
    pub label: &'static str,
    pub service_type: &'static str,
    /// Instance name, often the friendly device name ("客厅的电视").
    pub instance: String,
    /// Advertised host name without the `.local.` suffix.
    pub host: String,
    pub port: u16,
    pub txt: HashMap<String, String>,
}

pub fn strip_local(host: &str) -> String {
    let host = host.trim_end_matches('.');
    host.strip_suffix(".local").unwrap_or(host).to_owned()
}

/// Browses every service in [`SERVICES`] for `duration_ms` and returns the
/// resolved IPv4 instances.
pub fn discover_blocking(duration_ms: u64) -> Vec<MdnsHit> {
    let Ok(daemon) = ServiceDaemon::new() else {
        return Vec::new();
    };
    let deadline = Instant::now() + Duration::from_millis(duration_ms);
    let mut receivers: Vec<(&'static KnownService, String, Receiver<ServiceEvent>)> = Vec::new();
    for service in SERVICES {
        let full = format!("{}.local.", service.ty);
        if let Ok(rx) = daemon.browse(&full) {
            receivers.push((service, full, rx));
        }
    }
    let mut hits = Vec::new();
    let started = Instant::now();
    let mut last_hit = started;
    // Give responders time to wake up, then stop once the answers dry up.
    const MIN_WINDOW: Duration = Duration::from_millis(1500);
    const QUIESCE: Duration = Duration::from_millis(800);
    while Instant::now() < deadline {
        let mut got_any = false;
        for (service, _, rx) in &receivers {
            while let Ok(event) = rx.try_recv() {
                got_any = true;
                let ServiceEvent::ServiceResolved(svc) = event else {
                    continue;
                };
                for addr in &svc.addresses {
                    let IpAddr::V4(ip) = addr.to_ip_addr() else {
                        continue;
                    };
                    hits.push(MdnsHit {
                        ip,
                        label: service.label,
                        service_type: service.ty,
                        instance: mdns_sd::instance_name_unescaped(&svc.fullname),
                        host: strip_local(&svc.host),
                        port: svc.port,
                        txt: svc
                            .txt_properties
                            .iter()
                            .map(|p| (p.key().to_owned(), p.val_str().to_owned()))
                            .collect(),
                    });
                }
            }
        }
        let now = Instant::now();
        if got_any {
            last_hit = now;
        } else if now - started >= MIN_WINDOW && now - last_hit >= QUIESCE {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    for (_, full, _) in &receivers {
        let _ = daemon.stop_browse(full);
    }
    let _ = daemon.shutdown();
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_names_lose_the_mdns_suffix() {
        assert_eq!(strip_local("Android-abc123.local."), "Android-abc123");
        assert_eq!(strip_local("host.local"), "host");
        assert_eq!(strip_local("plain."), "plain");
    }

    #[test]
    fn service_labels_are_unique_enough_to_display() {
        let mut tys: Vec<&str> = SERVICES.iter().map(|s| s.ty).collect();
        tys.sort_unstable();
        let before = tys.len();
        tys.dedup();
        assert_eq!(before, tys.len(), "duplicate service type");
    }
}
