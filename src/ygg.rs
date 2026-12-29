//! Адрес Yggdrasil (0200::/7) как дополнительный адрес узла для контактов.
//!
//! Демон Yggdrasil ставит и настраивает пользователь (публичные пиры не вшиваются); своего клиента у узла нет. Если у
//! компьютера есть адрес 0200::/7 и peer-порт слушает IPv6, кнопка «Использовать» добавляет этот адрес в код для
//! гостей и в адреса для контактов и разрешает из сети Yggdrasil обращения контактов (`/api/peer/contact/…`) без
//! «Доступа снаружи»; остальной peer API этим не открывается. По умолчанию выключено.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;

const ENABLED: &str = "ygg_enabled";

pub fn enabled(node: &Node) -> bool {
    matches!(node.get_setting(ENABLED), Ok(Some(v)) if v == "1")
}

fn url_for(ip: Ipv6Addr, port: u16) -> String {
    format!("http://[{ip}]:{port}")
}

fn dual_stack(node: &Node) -> bool {
    node.peer_dual_stack
        .load(std::sync::atomic::Ordering::Relaxed)
}

fn published_at(node: &Node, detected: Option<Ipv6Addr>) -> Option<String> {
    detected
        .filter(|_| enabled(node) && dual_stack(node))
        .map(|ip| url_for(ip, node.peer_port))
}

/// Адрес, который узел сообщает контактам; `None` — выключено, нет адреса или порт слушает только IPv4.
pub fn address(node: &Node) -> Option<String> {
    if !enabled(node) {
        return None;
    }
    published_at(node, crate::reach::yggdrasil_address())
}

/// Принимать ли обращения контактов из сети Yggdrasil: только когда пользователь включил этот адрес. Какие пути этим
/// открываются, решает вызывающий (`api::dos_guard_impl`). Чёрный список и ограничители на такие источники действуют
/// как на любые внешние.
pub fn accepts_source(node: &Node, ip: &IpAddr) -> bool {
    matches!(ip, IpAddr::V6(v6) if crate::reach::is_ygg_v6(v6)) && enabled(node)
}

pub fn status(node: &Node) -> Value {
    let detected = crate::reach::yggdrasil_address();
    json!({
        "enabled": enabled(node),
        "detected": detected.map(|ip| ip.to_string()),
        "dual_stack": dual_stack(node),
        "url": detected.map(|ip| url_for(ip, node.peer_port)),
    })
}

fn set(node: &Node, on: bool, detected: Option<Ipv6Addr>) -> AppResult<()> {
    if on {
        if detected.is_none() {
            return Err(
                AppError::conflict("Yggdrasil is not running on this computer")
                    .with_code("ygg_not_found"),
            );
        }
        if !dual_stack(node) {
            return Err(AppError::conflict("the peer port does not listen on IPv6")
                .with_code("ygg_no_ipv6"));
        }
    }
    node.set_setting(ENABLED, if on { "1" } else { "0" })
}

#[derive(Deserialize)]
pub struct Body {
    enabled: bool,
}

pub async fn get_settings(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(status(&node))
}

pub async fn set_settings(
    State(node): State<Arc<Node>>,
    Json(body): Json<Body>,
) -> AppResult<Json<Value>> {
    set(&node, body.enabled, crate::reach::yggdrasil_address())?;
    Ok(Json(status(&node)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(dir: &std::path::Path) -> Arc<Node> {
        Node::open(crate::NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "t".into(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: None,
        })
        .unwrap()
    }

    #[test]
    fn off_by_default_and_needs_an_address_and_ipv6() {
        let dir = tempfile::tempdir().unwrap();
        let node = node(dir.path());
        let ygg: Ipv6Addr = "201:abcd::1".parse().unwrap();
        let source = IpAddr::V6(ygg);
        assert!(!enabled(&node) && !accepts_source(&node, &source));
        assert_eq!(
            set(&node, true, None).unwrap_err().code,
            Some("ygg_not_found")
        );
        assert_eq!(
            set(&node, true, Some(ygg)).unwrap_err().code,
            Some("ygg_no_ipv6")
        );
        node.peer_dual_stack
            .store(true, std::sync::atomic::Ordering::Relaxed);
        set(&node, true, Some(ygg)).unwrap();
        assert_eq!(
            published_at(&node, Some(ygg)).as_deref(),
            Some("http://[201:abcd::1]:4000")
        );
        assert_eq!(published_at(&node, None), None);
        assert!(accepts_source(&node, &source));
        for other in ["2001:db8::1", "203.0.113.4", "fd00::1"] {
            assert!(!accepts_source(&node, &other.parse().unwrap()), "{other}");
        }
        set(&node, false, None).unwrap();
        assert!(!accepts_source(&node, &source));
        assert_eq!(published_at(&node, Some(ygg)), None);
    }
}
