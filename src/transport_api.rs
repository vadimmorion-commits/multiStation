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
        rest.rsplit_once(':').map(|(h, _)| h).unwrap_or(rest).to_string()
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
    let list: Vec<Value> = TRANSPORTS
        .iter()
        .map(|t| {
            json!({
                "transport": transport_name(*t),
                "enabled": enabled.contains(t),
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


