//! Карта сети: `GET /api/network/topology` (волна 5, блок 3; docs/plans/proposals-media-network-2026-12-22.md, п. 2.3).
//!
//! Узлы — этот компьютер, устройства семьи, контакты других семей (друзья, соседи, пробный период) и устройства рядом
//! (UDP-обнаружение, не из семьи); рёбра — реальный способ связи и его свежесть. Всё берётся из состояния узла: таблицы
//! `devices`/`peer_sync` (адрес, которым идёт синхронизация, и её исход), `family_contacts`/`family_contact_messages`,
//! [`crate::discovery::list`], [`crate::reach::status`], [`crate::tunnel::links`]. Сетевых проб нет: карта отвечает
//! сразу и ничего не отправляет; маршрут синхронный, поэтому замок базы ни при каком `await` не держится.
//!
//! В ответе нет адресов, портов, ключей, токенов и полных device_id: узлы помечены индексами (`family-1`,
//! `contact-2`), у своих устройств — короткая метка из первых [`SHORT_ID_LEN`] символов device_id. Индексы стабильны
//! внутри одного ответа (порядок: устройства — по дате присоединения, контакты и соседи — по имени), но не между ответами.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;
use serde_json::Value;

use crate::db::Node;

/// Длина короткой метки устройства (начало device_id).
pub const SHORT_ID_LEN: usize = 6;
/// Пределы на число узлов каждого вида (остальные считаются в `truncated`).
pub const MAX_FAMILY: usize = 64;
pub const MAX_CONTACTS: usize = 64;
pub const MAX_NEARBY: usize = 32;
/// Синхронизация не старше этого — связь «свежая» (или две фоновые синхронизации, если интервал больше).
pub const FRESH_SECS: i64 = 900;
/// Обмен с контактом не старше суток — «свежий».
pub const CONTACT_FRESH_SECS: i64 = 24 * 3600;

// ---------- Коды ----------

/// Способ связи по адресу (`via` ребра, `address_kind` узла).
pub mod via {
    /// Оба узла на этом компьютере (адрес loopback).
    pub const SAME_COMPUTER: &str = "same_computer";
    /// Напрямую в своей сети: частный IPv4, link-local, ULA, 100.64/10, имя своей сети (`.lan`, `.local`, без точки).
    pub const LAN: &str = "lan";
    /// Глобальный IPv6 (2000::/3).
    pub const IPV6: &str = "ipv6";
    /// Публичный IPv4 или публичное доменное имя: проброс порта на роутере, VPS, домен.
    pub const INTERNET: &str = "internet";
    /// Yggdrasil (0200::/7).
    pub const YGG: &str = "ygg";
    /// Адрес `.onion` (Tor: только для контактов, см. [`crate::contact_route`]).
    pub const ONION: &str = "onion";
    /// Через посредника (адрес `…/t/…` или живое подключение к посреднику).
    pub const RELAY: &str = "relay";
    /// Адреса нет (или он не `http`/`https`): связи нет.
    pub const NONE: &str = "none";
}

/// Свежесть ребра (`status`).
pub mod status {
    /// Последняя связь удалась и она свежая (синхронизация до [`super::FRESH_SECS`] — своя исходящая или входящая от
    /// устройства, обмен с контактом до суток, сосед слышен по UDP сейчас, подключение к посреднику живо).
    pub const OK: &str = "ok";
    /// Последняя связь удалась, но давно.
    pub const STALE: &str = "stale";
    /// Последняя попытка не удалась (синхронизация с ошибкой, сообщения контакту повторяются или не дошли).
    pub const FAILING: &str = "failing";
    /// Связи ещё не было.
    pub const NEVER: &str = "never";
}

// ---------- Ответ ----------

#[derive(Clone, Debug, Serialize)]
pub struct Topology {
    pub checked_at: i64,
    pub this: ThisNode,
    pub nodes: Vec<TNode>,
    pub edges: Vec<TEdge>,
    pub truncated: Truncated,
}

/// Подробности об этом компьютере (узел `this` в `nodes`).
#[derive(Clone, Debug, Serialize)]
pub struct ThisNode {
    /// Вид объявленного адреса (коды [`via`]); `same_computer` — объявлен только для этого компьютера.
    pub advertise: &'static str,
    /// Адрес определён узлом сам и обновляется при смене сети (не задан владельцем).
    pub advertise_auto: bool,
    /// Совпадает ли объявленный адрес с текущим адресом в сети; `null` — объявлен именем или адреса в сети нет.
    pub advertise_current: Option<bool>,
    /// Адрес в своей сети сейчас: `lan` (частный), `cgnat` (100.64/10), `public`, `link_local`, `none` (сети нет).
    pub local_address: &'static str,
    pub listening: bool,
    pub dual_stack: bool,
    pub in_family: bool,
    /// Узел принимает запросы из интернета (`reach::external_allowed`).
    pub external_allowed: bool,
    /// «Доступ снаружи» включён владельцем.
    pub reach_enabled: bool,
    /// Проброс порта UPnP: `unknown|no_gateway|failed|not_public|mapped`.
    pub upnp: String,
    /// Есть объявляемый глобальный IPv6 (peer-порт его слушает).
    pub ipv6: bool,
    /// Объявлен публичный адрес (IP или домен).
    pub public_address: bool,
    /// Этот узел — посредник семьи / друзей и соседей; подключается к посредникам сам.
    pub hub: bool,
    pub contacts_hub: bool,
    pub hub_client: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TNode {
    /// `this`, `family-N`, `contact-N`, `nearby-N`.
    pub id: String,
    /// `this|family|contact|nearby`.
    pub kind: &'static str,
    pub name: String,
    /// Первые символы device_id (этот компьютер и устройства семьи); у контактов и соседей — `null`.
    pub short_id: Option<String>,
    /// `hub` — посредник семьи (этот узел или устройство, к которому он подключён), `contacts_hub` — посредник для
    /// друзей и соседей, `relay` — контакт, через которого этот узел принимает запросы.
    pub roles: Vec<&'static str>,
    /// Есть живой признак связи (`true`), последняя попытка не удалась и живых признаков нет (`false`), неизвестно (`null`).
    pub online: Option<bool>,
    /// Вид известного адреса (коды [`via`]).
    pub address_kind: &'static str,
    /// Контакт: `friend|neighbor|trial`; сосед: `family` (устройство по device_id из анонса известно этому узлу как
    /// не отозванный член семьи, но ещё не активно — ждёт одобрения) или `other` (чужое, отозванное или неизвестное:
    /// совпадение network_id в UDP-анонсе ничего не доказывает); остальные — `null`.
    pub relation: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TEdge {
    pub from: String,
    pub to: String,
    /// `family` (синхронизация), `contact` (обмен с другой семьёй), `hub_link` (подключение к посреднику: `from` —
    /// кто подключается, `to` — посредник), `nearby` (сосед слышен по UDP).
    pub kind: &'static str,
    /// Способ связи (коды [`via`]).
    pub via: &'static str,
    /// Свежесть (коды [`status`]).
    pub status: &'static str,
    /// Секунд с последней связи (любой признак: синхронизация, обмен, UDP, посредник); `null` — не было.
    pub last_contact_ago: Option<i64>,
    /// Секунд с последней успешной синхронизации (только `family`).
    pub last_sync_ago: Option<i64>,
    /// Секунд с последнего входящего подписанного запроса синхронизации от устройства (только `family`; в памяти узла,
    /// после перезапуска — `null`). Свежий входящий запрос — связь есть, даже если до устройства не достучаться (CGNAT).
    pub last_inbound_ago: Option<i64>,
    /// Устройство слышно по UDP-обнаружению в своей сети прямо сейчас.
    pub seen_nearby: bool,
    /// Все виды адресов контакта по порядку (только `contact`; у остальных пусто).
    pub routes: Vec<&'static str>,
    /// Своих сообщений этому контакту ждёт доставки (только `contact`).
    pub queued: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Truncated {
    pub family: usize,
    pub contacts: usize,
    pub nearby: usize,
}

// ---------- Маршрут ----------

/// GET /api/network/topology (только локальный API с токеном).
pub async fn topology_route(State(node): State<Arc<Node>>) -> Json<Topology> {
    Json(build(&node, crate::crypto::now_unix()))
}

// ---------- Разбор адресов ----------

/// Вид адреса peer API (коды [`via`]).
pub fn classify(address: &str) -> &'static str {
    // Зону IPv6 (`[fe80::1%25eth0]`) `url` не разбирает; для вида адреса она не важна.
    let address = crate::reach::without_ipv6_zone(address.trim());
    let address = address.as_ref();
    let Ok(url) = reqwest::Url::parse(address) else {
        return via::NONE;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return via::NONE;
    }
    let Some(host) = url.host_str().filter(|h| !h.is_empty()) else {
        return via::NONE;
    };
    if url.path().starts_with("/t/") {
        return via::RELAY;
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return classify_ip(&ip.to_canonical());
    }
    let name = bare.trim_end_matches('.').to_ascii_lowercase();
    if name == "onion" || name.ends_with(".onion") {
        via::ONION
    } else if name == "localhost" || name.ends_with(".localhost") {
        via::SAME_COMPUTER
    } else if crate::reach::advertised_publicly(address) {
        via::INTERNET
    } else {
        via::LAN
    }
}

fn classify_ip(ip: &IpAddr) -> &'static str {
    if ip.is_loopback() {
        return via::SAME_COMPUTER;
    }
    match ip {
        IpAddr::V6(v6) if crate::reach::is_ygg_v6(v6) => via::YGG,
        IpAddr::V6(v6) if crate::reach::is_global_v6(v6) => via::IPV6,
        _ if crate::reach::is_local_source(ip) => via::LAN,
        IpAddr::V4(v4) if crate::reach::is_public_v4(v4) => via::INTERNET,
        // Зарезервированные IPv4 (CLAT 192.0.0.4 и т. п.) из интернета недоступны — это адрес самого устройства.
        IpAddr::V4(_) => via::LAN,
        // Прочие IPv6 вне 2000::/3 (NAT64 и т. п.) — тоже интернет.
        IpAddr::V6(_) => via::INTERNET,
    }
}

fn local_address_kind(ip: Option<IpAddr>) -> &'static str {
    match ip.map(|ip| ip.to_canonical()) {
        None => "none",
        Some(IpAddr::V4(v4)) if v4.is_link_local() => "link_local",
        Some(IpAddr::V4(v4)) if v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64 => "cgnat",
        Some(IpAddr::V4(v4)) if crate::reach::is_public_v4(&v4) => "public",
        Some(IpAddr::V6(v6)) if (v6.segments()[0] & 0xffc0) == 0xfe80 => "link_local",
        Some(IpAddr::V6(v6)) if crate::reach::is_global_v6(&v6) => "public",
        Some(_) => "lan",
    }
}

/// IP-адрес из `http://host:port` (без квадратных скобок); имя — `None`.
fn host_ip(address: &str) -> Option<IpAddr> {
    crate::reach::url_host_ip(address.trim())
}

fn short_id(device_id: &str) -> String {
    device_id.chars().take(SHORT_ID_LEN).collect()
}

fn secs_ago(rfc3339: Option<&str>, now: i64) -> Option<i64> {
    let t = chrono::DateTime::parse_from_rfc3339(rfc3339?).ok()?;
    Some((now - t.timestamp()).max(0))
}

fn min_opt(values: impl IntoIterator<Item = Option<i64>>) -> Option<i64> {
    values.into_iter().flatten().min()
}

// ---------- Чтение состояния ----------

struct FamilyRow {
    device_id: String,
    name: String,
    address: Option<String>,
    last_attempt: Option<String>,
    last_success: Option<String>,
    last_error: Option<String>,
}

struct ContactRow {
    contact_id: String,
    name: String,
    status: String,
    addresses: Vec<String>,
}

#[derive(Default)]
struct ContactExchange {
    last_ok: Option<i64>,
    last_failed: Option<i64>,
    queued: usize,
    retrying: usize,
}

/// device_id устройств своей семьи, которые этот узел знает и которые не отозваны (активные и ждущие одобрения).
fn known_family_ids(node: &Node, network_id: &str) -> std::collections::HashSet<String> {
    let Ok(conn) = node.db.lock() else {
        return Default::default();
    };
    let Ok(mut stmt) =
        conn.prepare("SELECT device_id FROM devices WHERE network_id=?1 AND status<>'revoked'")
    else {
        return Default::default();
    };
    let ids = match stmt.query_map([network_id], |r| r.get::<_, String>(0)) {
        Ok(rows) => rows.flatten().collect(),
        Err(_) => Default::default(),
    };
    ids
}

fn family_rows(node: &Node, network_id: &str, me: &str) -> Vec<FamilyRow> {
    let Ok(conn) = node.db.lock() else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT d.device_id, d.name, d.address, s.last_attempt_at, s.last_success_at, s.last_error
         FROM devices d LEFT JOIN peer_sync s ON s.peer_device_id=d.device_id
         WHERE d.network_id=?1 AND d.status='active' AND d.device_id<>?2
         ORDER BY d.joined_at, d.device_id",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map(rusqlite::params![network_id, me], |r| {
        Ok(FamilyRow {
            device_id: r.get(0)?,
            name: r.get(1)?,
            address: r
                .get::<_, Option<String>>(2)?
                .filter(|a| !a.trim().is_empty()),
            last_attempt: r.get(3)?,
            last_success: r.get(4)?,
            last_error: r.get::<_, Option<String>>(5)?.filter(|e| !e.is_empty()),
        })
    });
    match rows {
        Ok(rows) => rows.flatten().collect(),
        Err(_) => Vec::new(),
    }
}

/// Действующие контакты: друзья, соседи, пробный период, который ещё не истёк (как в диагностике).
fn contact_rows(node: &Node, now: i64) -> Vec<ContactRow> {
    let Ok(conn) = node.db.lock() else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT contact_id, name, status, addresses FROM family_contacts
         WHERE status IN ('friend','neighbor') OR (status='trial' AND (trial_until IS NULL OR trial_until >= ?1))
         ORDER BY name COLLATE NOCASE, contact_id",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map([now], |r| {
        let addresses: String = r.get(3)?;
        Ok(ContactRow {
            contact_id: r.get(0)?,
            name: r.get(1)?,
            status: r.get(2)?,
            addresses: serde_json::from_str(&addresses).unwrap_or_default(),
        })
    });
    match rows {
        Ok(rows) => rows.flatten().collect(),
        Err(_) => Vec::new(),
    }
}

/// По каждому контакту: последний удачный обмен (входящее или доставленное), последняя неудача, очередь. Неудача и
/// очередь — только свои сообщения (`origin_device` — этот узел): чужие устройства семьи доставляют свои сами.
/// `ts` — секунды (создание), `status_at` — миллисекунды (смена статуса).
fn contact_exchange(node: &Node, me: &str) -> HashMap<String, ContactExchange> {
    let mut out = HashMap::new();
    let Ok(conn) = node.db.lock() else { return out };
    let Ok(mut stmt) = conn.prepare(
        "SELECT contact_id,
                MAX(CASE WHEN direction='in' THEN ts WHEN status='delivered' THEN MAX(ts, status_at / 1000) END),
                MAX(CASE WHEN direction='out' AND status='failed' AND origin_device=?1 THEN MAX(ts, status_at / 1000) END),
                SUM(CASE WHEN direction='out' AND status='queued' AND origin_device=?1 THEN 1 ELSE 0 END),
                SUM(CASE WHEN direction='out' AND status='queued' AND origin_device=?1 AND attempts>0 THEN 1 ELSE 0 END)
         FROM family_contact_messages GROUP BY contact_id",
    ) else {
        return out;
    };
    let rows = stmt.query_map([me], |r| {
        Ok((
            r.get::<_, String>(0)?,
            ContactExchange {
                last_ok: r.get(1)?,
                last_failed: r.get(2)?,
                queued: r.get::<_, Option<i64>>(3)?.unwrap_or(0).max(0) as usize,
                retrying: r.get::<_, Option<i64>>(4)?.unwrap_or(0).max(0) as usize,
            },
        ))
    });
    if let Ok(rows) = rows {
        out.extend(rows.flatten());
    }
    out
}

// ---------- Сборка ----------

/// Карта сети из текущего состояния узла (без сети и без `await`).
pub fn build(node: &Node, now: i64) -> Topology {
    let identity = node.identity();
    let me = identity.device_id.clone();
    let advertise_url = node.advertise_url();
    let network_id = node.network_id();
    let reach = crate::reach::status(node);
    let links = crate::tunnel::links(node);
    let peers = crate::discovery::list(node);
    let lan_ip = crate::reach::current_lan_ip();
    let local_ip = crate::discovery::local_ip()
        .and_then(|s| s.parse::<IpAddr>().ok())
        .filter(|ip| !ip.is_unspecified());
    let interval = crate::sync::sync_interval_secs(node) as i64;
    let fresh_secs = FRESH_SECS.max(interval.saturating_mul(2));
    let hub = crate::tunnel::hub_enabled(node);
    let contacts_hub = crate::tunnel::hub_contacts_enabled(node);

    let family = network_id
        .as_deref()
        .map(|net| family_rows(node, net, &me))
        .unwrap_or_default();
    let known_family = network_id
        .as_deref()
        .map(|net| known_family_ids(node, net))
        .unwrap_or_default();
    let seen = crate::sync::peers_seen(node);
    let contacts = contact_rows(node, now);
    let exchange = contact_exchange(node, &me);

    let advertise = classify(&advertise_url);
    let advertise_current = host_ip(&advertise_url).and_then(|adv| {
        let current: Vec<IpAddr> = [lan_ip, local_ip]
            .into_iter()
            .flatten()
            .map(|ip| ip.to_canonical())
            .collect();
        (!current.is_empty()).then(|| current.contains(&adv.to_canonical()))
    });
    let this = ThisNode {
        advertise,
        advertise_auto: node.advertise_auto.load(Ordering::Relaxed),
        advertise_current,
        local_address: local_address_kind(lan_ip.or(local_ip)),
        listening: node.peer_listening.load(Ordering::Relaxed),
        dual_stack: node.peer_dual_stack.load(Ordering::Relaxed),
        in_family: network_id.is_some(),
        external_allowed: crate::reach::external_allowed(node),
        reach_enabled: reach["enabled"] == Value::Bool(true),
        upnp: reach["upnp"]["state"]
            .as_str()
            .unwrap_or("unknown")
            .to_string(),
        ipv6: reach["ipv6"].as_array().is_some_and(|a| !a.is_empty()),
        public_address: crate::reach::advertised_publicly(&advertise_url),
        hub,
        contacts_hub,
        hub_client: crate::tunnel::client_enabled(node),
    };

    let mut this_roles = Vec::new();
    if hub {
        this_roles.push("hub");
    }
    if contacts_hub {
        this_roles.push("contacts_hub");
    }
    let mut nodes = vec![TNode {
        id: "this".into(),
        kind: "this",
        name: identity.name.clone(),
        short_id: Some(short_id(&me)),
        roles: this_roles,
        online: Some(true),
        address_kind: advertise,
        relation: None,
    }];
    let mut edges = Vec::new();
    let mut truncated = Truncated::default();

    // Соседи по UDP: device_id -> секунд назад.
    let heard: HashMap<&str, i64> = peers
        .iter()
        .filter_map(|p| {
            Some((
                p["device_id"].as_str()?,
                p["last_seen_secs_ago"].as_i64().unwrap_or(0),
            ))
        })
        .collect();
    let slot_ago: HashMap<&str, i64> = links
        .hub_slots
        .iter()
        .map(|(k, a)| (k.as_str(), *a))
        .collect();
    let hub_ago: HashMap<&str, i64> = links.hubs.iter().map(|(k, a)| (k.as_str(), *a)).collect();
    let contact_hub_ago: HashMap<&str, i64> = links
        .contact_hubs
        .iter()
        .map(|(k, a)| (k.as_str(), *a))
        .collect();

    // ----- Устройства семьи -----
    truncated.family = family.len().saturating_sub(MAX_FAMILY);
    let mut hub_link_edges = Vec::new();
    for (i, row) in family.iter().take(MAX_FAMILY).enumerate() {
        let id = format!("family-{}", i + 1);
        let route = row.address.as_deref().map(classify).unwrap_or(via::NONE);
        let last_sync_ago = secs_ago(row.last_success.as_deref(), now);
        let last_inbound_ago = seen
            .get(&row.device_id)
            .and_then(|s| s.inbound_at)
            .map(|t| (now - t).max(0));
        let attempted = row.last_attempt.is_some();
        // Последняя попытка не удалась: ошибка записана при последней попытке (успех её затирает).
        let failed = row.last_error.is_some();
        let last_attempt_ago = secs_ago(row.last_attempt.as_deref(), now);
        // Устройство само синхронизируется с этим узлом (например, из-за CGNAT до него не достучаться): связь есть, если
        // входящий запрос свежий и либо пришёл после нашей последней попытки, либо свежей исходящей связи нет вовсе
        // (до устройства не достучаться, но оно тянет данные само). Иначе — исходящая неудача новее: устройство пропало.
        let inbound_link = last_inbound_ago.is_some_and(|a| {
            a <= fresh_secs
                && (last_attempt_ago.is_none_or(|t| a < t)
                    || last_sync_ago.is_none_or(|s| s > fresh_secs))
        });
        let edge_status = if inbound_link {
            status::OK
        } else if failed {
            status::FAILING
        } else {
            match last_sync_ago.or(last_inbound_ago) {
                Some(a) if a <= fresh_secs => status::OK,
                Some(_) => status::STALE,
                None if attempted => status::FAILING,
                None => status::NEVER,
            }
        };
        let nearby = heard.get(row.device_id.as_str()).copied();
        let as_slot = slot_ago.get(row.device_id.as_str()).copied();
        let as_hub = hub_ago.get(row.device_id.as_str()).copied();
        let live =
            nearby.is_some() || as_slot.is_some() || as_hub.is_some() || edge_status == status::OK;
        let online = if live {
            Some(true)
        } else if edge_status == status::FAILING {
            Some(false)
        } else {
            None
        };
        let mut roles = Vec::new();
        if as_hub.is_some() {
            roles.push("hub");
        }
        nodes.push(TNode {
            id: id.clone(),
            kind: "family",
            name: row.name.clone(),
            short_id: Some(short_id(&row.device_id)),
            roles,
            online,
            address_kind: route,
            relation: None,
        });
        edges.push(TEdge {
            from: "this".into(),
            to: id.clone(),
            kind: "family",
            via: route,
            status: edge_status,
            last_contact_ago: min_opt([last_sync_ago, last_inbound_ago, nearby, as_slot, as_hub]),
            last_sync_ago,
            last_inbound_ago,
            seen_nearby: nearby.is_some(),
            routes: Vec::new(),
            queued: 0,
        });
        if let Some(ago) = as_slot {
            hub_link_edges.push(hub_link(&id, "this", ago));
        }
        if let Some(ago) = as_hub {
            hub_link_edges.push(hub_link("this", &id, ago));
        }
    }

    // ----- Контакты -----
    truncated.contacts = contacts.len().saturating_sub(MAX_CONTACTS);
    let mut contact_edges = Vec::new();
    for (i, c) in contacts.iter().take(MAX_CONTACTS).enumerate() {
        let id = format!("contact-{}", i + 1);
        let mut routes: Vec<&'static str> = Vec::new();
        for a in &c.addresses {
            let r = classify(a);
            if !routes.contains(&r) {
                routes.push(r);
            }
        }
        // Контакт слышен по UDP в своей сети (их адрес совпадает с объявленным соседом) — значит, напрямую рядом.
        let near = peers.iter().find_map(|p| {
            let url = p["peer_url"].as_str()?.trim_end_matches('/');
            c.addresses
                .iter()
                .any(|a| a.trim_end_matches('/') == url)
                .then(|| p["last_seen_secs_ago"].as_i64().unwrap_or(0))
        });
        let as_relay = contact_hub_ago.get(c.contact_id.as_str()).copied();
        let as_slot = slot_ago
            .get(format!("c-{}", c.contact_id).as_str())
            .copied();
        // Выбранный у контакта путь важнее набора адресов: «только через Tor» не должен выглядеть прямой связью.
        let route = match crate::contact_route::of(node, &c.contact_id).map(|r| r.mode) {
            Ok(Some(crate::contact_route::Mode::Tor)) => via::ONION,
            Ok(Some(crate::contact_route::Mode::Ygg)) => via::YGG,
            Ok(Some(crate::contact_route::Mode::Hub)) => via::RELAY,
            _ => contact_via(&routes, near.is_some()),
        };
        let ex = exchange.get(&c.contact_id);
        let last_ok = ex.and_then(|e| e.last_ok).map(|t| (now - t).max(0));
        let last_failed = ex.and_then(|e| e.last_failed).map(|t| (now - t).max(0));
        let retrying = ex.is_some_and(|e| e.retrying > 0);
        let failed_after_ok = match (last_failed, last_ok) {
            (Some(f), Some(o)) => f < o,
            (Some(_), None) => true,
            _ => false,
        };
        let edge_status = if retrying || failed_after_ok {
            status::FAILING
        } else {
            match last_ok {
                Some(a) if a <= CONTACT_FRESH_SECS => status::OK,
                Some(_) => status::STALE,
                None => status::NEVER,
            }
        };
        let live = near.is_some() || as_relay.is_some() || as_slot.is_some();
        let mut roles = Vec::new();
        if as_relay.is_some() {
            roles.push("relay");
        }
        nodes.push(TNode {
            id: id.clone(),
            kind: "contact",
            name: c.name.clone(),
            short_id: None,
            roles,
            online: if live || edge_status == status::OK {
                Some(true)
            } else if edge_status == status::FAILING {
                Some(false)
            } else {
                None
            },
            address_kind: route,
            relation: match c.status.as_str() {
                "friend" => Some("friend"),
                "neighbor" => Some("neighbor"),
                _ => Some("trial"),
            },
        });
        contact_edges.push(TEdge {
            from: "this".into(),
            to: id.clone(),
            kind: "contact",
            via: route,
            status: edge_status,
            last_contact_ago: min_opt([last_ok, near, as_relay, as_slot]),
            last_sync_ago: None,
            last_inbound_ago: None,
            seen_nearby: near.is_some(),
            routes,
            queued: ex.map(|e| e.queued).unwrap_or(0),
        });
        if let Some(ago) = as_relay {
            hub_link_edges.push(hub_link("this", &id, ago));
        }
        if let Some(ago) = as_slot {
            hub_link_edges.push(hub_link(&id, "this", ago));
        }
    }

    // ----- Соседи по UDP, которых нет среди устройств семьи -----
    let family_ids: Vec<&str> = family.iter().map(|r| r.device_id.as_str()).collect();
    let mut nearby: Vec<&Value> = peers
        .iter()
        .filter(|p| {
            p["device_id"]
                .as_str()
                .is_some_and(|d| !family_ids.contains(&d))
        })
        // Контакт, найденный по адресу, уже показан как контакт.
        .filter(|p| {
            let url = p["peer_url"]
                .as_str()
                .unwrap_or_default()
                .trim_end_matches('/');
            !contacts
                .iter()
                .any(|c| c.addresses.iter().any(|a| a.trim_end_matches('/') == url))
        })
        .collect();
    truncated.nearby = nearby.len().saturating_sub(MAX_NEARBY);
    nearby.truncate(MAX_NEARBY);
    let mut nearby_edges = Vec::new();
    for (i, p) in nearby.iter().enumerate() {
        let id = format!("nearby-{}", i + 1);
        let ago = p["last_seen_secs_ago"].as_i64().unwrap_or(0);
        nodes.push(TNode {
            id: id.clone(),
            kind: "nearby",
            name: p["name"].as_str().unwrap_or_default().to_string(),
            short_id: None,
            roles: Vec::new(),
            online: Some(true),
            address_kind: p["peer_url"].as_str().map(classify).unwrap_or(via::NONE),
            // Семья — только устройство, известное по device_id как не отозванное; совпадение network_id в анонсе
            // (его может прислать кто угодно) или отозванное устройство — `other`.
            relation: Some(
                if p["device_id"]
                    .as_str()
                    .is_some_and(|d| known_family.contains(d))
                {
                    "family"
                } else {
                    "other"
                },
            ),
        });
        nearby_edges.push(TEdge {
            from: "this".into(),
            to: id,
            kind: "nearby",
            via: via::LAN,
            status: status::OK,
            last_contact_ago: Some(ago),
            last_sync_ago: None,
            last_inbound_ago: None,
            seen_nearby: true,
            routes: Vec::new(),
            queued: 0,
        });
    }

    edges.extend(hub_link_edges);
    edges.extend(contact_edges);
    edges.extend(nearby_edges);
    Topology {
        checked_at: now,
        this,
        nodes,
        edges,
        truncated,
    }
}

fn hub_link(from: &str, to: &str, ago: i64) -> TEdge {
    TEdge {
        from: from.into(),
        to: to.into(),
        kind: "hub_link",
        via: via::RELAY,
        status: status::OK,
        last_contact_ago: Some(ago),
        last_sync_ago: None,
        last_inbound_ago: None,
        seen_nearby: false,
        routes: Vec::new(),
        queued: 0,
    }
}

/// Каким путём вероятнее всего идёт связь с контактом: слышен рядом — своя сеть; иначе первый адрес, доступный
/// из интернета (у другой семьи адрес её своей сети отсюда обычно недоступен), затем посредник, затем своя сеть.
fn contact_via(routes: &[&'static str], near: bool) -> &'static str {
    if near {
        return via::LAN;
    }
    for preferred in [
        via::INTERNET,
        via::IPV6,
        via::YGG,
        via::RELAY,
        via::LAN,
        via::SAME_COMPUTER,
        via::ONION,
    ] {
        if routes.contains(&preferred) {
            return preferred;
        }
    }
    via::NONE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_node(dir: &std::path::Path, advertise: &str) -> Arc<Node> {
        Node::open(crate::NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "Мой ПК".into(),
            local_port: 0,
            peer_port: 4061,
            advertise_url: Some(advertise.into()),
        })
        .unwrap()
    }

    fn add_device(node: &Node, id: &str, name: &str, address: Option<&str>, joined: &str) {
        let net = node.network_id().unwrap();
        node.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at)
                 VALUES(?1, ?2, ?3, 'pk-secret', 'active', ?4, ?5)",
                rusqlite::params![id, net, name, address, joined],
            )
            .unwrap();
    }

    fn mark_sync(
        node: &Node,
        id: &str,
        attempt_ago: i64,
        success_ago: Option<i64>,
        error: Option<&str>,
    ) {
        let at = |ago: i64| (chrono::Utc::now() - chrono::Duration::seconds(ago)).to_rfc3339();
        node.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO peer_sync(peer_device_id, last_attempt_at, last_success_at, last_error) VALUES(?1, ?2, ?3, ?4)",
                rusqlite::params![id, at(attempt_ago), success_ago.map(at), error],
            )
            .unwrap();
    }

    fn mark_sync_again(
        node: &Node,
        id: &str,
        attempt_ago: i64,
        success_ago: Option<i64>,
        error: Option<&str>,
    ) {
        node.db
            .lock()
            .unwrap()
            .execute("DELETE FROM peer_sync WHERE peer_device_id=?1", [id])
            .unwrap();
        mark_sync(node, id, attempt_ago, success_ago, error);
    }

    fn add_contact(
        node: &Node,
        id: &str,
        name: &str,
        status: &str,
        addresses: &[&str],
        trial_until: Option<i64>,
    ) {
        node.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO family_contacts(contact_id, name, their_key, addresses, direction, status, trial_until, requested_at, updated_at)
                 VALUES(?1, ?2, 'their-secret-key', ?3, 'out', ?4, ?5, 0, 0)",
                rusqlite::params![id, name, serde_json::to_string(addresses).unwrap(), status, trial_until],
            )
            .unwrap();
    }

    fn add_message(
        node: &Node,
        contact: &str,
        direction: &str,
        status: &str,
        ts: i64,
        attempts: i64,
    ) {
        let me = node.identity().device_id;
        node.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO family_contact_messages(message_id, contact_id, direction, body, ts, delivered, status, attempts, origin_device, status_at)
                 VALUES(?1, ?2, ?3, 'тело', ?4, 0, ?5, ?6, ?7, ?8)",
                rusqlite::params![uuid::Uuid::new_v4().to_string(), contact, direction, ts, status, attempts, me, ts * 1000],
            )
            .unwrap();
    }

    fn node_by<'a>(t: &'a Topology, name: &str) -> &'a TNode {
        t.nodes
            .iter()
            .find(|n| n.name == name)
            .unwrap_or_else(|| panic!("узел {name}: {:?}", t.nodes))
    }

    fn edge_to<'a>(t: &'a Topology, id: &str, kind: &str) -> &'a TEdge {
        t.edges
            .iter()
            .find(|e| e.kind == kind && (e.to == id || e.from == id))
            .unwrap_or_else(|| panic!("ребро {kind} {id}: {:?}", t.edges))
    }

    #[test]
    fn addresses_are_classified_by_real_kind() {
        for (a, v) in [
            ("http://127.0.0.1:4061", via::SAME_COMPUTER),
            ("http://[::1]:4061", via::SAME_COMPUTER),
            ("http://192.168.1.9:4061", via::LAN),
            ("http://10.0.0.2:4061/", via::LAN),
            ("http://100.80.1.2:4061", via::LAN),
            ("http://[fd00::5]:4061", via::LAN),
            ("http://[fe80::1]:4061", via::LAN),
            ("http://mypc.lan:4061", via::LAN),
            ("http://nas.local", via::LAN),
            ("http://[2001:db8::5]:4061", via::IPV6),
            ("http://[200:dead::1]:4061", via::YGG),
            ("http://203.0.113.7:4100", via::INTERNET),
            ("https://node.example.org", via::INTERNET),
            ("http://abcdef.onion", via::ONION),
            ("http://203.0.113.7:4100/t/dev-1", via::RELAY),
            ("http://localhost:4061", via::SAME_COMPUTER),
            ("http://LocalHost", via::SAME_COMPUTER),
            ("http://app.localhost:4061", via::SAME_COMPUTER),
            ("http://[fe80::1%25eth0]:4061", via::LAN),
            ("http://[fe80::1%eth0]:4061", via::LAN),
            ("http://[2001:db8::5%25eth0]:4061", via::IPV6),
            ("http://192.0.0.4:4061", via::LAN),
            ("http://198.18.0.5:4061", via::LAN),
            ("ftp://192.168.1.9", via::NONE),
            ("не адрес", via::NONE),
            ("", via::NONE),
        ] {
            assert_eq!(classify(a), v, "{a}");
        }
        assert_eq!(local_address_kind(None), "none");
        assert_eq!(
            local_address_kind(Some("192.168.1.5".parse().unwrap())),
            "lan"
        );
        assert_eq!(
            local_address_kind(Some("100.70.0.3".parse().unwrap())),
            "cgnat"
        );
        assert_eq!(
            local_address_kind(Some("169.254.2.2".parse().unwrap())),
            "link_local"
        );
        assert_eq!(
            local_address_kind(Some("203.0.113.5".parse().unwrap())),
            "public"
        );
    }

    #[test]
    fn lone_node_is_only_this_computer() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), "http://192.168.1.5:4061");
        let t = build(&node, crate::crypto::now_unix());
        assert_eq!(t.nodes.len(), 1);
        assert_eq!(t.nodes[0].id, "this");
        assert_eq!(t.nodes[0].kind, "this");
        assert_eq!(t.nodes[0].address_kind, via::LAN);
        assert!(t.edges.is_empty());
        assert!(!t.this.in_family && !t.this.advertise_auto && !t.this.hub);
        assert_eq!(t.this.advertise, via::LAN);
        assert!(!t.this.public_address && !t.this.external_allowed);
    }

    /// Устройства семьи: способ связи — по адресу, которым идёт синхронизация; свежесть — по её исходу; UDP-сосед и
    /// посредник — живые признаки. Контакты: способ — по их адресам и соседству, свежесть — по обмену и очереди.
    #[test]
    fn family_contacts_hub_and_nearby_from_node_state() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), "http://192.168.1.5:4061");
        crate::sync::create_network(&node, "Семья").unwrap();
        let net = node.network_id().unwrap();
        let now = crate::crypto::now_unix();
        add_device(
            &node,
            "aaaaaaaa-lan-ok",
            "Ноутбук",
            Some("http://192.168.1.20:4061"),
            "2026-12-01T00:00:00Z",
        );
        add_device(
            &node,
            "bbbbbbbb-v6-stale",
            "Телефон",
            Some("http://[2001:db8::7]:4061"),
            "2026-12-02T00:00:00Z",
        );
        add_device(
            &node,
            "cccccccc-vps-fail",
            "VPS",
            Some("https://node.example.org"),
            "2026-12-03T00:00:00Z",
        );
        add_device(
            &node,
            "dddddddd-none",
            "Старый",
            None,
            "2026-12-04T00:00:00Z",
        );
        add_device(
            &node,
            "eeeeeeee-hub-client",
            "Дача",
            Some("http://192.168.50.2:4061"),
            "2026-12-05T00:00:00Z",
        );
        mark_sync(&node, "aaaaaaaa-lan-ok", 60, Some(60), None);
        mark_sync(&node, "bbbbbbbb-v6-stale", 7200, Some(7200), None);
        mark_sync(
            &node,
            "cccccccc-vps-fail",
            30,
            Some(5000),
            Some("timeout 203.0.113.7"),
        );
        // Отозванное устройство на карту не попадает.
        node.db.lock().unwrap().execute(
            "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at) VALUES('ffff-revoked', ?1, 'Отозван', 'pk', 'revoked', NULL, '2026-12-06T00:00:00Z')",
            [&net],
        ).unwrap();
        // Сосед по UDP: сам «Ноутбук» и чужое устройство рядом.
        {
            let mut d = node.discovered.lock().unwrap();
            d.insert(
                "aaaaaaaa-lan-ok".into(),
                (
                    "Ноутбук".into(),
                    "http://192.168.1.20:4061".into(),
                    net.clone(),
                    now,
                ),
            );
            d.insert(
                "zzzz-foreign".into(),
                (
                    "Чужой ПК".into(),
                    "http://192.168.1.99:4061".into(),
                    String::new(),
                    now - 3,
                ),
            );
        }
        // Мы посредник семьи: «Дача» за NAT держит подключение; «VPS» — посредник для нас.
        node.set_setting("tunnel_hub", "1").unwrap();
        crate::tunnel::test_mark_links(
            &node,
            Some(("eeeeeeee-hub-client", "Дача")),
            Some("cccccccc-vps-fail"),
            Some("c2"),
        );
        // Контакты.
        add_contact(
            &node,
            "c1",
            "Ивановы",
            "friend",
            &["http://192.168.0.10:4061", "http://198.51.100.4:4061"],
            None,
        );
        add_contact(
            &node,
            "c2",
            "Петровы",
            "neighbor",
            &["http://10.1.1.1:4061", "http://198.51.100.9:4061/t/x"],
            None,
        );
        add_contact(
            &node,
            "c3",
            "Пробные",
            "trial",
            &["http://[2001:db8::99]:4061"],
            Some(now + 3600),
        );
        add_contact(
            &node,
            "c4",
            "Истёкшие",
            "trial",
            &["http://198.51.100.5:4061"],
            Some(now - 10),
        );
        add_contact(
            &node,
            "c5",
            "Запрос",
            "requested",
            &["http://198.51.100.6:4061"],
            None,
        );
        add_message(&node, "c1", "in", "delivered", now - 120, 0);
        add_message(&node, "c2", "out", "queued", now - 50, 3);
        add_message(&node, "c2", "in", "delivered", now - 90_000, 0);

        let t = build(&node, now);
        assert!(
            t.this.in_family && t.this.hub && t.this.external_allowed,
            "посредник принимает интернет"
        );
        assert_eq!(t.nodes[0].roles, vec!["hub"]);

        let lan = node_by(&t, "Ноутбук");
        assert_eq!(
            (lan.kind, lan.address_kind, lan.online),
            ("family", via::LAN, Some(true))
        );
        assert_eq!(lan.short_id.as_deref(), Some("aaaaaa"));
        let e = edge_to(&t, &lan.id, "family");
        assert_eq!(
            (e.via, e.status, e.seen_nearby),
            (via::LAN, status::OK, true)
        );
        assert!(
            e.last_sync_ago.is_some_and(|a| (55..=120).contains(&a)),
            "{e:?}"
        );
        assert!(
            e.last_contact_ago.is_some_and(|a| a <= 5),
            "UDP свежее синхронизации: {e:?}"
        );

        let v6 = node_by(&t, "Телефон");
        let e = edge_to(&t, &v6.id, "family");
        assert_eq!((e.via, e.status), (via::IPV6, status::STALE));
        assert_eq!(v6.online, None);

        let vps = node_by(&t, "VPS");
        let e = edge_to(&t, &vps.id, "family");
        assert_eq!((e.via, e.status), (via::INTERNET, status::FAILING));
        assert_eq!(vps.roles, vec!["hub"], "к нему подключён этот узел");
        assert_eq!(vps.online, Some(true), "подключение к посреднику живо");
        let link = t
            .edges
            .iter()
            .find(|e| e.kind == "hub_link" && e.to == vps.id)
            .unwrap();
        assert_eq!(
            (link.from.as_str(), link.via, link.status),
            ("this", via::RELAY, status::OK)
        );

        let none = node_by(&t, "Старый");
        let e = edge_to(&t, &none.id, "family");
        assert_eq!(
            (e.via, e.status, e.last_contact_ago),
            (via::NONE, status::NEVER, None)
        );

        let dacha = node_by(&t, "Дача");
        let link = t
            .edges
            .iter()
            .find(|e| e.kind == "hub_link" && e.from == dacha.id)
            .unwrap();
        assert_eq!(link.to, "this", "подключается к этому узлу-посреднику");
        assert_eq!(dacha.online, Some(true));
        assert!(t.nodes.iter().all(|n| n.name != "Отозван"));

        let c1 = node_by(&t, "Ивановы");
        assert_eq!(
            (c1.kind, c1.relation, c1.address_kind),
            ("contact", Some("friend"), via::INTERNET)
        );
        let e = edge_to(&t, &c1.id, "contact");
        assert_eq!(
            (e.status, e.routes.clone(), e.queued),
            (status::OK, vec![via::LAN, via::INTERNET], 0)
        );
        assert!(e.last_contact_ago.is_some_and(|a| (115..=125).contains(&a)));

        let c2 = node_by(&t, "Петровы");
        assert_eq!(c2.roles, vec!["relay"]);
        let e = edge_to(&t, &c2.id, "contact");
        assert_eq!(
            (e.via, e.status, e.queued),
            (via::RELAY, status::FAILING, 1),
            "очередь с повторами"
        );
        assert!(t
            .edges
            .iter()
            .any(|e| e.kind == "hub_link" && e.from == "this" && e.to == c2.id));

        let c3 = node_by(&t, "Пробные");
        assert_eq!(c3.relation, Some("trial"));
        assert_eq!(edge_to(&t, &c3.id, "contact").status, status::NEVER);
        assert!(
            t.nodes
                .iter()
                .all(|n| n.name != "Истёкшие" && n.name != "Запрос"),
            "истёкший пробный срок и запросы не показываются"
        );

        let foreign = node_by(&t, "Чужой ПК");
        assert_eq!(
            (foreign.kind, foreign.relation, foreign.online),
            ("nearby", Some("other"), Some(true))
        );
        assert_eq!(edge_to(&t, &foreign.id, "nearby").via, via::LAN);
        assert_eq!(
            t.nodes.iter().filter(|n| n.kind == "nearby").count(),
            1,
            "устройство семьи не дублируется как сосед"
        );

        // Ни адресов, ни ключей, ни полных id, ни текста ошибки.
        let text = serde_json::to_string(&t).unwrap();
        let identity = node.identity();
        for secret in [
            "192.168",
            "198.51",
            "203.0.113",
            "2001:db8",
            "example.org",
            "4061",
            "/t/",
            "pk-secret",
            "their-secret-key",
            "timeout",
            identity.device_id.as_str(),
            identity.public_key.as_str(),
            identity.private_key_b64.as_str(),
            node.local_token.as_str(),
            "aaaaaaaa-lan-ok",
            "zzzz-foreign",
            net.as_str(),
            "\"c1\"",
            "\"c2\"",
        ] {
            assert!(
                !text.contains(secret),
                "в ответе не должно быть «{secret}»: {text}"
            );
        }
    }

    #[test]
    fn contact_seen_nearby_goes_through_lan_and_failed_delivery_counts() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), "http://192.168.1.5:4061");
        let now = crate::crypto::now_unix();
        add_contact(
            &node,
            "n1",
            "Соседи",
            "neighbor",
            &["http://192.168.1.40:4061", "http://198.51.100.7:4061"],
            None,
        );
        add_message(&node, "n1", "in", "delivered", now - 100, 0);
        add_message(&node, "n1", "out", "failed", now - 10, 5);
        node.discovered.lock().unwrap().insert(
            "their-device".into(),
            (
                "Соседи-ПК".into(),
                "http://192.168.1.40:4061/".into(),
                "other-net".into(),
                now,
            ),
        );
        let t = build(&node, now);
        let n = node_by(&t, "Соседи");
        let e = edge_to(&t, &n.id, "contact");
        assert_eq!(
            (e.via, e.seen_nearby, e.status),
            (via::LAN, true, status::FAILING),
            "{e:?}"
        );
        assert!(
            t.nodes.iter().all(|n| n.kind != "nearby"),
            "контакт рядом не дублируется соседом"
        );
    }

    /// Устройство за CGNAT само тянет данные: исходящая синхронизация к нему не проходит, но свежий входящий запрос —
    /// связь есть (`ok`, в сети). Давний входящий запрос — не «ok».
    #[test]
    fn inbound_pull_counts_as_link_for_device_behind_nat() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), "http://192.168.1.5:4061");
        crate::sync::create_network(&node, "Семья").unwrap();
        let now = crate::crypto::now_unix();
        add_device(
            &node,
            "nat-phone",
            "Телефон",
            Some("http://10.20.0.7:4061"),
            "2026-12-01T00:00:00Z",
        );
        add_device(
            &node,
            "pull-only",
            "Планшет",
            Some("http://10.20.0.8:4061"),
            "2026-12-02T00:00:00Z",
        );
        add_device(
            &node,
            "old-inbound",
            "Старый",
            Some("http://10.20.0.9:4061"),
            "2026-12-03T00:00:00Z",
        );
        mark_sync(&node, "nat-phone", 20, None, Some("connect timeout"));
        mark_sync(&node, "old-inbound", 20, None, Some("connect timeout"));
        // Обе стороны связывались, потом устройство пропало: наша неудача новее его входящего запроса.
        add_device(
            &node,
            "went-off",
            "Ноутбук",
            Some("http://10.20.0.10:4061"),
            "2026-12-04T00:00:00Z",
        );
        mark_sync(&node, "went-off", 10, Some(60), Some("connect refused"));
        let t = build(&node, now);
        assert_eq!(
            edge_to(&t, &node_by(&t, "Телефон").id, "family").status,
            status::FAILING,
            "до входящего запроса"
        );

        crate::sync::note_inbound(&node, "nat-phone", true);
        crate::sync::note_inbound(&node, "pull-only", false);
        crate::sync::note_inbound(&node, "old-inbound", false);
        crate::sync::test_set_inbound_at(&node, "old-inbound", now - 10_000);
        crate::sync::test_set_inbound_at(&node, "went-off", now - 30);
        let t = build(&node, now);
        let phone = node_by(&t, "Телефон");
        let e = edge_to(&t, &phone.id, "family");
        assert_eq!((e.status, phone.online), (status::OK, Some(true)), "{e:?}");
        assert!(
            e.last_inbound_ago.is_some_and(|a| a <= 5)
                && e.last_contact_ago.is_some_and(|a| a <= 5),
            "{e:?}"
        );
        assert_eq!(e.last_sync_ago, None);
        let tab = node_by(&t, "Планшет");
        assert_eq!(
            (edge_to(&t, &tab.id, "family").status, tab.online),
            (status::OK, Some(true)),
            "своих попыток не было"
        );
        let old = node_by(&t, "Старый");
        let e = edge_to(&t, &old.id, "family");
        assert_eq!(
            (e.status, old.online),
            (status::FAILING, Some(false)),
            "давний входящий запрос связь не подтверждает"
        );
        assert!(e.last_inbound_ago.is_some_and(|a| a >= 9_990));
        let off = node_by(&t, "Ноутбук");
        let e = edge_to(&t, &off.id, "family");
        assert_eq!(
            (e.status, off.online),
            (status::FAILING, Some(false)),
            "исходящая неудача новее входящего: {e:?}"
        );
        // Тот же телефон за CGNAT: наша попытка после его запроса снова не удалась, но свежей исходящей связи нет —
        // связь по-прежнему есть (без «мигания» ok/failing между попытками).
        mark_sync_again(&node, "nat-phone", 1, None, Some("connect timeout"));
        crate::sync::test_set_inbound_at(&node, "nat-phone", now - 100);
        let t = build(&node, now);
        assert_eq!(
            edge_to(&t, &node_by(&t, "Телефон").id, "family").status,
            status::OK
        );
    }

    /// Сосед по UDP — `family` только если его device_id известен как не отозванный член семьи; совпадение network_id
    /// в анонсе и отозванное устройство — `other`. Неудача доставки чужого устройства семьи — не неудача этого узла.
    #[test]
    fn nearby_relation_by_known_device_and_failures_only_own() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), "http://192.168.1.5:4061");
        crate::sync::create_network(&node, "Семья").unwrap();
        let net = node.network_id().unwrap();
        let now = crate::crypto::now_unix();
        for (id, status) in [("dev-pending", "pending"), ("dev-revoked", "revoked")] {
            node.db.lock().unwrap().execute(
                "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at) VALUES(?1, ?2, ?1, 'pk', ?3, NULL, '2026-12-06T00:00:00Z')",
                rusqlite::params![id, net, status],
            ).unwrap();
        }
        {
            let mut d = node.discovered.lock().unwrap();
            d.insert(
                "dev-pending".into(),
                (
                    "Новый".into(),
                    "http://192.168.1.60:4061".into(),
                    net.clone(),
                    now,
                ),
            );
            d.insert(
                "dev-revoked".into(),
                (
                    "Отозванный".into(),
                    "http://192.168.1.61:4061".into(),
                    net.clone(),
                    now,
                ),
            );
            d.insert(
                "spoofer".into(),
                (
                    "Подделка".into(),
                    "http://192.168.1.62:4061".into(),
                    net.clone(),
                    now,
                ),
            );
        }
        let t = build(&node, now);
        assert_eq!(node_by(&t, "Новый").relation, Some("family"));
        assert_eq!(node_by(&t, "Отозванный").relation, Some("other"));
        assert_eq!(
            node_by(&t, "Подделка").relation,
            Some("other"),
            "network_id из UDP ничего не доказывает"
        );

        add_contact(
            &node,
            "c9",
            "Друзья",
            "friend",
            &["http://198.51.100.4:4061"],
            None,
        );
        add_message(&node, "c9", "in", "delivered", now - 100, 0);
        // Сообщение другого устройства семьи не дошло — не наша неудача.
        node.db.lock().unwrap().execute(
            "INSERT INTO family_contact_messages(message_id, contact_id, direction, body, ts, delivered, status, attempts, origin_device, status_at)
             VALUES('m-other', 'c9', 'out', 'тело', ?1, 0, 'failed', 5, 'other-device', ?2)",
            rusqlite::params![now - 10, (now - 10) * 1000],
        ).unwrap();
        let t = build(&node, now);
        assert_eq!(
            edge_to(&t, &node_by(&t, "Друзья").id, "contact").status,
            status::OK
        );
        add_message(&node, "c9", "out", "failed", now - 5, 5);
        let t = build(&node, now);
        assert_eq!(
            edge_to(&t, &node_by(&t, "Друзья").id, "contact").status,
            status::FAILING,
            "своя неудача"
        );
    }

    #[test]
    fn long_lists_are_truncated_and_counted() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), "http://192.168.1.5:4061");
        crate::sync::create_network(&node, "Семья").unwrap();
        for i in 0..(MAX_FAMILY + 3) {
            add_device(
                &node,
                &format!("dev-{i:03}"),
                &format!("У{i}"),
                None,
                &format!("2026-12-01T00:00:{:02}Z", i % 60),
            );
        }
        let t = build(&node, crate::crypto::now_unix());
        assert_eq!(
            t.nodes.iter().filter(|n| n.kind == "family").count(),
            MAX_FAMILY
        );
        assert_eq!(t.truncated.family, 3);
    }

    #[tokio::test]
    async fn topology_route_requires_local_token_and_has_stable_shape() {
        use tower::ServiceExt;
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), "http://192.168.1.5:4061");
        let router = crate::api::local_router(Arc::clone(&node));
        let request = |token: Option<&str>| {
            let mut b = axum::http::Request::builder().uri("/api/network/topology");
            if let Some(t) = token {
                b = b.header("x-dpp-token", t);
            }
            b.body(axum::body::Body::empty()).unwrap()
        };
        let res = router.clone().oneshot(request(None)).await.unwrap();
        assert_eq!(res.status(), axum::http::StatusCode::UNAUTHORIZED);
        let res = router
            .clone()
            .oneshot(request(Some("not-the-token")))
            .await
            .unwrap();
        assert_eq!(res.status(), axum::http::StatusCode::UNAUTHORIZED);
        let res = router
            .clone()
            .oneshot(request(Some(&node.local_token)))
            .await
            .unwrap();
        assert_eq!(res.status(), axum::http::StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        for key in ["checked_at", "this", "nodes", "edges", "truncated"] {
            assert!(v.get(key).is_some(), "{key}: {v}");
        }
        for key in [
            "advertise",
            "advertise_auto",
            "advertise_current",
            "local_address",
            "listening",
            "dual_stack",
            "in_family",
            "external_allowed",
            "reach_enabled",
            "upnp",
            "ipv6",
            "public_address",
            "hub",
            "contacts_hub",
            "hub_client",
        ] {
            assert!(v["this"].get(key).is_some(), "this.{key}: {v}");
        }
        assert_eq!(v["nodes"][0]["id"], "this");
        let text = String::from_utf8_lossy(&body);
        assert!(
            !text.contains(&node.local_token) && !text.contains("192.168.1.5"),
            "{text}"
        );
    }
}
