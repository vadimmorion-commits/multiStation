use crate::crypto;
use crate::db::Node;
use serde_json::{json, Value};
use std::net::UdpSocket;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const DISCOVERY_PORT: u16 = 43100;
const ANNOUNCE_INTERVAL: Duration = Duration::from_secs(3);
const PEER_TTL_SECS: i64 = 15;

fn announce_payload(node: &Node) -> Value {
    let identity = node.identity();
    json!({
        "proto": "dpp-disc-v1",
        "device_id": identity.device_id,
        "name": identity.name,
        "peer_url": node.advertise_url(),
        "network_id": node.network_id().unwrap_or_default(),
        "ts": crypto::now_unix(),
    })
}

fn start_listener(node: Arc<Node>) -> std::io::Result<()> {
    let socket = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT))?;
    socket.set_read_timeout(Some(Duration::from_secs(1)))?;
    socket.set_broadcast(true)?;
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match socket.recv_from(&mut buf) {
                Ok((n, _from)) => {
                    let parsed: Value = match serde_json::from_slice(&buf[..n]) {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    if parsed.get("proto").and_then(Value::as_str) != Some("dpp-disc-v1") {
                        continue;
                    }
                    let (Some(device_id), Some(name), Some(peer_url)) = (
                        parsed.get("device_id").and_then(Value::as_str),
                        parsed.get("name").and_then(Value::as_str),
                        parsed.get("peer_url").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    if device_id == node.identity().device_id || peer_url.is_empty() {
                        continue;
                    }
                    let network_id = parsed
                        .get("network_id")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let mut peers = node.discovered.lock().expect("discovery lock");
                    peers.insert(
                        device_id.to_string(),
                        (
                            name.to_string(),
                            peer_url.to_string(),
                            network_id.to_string(),
                            crypto::now_unix(),
                        ),
                    );
                }
                Err(_) => continue,
            }
        }
    });
    Ok(())
}

fn start_announcer(node: Arc<Node>) {
    std::thread::spawn(move || {
        let socket = match UdpSocket::bind(("0.0.0.0", 0)) {
            Ok(s) => s,
            Err(_) => return,
        };
        let _ = socket.set_broadcast(true);
        loop {
            // Анонс собирается заново каждый раз: адрес узла меняется при смене сети (`reach::refresh_advertise_to`),
            // имя и семья — по действиям владельца.
            let payload = announce_payload(&node).to_string();
            for _ in 0..3 {
                let _ = socket.send_to(payload.as_bytes(), ("255.255.255.255", DISCOVERY_PORT));
            }
            std::thread::sleep(ANNOUNCE_INTERVAL);
        }
    });
}

/// Состояние приёма обнаружения (`Node::discovery_state`): не запускался, слушает UDP, порт занят.
pub const STATE_NOT_STARTED: u8 = 0;
pub const STATE_LISTENING: u8 = 1;
pub const STATE_BIND_FAILED: u8 = 2;

pub fn spawn(node: Arc<Node>) {
    let state = match start_listener(Arc::clone(&node)) {
        Ok(()) => STATE_LISTENING,
        Err(_e) => {
            eprintln!("discovery: cannot bind UDP port {DISCOVERY_PORT}, LAN discovery is off");
            STATE_BIND_FAILED
        }
    };
    node.discovery_state
        .store(state, std::sync::atomic::Ordering::Relaxed);
    start_announcer(node);
}

/// Локальный IP машины в текущей сети (маршрут по умолчанию, пакеты не отправляются).
pub fn local_ip() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let ip = socket.local_addr().ok()?.ip().to_string();
    if ip == "0.0.0.0" || ip.is_empty() {
        None
    } else {
        Some(ip)
    }
}

/// Убирает устаревшие записи; вызывается перед отдачей списка.
pub fn list(node: &Node) -> Vec<Value> {
    let now = crypto::now_unix();
    // Своя семья — совпадающий непустой network_id: узел без семьи и сосед без семьи — не «одна сеть».
    let mine = node.network_id().unwrap_or_default();
    let mut peers = node.discovered.lock().expect("discovery lock");
    peers.retain(|_, (_, _, _, seen)| now - *seen <= PEER_TTL_SECS);
    let mut rows: Vec<Value> = peers
        .iter()
        .map(|(device_id, (name, url, network_id, seen))| {
            json!({
                "device_id": device_id,
                "name": name,
                "peer_url": url,
                "network_id": network_id,
                "last_seen_secs_ago": now - seen,
                "same_network": !mine.is_empty() && *network_id == mine,
            })
        })
        .collect();
    rows.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    rows
}

/// Проверяет, что по адресу отвечает живой узел и что это то самое устройство.
pub async fn probe(node: Arc<Node>, device_id: &str, address: &str) -> Result<Value, String> {
    let url = format!("{}/api/peer/health", address.trim_end_matches('/'));
    let deadline = Instant::now() + Duration::from_secs(3);
    let response = loop {
        match tokio::time::timeout(Duration::from_secs(2), node.http.get(&url).send()).await {
            Ok(Ok(res)) if res.status().is_success() => break res,
            _ if Instant::now() >= deadline => return Err("узел не отвечает".to_string()),
            _ => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    };
    let body: Value = response
        .json()
        .await
        .map_err(|_| "неверный ответ узла".to_string())?;
    if body.get("device_id").and_then(Value::as_str) != Some(device_id) {
        return Err("по этому адресу отвечает другое устройство".to_string());
    }
    Ok(body)
}
