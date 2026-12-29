use std::collections::HashSet;
use std::net::{IpAddr, UdpSocket};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::{Deserialize, Serialize};

use crate::error::Result;

pub const MDNS_SERVICE_TYPE: &str = "_didalike._tcp.local.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredHost {
    pub instance_name: String,
    pub host_device_id: String,
    pub host_name: String,
    pub addresses: Vec<String>,
    pub port: u16,
}

pub fn mdns_disabled_by_env() -> bool {
    std::env::var("DIDA_DISABLE_MDNS")
        .ok()
        .map(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
        .unwrap_or(false)
}

pub fn local_ipv4_addresses() -> Vec<String> {
    let mut addrs = Vec::new();
    for probe in ["8.8.8.8:80", "223.5.5.5:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(probe).is_ok() {
                if let Ok(local) = sock.local_addr() {
                    if let IpAddr::V4(v4) = local.ip() {
                        if !v4.is_loopback() && !v4.is_unspecified() {
                            let s = v4.to_string();
                            if !addrs.contains(&s) {
                                addrs.push(s);
                            }
                        }
                    }
                }
            }
        }
    }
    if addrs.is_empty() {
        addrs.push("127.0.0.1".to_string());
    }
    addrs
}

pub struct MdnsAdvertiser {
    daemon: Option<ServiceDaemon>,
    fullname: Option<String>,
    active: bool,
}

impl MdnsAdvertiser {
    pub fn start(
        host_device_id: &str,
        host_name: &str,
        port: u16,
        addresses: &[String],
    ) -> Self {
        if mdns_disabled_by_env() {
            return Self::inactive();
        }

        let daemon = match ServiceDaemon::new() {
            Ok(d) => d,
            Err(e) => {
                eprintln!("[dida-sync] mDNS daemon unavailable: {e}");
                return Self::inactive();
            }
        };

        let short_id = sanitize_dns_label(host_device_id, 24);
        let instance_name = if short_id.is_empty() {
            "didalike-host".to_string()
        } else {
            format!("didalike-{short_id}")
        };
        let dns_host = format!("{instance_name}.local.");
        let ip_list = if addresses.is_empty() {
            "127.0.0.1".to_string()
        } else {
            addresses.join(",")
        };
        let props = [
            ("v", "1"),
            ("device_id", host_device_id),
            ("name", host_name),
        ];

        let info = match ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            &instance_name,
            &dns_host,
            ip_list.as_str(),
            port,
            &props[..],
        ) {
            Ok(info) => info,
            Err(e) => {
                eprintln!("[dida-sync] failed to build mDNS ServiceInfo: {e}");
                let _ = daemon.shutdown();
                return Self::inactive();
            }
        };

        let fullname = info.get_fullname().to_string();
        if let Err(e) = daemon.register(info) {
            eprintln!("[dida-sync] failed to register mDNS service: {e}");
            let _ = daemon.shutdown();
            return Self::inactive();
        }

        Self {
            daemon: Some(daemon),
            fullname: Some(fullname),
            active: true,
        }
    }

    pub(crate) fn inactive() -> Self {
        Self {
            daemon: None,
            fullname: None,
            active: false,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn stop(&mut self) {
        self.active = false;
        if let Some(daemon) = self.daemon.take() {
            if let Some(fullname) = self.fullname.take() {
                if let Ok(rx) = daemon.unregister(&fullname) {
                    let _ = rx.recv_timeout(Duration::from_millis(250));
                }
            }
            if let Ok(rx) = daemon.shutdown() {
                let _ = rx.recv_timeout(Duration::from_millis(250));
            }
        }
    }
}

impl Drop for MdnsAdvertiser {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn discover_lan_hosts(timeout_ms: u64) -> Result<Vec<DiscoveredHost>> {
    if mdns_disabled_by_env() {
        return Ok(Vec::new());
    }

    let daemon = match ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[dida-sync] mDNS discovery daemon unavailable: {e}");
            return Ok(Vec::new());
        }
    };

    let receiver = match daemon.browse(MDNS_SERVICE_TYPE) {
        Ok(rx) => rx,
        Err(e) => {
            eprintln!("[dida-sync] mDNS browse failed: {e}");
            if let Ok(rx) = daemon.shutdown() {
                let _ = rx.recv_timeout(Duration::from_millis(200));
            }
            return Ok(Vec::new());
        }
    };

    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(50));
    let mut hosts = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        if remaining.is_zero() {
            break;
        }
        match receiver.recv_timeout(remaining) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                let instance_name = info.get_fullname().to_string();
                let host_device_id = info
                    .get_property_val_str("device_id")
                    .unwrap_or("")
                    .to_string();
                let host_name = info
                    .get_property_val_str("name")
                    .unwrap_or(&instance_name)
                    .to_string();
                let dedup_key = if host_device_id.is_empty() {
                    instance_name.clone()
                } else {
                    host_device_id.clone()
                };
                if !seen_keys.insert(dedup_key) {
                    continue;
                }

                let mut v4: Vec<String> = Vec::new();
                let mut v6: Vec<String> = Vec::new();
                for addr in info.get_addresses() {
                    match addr {
                        IpAddr::V4(ip) => v4.push(ip.to_string()),
                        IpAddr::V6(ip) => v6.push(ip.to_string()),
                    }
                }
                v4.sort();
                v6.sort();
                v4.extend(v6);

                hosts.push(DiscoveredHost {
                    instance_name,
                    host_device_id,
                    host_name,
                    addresses: v4,
                    port: info.get_port(),
                });
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }

    let _ = daemon.stop_browse(MDNS_SERVICE_TYPE);
    if let Ok(rx) = daemon.shutdown() {
        let _ = rx.recv_timeout(Duration::from_millis(200));
    }

    Ok(hosts)
}

fn sanitize_dns_label(input: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_len));
    for ch in input.chars() {
        if out.len() >= max_len {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '-' && !out.is_empty() {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mdns_service_type_and_disable_env_respected() {
        assert_eq!(MDNS_SERVICE_TYPE, "_didalike._tcp.local.");
        let prev = std::env::var_os("DIDA_DISABLE_MDNS");
        std::env::set_var("DIDA_DISABLE_MDNS", "1");
        assert!(mdns_disabled_by_env());
        let adv = MdnsAdvertiser::start("dev-1", "Test Host", 18080, &["127.0.0.1".into()]);
        assert!(!adv.is_active());
        assert!(discover_lan_hosts(50).unwrap().is_empty());
        assert!(!local_ipv4_addresses().is_empty());
        match prev {
            Some(v) => std::env::set_var("DIDA_DISABLE_MDNS", v),
            None => std::env::remove_var("DIDA_DISABLE_MDNS"),
        }
    }
}
