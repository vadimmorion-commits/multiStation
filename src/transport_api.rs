use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::transport::{self, Payload, Transport};
use axum::extract::{Query, State};
use axum::Json;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
pub struct PlanQuery {
    device_id: String,
    #[serde(default)]
    payload: Option<String>,
}

fn parse_payload(s: Option<&str>) -> AppResult<Payload> {
    let raw = s.unwrap_or("text");
    Payload::parse(raw).ok_or_else(|| AppError::bad_request(format!("unknown payload type: {raw}")))
}

fn device_address(node: &Arc<Node>, device_id: &str) -> AppResult<String> {
    let conn = node.db.lock().expect("db lock");
    let addr: Option<String> = conn
        .query_row(
            "SELECT address FROM devices WHERE device_id=?1 AND status='active'",
            params![device_id],
            |r| r.get(0),
        )
        .ok();
    addr.filter(|a| !a.trim().is_empty())
        .ok_or_else(|| AppError::not_found("device has no known address yet"))
}

fn host_of(address: &str) -> String {
    let rest = address
        .split("://")
        .nth(1)
        .unwrap_or(address)
        .split('/')
        .next()
        .unwrap_or_default();
    if let Some(stripped) = rest.strip_prefix('[') {
        stripped.split(']').next().unwrap_or_default().to_string()
    } else {
        rest.rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(rest)
            .to_string()
    }
}

fn current_transport(address: &str) -> Transport {
    transport::transport_for_host(&host_of(address))
}

const TRANSPORTS: [Transport; 5] = [
    Transport::Lan,
    Transport::Ygg,
    Transport::Onion,
    Transport::Https,
    Transport::Bundle,
];

const ENABLED_KEY: &str = "enabled_transports";

/// Транспорт действительно работает на этом узле сейчас: локальная сеть и прямой HTTP(S) — обычные запросы peer API,
/// пакет — `/api/bundle/export|import`. Yggdrasil — те же HTTP-запросы по адресу 0200::/7, своего клиента у узла нет:
/// готов, только если демон Yggdrasil запущен на этом компьютере (`ygg_ready`: есть свой адрес 0200::/7 —
/// [`crate::reach::yggdrasil_address`]) и peer-порт слушает IPv6 (dual-stack), иначе узлы Yggdrasil до него не
/// достучатся. Tor есть только для контактов ([`crate::tor`], путь выбирается у каждого в [`crate::contact_route`]):
/// устройства своей семьи через него не связываются, поэтому в этом списке он не «готов». Прокси
/// (`proxy_url`) — не транспорт и к запросам не применяется, поэтому в этом списке его нет вовсе.
pub fn is_ready(t: Transport, ygg_ready: bool) -> bool {
    match t {
        Transport::Lan | Transport::Https | Transport::Bundle => true,
        Transport::Ygg => ygg_ready,
        Transport::Onion => false,
    }
}

/// Yggdrasil готов на этом узле: есть свой адрес 0200::/7 и peer-порт слушает IPv6.
pub fn ygg_ready(node: &Node) -> bool {
    node.peer_dual_stack
        .load(std::sync::atomic::Ordering::Relaxed)
        && crate::reach::yggdrasil_address().is_some()
}

fn transport_name(t: Transport) -> &'static str {
    match t {
        Transport::Lan => "lan",
        Transport::Ygg => "ygg",
        Transport::Onion => "onion",
        Transport::Https => "https",
        Transport::Bundle => "bundle",
    }
}

fn parse_transport(name: &str) -> Option<Transport> {
    TRANSPORTS
        .iter()
        .copied()
        .find(|t| transport_name(*t) == name.trim().to_lowercase())
}

/// Включённые пользователем транспорты (settings.enabled_transports, CSV).
/// Пусто/нет записи — все разрешены.
pub fn enabled_transports(node: &Node) -> Vec<Transport> {
    let raw = node
        .get_setting(ENABLED_KEY)
        .ok()
        .flatten()
        .unwrap_or_default();
    let names: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        return TRANSPORTS.to_vec();
    }
    TRANSPORTS
        .iter()
        .copied()
        .filter(|t| names.iter().any(|n| n == transport_name(*t)))
        .collect()
}

#[derive(Deserialize)]
pub struct TransportSettingsBody {
    enabled: Vec<String>,
}

/// Текущие переключатели сетей: какие технологии разрешены для связи.
pub async fn transport_settings(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let enabled = enabled_transports(&node);
    let ygg = ygg_ready(&node);
    let list: Vec<Value> = TRANSPORTS
        .iter()
        .map(|t| {
            json!({
                "transport": transport_name(*t),
                "enabled": enabled.contains(t),
                "ready": is_ready(*t, ygg),
            })
        })
        .collect();
    Ok(Json(json!({ "transports": list })))
}

/// Сохранить переключатели. Хотя бы один транспорт должен остаться включённым.
pub async fn set_transport_settings(
    State(node): State<Arc<Node>>,
    Json(body): Json<TransportSettingsBody>,
) -> AppResult<Json<Value>> {
    let mut chosen: Vec<Transport> = Vec::new();
    for raw in &body.enabled {
        let t = parse_transport(raw)
            .ok_or_else(|| AppError::bad_request(format!("unknown transport: {raw}")))?;
        if !chosen.contains(&t) {
            chosen.push(t);
        }
    }
    if chosen.is_empty() {
        return Err(AppError::bad_request(
            "at least one transport must stay enabled",
        ));
    }
    let csv: Vec<&'static str> = TRANSPORTS
        .iter()
        .copied()
        .filter(|t| chosen.contains(t))
        .map(transport_name)
        .collect();
    node.set_setting(ENABLED_KEY, &csv.join(","))?;
    transport_settings(State(node)).await
}

/// План подключения: упорядоченная цепочка транспортов для данного типа данных.
pub async fn plan_route(
    State(node): State<Arc<Node>>,
    Query(q): Query<PlanQuery>,
) -> AppResult<Json<Value>> {
    let payload = parse_payload(q.payload.as_deref())?;
    let address = device_address(&node, &q.device_id)?;
    let current = current_transport(&address);
    let mut available: Vec<Transport> = enabled_transports(&node);
    if !available.contains(&current) {
        available.push(current);
    }
    let attempts = transport::plan(payload, &available);
    let list: Vec<Value> = attempts
        .iter()
        .map(|a| {
            let same = a.transport == current;
            json!({
                "transport": a.transport,
                "rank": a.rank,
                "reason": a.reason,
                "current": same,
                "address": if same { Some(address.clone()) } else { None },
            })
        })
        .collect();
    Ok(Json(json!({
        "device_id": q.device_id,
        "payload": q.payload.as_deref().unwrap_or("text"),
        "current": current,
        "attempts": list,
    })))
}

/// Проверка доступности: пробуем текущий адрес устройства, при неудаче
/// отдаём следующую попытку из плана (перебор).
pub async fn probe_route(
    State(node): State<Arc<Node>>,
    Query(q): Query<PlanQuery>,
) -> AppResult<Json<Value>> {
    let payload = parse_payload(q.payload.as_deref())?;
    let address = device_address(&node, &q.device_id)?;
    let current = current_transport(&address);
    let started = std::time::Instant::now();
    let url = format!("{}/api/peer/health", address.trim_end_matches('/'));
    let reachable = match crate::sync::signed_get(&node, &url).await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    };
    let latency = started.elapsed().as_millis() as u64;
    let mut available: Vec<Transport> = enabled_transports(&node);
    if !available.contains(&current) {
        available.push(current);
    }
    let attempts = transport::plan(payload, &available);
    let failed = [current];
    let next = transport::next_after(&attempts, &failed);
    Ok(Json(json!({
        "device_id": q.device_id,
        "payload": q.payload.as_deref().unwrap_or("text"),
        "current": current,
        "reachable": reachable,
        "latency_ms": latency,
        "next": next.map(|a| json!({ "transport": a.transport, "reason": a.reason })),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Готовыми помечены только транспорты, которые узел умеет сам; прокси в списке нет.
    #[tokio::test]
    async fn settings_mark_only_working_transports_ready_and_list_no_proxy() {
        let dir = tempfile::tempdir().unwrap();
        let node = Node::open(crate::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "t".into(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: Some("http://192.168.1.5:4000".into()),
        })
        .unwrap();
        let Json(v) = transport_settings(State(Arc::clone(&node))).await.unwrap();
        let list = v["transports"].as_array().unwrap();
        let ready: Vec<&str> = list
            .iter()
            .filter(|t| t["ready"] == true)
            .map(|t| t["transport"].as_str().unwrap())
            .collect();
        assert_eq!(
            ready,
            vec!["lan", "https", "bundle"],
            "peer-порт без IPv6 — Yggdrasil не готов"
        );
        assert!(!ygg_ready(&node));
        // Yggdrasil готов только при своём адресе 0200::/7 и IPv6 на peer-порту; Tor — никогда.
        assert!(is_ready(Transport::Ygg, true) && !is_ready(Transport::Ygg, false));
        assert!(!is_ready(Transport::Onion, true));
        node.peer_dual_stack
            .store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            ygg_ready(&node),
            crate::reach::yggdrasil_address().is_some()
        );
        let all: Vec<&str> = list
            .iter()
            .map(|t| t["transport"].as_str().unwrap())
            .collect();
        assert_eq!(all, vec!["lan", "ygg", "onion", "https", "bundle"]);
        assert!(!v.to_string().contains("proxy"), "{v}");
        assert!(parse_transport("proxy_tunnel").is_none() && parse_transport("proxy").is_none());
    }
}
