//! Allowlisted support text; never serializes the controller's status/identity JSON.
use sharescreen_protocol::{MonitorInfo, NetworkInventory};
use std::net::IpAddr;

#[derive(Clone, Copy)]
pub enum Connection {
    Waiting,
    Windows,
    MacExtended,
    TextOnly,
    Reverse,
    Unknown,
}
pub struct Context<'a> {
    pub paired: bool,
    pub sharing: bool,
    pub stopping: bool,
    pub desktop_available: bool,
    pub connection: Connection,
    pub monitors: Option<&'a [MonitorInfo]>,
    pub network: &'a NetworkInventory,
}
pub fn summary(context: Context<'_>) -> String {
    let mut lines = vec![
        "ShareScreen Windows 診斷摘要".into(),
        format!("版本：{}-dev", env!("SHARESCREEN_APP_VERSION")),
        format!(
            "配對：{}",
            if context.paired {
                "已記住 Mac"
            } else {
                "未配對"
            }
        ),
        format!(
            "共享程序：{}",
            if context.stopping {
                "停止中"
            } else if context.sharing {
                "正在執行"
            } else {
                "停止"
            }
        ),
        format!(
            "原生輸入桌面：{}",
            if context.desktop_available {
                "可存取"
            } else {
                "目前無法存取"
            }
        ),
        format!(
            "連線：{}",
            if !context.sharing {
                "尚未啟動共享"
            } else {
                match context.connection {
                    Connection::Waiting => "等待 Mac",
                    Connection::Windows => "已連線 · Windows 模式",
                    Connection::Reverse => "已連線 · Windows 主控 Mac",
                    Connection::TextOnly => "已連線 · 僅剪貼簿",
                    Connection::MacExtended => "已連線 · Mac 延伸模式",
                    Connection::Unknown => "狀態未確認",
                }
            }
        ),
    ];
    if let Some(monitors) = context.monitors {
        lines.push(format!("Windows 螢幕數：{}", monitors.len()));
        for (index, monitor) in monitors.iter().take(7).enumerate() {
            if (1..=32768).contains(&monitor.width)
                && (1..=32768).contains(&monitor.height)
                && (50..=400).contains(&monitor.scale)
            {
                lines.push(format!(
                    "Windows 螢幕 {}：{}×{}，縮放 {}%",
                    index + 1,
                    monitor.width,
                    monitor.height,
                    monitor.scale
                ));
            } else {
                lines.push(format!("Windows 螢幕 {}：尺寸未確認", index + 1));
            }
        }
    } else {
        lines.push("Windows 螢幕：無法讀取目前資訊".into());
    }
    for (index, adapter) in context.network.adapters.iter().take(24).enumerate() {
        let kind = match adapter.kind.as_str() {
            "wifi" => "Wi-Fi",
            "ethernet" => "有線網路",
            "thunderbolt" => "Thunderbolt",
            _ => "其他／未確認",
        };
        let addresses: Vec<_> = adapter
            .addresses
            .iter()
            .take(8)
            .filter_map(|address| address.split('%').next()?.parse::<IpAddr>().ok())
            .map(|address| address.to_string())
            .collect();
        lines.push(format!(
            "Windows 介面 {}：{}，{}，IP {}",
            index + 1,
            kind,
            if adapter.up { "已啟用" } else { "未啟用" },
            if addresses.is_empty() {
                "未確認".into()
            } else {
                addresses.join("、")
            }
        ));
    }
    lines.push("此摘要含 IP 與裝置狀態；不含配對碼、金鑰、憑證、裝置名稱或鍵盤內容。".into());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharescreen_protocol::NetworkAdapter;
    #[test]
    fn ignores_names_ids_errors_and_invalid_addresses() {
        let network = NetworkInventory {
            adapters: vec![NetworkAdapter {
                id: "PRIVATE_ID".into(),
                name: "PRIVATE_NAME".into(),
                kind: "wifi".into(),
                up: true,
                addresses: vec![
                    "192.168.1.2".into(),
                    "fe80::1%PRIVATE_ZONE".into(),
                    "PRIVATE_SECRET".into(),
                ],
                link_speed_bps: None,
            }],
            listeners: vec!["PRIVATE_LISTENER".into()],
            error: Some("PRIVATE_ERROR".into()),
        };
        let text = summary(Context {
            paired: true,
            sharing: false,
            stopping: false,
            desktop_available: true,
            connection: Connection::MacExtended,
            monitors: None,
            network: &network,
        });
        assert!(!text.contains("PRIVATE_"));
        assert!(text.contains("192.168.1.2、fe80::1"));
        assert!(text.contains("連線：尚未啟動共享"));
        assert!(!text.contains("已連線"));
    }
    #[test]
    fn reports_current_lifecycle_and_bounds_without_monitor_identity() {
        let network = NetworkInventory {
            adapters: vec![],
            listeners: vec![],
            error: None,
        };
        let monitors = vec![MonitorInfo {
            id: "PRIVATE_ID".into(),
            name: "PRIVATE_PANEL".into(),
            x: 0,
            y: 0,
            width: 1080,
            height: 1920,
            scale: 125,
            is_internal: Some(true),
            connector: None,
            stable_id: Some("PRIVATE_BINDING".into()),
        }];
        let text = summary(Context {
            paired: true,
            sharing: true,
            stopping: true,
            desktop_available: false,
            connection: Connection::MacExtended,
            monitors: Some(&monitors),
            network: &network,
        });
        assert!(!text.contains("PRIVATE_"));
        assert!(text.contains("1080×1920，縮放 125%"));
        assert!(text.contains("共享程序：停止中"));
        assert!(text.contains("目前無法存取"));
    }
}
