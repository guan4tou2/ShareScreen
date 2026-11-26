//! Bounded OS observations, exchanged only inside an authenticated session.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkAdapter {
    pub id: String,
    pub name: String,
    /// OS type: wifi / ethernet / thunderbolt / other. Never inferred from label text.
    pub kind: String,
    pub up: bool,
    pub addresses: Vec<String>,
    /// Negotiated OS link rate, not measured usable throughput.
    pub link_speed_bps: Option<u64>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NetworkInventory {
    pub adapters: Vec<NetworkAdapter>,
    /// Only sockets the Agent actually opened; never advertise all adapter IPs as listeners.
    pub listeners: Vec<String>,
    pub error: Option<String>,
}
impl NetworkInventory {
    pub fn valid(&self) -> bool {
        self.adapters.len() <= 16
            && self.listeners.len() <= 8
            && self.error.as_ref().is_none_or(|e| e.len() <= 128)
            && self.adapters.iter().all(|a| {
                a.id.len() <= 192
                    && a.name.len() <= 192
                    && ["wifi", "ethernet", "thunderbolt", "other"].contains(&a.kind.as_str())
                    && a.addresses.len() <= 8
                    && a.addresses.iter().all(|ip| {
                        ip.len() <= 64
                            && ip
                                .split('%')
                                .next()
                                .is_some_and(|s| s.parse::<std::net::IpAddr>().is_ok())
                    })
            })
            && self.listeners.iter().all(|s| {
                s.len() <= 96
                    && s.parse::<std::net::SocketAddr>().is_ok_and(|a| {
                        a.port() != 0 && !a.ip().is_unspecified() && !a.ip().is_multicast()
                    })
            })
            && serde_json::to_vec(self).is_ok_and(|v| v.len() <= 10 * 1024)
    }
}
