//! Диагностика сети узла: `GET /api/network/diagnose` (волна 5, блок 2; docs/plans/network-helper-plan-2026-12-22.md).
//!
//! Две части. [`collect`] собирает факты о настоящем узле: слушатель peer-порта, самопроверка порта, адрес в сети,
//! профиль сети и правила брандмауэра Windows (только чтение), UDP-обнаружение, объявленный адрес, «Доступ снаружи»,
//! посредник, устройства семьи (короткая проверка каждого) и контакты других семей. Сетевые пробы идут параллельно,
//! каждая не дольше [`PROBE_TIMEOUT`]; замок базы не держится во время ожидания. [`evaluate`] — чистая функция из фактов
//! в проверки: её проверяют тесты на подменных фактах.
//!
//! В ответе нет адресов, ключей, токенов и текстов ошибок ОС: только стабильные коды, статусы и спокойные фразы.
//! Ничего не меняется: брандмауэр и профиль сети только читаются (реестр и `Get-NetConnectionProfile`).
//! Если факт прочитать не удалось или он неоднозначен, проверка честно говорит `unknown`, а не «всё хорошо».

use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::Json;
use serde::Serialize;
use serde_json::Value;

use crate::db::Node;

/// Предел одной сетевой пробы (самопроверка порта, устройство семьи, чтение профиля и брандмауэра).
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// Сколько устройств семьи проверяется за один вызов (остальные оцениваются по последней синхронизации).
const MAX_FAMILY_PROBES: usize = 32;
/// Синхронизация за последние сутки считается «недавней связью».
const RECENT_SECS: i64 = 24 * 3600;

// ---------- Стабильные коды проверок ----------

/// Слушатель peer-порта: запущен ли, dual-stack или откат на IPv4.
pub const CHECK_PEER_LISTENER: &str = "peer_listener";
/// Самопроверка: peer-порт отвечает с этого же компьютера и это именно этот узел.
pub const CHECK_PORT_LOCAL: &str = "port_local";
/// Адрес устройства в текущей сети (есть ли сеть, своя сеть, мобильная/оператор, напрямую в интернете).
pub const CHECK_LOCAL_ADDRESS: &str = "local_address";
/// Профиль сети Windows: частная, доменная или общедоступная.
pub const CHECK_NETWORK_PROFILE: &str = "network_profile";
/// Правило брандмауэра Windows для peer-порта (и обнаружения).
pub const CHECK_FIREWALL_RULE: &str = "firewall_rule";
/// UDP-обнаружение соседей в своей сети.
pub const CHECK_DISCOVERY: &str = "discovery";
/// Объявленный адрес (`advertise_url`): своя сеть, публичный, сам компьютер.
pub const CHECK_ADVERTISE_URL: &str = "advertise_url";
/// Совпадает ли объявленный адрес с текущим адресом в сети.
pub const CHECK_ADVERTISE_ACTUAL: &str = "advertise_actual";
/// Доступ из интернета: «Доступ снаружи» (UPnP, IPv6), публичный адрес, посредник.
pub const CHECK_EXTERNAL_ACCESS: &str = "external_access";
/// Посредник: этот узел — посредник, подключён к посреднику или не использует его.
pub const CHECK_HUB: &str = "hub";
/// Устройства семьи: есть ли, отвечают ли сейчас, когда была последняя синхронизация.
pub const CHECK_FAMILY_DEVICES: &str = "family_devices";
/// Контакты других семей: есть ли, последний обмен, сообщения в очереди.
pub const CHECK_CONTACTS: &str = "contacts";

/// Все коды в порядке выдачи.
pub const ALL_CHECKS: [&str; 12] = [
    CHECK_PEER_LISTENER,
    CHECK_PORT_LOCAL,
    CHECK_LOCAL_ADDRESS,
    CHECK_NETWORK_PROFILE,
    CHECK_FIREWALL_RULE,
    CHECK_DISCOVERY,
    CHECK_ADVERTISE_URL,
    CHECK_ADVERTISE_ACTUAL,
    CHECK_EXTERNAL_ACCESS,
    CHECK_HUB,
    CHECK_FAMILY_DEVICES,
    CHECK_CONTACTS,
];

// ---------- Ответ ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Fail,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    /// Стабильный код проверки (`CHECK_*`).
    pub code: &'static str,
    pub status: Status,
    /// Стабильный код состояния внутри проверки (для переводов и тестов), например `ipv4_only`.
    pub reason: &'static str,
    pub title: &'static str,
    /// Короткая спокойная фраза без адресов и текстов ошибок.
    pub detail: String,
    /// Что можно сделать; `null`, если ничего делать не нужно.
    pub fix_hint: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// Худший статус проверок: `fail`, если есть хоть одна `fail`; иначе `warn`; иначе `ok`; `unknown` — только
    /// если ни одна проверка не дала ответа.
    pub condition: Status,
    /// Состояние для интерфейса (`normal|restricted|lan_only|offline`, как `NetworkCondition` в вебе).
    pub network_condition: &'static str,
    pub checked_at: i64,
    pub checks: Vec<Check>,
}

/// `condition` из проверок: fail > warn > ok; `unknown` не портит общий итог, если есть другие ответы.
pub fn condition_of(checks: &[Check]) -> Status {
    let has = |s: Status| checks.iter().any(|c| c.status == s);
    if has(Status::Fail) {
        Status::Fail
    } else if has(Status::Warn) {
        Status::Warn
    } else if has(Status::Ok) {
        Status::Ok
    } else {
        Status::Unknown
    }
}

// ---------- Факты ----------

/// Самопроверка peer-порта.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PortProbe {
    /// Не проверялся (слушатель не запущен).
    #[default]
    NotRun,
    /// Ответил этот узел (`/api/peer/health` с нашим device_id).
    OwnNode,
    /// Соединение принято, но HTTP-ответа нет (например, включён TLS).
    Accepts,
    /// Ответил кто-то другой.
    OtherProgram,
    /// Не ответил.
    NoAnswer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Public,
    Private,
    Domain,
}

/// Профиль подключения Windows (`Get-NetConnectionProfile`) и его интерфейс.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetProfile {
    /// `InterfaceIndex`.
    pub index: u32,
    pub category: Category,
}

/// Сетевой интерфейс и его адреса (для сопоставления адреса своей сети с профилем).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub index: u32,
    pub ips: Vec<IpAddr>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NetInfo {
    pub profiles: Vec<NetProfile>,
    pub adapters: Vec<Adapter>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum ProfileFacts {
    /// Не Windows.
    #[default]
    NotWindows,
    /// Чтение ещё идёт.
    Pending,
    /// Windows не ответила.
    Unavailable,
    Read(NetInfo),
}

/// От каких удалённых адресов правило действует целиком: от всей своей сети и/или от всего интернета.
/// Правило только для отдельных адресов (`RA4=203.0.113.5`, `DNS`, один адрес своей сети) не покрывает ни то, ни другое.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct RemoteScope {
    pub lan: bool,
    pub internet: bool,
}

/// Правило без ограничения удалённых адресов.
pub const ANY_REMOTE: RemoteScope = RemoteScope {
    lan: true,
    internet: true,
};

/// Входящее правило брандмауэра, которое может касаться этого узла (своя программа или любая программа).
#[derive(Clone, Debug, PartialEq)]
pub struct FwRule {
    pub allow: bool,
    /// `None` — любой протокол; 6 — TCP, 17 — UDP.
    pub protocol: Option<u16>,
    /// `None` — любой порт; иначе диапазоны (пустой список — только служебные слова вроде `RPC`, порт не подходит).
    pub ports: Option<Vec<(u16, u16)>>,
    /// `None` — все профили.
    pub profiles: Option<Vec<Category>>,
    /// Удалённые адреса (`RA4`/`RA6`).
    pub remote: RemoteScope,
    /// Правило из групповой политики (или MDM), а не локальное.
    pub policy: bool,
    /// Правило именно для нашей программы или с явным списком портов (а не «всё с адресов администраторов»).
    pub targeted: bool,
}

/// Настройки профиля брандмауэра с учётом групповой политики (политика сильнее локальной настройки).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FwProfile {
    /// `EnableFirewall` (`None` — не задано, по умолчанию включён).
    pub enabled: Option<bool>,
    /// `DoNotAllowExceptions=1`: «Блокировать все входящие подключения», разрешающие правила не действуют.
    pub block_all: bool,
    /// `block_all` задан политикой организации.
    pub block_all_by_policy: bool,
    /// `DefaultInboundAction=0`: входящие без подходящего правила пропускаются.
    pub default_allow: bool,
    /// Политика `AllowLocalPolicyMerge=0`: локальные правила не действуют, только правила политики.
    pub local_rules_ignored: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum FirewallFacts {
    #[default]
    NotWindows,
    Unavailable,
    Read {
        /// Домен, частная, общедоступная.
        profiles: [FwProfile; 3],
        rules: Vec<FwRule>,
    },
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct FamilyDevice {
    /// Ответил ли сейчас (`None` — адрес неизвестен или не http/https, не проверялся).
    pub reachable_now: Option<bool>,
    /// Секунд с последней успешной синхронизации.
    pub last_success_ago: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub peer_port: u16,
    pub discovery_port: u16,
    pub listening: bool,
    pub dual_stack: bool,
    pub fallback_reason: Option<String>,
    pub port_probe: PortProbe,
    /// Адрес по маршруту в интернет (`discovery::local_ip`).
    pub local_ip: Option<IpAddr>,
    /// Адрес по маршруту к роутеру (`server::detect_lan_ip`, им узел объявляется при запуске); с VPN может отличаться.
    pub lan_ip: Option<IpAddr>,
    /// Есть глобальный IPv6-адрес по маршруту в интернет (независимо от «Доступа снаружи»).
    pub ipv6_global: bool,
    pub advertise_url: String,
    /// Адрес определён узлом сам (`Node::advertise_auto`): публичный автоадрес интернет не открывает
    /// (`reach::owner_advertised_publicly`).
    pub advertise_auto: bool,
    pub profile: ProfileFacts,
    pub firewall: FirewallFacts,
    /// Сторонние брандмауэры (например, ESET): их правила Windows не показывают и не применяют.
    /// Пустой список — или их нет, или прочитать не удалось (тогда проверки про брандмауэр сами честно говорят `unknown`).
    pub third_party_firewall: Vec<String>,
    pub discovery_state: u8,
    pub neighbors: usize,
    pub neighbors_family: usize,
    pub reach_enabled: bool,
    /// `reach::status` → `upnp.state`: unknown, no_gateway, failed, not_public, mapped.
    pub upnp_state: String,
    /// Глобальный IPv6 есть и peer-порт его слушает.
    pub ipv6_reachable: bool,
    pub hub_enabled: bool,
    pub hub_contacts_enabled: bool,
    pub hub_devices: usize,
    pub client_enabled: bool,
    pub connected_hubs: usize,
    pub connected_contact_hubs: usize,
    pub in_family: bool,
    /// Список устройств семьи прочитать не удалось (база не ответила).
    pub family_unavailable: bool,
    pub family: Vec<FamilyDevice>,
    /// Контакты прочитать не удалось (база не ответила).
    pub contacts_unavailable: bool,
    /// Действующие контакты: друзья, соседи, пробный период, который ещё не истёк.
    pub contacts: usize,
    pub contacts_last_exchange_ago: Option<i64>,
    pub contacts_queued: usize,
}

// ---------- Маршрут ----------

/// Параметры `GET /api/network/diagnose`: `fresh=1` — явная повторная проверка, читать заново (без кэша).
#[derive(Debug, Default, serde::Deserialize)]
pub struct DiagnoseQuery {
    #[serde(default)]
    fresh: Option<String>,
}

/// Явная ли это проверка: `?fresh=1` (или `true`). Старый интерфейс параметра не шлёт — работает по-прежнему.
fn query_fresh(q: &DiagnoseQuery) -> bool {
    matches!(q.fresh.as_deref().map(str::trim), Some("1") | Some("true"))
}

/// GET /api/network/diagnose (только локальный API с токеном).
pub async fn diagnose_route(
    State(node): State<Arc<Node>>,
    Query(q): Query<DiagnoseQuery>,
) -> Json<Report> {
    Json(diagnose_with(&node, query_fresh(&q)).await)
}

pub async fn diagnose(node: &Arc<Node>) -> Report {
    diagnose_with(node, false).await
}

/// Проверка сети. `fresh` — человек сам нажал «Проверить ещё раз»: профиль сети и сторонние брандмауэры
/// читаются заново, не из кэша (иначе минуту после смены «Общедоступная» → «Частная» показывался бы старый ответ).
pub async fn diagnose_with(node: &Arc<Node>, fresh: bool) -> Report {
    let facts = collect_with(node, fresh).await;
    let mut report = evaluate(&facts);
    report.checked_at = crate::crypto::now_unix();
    report
}

// ---------- Сбор фактов ----------

/// Устройство семьи для проверки: id и адрес (адрес в ответ не попадает).
struct FamilyRow {
    device_id: String,
    address: Option<String>,
    last_success_ago: Option<i64>,
}

pub async fn collect(node: &Arc<Node>) -> Facts {
    collect_with(node, false).await
}

pub async fn collect_with(node: &Arc<Node>, fresh: bool) -> Facts {
    let now = crate::crypto::now_unix();
    // Всё синхронное — до первого await: замки базы и состояния отпускаются здесь.
    let listening = node.peer_listening.load(Ordering::Relaxed);
    let dual_stack = node.peer_dual_stack.load(Ordering::Relaxed);
    let fallback_reason = node
        .peer_bind_fallback
        .lock()
        .map(|g| g.clone())
        .unwrap_or(None);
    let local_ip = crate::discovery::local_ip().and_then(|s| s.parse::<IpAddr>().ok());
    let lan_ip = crate::server::detect_lan_ip()
        .parse::<IpAddr>()
        .ok()
        .filter(|ip| !ip.is_loopback());
    let ipv6_global = !crate::reach::global_ipv6().is_empty();
    let peers = crate::discovery::list(node);
    let reach = crate::reach::status(node);
    let tunnel = crate::tunnel::status(node);
    let count = |v: &Value| v.as_array().map(Vec::len).unwrap_or(0);
    let network_id = node.network_id();
    let neighbors_family = family_neighbors(&peers, network_id.as_deref());
    let (family_rows, family_unavailable) =
        match network_id.as_deref().map(|net| family_rows(node, net, now)) {
            None => (Vec::new(), false),
            Some(Ok(rows)) => (rows, false),
            Some(Err(())) => (Vec::new(), true),
        };
    let contact = contact_facts(node, now);
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_string());

    let peer_port = node.peer_port;
    let discovery_port = crate::discovery::DISCOVERY_PORT;
    let my_id = node.identity().device_id;
    let port_probe = async {
        if listening {
            probe_own_port(peer_port, &my_id).await
        } else {
            PortProbe::NotRun
        }
    };
    let family_probe = probe_family(&family_rows);
    let profile = read_profile(fresh);
    let third_party_firewall = read_third_party_firewall(fresh);
    let own: Vec<IpAddr> = [lan_ip, local_ip]
        .into_iter()
        .flatten()
        .filter(usable)
        .collect();
    let firewall = read_firewall(exe, own);
    let (port_probe, reachable, profile, firewall, third_party_firewall) = tokio::join!(
        port_probe,
        family_probe,
        profile,
        firewall,
        third_party_firewall
    );
    let (contacts, contacts_last_exchange_ago, contacts_queued) = contact.unwrap_or_default();

    Facts {
        peer_port,
        discovery_port,
        listening,
        dual_stack,
        fallback_reason,
        port_probe,
        local_ip,
        lan_ip,
        ipv6_global,
        advertise_url: node.advertise_url(),
        advertise_auto: node.advertise_auto.load(Ordering::Relaxed),
        profile,
        firewall,
        third_party_firewall,
        discovery_state: node.discovery_state.load(Ordering::Relaxed),
        neighbors: peers.len(),
        neighbors_family,
        reach_enabled: reach["enabled"] == Value::Bool(true),
        upnp_state: reach["upnp"]["state"]
            .as_str()
            .unwrap_or("unknown")
            .to_string(),
        ipv6_reachable: count(&reach["ipv6"]) > 0,
        hub_enabled: tunnel["hub_enabled"] == Value::Bool(true),
        hub_contacts_enabled: tunnel["hub_contacts_enabled"] == Value::Bool(true),
        hub_devices: count(&tunnel["hub_devices"]),
        client_enabled: tunnel["client_enabled"] == Value::Bool(true),
        connected_hubs: count(&tunnel["connected_hubs"]),
        connected_contact_hubs: count(&tunnel["connected_contact_hubs"]),
        in_family: network_id.is_some(),
        family_unavailable,
        family: family_rows
            .iter()
            .zip(reachable)
            .map(|(row, reachable_now)| FamilyDevice {
                reachable_now,
                last_success_ago: row.last_success_ago,
            })
            .collect(),
        contacts_unavailable: contact.is_none(),
        contacts,
        contacts_last_exchange_ago,
        contacts_queued,
    }
}

/// Соседи из своей семьи: совпадает непустой `network_id`. Без своей семьи — ни одного (соседи без семьи тоже
/// присылают пустой `network_id`, и это не «ваша семья»).
fn family_neighbors(peers: &[Value], network_id: Option<&str>) -> usize {
    let Some(net) = network_id.filter(|n| !n.is_empty()) else {
        return 0;
    };
    peers
        .iter()
        .filter(|p| p["network_id"].as_str() == Some(net))
        .count()
}

/// Активные устройства семьи, кроме себя. Ошибка базы — `Err` (проверка станет `unknown`, а не «никого нет»).
fn family_rows(node: &Node, network_id: &str, now: i64) -> Result<Vec<FamilyRow>, ()> {
    let me = node.identity().device_id;
    let conn = node.db.lock().map_err(|_| ())?;
    let mut stmt = conn
        .prepare(
            "SELECT d.device_id, d.address, s.last_success_at
             FROM devices d LEFT JOIN peer_sync s ON s.peer_device_id=d.device_id
             WHERE d.network_id=?1 AND d.status='active' AND d.device_id<>?2
             ORDER BY d.joined_at",
        )
        .map_err(|_| ())?;
    let rows = stmt
        .query_map(rusqlite::params![network_id, me], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|_| ())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ())?;
    Ok(rows
        .into_iter()
        .map(|(device_id, address, last)| FamilyRow {
            device_id,
            address: address.filter(|a| !a.trim().is_empty()),
            last_success_ago: last
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok())
                .map(|t| (now - t.timestamp()).max(0)),
        })
        .collect())
}

/// Контакты других семей: сколько действующих (друзья, соседи, пробный период до `trial_until`; не запросы, не
/// гости, не истёкшие), секунд с последнего обмена, сколько своих сообщений ждут доставки. Ошибка базы — `None`.
fn contact_facts(node: &Node, now: i64) -> Option<(usize, Option<i64>, usize)> {
    let me = node.identity().device_id;
    let conn = node.db.lock().ok()?;
    let contacts: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM family_contacts
             WHERE status IN ('friend','neighbor') OR (status='trial' AND (trial_until IS NULL OR trial_until >= ?1))",
            [now],
            |r| r.get(0),
        )
        .ok()?;
    // `ts` — секунды (создание), `status_at` — миллисекунды (доставка из очереди).
    let last: Option<i64> = conn
        .query_row(
            "SELECT MAX(CASE WHEN direction='in' THEN ts WHEN status='delivered' THEN MAX(ts, status_at / 1000) END)
             FROM family_contact_messages",
            [],
            |r| r.get(0),
        )
        .ok()?;
    let queued: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM family_contact_messages WHERE direction='out' AND status='queued' AND origin_device=?1",
            [me],
            |r| r.get(0),
        )
        .ok()?;
    Some((
        contacts.max(0) as usize,
        last.map(|t| (now - t).max(0)),
        queued.max(0) as usize,
    ))
}

/// HTTP-клиент проб: без переходов по редиректам (ответ 3xx — «не тот узел»); `direct` — без прокси (для 127.0.0.1:
/// системный прокси Windows или `HTTP_PROXY` иначе увели бы самопроверку на чужой компьютер).
fn probe_client(direct: bool) -> Option<reqwest::Client> {
    let builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(PROBE_TIMEOUT);
    let builder = if direct { builder.no_proxy() } else { builder };
    builder.build().ok()
}

/// Адрес проверки устройства: только `http`/`https` с именем хоста; остальное (`file:`, `ftp:`, мусор) не проверяется.
pub fn health_url(address: &str) -> Option<String> {
    let address = address.trim();
    let url = reqwest::Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    Some(format!("{}/api/peer/health", address.trim_end_matches('/')))
}

/// Самопроверка: `/api/peer/health` на своём порту по 127.0.0.1 (dual-stack `[::]` принимает и IPv4); без HTTP-ответа
/// (запрет peer API в мобильной сети) — хотя бы TCP-соединение.
async fn probe_own_port(port: u16, my_id: &str) -> PortProbe {
    if let Some(client) = probe_client(true) {
        let url = format!("http://127.0.0.1:{port}/api/peer/health");
        let sent = tokio::time::timeout(
            Duration::from_secs(2),
            client.get(&url).timeout(Duration::from_secs(2)).send(),
        )
        .await;
        if let Ok(Ok(resp)) = sent {
            if resp.status().is_success() {
                let body =
                    tokio::time::timeout(Duration::from_millis(500), resp.json::<Value>()).await;
                return match body {
                    Ok(Ok(v)) if v["device_id"].as_str() == Some(my_id) => PortProbe::OwnNode,
                    _ => PortProbe::OtherProgram,
                };
            }
        }
    }
    let connect = tokio::time::timeout(
        Duration::from_secs(1),
        tokio::net::TcpStream::connect(("127.0.0.1", port)),
    )
    .await;
    match connect {
        Ok(Ok(_)) => PortProbe::Accepts,
        _ => PortProbe::NoAnswer,
    }
}

/// Короткая проверка устройств семьи: `/api/peer/health` по известному адресу, параллельно, не дольше 2,5 с каждое,
/// без редиректов и только `http`/`https`.
async fn probe_family(rows: &[FamilyRow]) -> Vec<Option<bool>> {
    let client = probe_client(false);
    let probes = rows.iter().enumerate().map(|(i, row)| {
        let client = client.clone();
        async move {
            let url = health_url(row.address.as_deref()?)?;
            if i >= MAX_FAMILY_PROBES {
                return None;
            }
            let client = client?;
            let limit = Duration::from_millis(2500);
            let fut = async {
                let resp = client.get(&url).timeout(limit).send().await.ok()?;
                if !resp.status().is_success() {
                    return Some(false);
                }
                let v: Value = resp.json().await.ok()?;
                Some(v["device_id"].as_str() == Some(row.device_id.as_str()))
            };
            Some(matches!(
                tokio::time::timeout(limit, fut).await,
                Ok(Some(true))
            ))
        }
    });
    futures_util::future::join_all(probes).await
}

// ---------- Windows: профиль сети (Get-NetConnectionProfile, только чтение) ----------

/// Значение или массив значений (PowerShell отдаёт одиночный элемент без массива).
fn as_list(v: Option<&Value>) -> Vec<&Value> {
    match v {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a.iter().collect(),
        Some(other) => vec![other],
    }
}

fn index_of(v: &Value) -> Option<u32> {
    v.get("i")
        .and_then(Value::as_u64)
        .and_then(|i| u32::try_from(i).ok())
}

/// Разбор `{p: [{i: InterfaceIndex, c: NetworkCategory}], a: [{i: индекс интерфейса, ips: [адреса]}]}`.
/// NetworkCategory: 0 — Public, 1 — Private, 2 — DomainAuthenticated.
pub fn parse_net_info(json: &str) -> Option<NetInfo> {
    let v: Value = serde_json::from_str(json.trim()).ok()?;
    if !v.is_object() {
        return None;
    }
    let mut info = NetInfo::default();
    for p in as_list(v.get("p")) {
        let Some(index) = index_of(p) else { continue };
        let category = match p.get("c").and_then(Value::as_i64) {
            Some(0) => Category::Public,
            Some(1) => Category::Private,
            Some(2) => Category::Domain,
            _ => continue,
        };
        info.profiles.push(NetProfile { index, category });
    }
    for a in as_list(v.get("a")) {
        let Some(index) = index_of(a) else { continue };
        let ips = as_list(a.get("ips"))
            .into_iter()
            .filter_map(Value::as_str)
            .filter_map(|s| s.split('%').next()?.trim().parse::<IpAddr>().ok())
            .collect();
        info.adapters.push(Adapter { index, ips });
    }
    Some(info)
}

/// Профиль сети того интерфейса, у которого адрес своей сети (`candidates`: адрес к роутеру, затем по маршруту в
/// интернет). Виртуальные адаптеры (Hyper-V, WSL) и VPN со своим профилем на итог не влияют. Ошибки:
/// `no_profile` — подключений нет; `not_matched` — интерфейс своей сети не найден или у него нет профиля.
pub fn current_category(info: &NetInfo, candidates: &[IpAddr]) -> Result<Category, &'static str> {
    if info.profiles.is_empty() {
        return Err("no_profile");
    }
    for ip in candidates.iter().map(|ip| ip.to_canonical()) {
        let found = info
            .adapters
            .iter()
            .filter(|a| a.ips.iter().any(|x| x.to_canonical() == ip))
            .find_map(|a| info.profiles.iter().find(|p| p.index == a.index));
        if let Some(p) = found {
            return Ok(p.category);
        }
    }
    Err("not_matched")
}

#[cfg(windows)]
mod win_profile {
    //! `Get-NetConnectionProfile` бывает медленным (секунды на загруженном ПК), поэтому чтение идёт в фоне и
    //! кэшируется на минуту. Первого ответа диагностика ждёт не дольше [`super::PROBE_TIMEOUT`] (иначе «ещё
    //! определяется»); дальше сразу отдаёт последний ответ, а устаревший обновляет в фоне. Одновременно идёт не больше
    //! одного чтения. Окно консоли не открывается. Адреса интерфейсов (.NET `NetworkInterface`, без CIM) нужны только
    //! для сопоставления с адресом своей сети и в ответ не попадают.
    use super::{parse_net_info, NetInfo, ProfileFacts, PROBE_TIMEOUT};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tokio::sync::watch;

    const TTL: Duration = Duration::from_secs(60);
    const HARD_LIMIT: Duration = Duration::from_secs(60);
    const SCRIPT: &str = "$p = @(Get-NetConnectionProfile -ErrorAction SilentlyContinue | ForEach-Object { \
                          [pscustomobject]@{i=[int]$_.InterfaceIndex; c=[int]$_.NetworkCategory} }); \
                          $a = @([System.Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | ForEach-Object { \
                          $pr = $_.GetIPProperties(); $ix = -1; \
                          try { $v = $pr.GetIPv4Properties(); if ($v) { $ix = $v.Index } } catch {}; \
                          if ($ix -lt 0) { try { $v = $pr.GetIPv6Properties(); if ($v) { $ix = $v.Index } } catch {} }; \
                          [pscustomobject]@{i=[int]$ix; ips=@($pr.UnicastAddresses | ForEach-Object { $_.Address.ToString() })} }); \
                          [pscustomobject]@{p=$p; a=$a} | ConvertTo-Json -Compress -Depth 4";

    struct Slot {
        at: Option<Instant>,
        value: Option<Option<NetInfo>>,
        pending: Option<watch::Receiver<bool>>,
    }

    static SLOT: Mutex<Slot> = Mutex::new(Slot {
        at: None,
        value: None,
        pending: None,
    });

    fn facts(v: &Option<NetInfo>) -> ProfileFacts {
        match v {
            Some(p) => ProfileFacts::Read(p.clone()),
            None => ProfileFacts::Unavailable,
        }
    }

    /// Отдавать ли сохранённый ответ: пока он моложе `TTL` и это не явная повторная проверка (`force`).
    fn cache_usable(at: Option<Instant>, force: bool, now: Instant) -> bool {
        !force && at.is_some_and(|t| now.duration_since(t) < TTL)
    }

    #[test]
    fn explicit_check_ignores_profile_cache() {
        let now = Instant::now();
        assert!(cache_usable(Some(now), false, now + Duration::from_secs(5)));
        assert!(
            !cache_usable(Some(now), true, now + Duration::from_secs(5)),
            "явная проверка читает профиль сети заново"
        );
        assert!(!cache_usable(
            Some(now),
            false,
            now + TTL + Duration::from_secs(1)
        ));
        assert!(!cache_usable(None, false, now));
    }

    async fn run() -> Option<NetInfo> {
        let mut cmd = tokio::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .creation_flags(0x0800_0000);
        let out = tokio::time::timeout(HARD_LIMIT, cmd.output())
            .await
            .ok()?
            .ok()?;
        parse_net_info(&String::from_utf8_lossy(&out.stdout))
    }

    /// `force` — явная повторная проверка: кэш не используется и устаревший ответ не отдаётся; ответ ждём не дольше
    /// [`PROBE_TIMEOUT`], а если не успел — вернём что есть (прошлый ответ или «ещё определяется»), чтение идёт в фоне.
    pub async fn read(force: bool) -> ProfileFacts {
        let mut rx = {
            let mut s = SLOT.lock().expect("profile lock");
            if cache_usable(s.at, force, Instant::now()) {
                if let Some(v) = &s.value {
                    return facts(v);
                }
            }
            // Чтение, начатое в уже закрытом рантайме (тесты), брошено: начинаем заново.
            if s.pending
                .as_ref()
                .is_some_and(|rx| rx.has_changed().is_err())
            {
                s.pending = None;
            }
            if s.pending.is_none() {
                let (tx, rx) = watch::channel(false);
                s.pending = Some(rx);
                tokio::spawn(async move {
                    let v = run().await;
                    {
                        let mut s = SLOT.lock().expect("profile lock");
                        s.at = Some(Instant::now());
                        s.value = Some(v);
                        s.pending = None;
                    }
                    let _ = tx.send(true);
                });
            }
            // Есть прошлый ответ и проверка не явная — отдаём его сразу, свежий придёт к следующему вызову.
            if !force {
                if let Some(v) = &s.value {
                    return facts(v);
                }
            }
            s.pending.clone().expect("pending profile read")
        };
        let _ = tokio::time::timeout(PROBE_TIMEOUT, rx.wait_for(|done| *done)).await;
        let s = SLOT.lock().expect("profile lock");
        match &s.value {
            Some(v) => facts(v),
            None => ProfileFacts::Pending,
        }
    }
}

#[cfg(windows)]
mod win_firewall_products {
    //! Сторонние брандмауэры (например, ESET): сведения `SecurityCenter2`, класс `FirewallProduct`. Только чтение,
    //! кэш на пять минут, окно консоли не открывается. Ничего не отключается и не обходится: Windows о правилах
    //! такого брандмауэра ничего не знает, поэтому проверка честно говорит об этом вслух.
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tokio::sync::watch;

    use super::PROBE_TIMEOUT;

    const TTL: Duration = Duration::from_secs(300);
    const HARD_LIMIT: Duration = Duration::from_secs(30);
    const SCRIPT: &str =
        "Get-CimInstance -Namespace root/SecurityCenter2 -ClassName FirewallProduct \
                          -ErrorAction SilentlyContinue | ForEach-Object { $_.displayName }";

    struct Slot {
        at: Option<Instant>,
        value: Vec<String>,
        pending: Option<watch::Receiver<bool>>,
    }

    static SLOT: Mutex<Slot> = Mutex::new(Slot {
        at: None,
        value: Vec::new(),
        pending: None,
    });

    async fn run() -> Vec<String> {
        let mut cmd = tokio::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .creation_flags(0x0800_0000);
        let Ok(Ok(out)) = tokio::time::timeout(HARD_LIMIT, cmd.output()).await else {
            return Vec::new();
        };
        parse_products(&String::from_utf8_lossy(&out.stdout))
    }

    /// Имена из вывода PowerShell: по одному в строке; пустые и встроенный брандмауэр Windows отбрасываются.
    fn parse_products(text: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if is_builtin(line) {
                continue;
            }
            let name: String = line.chars().take(60).collect();
            if !out.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                out.push(name);
            }
        }
        out
    }

    fn is_builtin(name: &str) -> bool {
        let n = name.to_lowercase();
        n.contains("windows firewall")
            || n.contains("брандмауэр windows")
            || n.contains("microsoft defender")
            || n.contains("защитник microsoft")
    }

    /// `force` — явная повторная проверка: прочитать заново, а не брать сохранённый ответ.
    pub async fn read(force: bool) -> Vec<String> {
        let mut rx = {
            let mut s = SLOT.lock().expect("firewall products lock");
            if !force && s.at.is_some_and(|t| t.elapsed() < TTL) {
                return s.value.clone();
            }
            // Чтение из уже закрытого рантайма (тесты) брошено: начинаем заново.
            if s.pending
                .as_ref()
                .is_some_and(|rx| rx.has_changed().is_err())
            {
                s.pending = None;
            }
            if s.pending.is_none() {
                let (tx, rx) = watch::channel(false);
                s.pending = Some(rx);
                tokio::spawn(async move {
                    let v = run().await;
                    {
                        let mut s = SLOT.lock().expect("firewall products lock");
                        s.at = Some(Instant::now());
                        s.value = v;
                        s.pending = None;
                    }
                    let _ = tx.send(true);
                });
            }
            // Неявная проверка не ждёт: отдаём, что есть (возможно, пусто — чтение идёт в фоне).
            if !force {
                return s.value.clone();
            }
            s.pending.clone().expect("pending firewall products read")
        };
        let _ = tokio::time::timeout(PROBE_TIMEOUT, rx.wait_for(|done| *done)).await;
        let s = SLOT.lock().expect("firewall products lock");
        s.value.clone()
    }
}

/// Считает ли Windows сеть к роутеру общедоступной (только чтение, кэш диагностики). `None` — неизвестно.
pub(crate) async fn network_is_public() -> Option<bool> {
    let candidates: Vec<IpAddr> = [
        crate::server::detect_lan_ip().parse::<IpAddr>().ok(),
        crate::discovery::local_ip().and_then(|s| s.parse::<IpAddr>().ok()),
    ]
    .into_iter()
    .flatten()
    .filter(usable)
    .collect();
    match read_profile(false).await {
        ProfileFacts::Read(info) => current_category(&info, &candidates)
            .ok()
            .map(|c| c == Category::Public),
        _ => None,
    }
}

async fn read_profile(force: bool) -> ProfileFacts {
    #[cfg(windows)]
    {
        win_profile::read(force).await
    }
    #[cfg(not(windows))]
    {
        let _ = force;
        ProfileFacts::NotWindows
    }
}

/// Сторонние брандмауэры, установленные на этом компьютере (например, ESET): только чтение сведений
/// `SecurityCenter2`. Пока идёт первое чтение — пустой список (проверки не обещают «в порядке» и без него).
async fn read_third_party_firewall(force: bool) -> Vec<String> {
    #[cfg(windows)]
    {
        win_firewall_products::read(force).await
    }
    #[cfg(not(windows))]
    {
        let _ = force;
        Vec::new()
    }
}

/// Имена сторонних брандмауэров для `GET /api/network/lan-info` (пусто — нет или не прочитаны).
pub async fn third_party_firewalls(force: bool) -> Vec<String> {
    read_third_party_firewall(force).await
}

// ---------- Windows: брандмауэр (реестр, только чтение) ----------

/// Диапазон адресов записи `RA4`/`RA6`: один адрес, `a-b`, `адрес/маска` или `адрес/длина`.
fn address_range(item: &str) -> Option<(IpAddr, IpAddr)> {
    if let Some((a, b)) = item.split_once('-') {
        return Some((a.trim().parse().ok()?, b.trim().parse().ok()?));
    }
    let Some((base, mask)) = item.split_once('/') else {
        let ip: IpAddr = item.trim().parse().ok()?;
        return Some((ip, ip));
    };
    let base: IpAddr = base.trim().parse().ok()?;
    let mask = mask.trim();
    match base {
        IpAddr::V4(v4) => {
            let bits = match mask.parse::<std::net::Ipv4Addr>() {
                Ok(m) => u32::from(m).count_ones(),
                Err(_) => mask.parse::<u32>().ok().filter(|b| *b <= 32)?,
            };
            let host = if bits == 0 {
                u32::MAX
            } else {
                (1u32 << (32 - bits)).wrapping_sub(1)
            };
            let start = u32::from(v4) & !host;
            Some((IpAddr::V4(start.into()), IpAddr::V4((start | host).into())))
        }
        IpAddr::V6(v6) => {
            let bits = mask.parse::<u32>().ok().filter(|b| *b <= 128)?;
            let host = if bits == 0 {
                u128::MAX
            } else {
                (1u128 << (128 - bits)).wrapping_sub(1)
            };
            let start = u128::from(v6) & !host;
            Some((IpAddr::V6(start.into()), IpAddr::V6((start | host).into())))
        }
    }
}

fn in_range(ip: &IpAddr, start: &IpAddr, end: &IpAddr) -> bool {
    match (ip.to_canonical(), start.to_canonical(), end.to_canonical()) {
        (IpAddr::V4(ip), IpAddr::V4(a), IpAddr::V4(b)) => {
            (u32::from(a)..=u32::from(b)).contains(&u32::from(ip))
        }
        (IpAddr::V6(ip), IpAddr::V6(a), IpAddr::V6(b)) => {
            (u128::from(a)..=u128::from(b)).contains(&u128::from(ip))
        }
        _ => false,
    }
}

/// Что покрывает одна запись удалённых адресов правила. `own` — адреса этого устройства в своей сети: диапазон
/// считается «своей сетью», только если в нём есть адрес устройства (офисная подсеть администраторов из групповой
/// политики — не своя сеть дома).
fn remote_entry(item: &str, own: &[IpAddr]) -> RemoteScope {
    let item = item.trim();
    let kw = |s: &str| item.eq_ignore_ascii_case(s);
    if kw("*") || kw("Any") {
        return ANY_REMOTE;
    }
    // LocalSubnet — своя подсеть; IntrAnet — адреса, отмеченные как внутренняя сеть.
    if kw("LocalSubnet") || kw("IntrAnet") {
        return RemoteScope {
            lan: true,
            internet: false,
        };
    }
    if kw("Internet") {
        return RemoteScope {
            lan: false,
            internet: true,
        };
    }
    let Some((start, end)) = address_range(item) else {
        // DNS, DHCP, WINS, DefaultGateway, RmtIntrAnet, Ply2Renders и прочее — отдельные адреса.
        return RemoteScope::default();
    };
    let all = match (start, end) {
        (IpAddr::V4(a), IpAddr::V4(b)) => u32::from(a) == 0 && u32::from(b) == u32::MAX,
        (IpAddr::V6(a), IpAddr::V6(b)) => u128::from(a) == 0 && u128::from(b) == u128::MAX,
        _ => false,
    };
    if all {
        return ANY_REMOTE;
    }
    // Частный диапазон (больше одного адреса) с адресом устройства — как LocalSubnet; один адрес, чужая подсеть или
    // публичные адреса — отдельные адреса.
    let local = start != end
        && crate::reach::is_local_source(&start)
        && crate::reach::is_local_source(&end)
        && own.iter().any(|ip| in_range(ip, &start, &end));
    RemoteScope {
        lan: local,
        internet: false,
    }
}

/// Разбор правила из `FirewallRules` (`v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|…|`).
/// Возвращает правило, только если оно включено, входящее и может касаться нашей программы: без привязки к программе
/// или к нашему exe (`exe` — путь в нижнем регистре), не служба и не пакет Store. `policy` — правило из групповой политики;
/// `own` — адреса устройства в своей сети (для диапазонов `RA4`/`RA6`).
pub fn parse_fw_rule(raw: &str, exe: Option<&str>, policy: bool, own: &[IpAddr]) -> Option<FwRule> {
    let mut action = None;
    let mut active = false;
    let mut inbound = false;
    let mut protocol = None;
    let mut ports: Option<Vec<(u16, u16)>> = None;
    let mut profiles: Option<Vec<Category>> = None;
    let mut remote: Option<RemoteScope> = None;
    let mut app = None;
    let mut restricted = false;
    for part in raw.trim_end_matches('\0').split('|') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        match k {
            "Action" => action = Some(v.eq_ignore_ascii_case("Allow")),
            "Active" => active = v.eq_ignore_ascii_case("TRUE"),
            "Dir" => inbound = v.eq_ignore_ascii_case("In"),
            "Protocol" => protocol = Some(v.parse::<u16>().ok()?),
            "Profile" => {
                let c = match v.to_ascii_lowercase().as_str() {
                    "public" => Category::Public,
                    "private" => Category::Private,
                    "domain" => Category::Domain,
                    _ => continue,
                };
                profiles.get_or_insert_with(Vec::new).push(c);
            }
            "App" => app = Some(expand_env(v).to_lowercase()),
            "Svc" | "PFN" => restricted = true,
            // RA4/RA6 — адреса и диапазоны, RA42/RA62 — служебные слова (LocalSubnet, Internet, …).
            _ if k.starts_with("RA4") || k.starts_with("RA6") => {
                let scope = remote.get_or_insert_with(RemoteScope::default);
                for item in v.split(',') {
                    let e = remote_entry(item, own);
                    scope.lan |= e.lan;
                    scope.internet |= e.internet;
                }
            }
            _ if k.starts_with("LPort") => {
                let list = ports.get_or_insert_with(Vec::new);
                for item in v.split(',') {
                    let range = match item.split_once('-') {
                        Some((a, b)) => a.trim().parse().ok().zip(b.trim().parse().ok()),
                        None => item.trim().parse().ok().map(|p| (p, p)),
                    };
                    if let Some(r) = range {
                        list.push(r);
                    }
                }
            }
            _ => {}
        }
    }
    if !active || !inbound || restricted {
        return None;
    }
    if let Some(app) = &app {
        if exe != Some(app.as_str()) {
            return None;
        }
    }
    let targeted = app.is_some() || ports.is_some();
    Some(FwRule {
        allow: action?,
        protocol,
        ports,
        profiles,
        remote: remote.unwrap_or(ANY_REMOTE),
        policy,
        targeted,
    })
}

/// `%SystemRoot%\…` и подобные переменные в путях программ правил.
fn expand_env(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else {
            break;
        };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => out.push_str(&v),
            _ => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Откуда подключение: из своей сети или из интернета.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Lan,
    Internet,
}

/// Итог правил для протокола и порта в профиле: запрет сильнее разрешения (как в брандмауэре Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FwVerdict {
    Blocked,
    Allowed,
    /// Разрешение для нашей программы или порта в этом профиле есть, но только для отдельных удалённых адресов.
    Limited,
    /// Разрешение есть, но для другого профиля сети.
    AllowedElsewhere,
    NoRule,
}

/// `local_rules: false` — локальные правила отключены политикой (`AllowLocalPolicyMerge=0`), действуют только правила
/// политики. Запрет для отдельных адресов полным запретом не считается.
pub fn fw_verdict(
    rules: &[FwRule],
    protocol: u16,
    port: u16,
    category: Category,
    from: Source,
    local_rules: bool,
) -> FwVerdict {
    let matches = |r: &&FwRule| {
        (local_rules || r.policy)
            && r.protocol.is_none_or(|p| p == protocol)
            && r.ports
                .as_ref()
                .is_none_or(|list| list.iter().any(|(a, b)| *a <= port && port <= *b))
    };
    let covers = |r: &FwRule| match from {
        Source::Lan => r.remote.lan,
        Source::Internet => r.remote.internet,
    };
    let in_profile = |r: &FwRule| r.profiles.as_ref().is_none_or(|p| p.contains(&category));
    let relevant: Vec<&FwRule> = rules.iter().filter(matches).collect();
    if relevant
        .iter()
        .any(|r| in_profile(r) && !r.allow && covers(r))
    {
        FwVerdict::Blocked
    } else if relevant
        .iter()
        .any(|r| in_profile(r) && r.allow && covers(r))
    {
        FwVerdict::Allowed
    } else if relevant
        .iter()
        .any(|r| in_profile(r) && r.allow && r.targeted)
    {
        // Только правила для нашей программы или порта: общие правила «всё с адресов администраторов» — не про нас.
        FwVerdict::Limited
    } else if relevant.iter().any(|r| r.allow && covers(r)) {
        FwVerdict::AllowedElsewhere
    } else {
        FwVerdict::NoRule
    }
}

/// Итог профиля брандмауэра для подключения: выключен, «блокировать все», правила, пропуск по умолчанию.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FwPass {
    Off,
    BlockAll,
    DefaultAllow,
    Rules(FwVerdict),
}

impl FwPass {
    pub fn passes(self) -> bool {
        matches!(
            self,
            FwPass::Off | FwPass::DefaultAllow | FwPass::Rules(FwVerdict::Allowed)
        )
    }
}

pub fn fw_pass(
    profile: &FwProfile,
    rules: &[FwRule],
    protocol: u16,
    port: u16,
    category: Category,
    from: Source,
) -> FwPass {
    if profile.enabled == Some(false) {
        return FwPass::Off;
    }
    if profile.block_all {
        return FwPass::BlockAll;
    }
    match fw_verdict(
        rules,
        protocol,
        port,
        category,
        from,
        !profile.local_rules_ignored,
    ) {
        v @ (FwVerdict::Blocked | FwVerdict::Allowed) => FwPass::Rules(v),
        _ if profile.default_allow => FwPass::DefaultAllow,
        v => FwPass::Rules(v),
    }
}

fn profile_index(c: Category) -> usize {
    match c {
        Category::Domain => 0,
        Category::Private => 1,
        Category::Public => 2,
    }
}

#[cfg(windows)]
mod win_registry {
    //! Чтение реестра HKLM без записи (WinAPI, без запуска программ). «Нет ключа или значения» — `Ok(None)`,
    //! любая другая неудача — `Err` (проверка станет `unknown`).
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW, HKEY,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RRF_RT_REG_DWORD,
    };

    #[derive(Debug)]
    pub struct Failed;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn dword(path: &str, name: &str) -> Result<Option<u32>, Failed> {
        let (path, name) = (wide(path), wide(name));
        let mut data: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: строки оканчиваются нулём, буфер — u32 указанного размера.
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                path.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut data as *mut u32).cast(),
                &mut size,
            )
        };
        match rc {
            ERROR_SUCCESS => Ok(Some(data)),
            ERROR_FILE_NOT_FOUND => Ok(None),
            _ => Err(Failed),
        }
    }

    /// Наибольшие длины имени (символы) и данных (байты) значений ключа.
    fn max_sizes(key: HKEY) -> Result<(u32, u32), Failed> {
        let (mut max_name, mut max_data) = (0u32, 0u32);
        // SAFETY: ненужные выходные параметры — null, ключ открыт вызывающим.
        let rc = unsafe {
            RegQueryInfoKeyW(
                key,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut max_name,
                &mut max_data,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if rc == ERROR_SUCCESS {
            Ok((max_name, max_data))
        } else {
            Err(Failed)
        }
    }

    fn read_values(key: HKEY) -> Result<Vec<String>, Failed> {
        let (max_name, max_data) = max_sizes(key)?;
        let mut name = vec![0u16; max_name as usize + 1];
        let mut data = vec![0u8; max_data as usize + 2];
        let mut out = Vec::new();
        let mut index = 0u32;
        let mut grown = 0;
        loop {
            let mut name_len = name.len() as u32;
            let mut data_len = data.len() as u32;
            let mut kind = 0u32;
            // SAFETY: длины буферов передаются вместе с указателями.
            let rc = unsafe {
                RegEnumValueW(
                    key,
                    index,
                    name.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut data_len,
                )
            };
            match rc {
                ERROR_NO_MORE_ITEMS => return Ok(out),
                // Значение выросло после RegQueryInfoKeyW: увеличиваем буферы и читаем его заново (не пропускаем).
                ERROR_MORE_DATA if grown < 4 => {
                    grown += 1;
                    let (max_name, max_data) = max_sizes(key)?;
                    let name_size = (max_name as usize + 1).max(name.len() * 2);
                    let data_size = (max_data as usize + 2)
                        .max(data.len() * 2)
                        .max(data_len as usize + 2);
                    name.resize(name_size, 0);
                    data.resize(data_size, 0);
                    continue;
                }
                ERROR_SUCCESS => {}
                _ => return Err(Failed),
            }
            grown = 0;
            index += 1;
            if kind != REG_SZ {
                continue;
            }
            let len = (data_len as usize).min(data.len());
            let units: Vec<u16> = data[..len]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            out.push(
                String::from_utf16_lossy(&units)
                    .trim_end_matches('\0')
                    .to_string(),
            );
        }
    }

    /// Все строковые значения ключа (`REG_SZ`); ключа нет — `Ok(None)`.
    pub fn string_values(path: &str) -> Result<Option<Vec<String>>, Failed> {
        let path = wide(path);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: путь оканчивается нулём, `key` — выходной параметр.
        match unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) } {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            _ => return Err(Failed),
        }
        let result = read_values(key);
        // SAFETY: ключ открыт выше.
        unsafe { RegCloseKey(key) };
        result.map(Some)
    }
}

async fn read_firewall(exe: Option<String>, own: Vec<IpAddr>) -> FirewallFacts {
    #[cfg(windows)]
    {
        const BASE: &str =
            r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
        const POLICY: &str = r"SOFTWARE\Policies\Microsoft\WindowsFirewall";
        let exe = exe.map(|e| e.to_lowercase());
        let task =
            tokio::task::spawn_blocking(move || -> Result<FirewallFacts, win_registry::Failed> {
                use win_registry::{dword, string_values};
                let mut profiles = [FwProfile::default(); 3];
                // Локальные ключи и ключи групповой политики: домен, частная, общедоступная.
                let keys = [
                    ("DomainProfile", "DomainProfile"),
                    ("StandardProfile", "PrivateProfile"),
                    ("PublicProfile", "PublicProfile"),
                ];
                for (slot, (local, policy)) in profiles.iter_mut().zip(keys) {
                    let (local, policy) =
                        (format!(r"{BASE}\{local}"), format!(r"{POLICY}\{policy}"));
                    let both =
                        |name: &str| -> Result<(Option<u32>, Option<u32>), win_registry::Failed> {
                            Ok((dword(&policy, name)?, dword(&local, name)?))
                        };
                    let (pe, le) = both("EnableFirewall")?;
                    let (pd, ld) = both("DoNotAllowExceptions")?;
                    let (pa, la) = both("DefaultInboundAction")?;
                    *slot = FwProfile {
                        enabled: pe.or(le).map(|v| v != 0),
                        block_all: pd.or(ld) == Some(1),
                        block_all_by_policy: pd == Some(1),
                        default_allow: pa.or(la) == Some(0),
                        local_rules_ignored: dword(&policy, "AllowLocalPolicyMerge")? == Some(0),
                    };
                }
                let mut rules = Vec::new();
                // Локальные правила, правила групповой политики и MDM (Intune) — один формат строк.
                for (path, policy) in [
                    (format!(r"{BASE}\FirewallRules"), false),
                    (format!(r"{POLICY}\FirewallRules"), true),
                    (format!(r"{BASE}\Mdm\FirewallRules"), true),
                ] {
                    for raw in string_values(&path)?.unwrap_or_default() {
                        rules.extend(parse_fw_rule(&raw, exe.as_deref(), policy, &own));
                    }
                }
                Ok(FirewallFacts::Read { profiles, rules })
            });
        match tokio::time::timeout(PROBE_TIMEOUT, task).await {
            Ok(Ok(Ok(f))) => f,
            _ => FirewallFacts::Unavailable,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (exe, own);
        FirewallFacts::NotWindows
    }
}

// ---------- Оценка ----------

fn check(
    code: &'static str,
    status: Status,
    reason: &'static str,
    title: &'static str,
    detail: String,
) -> Check {
    Check {
        code,
        status,
        reason,
        title,
        detail,
        fix_hint: None,
    }
}

impl Check {
    fn fix(mut self, hint: impl Into<String>) -> Check {
        self.fix_hint = Some(hint.into());
        self
    }
}

/// «5 мин назад», «3 ч назад», «2 дн. назад».
pub fn ago(secs: i64) -> String {
    match secs {
        s if s < 120 => "только что".to_string(),
        s if s < 3600 => format!("{} мин назад", s / 60),
        s if s < 2 * 86400 => format!("{} ч назад", s / 3600),
        s => format!("{} дн. назад", s / 86400),
    }
}

/// Хост из `advertise_url` (без схемы, порта и квадратных скобок IPv6).
fn advertise_host(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let authority = rest.split('/').next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority
            .rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(authority),
    };
    host.trim().trim_end_matches('.').to_string()
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback() || ip.is_unspecified())
            .unwrap_or(false)
}

fn is_link_local(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
    }
}

fn usable(ip: &IpAddr) -> bool {
    !ip.is_loopback() && !ip.is_unspecified()
}

fn fallback_port_taken(reason: &str) -> bool {
    let r = reason.to_ascii_lowercase();
    r.contains("10048")
        || r.contains("in use")
        || r.contains("os error 98)")
        || r.contains("os error 48)")
}

/// Должен ли узел принимать подключения из интернета: «Доступ снаружи», посредник или публичный адрес.
fn external_wanted(f: &Facts) -> bool {
    f.reach_enabled
        || f.hub_enabled
        || f.hub_contacts_enabled
        || crate::reach::owner_advertised_publicly(&f.advertise_url, f.advertise_auto)
}

pub fn evaluate(f: &Facts) -> Report {
    let candidates: Vec<IpAddr> = [f.lan_ip, f.local_ip]
        .into_iter()
        .flatten()
        .filter(usable)
        .collect();
    let category = match &f.profile {
        ProfileFacts::Read(info) => current_category(info, &candidates),
        _ => Err("not_read"),
    };
    let checks = vec![
        peer_listener(f),
        port_local(f),
        local_address(f),
        network_profile(f, category),
        firewall_rule(f, category),
        discovery(f),
        advertise_url(f),
        advertise_actual(f),
        external_access(f),
        hub(f),
        family_devices(f),
        contacts(f),
    ];
    let condition = condition_of(&checks);
    let network_condition = network_condition(&checks);
    Report {
        condition,
        network_condition,
        checked_at: 0,
        checks,
    }
}

/// `offline` — нет сети; `restricted` — приёму подключений что-то мешает; `normal` — до узла можно достучаться из
/// интернета (публичный адрес, порт на роутере, IPv6, посредник); `lan_only` — подключения только в своей сети
/// (в том числе когда своя сеть есть, а выхода в интернет нет).
fn network_condition(checks: &[Check]) -> &'static str {
    let by = |code: &str| checks.iter().find(|c| c.code == code);
    if by(CHECK_LOCAL_ADDRESS).is_some_and(|c| c.status == Status::Fail) {
        return "offline";
    }
    let blocking = [
        CHECK_PEER_LISTENER,
        CHECK_PORT_LOCAL,
        CHECK_NETWORK_PROFILE,
        CHECK_FIREWALL_RULE,
    ];
    if checks
        .iter()
        .any(|c| blocking.contains(&c.code) && matches!(c.status, Status::Warn | Status::Fail))
    {
        return "restricted";
    }
    if by(CHECK_LOCAL_ADDRESS).is_some_and(|c| c.reason == "no_internet") {
        return "lan_only";
    }
    let external = by(CHECK_EXTERNAL_ACCESS).is_some_and(|c| {
        matches!(
            c.reason,
            "public_address" | "router_port" | "ipv6" | "router_port_ipv6" | "hub"
        )
    });
    let via_hub = by(CHECK_HUB).is_some_and(|c| c.reason == "connected");
    if external || via_hub {
        "normal"
    } else {
        "lan_only"
    }
}

fn peer_listener(f: &Facts) -> Check {
    const T: &str = "Приём подключений";
    let port = f.peer_port;
    if !f.listening {
        return check(CHECK_PEER_LISTENER, Status::Warn, "not_listening", T, "Приём подключений от других устройств сейчас не запущен.".into())
            .fix(format!("Перезапустите приложение. Если не поможет, проверьте, не занят ли порт {port} другой программой."));
    }
    // Сторонний брандмауэр (ESET и подобные): порт слушается, но пропустит ли его брандмауэр — проверить нельзя.
    if !f.third_party_firewall.is_empty() {
        return check(
            CHECK_PEER_LISTENER,
            Status::Warn,
            "third_party_firewall",
            T,
            format!(
                "Приём подключений запущен, но на компьютере есть сторонний брандмауэр: {}. Его правила Windows не видит, поэтому проверить подключение с других устройств нельзя: разрешите MultiStation в этом брандмауэре.",
                f.third_party_firewall.join(", ")
            ),
        )
        .fix("Правила брандмауэра Windows на сторонний брандмауэр не действуют: откройте его настройки и разрешите программу и порт приёма подключений.");
    }
    if f.dual_stack {
        return check(
            CHECK_PEER_LISTENER,
            Status::Ok,
            "dual_stack",
            T,
            format!("Порт {port} принимает подключения по IPv4 и IPv6."),
        );
    }
    match f.fallback_reason.as_deref() {
        Some(r) if fallback_port_taken(r) => check(
            CHECK_PEER_LISTENER,
            Status::Warn,
            "ipv4_only_port_taken",
            T,
            format!("Порт {port} принимает подключения только по IPv4: вариант с IPv6 занят другой программой. В своей сети устройства подключаются как обычно."),
        )
        .fix("Закройте вторую копию приложения или программу, занявшую этот порт, и перезапустите приложение."),
        // IPv6 на устройстве нет — это свойство сети, а не неполадка: приём по IPv4 работает как обычно.
        _ => check(
            CHECK_PEER_LISTENER,
            Status::Ok,
            "ipv4_only",
            T,
            format!("Порт {port} принимает подключения по IPv4: IPv6 на этом устройстве недоступен. В своей сети устройства подключаются как обычно."),
        ),
    }
}

fn port_local(f: &Facts) -> Check {
    const T: &str = "Самопроверка порта";
    let port = f.peer_port;
    match f.port_probe {
        PortProbe::NotRun => check(
            CHECK_PORT_LOCAL,
            Status::Unknown,
            "not_checked",
            T,
            "Не проверялось: приём подключений не запущен.".into(),
        ),
        PortProbe::OwnNode => check(
            CHECK_PORT_LOCAL,
            Status::Ok,
            "answers",
            T,
            format!("Порт {port} отвечает с этого компьютера."),
        ),
        PortProbe::Accepts => check(
            CHECK_PORT_LOCAL,
            Status::Ok,
            "accepts",
            T,
            format!("Порт {port} принимает подключения с этого компьютера."),
        ),
        PortProbe::OtherProgram => check(
            CHECK_PORT_LOCAL,
            Status::Warn,
            "other_program",
            T,
            format!("На порту {port} отвечает другая программа."),
        )
        .fix("Закройте её или выберите другой порт и перезапустите приложение."),
        PortProbe::NoAnswer => check(
            CHECK_PORT_LOCAL,
            Status::Fail,
            "no_answer",
            T,
            format!("Порт {port} не ответил даже с этого компьютера."),
        )
        .fix("Перезапустите приложение."),
    }
}

fn local_address(f: &Facts) -> Check {
    const T: &str = "Подключение к сети";
    let Some(ip) = f.local_ip.filter(usable) else {
        // Маршрута в интернет по IPv4 нет, но своя сеть (адрес к роутеру) или IPv6 есть — это не «нет сети».
        if f.lan_ip
            .is_some_and(|ip| usable(&ip) && !is_link_local(&ip))
        {
            if f.ipv6_global {
                return check(
                    CHECK_LOCAL_ADDRESS,
                    Status::Ok,
                    "ipv6_only",
                    T,
                    "Устройство в своей сети, в интернет выходит только по IPv6.".into(),
                );
            }
            return check(
                CHECK_LOCAL_ADDRESS,
                Status::Warn,
                "no_internet",
                T,
                "Устройство в своей сети, но выхода в интернет сейчас нет: подключаться можно только из своей сети.".into(),
            )
            .fix("Проверьте, что роутер подключён к интернету.");
        }
        if f.ipv6_global {
            return check(
                CHECK_LOCAL_ADDRESS,
                Status::Ok,
                "ipv6_only",
                T,
                "Устройство подключено к интернету только по IPv6.".into(),
            );
        }
        return check(
            CHECK_LOCAL_ADDRESS,
            Status::Fail,
            "no_network",
            T,
            "Устройство сейчас не подключено к сети.".into(),
        )
        .fix("Проверьте Wi-Fi или кабель.");
    };
    if is_link_local(&ip) {
        return check(
            CHECK_LOCAL_ADDRESS,
            Status::Warn,
            "no_router_address",
            T,
            "Роутер не выдал устройству адрес: другие устройства его не увидят.".into(),
        )
        .fix("Переподключитесь к Wi-Fi или перезагрузите роутер.");
    }
    let carrier =
        matches!(ip, IpAddr::V4(v4) if v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64);
    if carrier {
        check(
            CHECK_LOCAL_ADDRESS,
            Status::Ok,
            "carrier",
            T,
            "Устройство подключено через мобильную сеть, VPN или сеть оператора.".into(),
        )
    } else if crate::reach::is_local_source(&ip) {
        check(
            CHECK_LOCAL_ADDRESS,
            Status::Ok,
            "lan",
            T,
            "Устройство в локальной сети (через роутер).".into(),
        )
    } else {
        check(
            CHECK_LOCAL_ADDRESS,
            Status::Ok,
            "public",
            T,
            "Устройство подключено к интернету напрямую, без роутера.".into(),
        )
    }
}

fn network_profile(f: &Facts, category: Result<Category, &'static str>) -> Check {
    if matches!(f.profile, ProfileFacts::NotWindows) {
        return check(
            CHECK_NETWORK_PROFILE,
            Status::Unknown,
            "not_supported",
            "Профиль сети",
            "Профиль сети на этой системе не проверяется.".into(),
        );
    }
    const T: &str = "Профиль сети Windows";
    match (&f.profile, category) {
        (ProfileFacts::Pending, _) => check(
            CHECK_NETWORK_PROFILE,
            Status::Unknown,
            "pending",
            T,
            "Профиль сети ещё определяется — повторите проверку через несколько секунд.".into(),
        ),
        (ProfileFacts::Unavailable, _) | (ProfileFacts::NotWindows, _) => check(
            CHECK_NETWORK_PROFILE,
            Status::Unknown,
            "unavailable",
            T,
            "Windows не сообщила профиль сети.".into(),
        ),
        (ProfileFacts::Read(_), Err("no_profile")) => check(
            CHECK_NETWORK_PROFILE,
            Status::Unknown,
            "no_profile",
            T,
            "Активных подключений Windows не показывает.".into(),
        ),
        (ProfileFacts::Read(_), Err(_)) => check(
            CHECK_NETWORK_PROFILE,
            Status::Unknown,
            "not_matched",
            T,
            "Не удалось понять, какое подключение ведёт в вашу сеть, поэтому профиль не проверен."
                .into(),
        ),
        (_, Ok(Category::Public)) => {
            let fw_off = matches!(&f.firewall, FirewallFacts::Read { profiles, .. } if profiles[profile_index(Category::Public)].enabled == Some(false));
            if fw_off {
                return check(
                    CHECK_NETWORK_PROFILE,
                    Status::Ok,
                    "public_firewall_off",
                    T,
                    "Windows считает эту сеть общедоступной, но брандмауэр для неё выключен — подключениям это не мешает.".into(),
                );
            }
            check(
                CHECK_NETWORK_PROFILE,
                Status::Warn,
                "public",
                T,
                "Windows считает эту сеть общедоступной: подключения от устройств семьи могут не проходить.".into(),
            )
            .fix("Если это ваша домашняя сеть: «Параметры → Сеть и Интернет → свойства подключения» и выберите «Частная сеть».")
        }
        (_, Ok(Category::Private)) => check(
            CHECK_NETWORK_PROFILE,
            Status::Ok,
            "private",
            T,
            "Windows считает эту сеть частной.".into(),
        ),
        (_, Ok(Category::Domain)) => check(
            CHECK_NETWORK_PROFILE,
            Status::Ok,
            "domain",
            T,
            "Сеть рабочего домена.".into(),
        ),
    }
}

const HINT_LAN: &str = "Скопируйте команду в разделе «Сеть → Помощь по локальной сети» и выполните её в PowerShell от имени администратора.";

fn firewall_rule(f: &Facts, category: Result<Category, &'static str>) -> Check {
    let (profiles, rules) = match &f.firewall {
        FirewallFacts::NotWindows => {
            return check(
                CHECK_FIREWALL_RULE,
                Status::Unknown,
                "not_supported",
                "Брандмауэр",
                "Брандмауэр на этой системе не проверяется.".into(),
            )
        }
        FirewallFacts::Unavailable => {
            return check(
                CHECK_FIREWALL_RULE,
                Status::Unknown,
                "unavailable",
                "Брандмауэр Windows",
                "Правила брандмауэра прочитать не удалось.".into(),
            )
        }
        FirewallFacts::Read { profiles, rules } => (profiles, rules),
    };
    const T: &str = "Брандмауэр Windows";
    let port = f.peer_port;
    let Ok(cat) = category else {
        // Профиль не определён: «пропускает» говорим, только если пропускает в сетях любого типа.
        let everywhere = [Category::Domain, Category::Private, Category::Public]
            .into_iter()
            .all(|c| fw_pass(&profiles[profile_index(c)], rules, 6, port, c, Source::Lan).passes());
        if everywhere {
            return check(
                CHECK_FIREWALL_RULE,
                Status::Ok,
                "allowed_any_profile",
                T,
                format!("Брандмауэр пропускает подключения к порту {port} в сетях любого типа."),
            );
        }
        return check(
            CHECK_FIREWALL_RULE,
            Status::Unknown,
            "profile_unknown",
            T,
            format!("Профиль сети не определён, поэтому неясно, какие правила брандмауэра действуют для порта {port}."),
        );
    };
    let fp = &profiles[profile_index(cat)];
    let lan = fw_pass(fp, rules, 6, port, cat, Source::Lan);
    // Разрешение есть среди локальных правил, но политика организации их не применяет.
    let local_ignored = fp.local_rules_ignored
        && !lan.passes()
        && !matches!(lan, FwPass::BlockAll | FwPass::Rules(FwVerdict::Blocked))
        && fw_verdict(rules, 6, port, cat, Source::Lan, true) == FwVerdict::Allowed;
    if local_ignored {
        return check(
            CHECK_FIREWALL_RULE,
            Status::Warn,
            "local_rules_ignored",
            T,
            format!("Разрешение для порта {port} есть, но политика организации не применяет локальные правила брандмауэра."),
        )
        .fix(format!("Попросите администратора разрешить входящие подключения к порту {port} для приложения."));
    }
    match lan {
        FwPass::Off => {
            return check(CHECK_FIREWALL_RULE, Status::Ok, "firewall_off", T, "Брандмауэр Windows для этой сети выключен и подключениям не мешает.".into())
        }
        FwPass::BlockAll => {
            let hint = if fp.block_all_by_policy {
                "Так настроено политикой организации — обратитесь к администратору."
            } else {
                "«Безопасность Windows → Брандмауэр и защита сети» → эта сеть: снимите флажок «Блокировать все входящие подключения»."
            };
            return check(
                CHECK_FIREWALL_RULE,
                Status::Warn,
                "block_all",
                T,
                "Брандмауэр Windows для этой сети не пропускает входящие подключения, даже разрешённые.".into(),
            )
            .fix(hint);
        }
        FwPass::Rules(FwVerdict::Blocked) => {
            return check(
                CHECK_FIREWALL_RULE,
                Status::Warn,
                "blocked",
                T,
                format!("В брандмауэре Windows есть запрет входящих подключений к приложению или порту {port}."),
            )
            .fix("Откройте «Брандмауэр Защитника Windows → Разрешение взаимодействия с приложением», найдите приложение и разрешите его для частной сети.")
        }
        FwPass::Rules(FwVerdict::Limited) => {
            return check(
                CHECK_FIREWALL_RULE,
                Status::Warn,
                "limited_rule",
                T,
                format!("Разрешение для порта {port} действует только для отдельных адресов: другие устройства семьи могут не подключиться."),
            )
            .fix(HINT_LAN)
        }
        FwPass::Rules(FwVerdict::AllowedElsewhere) => return other_profile(cat, port),
        FwPass::Rules(FwVerdict::NoRule) => {
            return check(
                CHECK_FIREWALL_RULE,
                Status::Warn,
                "no_rule",
                T,
                format!("Разрешения для порта {port} не найдено: устройства семьи могут не подключиться."),
            )
            .fix(HINT_LAN)
        }
        FwPass::DefaultAllow | FwPass::Rules(FwVerdict::Allowed) => {}
    }
    // Своя сеть проходит. Если узел должен принимать интернет — правило не должно ограничиваться своей сетью.
    if external_wanted(f) && !fw_pass(fp, rules, 6, port, cat, Source::Internet).passes() {
        return check(
            CHECK_FIREWALL_RULE,
            Status::Warn,
            "local_only_rule",
            T,
            format!("Брандмауэр пропускает подключения к порту {port} только из вашей сети: из интернета они не пройдут."),
        )
        .fix("Скопируйте команду из блока «Доступ из интернета» в разделе «Сеть → Помощь по локальной сети» и выполните её в PowerShell от имени администратора.");
    }
    let udp_note = if fw_pass(fp, rules, 17, f.discovery_port, cat, Source::Lan).passes() {
        String::new()
    } else {
        format!(" Для поиска соседей (UDP {}) разрешения не найдено — устройство можно добавить по приглашению.", f.discovery_port)
    };
    if lan == FwPass::DefaultAllow {
        return check(
            CHECK_FIREWALL_RULE,
            Status::Ok,
            "default_allow",
            T,
            format!("Брандмауэр для этой сети пропускает входящие подключения без отдельного правила, в том числе к порту {port}.{udp_note}"),
        );
    }
    check(
        CHECK_FIREWALL_RULE,
        Status::Ok,
        "allowed",
        T,
        format!("Брандмауэр пропускает подключения к порту {port}.{udp_note}"),
    )
}

/// Разрешение есть только для сетей другого типа: текст и подсказка зависят от того, что за сеть сейчас.
fn other_profile(cat: Category, port: u16) -> Check {
    const T: &str = "Брандмауэр Windows";
    let (detail, hint) = match cat {
        Category::Public => (
            format!("Разрешение для порта {port} есть, но для сетей другого типа, а эта сеть отмечена как общедоступная."),
            "Если это ваша домашняя сеть, отметьте её как частную (см. «Профиль сети Windows»).",
        ),
        Category::Private => (format!("Сеть уже частная, но разрешение для порта {port} действует только в сетях другого типа."), HINT_LAN),
        Category::Domain => (
            format!("Это сеть рабочего домена, а разрешение для порта {port} действует только в сетях другого типа."),
            "Выполните команду из раздела «Сеть → Помощь по локальной сети» в PowerShell от имени администратора (она добавляет правило и для доменной сети) или обратитесь к администратору.",
        ),
    };
    check(
        CHECK_FIREWALL_RULE,
        Status::Warn,
        "other_profile",
        T,
        detail,
    )
    .fix(hint)
}

fn discovery(f: &Facts) -> Check {
    const T: &str = "Поиск соседних устройств";
    let dport = f.discovery_port;
    match f.discovery_state {
        crate::discovery::STATE_LISTENING if f.neighbors == 0 => {
            check(CHECK_DISCOVERY, Status::Ok, "no_neighbors", T, "Поиск работает, соседних устройств сейчас не видно.".into())
        }
        crate::discovery::STATE_LISTENING if f.in_family => check(
            CHECK_DISCOVERY,
            Status::Ok,
            "neighbors",
            T,
            format!("Рядом видно устройств: {} (из вашей семьи: {}).", f.neighbors, f.neighbors_family),
        ),
        crate::discovery::STATE_LISTENING => {
            check(CHECK_DISCOVERY, Status::Ok, "neighbors", T, format!("Рядом видно устройств: {}.", f.neighbors))
        }
        crate::discovery::STATE_BIND_FAILED => check(
            CHECK_DISCOVERY,
            Status::Warn,
            "port_busy",
            T,
            format!("Поиск соседей выключен: порт UDP {dport} занят другой программой или второй копией приложения. Добавить устройство можно по приглашению."),
        )
        .fix("Закройте вторую копию приложения и перезапустите его."),
        _ => check(CHECK_DISCOVERY, Status::Unknown, "not_started", T, "Поиск соседних устройств не запускался.".into()),
    }
}

fn advertise_url(f: &Facts) -> Check {
    const T: &str = "Адрес для других устройств";
    let host = advertise_host(&f.advertise_url);
    if host.is_empty() {
        return check(
            CHECK_ADVERTISE_URL,
            Status::Fail,
            "missing",
            T,
            "Адрес для других устройств не задан.".into(),
        )
        .fix("Перезапустите приложение — адрес определится заново.");
    }
    if is_loopback_host(&host) {
        return check(
            CHECK_ADVERTISE_URL,
            Status::Warn,
            "loopback",
            T,
            "Другим устройствам сообщается адрес самого компьютера: по нему подключиться можно только отсюда.".into(),
        )
        .fix("Подключитесь к сети и перезапустите приложение.");
    }
    if host.parse::<IpAddr>().is_ok_and(|ip| is_link_local(&ip)) {
        return check(
            CHECK_ADVERTISE_URL,
            Status::Warn,
            "link_local",
            T,
            "Сообщаемый адрес выдан без роутера: другие устройства могут его не найти.".into(),
        )
        .fix("Переподключитесь к Wi-Fi и перезапустите приложение.");
    }
    if crate::reach::advertised_publicly(&f.advertise_url) && f.advertise_auto {
        check(
            CHECK_ADVERTISE_URL,
            Status::Ok,
            "public",
            T,
            "Другим устройствам сообщается публичный адрес, определённый автоматически: из интернета узел подключения не принимает, пока вы не включите «Доступ снаружи» или не зададите адрес сами.".into(),
        )
    } else if crate::reach::advertised_publicly(&f.advertise_url) {
        check(
            CHECK_ADVERTISE_URL,
            Status::Ok,
            "public",
            T,
            "Другим устройствам сообщается публичный адрес: подключиться можно из интернета."
                .into(),
        )
    } else {
        check(
            CHECK_ADVERTISE_URL,
            Status::Ok,
            "lan",
            T,
            "Другим устройствам сообщается адрес в вашей локальной сети.".into(),
        )
    }
}

fn advertise_actual(f: &Facts) -> Check {
    const T: &str = "Актуальность адреса";
    let host = advertise_host(&f.advertise_url);
    let Ok(advertised) = host.parse::<IpAddr>() else {
        return check(
            CHECK_ADVERTISE_ACTUAL,
            Status::Unknown,
            "not_compared",
            T,
            "Адрес задан именем, с текущим адресом в сети он не сравнивается.".into(),
        );
    };
    if crate::reach::advertised_publicly(&f.advertise_url) {
        return check(
            CHECK_ADVERTISE_ACTUAL,
            Status::Unknown,
            "not_compared",
            T,
            "Публичный адрес с адресом в локальной сети не сравнивается.".into(),
        );
    }
    // Адрес по маршруту в интернет и по маршруту к роутеру: с VPN они разные, совпадение с любым — адрес актуален.
    let current: Vec<IpAddr> = [f.local_ip, f.lan_ip]
        .into_iter()
        .flatten()
        .filter(usable)
        .map(|ip| ip.to_canonical())
        .collect();
    if current.is_empty() {
        return check(
            CHECK_ADVERTISE_ACTUAL,
            Status::Unknown,
            "no_network",
            T,
            "Сейчас нет сети, сравнивать не с чем.".into(),
        );
    }
    if current.contains(&advertised.to_canonical()) {
        check(
            CHECK_ADVERTISE_ACTUAL,
            Status::Ok,
            "current",
            T,
            "Сообщаемый адрес совпадает с текущим адресом в сети.".into(),
        )
    } else {
        check(
            CHECK_ADVERTISE_ACTUAL,
            Status::Warn,
            "changed",
            T,
            "Адрес в сети сменился после запуска приложения: другие устройства могут искать его по старому адресу.".into(),
        )
        .fix("Перезапустите приложение — адрес обновится.")
    }
}

fn external_access(f: &Facts) -> Check {
    const T: &str = "Доступ из интернета";
    if crate::reach::owner_advertised_publicly(&f.advertise_url, f.advertise_auto) {
        return check(
            CHECK_EXTERNAL_ACCESS,
            Status::Ok,
            "public_address",
            T,
            "Устройство объявлено по публичному адресу и принимает подключения из интернета."
                .into(),
        );
    }
    if f.reach_enabled {
        let mapped = f.upnp_state == "mapped";
        let (reason, detail) = match (mapped, f.ipv6_reachable) {
            (true, true) => ("router_port_ipv6", "Роутер открыл порт, есть и IPv6. Подключение снаружи пока никто не проверял."),
            (true, false) => ("router_port", "Роутер открыл порт для подключений из интернета. Подключение снаружи пока никто не проверял."),
            (false, true) => ("ipv6", "Подключения из интернета возможны по IPv6. Подключение снаружи пока никто не проверял."),
            (false, false) => ("", ""),
        };
        if !reason.is_empty() {
            return check(CHECK_EXTERNAL_ACCESS, Status::Ok, reason, T, detail.into());
        }
        let port = f.peer_port;
        let hint_router = format!("Включите UPnP в настройках роутера или откройте на нём порт {port} вручную. Другой путь — посредник семьи.");
        return match f.upnp_state.as_str() {
            "not_public" => check(
                CHECK_EXTERNAL_ACCESS,
                Status::Warn,
                "carrier_nat",
                T,
                "Провайдер выдаёт один общий адрес на многих абонентов, поэтому напрямую из интернета устройство недоступно.".into(),
            )
            .fix("Поможет посредник: устройство семьи с публичным адресом (например, VPS)."),
            "no_gateway" => check(CHECK_EXTERNAL_ACCESS, Status::Warn, "no_upnp", T, "Роутер не открыл порт автоматически: UPnP выключен или не поддерживается.".into())
                .fix(hint_router),
            "failed" => check(CHECK_EXTERNAL_ACCESS, Status::Warn, "router_refused", T, "Роутер не согласился открыть порт.".into()).fix(hint_router),
            _ => check(CHECK_EXTERNAL_ACCESS, Status::Unknown, "pending", T, "Доступ из интернета ещё проверяется.".into()),
        };
    }
    if f.hub_enabled || f.hub_contacts_enabled {
        return check(
            CHECK_EXTERNAL_ACCESS,
            Status::Ok,
            "hub",
            T,
            "Устройство работает посредником и принимает подключения из интернета.".into(),
        );
    }
    check(
        CHECK_EXTERNAL_ACCESS,
        Status::Ok,
        "off",
        T,
        "«Доступ снаружи» выключен: устройство принимает подключения только из своей сети.".into(),
    )
}

fn hub(f: &Facts) -> Check {
    const T: &str = "Посредник";
    if f.hub_enabled || f.hub_contacts_enabled {
        return check(
            CHECK_HUB,
            Status::Ok,
            "serving",
            T,
            format!(
                "Устройство — посредник. Подключено устройств: {}.",
                f.hub_devices
            ),
        );
    }
    if f.connected_hubs > 0 {
        return check(
            CHECK_HUB,
            Status::Ok,
            "connected",
            T,
            "Подключено к посреднику семьи.".into(),
        );
    }
    if f.client_enabled {
        return check(
            CHECK_HUB,
            Status::Warn,
            "not_connected",
            T,
            "Посредник семьи сейчас не отвечает: подключения через него не проходят.".into(),
        )
        .fix("Проверьте, что устройство-посредник включено и доступно.");
    }
    if f.connected_contact_hubs > 0 {
        return check(
            CHECK_HUB,
            Status::Ok,
            "contact_hub",
            T,
            "Подключено к посреднику из друзей или соседей.".into(),
        );
    }
    check(
        CHECK_HUB,
        Status::Ok,
        "not_used",
        T,
        "Посредник не используется.".into(),
    )
}

fn family_devices(f: &Facts) -> Check {
    const T: &str = "Устройства семьи";
    if !f.in_family {
        return check(
            CHECK_FAMILY_DEVICES,
            Status::Unknown,
            "no_family",
            T,
            "Семья на этом устройстве ещё не создана.".into(),
        );
    }
    if f.family_unavailable {
        return check(
            CHECK_FAMILY_DEVICES,
            Status::Unknown,
            "unavailable",
            T,
            "Список устройств семьи сейчас прочитать не удалось — повторите проверку.".into(),
        );
    }
    let total = f.family.len();
    if total == 0 {
        return check(
            CHECK_FAMILY_DEVICES,
            Status::Ok,
            "alone",
            T,
            "Других устройств в семье пока нет.".into(),
        );
    }
    let now = f
        .family
        .iter()
        .filter(|d| d.reachable_now == Some(true))
        .count();
    let last = f.family.iter().filter_map(|d| d.last_success_ago).min();
    if now == total {
        return check(
            CHECK_FAMILY_DEVICES,
            Status::Ok,
            "all_reachable",
            T,
            format!("На связи все устройства семьи: {total}."),
        );
    }
    if now > 0 {
        return check(
            CHECK_FAMILY_DEVICES,
            Status::Ok,
            "some_reachable",
            T,
            format!("Сейчас отвечают {now} из {total}; остальные, возможно, выключены или в другой сети."),
        );
    }
    match last {
        Some(s) if s <= RECENT_SECS => check(
            CHECK_FAMILY_DEVICES,
            Status::Ok,
            "recently_synced",
            T,
            format!("Сейчас никто не ответил, последняя связь — {}. Устройства, возможно, выключены или в другой сети.", ago(s)),
        ),
        Some(s) => check(
            CHECK_FAMILY_DEVICES,
            Status::Warn,
            "long_ago",
            T,
            format!("Сейчас никто не ответил, последняя связь — {}.", ago(s)),
        )
        .fix("Включите другое устройство семьи в той же сети или настройте посредника."),
        None => check(CHECK_FAMILY_DEVICES, Status::Warn, "never", T, "Связи с другими устройствами семьи пока не было.".into())
            .fix("Включите другое устройство семьи в той же сети или добавьте его по приглашению заново."),
    }
}

fn contacts(f: &Facts) -> Check {
    const T: &str = "Контакты других семей";
    if f.contacts_unavailable {
        return check(
            CHECK_CONTACTS,
            Status::Unknown,
            "unavailable",
            T,
            "Контакты сейчас прочитать не удалось — повторите проверку.".into(),
        );
    }
    if f.contacts == 0 {
        return check(
            CHECK_CONTACTS,
            Status::Ok,
            "none",
            T,
            "Контактов других семей пока нет.".into(),
        );
    }
    let last = match f.contacts_last_exchange_ago {
        Some(s) => format!("последний обмен — {}", ago(s)),
        None => "обмена сообщениями ещё не было".to_string(),
    };
    // Сообщения в очереди — обычное дело (контакт не в сети): спокойная информация, не предупреждение.
    if f.contacts_queued > 0 {
        return check(
            CHECK_CONTACTS,
            Status::Ok,
            "queued",
            T,
            format!("Контактов: {}; {last}. Ждут доставки сообщений: {} — они уйдут, когда контакт будет на связи.", f.contacts, f.contacts_queued),
        );
    }
    check(
        CHECK_CONTACTS,
        Status::Ok,
        "ok",
        T,
        format!("Контактов: {}; {last}.", f.contacts),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAN_IP: &str = "192.168.1.5";
    /// Адрес устройства в своей сети (для диапазонов RA4/RA6).
    const OWN: &[IpAddr] = &[IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 5))];

    fn rule(allow: bool, profiles: Option<Vec<Category>>) -> FwRule {
        FwRule {
            allow,
            protocol: None,
            ports: None,
            profiles,
            remote: ANY_REMOTE,
            policy: false,
            targeted: false,
        }
    }

    fn fw(rules: Vec<FwRule>) -> FirewallFacts {
        FirewallFacts::Read {
            profiles: [FwProfile::default(); 3],
            rules,
        }
    }

    /// Один интерфейс своей сети с профилем `category`.
    fn net(category: Category) -> ProfileFacts {
        ProfileFacts::Read(NetInfo {
            profiles: vec![NetProfile { index: 7, category }],
            adapters: vec![Adapter {
                index: 7,
                ips: vec![LAN_IP.parse().unwrap()],
            }],
        })
    }

    fn base() -> Facts {
        Facts {
            peer_port: 4061,
            discovery_port: 43100,
            listening: true,
            dual_stack: true,
            port_probe: PortProbe::OwnNode,
            local_ip: Some(LAN_IP.parse().unwrap()),
            lan_ip: Some(LAN_IP.parse().unwrap()),
            advertise_url: "http://192.168.1.5:4061".into(),
            profile: net(Category::Private),
            firewall: fw(vec![rule(true, Some(vec![Category::Private]))]),
            discovery_state: crate::discovery::STATE_LISTENING,
            upnp_state: "unknown".into(),
            ..Default::default()
        }
    }

    fn get<'a>(r: &'a Report, code: &str) -> &'a Check {
        r.checks
            .iter()
            .find(|c| c.code == code)
            .unwrap_or_else(|| panic!("нет проверки {code}"))
    }

    fn fw_check(f: &Facts) -> Check {
        get(&evaluate(f), CHECK_FIREWALL_RULE).clone()
    }

    #[test]
    fn codes_are_stable_unique_and_all_reported() {
        assert_eq!(
            ALL_CHECKS,
            [
                "peer_listener",
                "port_local",
                "local_address",
                "network_profile",
                "firewall_rule",
                "discovery",
                "advertise_url",
                "advertise_actual",
                "external_access",
                "hub",
                "family_devices",
                "contacts"
            ]
        );
        let r = evaluate(&base());
        let codes: Vec<&str> = r.checks.iter().map(|c| c.code).collect();
        assert_eq!(
            codes,
            ALL_CHECKS.to_vec(),
            "каждая проверка ровно один раз, в стабильном порядке"
        );
    }

    #[test]
    fn healthy_home_node_is_ok_and_lan_only() {
        let r = evaluate(&base());
        for c in &r.checks {
            assert_ne!(c.status, Status::Fail, "{c:?}");
            assert_ne!(c.status, Status::Warn, "{c:?}");
        }
        assert_eq!(r.condition, Status::Ok);
        assert_eq!(
            r.network_condition, "lan_only",
            "«Доступ снаружи» выключен — только своя сеть"
        );
    }

    #[test]
    fn missing_listener_and_dual_stack_fallback() {
        let mut f = base();
        f.listening = false;
        f.dual_stack = false;
        f.port_probe = PortProbe::NotRun;
        let r = evaluate(&f);
        let c = get(&r, CHECK_PEER_LISTENER);
        assert_eq!((c.status, c.reason), (Status::Warn, "not_listening"));
        assert!(c.fix_hint.is_some());
        assert_eq!(
            get(&r, CHECK_PORT_LOCAL).status,
            Status::Unknown,
            "без слушателя самопроверка не выдумывается"
        );
        assert_eq!(r.condition, Status::Warn);
        assert_eq!(r.network_condition, "restricted");

        // Откат: [::] занят другой программой (Windows 10048, Linux 98) — предупреждение.
        f.listening = true;
        f.port_probe = PortProbe::OwnNode;
        for reason in [
            "Обычно разрешается только одно использование адреса сокета (os error 10048)",
            "Address already in use (os error 98)",
        ] {
            f.fallback_reason = Some(reason.into());
            let r = evaluate(&f);
            let c = get(&r, CHECK_PEER_LISTENER);
            assert_eq!(
                (c.status, c.reason),
                (Status::Warn, "ipv4_only_port_taken"),
                "{reason}"
            );
            assert!(
                !c.detail.contains("os error"),
                "текст ОС в ответ не попадает: {}",
                c.detail
            );
        }
        // IPv6 нет вовсе — свойство сети, а не неполадка: ok и не restricted.
        f.fallback_reason = Some("Address family not supported by protocol (os error 97)".into());
        let r = evaluate(&f);
        let c = get(&r, CHECK_PEER_LISTENER);
        assert_eq!((c.status, c.reason), (Status::Ok, "ipv4_only"));
        assert_eq!(r.condition, Status::Ok);
        assert_eq!(
            r.network_condition, "lan_only",
            "один IPv4 не делает сеть «ограниченной»"
        );
        f.reach_enabled = true;
        f.upnp_state = "mapped".into();
        f.firewall = fw(vec![rule(true, None)]);
        assert_eq!(
            evaluate(&f).network_condition,
            "normal",
            "IPv4-порт на роутере без IPv6 — обычная работа"
        );
    }

    #[test]
    fn port_probe_outcomes() {
        let mut f = base();
        for (probe, status, reason) in [
            (PortProbe::OwnNode, Status::Ok, "answers"),
            (PortProbe::Accepts, Status::Ok, "accepts"),
            (PortProbe::OtherProgram, Status::Warn, "other_program"),
            (PortProbe::NoAnswer, Status::Fail, "no_answer"),
        ] {
            f.port_probe = probe;
            let r = evaluate(&f);
            let c = get(&r, CHECK_PORT_LOCAL);
            assert_eq!((c.status, c.reason), (status, reason));
        }
        assert_eq!(evaluate(&f).condition, Status::Fail);
    }

    #[test]
    fn advertise_url_public_private_loopback() {
        let mut f = base();
        let r = evaluate(&f);
        assert_eq!(get(&r, CHECK_ADVERTISE_URL).reason, "lan");
        assert_eq!(get(&r, CHECK_ADVERTISE_ACTUAL).reason, "current");
        assert_eq!(get(&r, CHECK_EXTERNAL_ACCESS).reason, "off");

        f.advertise_url = "http://203.0.113.7:4100".into();
        f.firewall = fw(vec![rule(true, None)]);
        let r = evaluate(&f);
        let c = get(&r, CHECK_ADVERTISE_URL);
        assert_eq!((c.status, c.reason), (Status::Ok, "public"));
        assert_eq!(
            get(&r, CHECK_ADVERTISE_ACTUAL).status,
            Status::Unknown,
            "публичный адрес с LAN не сравнивается"
        );
        assert_eq!(get(&r, CHECK_EXTERNAL_ACCESS).reason, "public_address");
        assert_eq!(r.network_condition, "normal");

        // Тот же публичный адрес, но определённый узлом сам: интернет он не открывает (как `reach::external_allowed`).
        let mut auto = f.clone();
        auto.advertise_auto = true;
        let r = evaluate(&auto);
        let c = get(&r, CHECK_ADVERTISE_URL);
        assert_eq!(c.reason, "public");
        assert!(c.detail.contains("не принимает"), "{}", c.detail);
        assert_eq!(get(&r, CHECK_EXTERNAL_ACCESS).reason, "off");
        auto.reach_enabled = true;
        auto.upnp_state = "mapped".into();
        assert_eq!(
            get(&evaluate(&auto), CHECK_EXTERNAL_ACCESS).reason,
            "router_port"
        );

        f.advertise_url = "https://node.example.org".into();
        let r = evaluate(&f);
        assert_eq!(get(&r, CHECK_ADVERTISE_URL).reason, "public");
        assert_eq!(get(&r, CHECK_ADVERTISE_ACTUAL).reason, "not_compared");

        // Имена своей сети — не публичный адрес: интернет не обещается.
        for name in [
            "http://mypc.lan:4061",
            "http://my-pc.local:4061",
            "http://nas.home.arpa:4061",
            "http://mypc:4061",
            "http://MYPC.LAN.:4061",
        ] {
            f.advertise_url = name.into();
            let r = evaluate(&f);
            assert_eq!(get(&r, CHECK_ADVERTISE_URL).reason, "lan", "{name}");
            assert_eq!(get(&r, CHECK_EXTERNAL_ACCESS).reason, "off", "{name}");
            assert_eq!(r.network_condition, "lan_only", "{name}");
        }

        f.advertise_url = "http://[fd00::5]:4061".into();
        assert_eq!(get(&evaluate(&f), CHECK_ADVERTISE_URL).reason, "lan");

        f.advertise_url = "http://127.0.0.1:4061".into();
        let r = evaluate(&f);
        let c = get(&r, CHECK_ADVERTISE_URL);
        assert_eq!((c.status, c.reason), (Status::Warn, "loopback"));
        assert_eq!(
            get(&r, CHECK_ADVERTISE_ACTUAL).reason,
            "changed",
            "запущено без сети, теперь сеть есть"
        );

        f.advertise_url = "http://192.168.1.77:4061".into();
        let c = get(&evaluate(&f), CHECK_ADVERTISE_ACTUAL).clone();
        assert_eq!((c.status, c.reason), (Status::Warn, "changed"));

        // VPN: маршрут в интернет идёт через другой адаптер, а объявлен адрес по маршруту к роутеру — это не «сменился».
        f.advertise_url = "http://192.168.1.5:4061".into();
        f.local_ip = Some("10.8.0.2".parse().unwrap());
        f.lan_ip = Some("192.168.1.5".parse().unwrap());
        assert_eq!(get(&evaluate(&f), CHECK_ADVERTISE_ACTUAL).reason, "current");

        f.advertise_url = String::new();
        assert_eq!(get(&evaluate(&f), CHECK_ADVERTISE_URL).status, Status::Fail);
    }

    #[test]
    fn local_address_kinds() {
        let mut f = base();
        f.lan_ip = None;
        for (ip, status, reason) in [
            (None, Status::Fail, "no_network"),
            (Some("127.0.0.1"), Status::Fail, "no_network"),
            (Some("169.254.3.4"), Status::Warn, "no_router_address"),
            (Some("10.0.0.7"), Status::Ok, "lan"),
            (Some("100.72.1.2"), Status::Ok, "carrier"),
            (Some("198.51.100.4"), Status::Ok, "public"),
        ] {
            f.local_ip = ip.map(|s| s.parse().unwrap());
            let r = evaluate(&f);
            let c = get(&r, CHECK_LOCAL_ADDRESS);
            assert_eq!((c.status, c.reason), (status, reason), "{ip:?}");
            if reason == "no_network" {
                assert_eq!(r.network_condition, "offline");
            }
        }
    }

    /// Нет IPv4-маршрута по умолчанию, но своя сеть или IPv6 есть — не «нет сети».
    #[test]
    fn no_default_route_with_lan_or_ipv6_is_not_offline() {
        let mut f = base();
        f.local_ip = None;
        let r = evaluate(&f);
        let c = get(&r, CHECK_LOCAL_ADDRESS);
        assert_eq!((c.status, c.reason), (Status::Warn, "no_internet"));
        assert!(c.detail.contains("только из своей сети"), "{}", c.detail);
        assert_eq!(r.network_condition, "lan_only");
        // Даже с открытым портом на роутере без интернета «normal» не обещается.
        f.reach_enabled = true;
        f.upnp_state = "mapped".into();
        f.firewall = fw(vec![rule(true, None)]);
        assert_eq!(evaluate(&f).network_condition, "lan_only");

        f.ipv6_global = true;
        let c = get(&evaluate(&f), CHECK_LOCAL_ADDRESS).clone();
        assert_eq!((c.status, c.reason), (Status::Ok, "ipv6_only"));
        f.lan_ip = None;
        let r = evaluate(&f);
        assert_eq!(get(&r, CHECK_LOCAL_ADDRESS).reason, "ipv6_only");
        assert_ne!(r.network_condition, "offline");
        f.ipv6_global = false;
        let r = evaluate(&f);
        assert_eq!(get(&r, CHECK_LOCAL_ADDRESS).reason, "no_network");
        assert_eq!(r.network_condition, "offline");
        // Адрес без роутера (169.254) своей сетью не считается.
        f.lan_ip = Some("169.254.1.1".parse().unwrap());
        assert_eq!(evaluate(&f).network_condition, "offline");
    }

    #[test]
    fn no_family_and_no_contacts_are_ok_or_unknown() {
        let mut f = base();
        let r = evaluate(&f);
        assert_eq!(
            get(&r, CHECK_FAMILY_DEVICES).status,
            Status::Unknown,
            "семьи нет"
        );
        let c = get(&r, CHECK_CONTACTS);
        assert_eq!((c.status, c.reason), (Status::Ok, "none"));

        f.in_family = true;
        let c = get(&evaluate(&f), CHECK_FAMILY_DEVICES).clone();
        assert_eq!((c.status, c.reason), (Status::Ok, "alone"));

        f.family = vec![
            FamilyDevice {
                reachable_now: Some(true),
                last_success_ago: Some(60),
            },
            FamilyDevice {
                reachable_now: Some(false),
                last_success_ago: None,
            },
        ];
        assert_eq!(
            get(&evaluate(&f), CHECK_FAMILY_DEVICES).reason,
            "some_reachable"
        );
        f.family[1].reachable_now = Some(true);
        assert_eq!(
            get(&evaluate(&f), CHECK_FAMILY_DEVICES).reason,
            "all_reachable"
        );
        f.family = vec![FamilyDevice {
            reachable_now: Some(false),
            last_success_ago: Some(3 * 3600),
        }];
        let c = get(&evaluate(&f), CHECK_FAMILY_DEVICES).clone();
        assert_eq!((c.status, c.reason), (Status::Ok, "recently_synced"));
        assert!(c.detail.contains("3 ч назад"), "{}", c.detail);
        f.family = vec![FamilyDevice {
            reachable_now: None,
            last_success_ago: Some(5 * 86400),
        }];
        assert_eq!(
            get(&evaluate(&f), CHECK_FAMILY_DEVICES).status,
            Status::Warn
        );
        f.family = vec![FamilyDevice {
            reachable_now: Some(false),
            last_success_ago: None,
        }];
        assert_eq!(get(&evaluate(&f), CHECK_FAMILY_DEVICES).reason, "never");

        f.contacts = 2;
        f.contacts_last_exchange_ago = Some(600);
        let c = get(&evaluate(&f), CHECK_CONTACTS).clone();
        assert_eq!((c.status, c.reason), (Status::Ok, "ok"));
        assert!(c.detail.contains("10 мин назад"), "{}", c.detail);
        // Очередь сообщений (контакт не в сети) — спокойная информация.
        f.contacts_queued = 3;
        let c = get(&evaluate(&f), CHECK_CONTACTS).clone();
        assert_eq!((c.status, c.reason), (Status::Ok, "queued"));
        assert!(c.fix_hint.is_none());
    }

    #[test]
    fn database_failures_are_unknown_not_ok() {
        let mut f = base();
        f.in_family = true;
        f.family_unavailable = true;
        f.contacts_unavailable = true;
        let r = evaluate(&f);
        let c = get(&r, CHECK_FAMILY_DEVICES);
        assert_eq!((c.status, c.reason), (Status::Unknown, "unavailable"));
        let c = get(&r, CHECK_CONTACTS);
        assert_eq!((c.status, c.reason), (Status::Unknown, "unavailable"));

        // Настоящая база: таблица пропала — чтение даёт ошибку, а не «никого нет».
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), 4000);
        let now = crate::crypto::now_unix();
        assert!(family_rows(&node, "net", now).unwrap().is_empty());
        assert_eq!(contact_facts(&node, now), Some((0, None, 0)));
        node.db
            .lock()
            .unwrap()
            .execute_batch("DROP TABLE peer_sync; DROP TABLE family_contact_messages;")
            .unwrap();
        assert!(family_rows(&node, "net", now).is_err());
        assert!(contact_facts(&node, now).is_none());
    }

    #[test]
    fn contacts_count_only_active_ones() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), 4000);
        let now = crate::crypto::now_unix();
        {
            let conn = node.db.lock().unwrap();
            for (id, status, trial_until) in [
                ("c1", "friend", None),
                ("c2", "neighbor", None),
                ("c3", "trial", Some(now + 3600)),
                ("c4", "trial", Some(now - 3600)),
                ("c5", "requested", None),
                ("c6", "guest", None),
                ("c7", "rejected", None),
                ("c8", "blocked", None),
            ] {
                conn.execute(
                    "INSERT INTO family_contacts(contact_id, name, their_key, direction, status, trial_until, requested_at, updated_at)
                     VALUES(?1, ?1, 'k', 'outgoing', ?2, ?3, ?4, ?4)",
                    rusqlite::params![id, status, trial_until, now],
                )
                .unwrap();
            }
        }
        let (count, last, queued) = contact_facts(&node, now).unwrap();
        assert_eq!(
            count, 3,
            "друзья, соседи и неистёкший пробный период; не запросы, гости, истёкшие"
        );
        assert_eq!((last, queued), (None, 0));
    }

    #[test]
    fn family_neighbors_need_own_family() {
        let peers = vec![
            serde_json::json!({"network_id": ""}),
            serde_json::json!({"network_id": "net-a"}),
            serde_json::json!({"network_id": "net-b"}),
        ];
        assert_eq!(
            family_neighbors(&peers, None),
            0,
            "без семьи соседи без семьи — не «ваша семья»"
        );
        assert_eq!(family_neighbors(&peers, Some("")), 0);
        assert_eq!(family_neighbors(&peers, Some("net-a")), 1);

        // Список обнаружения: у узла без семьи сосед без семьи — не «ваша сеть».
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), 4000);
        let now = crate::crypto::now_unix();
        node.discovered.lock().unwrap().insert(
            "dev-x".into(),
            (
                "X".into(),
                "http://192.168.1.9:4000".into(),
                String::new(),
                now,
            ),
        );
        let list = crate::discovery::list(&node);
        assert_eq!(list[0]["same_network"], Value::Bool(false));

        let mut f = base();
        f.neighbors = 1;
        let c = get(&evaluate(&f), CHECK_DISCOVERY).clone();
        assert!(
            !c.detail.contains("семьи"),
            "без семьи счётчик семьи не показывается: {}",
            c.detail
        );
        f.in_family = true;
        f.neighbors_family = 1;
        assert!(get(&evaluate(&f), CHECK_DISCOVERY)
            .detail
            .contains("из вашей семьи: 1"));
    }

    fn with_status(code: &'static str, status: Status) -> Check {
        check(code, status, "x", "t", String::new())
    }

    #[test]
    fn condition_is_the_worst_check() {
        use Status::*;
        let c = |list: &[Status]| {
            condition_of(
                &list
                    .iter()
                    .map(|s| with_status("c", *s))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(c(&[]), Unknown);
        assert_eq!(c(&[Unknown, Unknown]), Unknown);
        assert_eq!(c(&[Ok, Unknown]), Ok, "«не проверено» не портит общий итог");
        assert_eq!(c(&[Ok, Warn, Unknown]), Warn);
        assert_eq!(c(&[Warn, Fail, Ok]), Fail);
        // В полном отчёте: одна худшая проверка задаёт condition.
        let mut f = base();
        assert_eq!(evaluate(&f).condition, Ok);
        f.discovery_state = crate::discovery::STATE_BIND_FAILED;
        assert_eq!(evaluate(&f).condition, Warn);
        f.local_ip = None;
        f.lan_ip = None;
        assert_eq!(evaluate(&f).condition, Fail);
    }

    #[test]
    fn non_windows_checks_are_unknown_without_windows_wording() {
        let mut f = base();
        f.profile = ProfileFacts::NotWindows;
        f.firewall = FirewallFacts::NotWindows;
        let r = evaluate(&f);
        for code in [CHECK_NETWORK_PROFILE, CHECK_FIREWALL_RULE] {
            let c = get(&r, code);
            assert_eq!(
                (c.status, c.reason),
                (Status::Unknown, "not_supported"),
                "{code}"
            );
            let text = serde_json::to_string(c).unwrap();
            assert!(
                !text.contains("Windows") && !text.contains("windows"),
                "{text}"
            );
            assert!(
                c.detail.contains("на этой системе не проверяется"),
                "{}",
                c.detail
            );
        }
        assert_eq!(
            r.condition,
            Status::Ok,
            "unknown этих проверок не портит итог"
        );
    }

    #[test]
    fn profile_is_taken_from_own_network_interface() {
        let json = r#"{"p":[{"i":16,"c":1},{"i":30,"c":0},{"i":41,"c":0}],"a":[{"i":16,"ips":["192.168.1.5","fe80::1%16"]},{"i":30,"ips":"172.20.0.1"},{"i":41,"ips":["10.8.0.2"]},{"i":-1,"ips":[]}]}"#;
        let info = parse_net_info(json).unwrap();
        assert_eq!(info.profiles.len(), 3);
        assert_eq!(info.adapters.len(), 3, "интерфейс без индекса пропускается");
        assert_eq!(info.adapters[0].ips.len(), 2, "IPv6 с зоной разбирается");
        assert_eq!(
            info.adapters[1].ips,
            vec!["172.20.0.1".parse::<IpAddr>().unwrap()],
            "одиночный адрес без массива"
        );
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        // Hyper-V/WSL (172.20…) и VPN (10.8…) общедоступные, но своя сеть — частная.
        assert_eq!(
            current_category(&info, &[ip("192.168.1.5"), ip("10.8.0.2")]),
            Ok(Category::Private)
        );
        // Адрес к роутеру не нашёлся — следующий кандидат (адрес по маршруту в интернет, здесь VPN).
        assert_eq!(
            current_category(&info, &[ip("192.168.9.9"), ip("10.8.0.2")]),
            Ok(Category::Public)
        );
        assert_eq!(
            current_category(&info, &[ip("::ffff:192.168.1.5")]),
            Ok(Category::Private)
        );
        assert_eq!(
            current_category(&info, &[ip("192.168.9.9")]),
            Err("not_matched")
        );
        assert_eq!(current_category(&info, &[]), Err("not_matched"));
        let no_profiles =
            parse_net_info(r#"{"p":[],"a":[{"i":16,"ips":["192.168.1.5"]}]}"#).unwrap();
        assert_eq!(
            current_category(&no_profiles, &[ip("192.168.1.5")]),
            Err("no_profile")
        );
        assert!(parse_net_info("не json").is_none());
        assert!(parse_net_info("[]").is_none());

        // В отчёте: виртуальный адаптер с общедоступным профилем не портит частную сеть.
        let mut f = base();
        f.profile = ProfileFacts::Read(info.clone());
        let r = evaluate(&f);
        assert_eq!(get(&r, CHECK_NETWORK_PROFILE).reason, "private");
        assert_eq!(r.network_condition, "lan_only");
        // Сопоставить нельзя — unknown, а брандмауэр не выдумывает профиль.
        f.lan_ip = Some(ip("192.168.9.9"));
        f.local_ip = Some(ip("192.168.9.9"));
        let r = evaluate(&f);
        let c = get(&r, CHECK_NETWORK_PROFILE);
        assert_eq!((c.status, c.reason), (Status::Unknown, "not_matched"));
        let c = get(&r, CHECK_FIREWALL_RULE);
        assert_eq!(
            (c.status, c.reason),
            (Status::Unknown, "profile_unknown"),
            "правило только для частной сети"
        );
        f.firewall = fw(vec![rule(true, None)]);
        assert_eq!(fw_check(&f).reason, "allowed_any_profile");

        f = base();
        f.profile = net(Category::Public);
        let r = evaluate(&f);
        let c = get(&r, CHECK_NETWORK_PROFILE);
        assert_eq!((c.status, c.reason), (Status::Warn, "public"));
        f.profile = ProfileFacts::Pending;
        let r = evaluate(&f);
        assert_eq!(get(&r, CHECK_NETWORK_PROFILE).status, Status::Unknown);
        assert!(get(&r, CHECK_FIREWALL_RULE).detail.contains("не определён"));
    }

    /// Брандмауэр общедоступного профиля выключен — общедоступная сеть подключениям не мешает.
    #[test]
    fn public_profile_with_firewall_off_is_not_a_problem() {
        let mut f = base();
        f.profile = net(Category::Public);
        let mut profiles = [FwProfile::default(); 3];
        profiles[2].enabled = Some(false);
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![],
        };
        let r = evaluate(&f);
        let c = get(&r, CHECK_NETWORK_PROFILE);
        assert_eq!((c.status, c.reason), (Status::Ok, "public_firewall_off"));
        assert_eq!(get(&r, CHECK_FIREWALL_RULE).reason, "firewall_off");
        assert_eq!(r.network_condition, "lan_only");
        assert_eq!(r.condition, Status::Ok);
        // Выключен брандмауэр другого профиля — общедоступная сеть по-прежнему warn.
        let mut profiles = [FwProfile::default(); 3];
        profiles[1].enabled = Some(false);
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![],
        };
        assert_eq!(get(&evaluate(&f), CHECK_NETWORK_PROFILE).reason, "public");
    }

    #[test]
    fn other_profile_texts_depend_on_current_network() {
        let mut f = base();
        // Общедоступная сеть, правило для частной: предлагается отметить сеть частной.
        f.profile = net(Category::Public);
        let c = fw_check(&f);
        assert_eq!((c.status, c.reason), (Status::Warn, "other_profile"));
        assert!(c.detail.contains("общедоступная"), "{}", c.detail);
        assert!(c.fix_hint.as_deref().unwrap().contains("частную"));
        // Сеть уже частная, правило для общедоступной: не «отметьте частной», а команда.
        f.profile = net(Category::Private);
        f.firewall = fw(vec![rule(true, Some(vec![Category::Public]))]);
        let c = fw_check(&f);
        assert_eq!(c.reason, "other_profile");
        assert!(c.detail.contains("уже частная"), "{}", c.detail);
        assert!(
            !c.fix_hint.as_deref().unwrap().contains("отметьте"),
            "{:?}",
            c.fix_hint
        );
        assert!(c
            .fix_hint
            .as_deref()
            .unwrap()
            .contains("Помощь по локальной сети"));
        // Доменная сеть: профиль не поменять — команда (она добавляет и доменную) или администратор.
        f.profile = net(Category::Domain);
        f.firewall = fw(vec![rule(true, Some(vec![Category::Private]))]);
        let c = fw_check(&f);
        assert!(c.detail.contains("домена"), "{}", c.detail);
        let hint = c.fix_hint.unwrap();
        assert!(!hint.contains("частн"), "{hint}");
        assert!(hint.contains("администратор"), "{hint}");
        // Профиль не определён — не «другой профиль».
        f.profile = ProfileFacts::Unavailable;
        assert_eq!(fw_check(&f).reason, "profile_unknown");
    }

    #[test]
    fn firewall_registry_rules_are_parsed_and_evaluated() {
        let exe = r"c:\program files\multistation\dpp.exe";
        let lan = r"v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Domain|Profile=Private|LPort=4061|RA4=LocalSubnet|RA6=LocalSubnet|App=C:\Program Files\MultiStation\dpp.exe|Name=MultiStation LAN TCP 4061|";
        let rule = parse_fw_rule(lan, Some(exe), false, OWN).expect("наше правило");
        assert_eq!(rule.protocol, Some(6));
        assert_eq!(rule.ports, Some(vec![(4061, 4061)]));
        assert_eq!(
            rule.profiles,
            Some(vec![Category::Domain, Category::Private])
        );
        assert_eq!(
            rule.remote,
            RemoteScope {
                lan: true,
                internet: false
            },
            "LocalSubnet — только своя сеть"
        );
        assert!(
            parse_fw_rule(lan, Some(r"c:\other\dpp.exe"), false, OWN).is_none(),
            "правило другой программы не касается узла"
        );
        assert!(parse_fw_rule(
            &lan.replace("Active=TRUE", "Active=FALSE"),
            Some(exe),
            false,
            OWN
        )
        .is_none());
        assert!(parse_fw_rule(&lan.replace("Dir=In", "Dir=Out"), Some(exe), false, OWN).is_none());
        assert!(parse_fw_rule(
            r"v2.33|Action=Allow|Active=TRUE|Dir=In|Svc=Dnscache|Name=x|",
            Some(exe),
            false,
            OWN
        )
        .is_none());
        let range = parse_fw_rule(r"v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=4000-4100|LPort=RPC|Name=ports|", None, false, OWN).unwrap();
        assert_eq!(range.ports, Some(vec![(4000, 4100)]));
        assert_eq!(range.remote, ANY_REMOTE, "без RA4/RA6 — любые адреса");
        let rpc_only = parse_fw_rule(
            r"v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=RPC|Name=rpc|",
            None,
            false,
            OWN,
        )
        .unwrap();

        let rules = vec![rule.clone(), rpc_only];
        let lan_v = |rules: &[FwRule], proto, port, cat| {
            fw_verdict(rules, proto, port, cat, Source::Lan, true)
        };
        assert_eq!(
            lan_v(&rules, 6, 4061, Category::Private),
            FwVerdict::Allowed
        );
        assert_eq!(
            lan_v(&rules, 6, 4062, Category::Private),
            FwVerdict::NoRule,
            "служебные слова портов не подходят"
        );
        assert_eq!(
            lan_v(&rules, 17, 4061, Category::Private),
            FwVerdict::NoRule
        );
        assert_eq!(
            lan_v(&rules, 6, 4061, Category::Public),
            FwVerdict::AllowedElsewhere
        );
        assert_eq!(
            lan_v(&[range], 6, 4061, Category::Public),
            FwVerdict::Allowed,
            "без Profile — все профили"
        );
        // Запрет для программы (Windows создаёт его при «Отмена» в окне брандмауэра) сильнее разрешения.
        let block_raw = r"v2.33|Action=Block|Active=TRUE|Dir=In|Protocol=6|Profile=Private|App=%TESTNETDIAG_ROOT%\dpp.exe|Name=dpp.exe|";
        assert!(
            parse_fw_rule(block_raw, Some(exe), false, OWN).is_none(),
            "переменная не задана — путь не наш"
        );
        std::env::set_var("TESTNETDIAG_ROOT", r"C:\Program Files\MultiStation");
        let block =
            parse_fw_rule(block_raw, Some(exe), false, OWN).expect("путь с переменной окружения");
        assert_eq!(
            lan_v(&[rule.clone(), block.clone()], 6, 4061, Category::Private),
            FwVerdict::Blocked
        );

        let mut f = base();
        f.firewall = fw(vec![rule.clone(), block]);
        let r = evaluate(&f);
        let c = get(&r, CHECK_FIREWALL_RULE);
        assert_eq!((c.status, c.reason), (Status::Warn, "blocked"));
        assert_eq!(r.network_condition, "restricted");
        f.firewall = fw(vec![]);
        let c = fw_check(&f);
        assert_eq!((c.status, c.reason), (Status::Warn, "no_rule"));
        assert!(c
            .fix_hint
            .as_deref()
            .unwrap_or_default()
            .contains("Помощь по локальной сети"));
        let mut profiles = [FwProfile::default(); 3];
        profiles[1].enabled = Some(false);
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![],
        };
        assert_eq!(fw_check(&f).reason, "firewall_off");
        f.firewall = fw(vec![rule]);
        let c = fw_check(&f);
        assert_eq!(c.reason, "allowed");
        assert!(
            c.detail.contains("UDP 43100"),
            "правила для обнаружения нет — сказано спокойно: {}",
            c.detail
        );
    }

    #[test]
    fn remote_addresses_of_rules() {
        let parse = |ra: &str| {
            parse_fw_rule(
                &format!("v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|{ra}|Name=x|"),
                None,
                false,
                OWN,
            )
            .unwrap()
            .remote
        };
        let lan_only = RemoteScope {
            lan: true,
            internet: false,
        };
        let specific = RemoteScope::default();
        assert_eq!(parse("RA4=LocalSubnet|RA6=LocalSubnet"), lan_only);
        assert_eq!(parse("RA42=IntrAnet"), lan_only);
        assert_eq!(
            parse("RA4=192.168.1.0/255.255.255.0"),
            lan_only,
            "частная подсеть с маской"
        );
        assert_eq!(
            parse("RA4=192.168.0.0/16"),
            lan_only,
            "частная подсеть с длиной префикса"
        );
        // Частная подсеть без адреса устройства (офисные администраторы из групповой политики) — не своя сеть.
        assert_eq!(parse("RA4=10.0.0.0/8"), specific);
        let no_own = parse_fw_rule(
            "v2.33|Action=Allow|Active=TRUE|Dir=In|RA4=192.168.1.0/255.255.255.0|Name=x|",
            None,
            true,
            &[],
        )
        .unwrap();
        assert_eq!(no_own.remote, specific);
        assert_eq!(parse("RA4=192.168.1.1-192.168.1.254"), lan_only);
        assert_eq!(
            parse("RA6=fd00::/8"),
            specific,
            "ULA-диапазон без адреса устройства"
        );
        let own6 = ["fd00::5".parse::<IpAddr>().unwrap()];
        let ula = parse_fw_rule(
            "v2.33|Action=Allow|Active=TRUE|Dir=In|RA6=fd00::/8|Name=x|",
            None,
            false,
            &own6,
        )
        .unwrap();
        assert_eq!(ula.remote, lan_only);
        assert_eq!(
            parse("RA4=192.168.1.7"),
            specific,
            "один адрес своей сети — не вся сеть"
        );
        assert_eq!(parse("RA4=203.0.113.5"), specific);
        assert_eq!(parse("RA4=DNS,DHCP"), specific);
        assert_eq!(
            parse("RA42=Internet"),
            RemoteScope {
                lan: false,
                internet: true
            }
        );
        assert_eq!(parse("RA4=*"), ANY_REMOTE);
        assert_eq!(parse("RA4=0.0.0.0-255.255.255.255"), ANY_REMOTE);
        assert_eq!(parse("RA4=LocalSubnet|RA42=Internet"), ANY_REMOTE);

        // Запрет для конкретного удалённого адреса — не полный запрет.
        let allow = rule(true, None);
        let block_one = FwRule {
            remote: specific,
            ..rule(false, None)
        };
        assert_eq!(
            fw_verdict(
                &[allow.clone(), block_one],
                6,
                4061,
                Category::Private,
                Source::Lan,
                true
            ),
            FwVerdict::Allowed
        );
        let block_lan = FwRule {
            remote: lan_only,
            ..rule(false, None)
        };
        assert_eq!(
            fw_verdict(
                &[allow.clone(), block_lan.clone()],
                6,
                4061,
                Category::Private,
                Source::Lan,
                true
            ),
            FwVerdict::Blocked
        );
        assert_eq!(
            fw_verdict(
                &[allow, block_lan],
                6,
                4061,
                Category::Private,
                Source::Internet,
                true
            ),
            FwVerdict::Allowed
        );
        // Разрешение нашей программе или порту только для отдельных адресов — не «разрешено».
        let allow_one = FwRule {
            remote: specific,
            targeted: true,
            ..rule(true, None)
        };
        assert_eq!(
            fw_verdict(
                std::slice::from_ref(&allow_one),
                6,
                4061,
                Category::Private,
                Source::Lan,
                true
            ),
            FwVerdict::Limited
        );
        let mut f = base();
        f.firewall = fw(vec![allow_one]);
        let c = fw_check(&f);
        assert_eq!((c.status, c.reason), (Status::Warn, "limited_rule"));
        // Общее правило «всё с адресов администраторов» (без программы и портов) к узлу отношения не имеет.
        let admins = parse_fw_rule("v2.33|Action=Allow|Active=TRUE|Dir=In|RA4=10.20.0.0/255.255.0.0|RA4=10.30.1.7|Name=admins|", None, true, OWN).unwrap();
        assert!(!admins.targeted);
        f.firewall = fw(vec![admins]);
        assert_eq!(fw_check(&f).reason, "no_rule");
    }

    /// «Доступ снаружи» включён, а правило только для своей сети — из интернета не пройдёт.
    #[test]
    fn local_only_rule_with_external_access_is_a_warning() {
        let mut f = base();
        let lan_rule = FwRule {
            remote: RemoteScope {
                lan: true,
                internet: false,
            },
            ..rule(true, Some(vec![Category::Private, Category::Domain]))
        };
        f.firewall = fw(vec![lan_rule.clone()]);
        assert_eq!(
            fw_check(&f).reason,
            "allowed",
            "без «Доступа снаружи» правила своей сети достаточно"
        );
        let setups: [fn(&mut Facts); 3] = [
            |f| {
                f.reach_enabled = true;
                f.upnp_state = "mapped".into();
            },
            |f| f.hub_enabled = true,
            |f| f.advertise_url = "http://203.0.113.7:4061".into(),
        ];
        for setup in setups {
            let mut f = f.clone();
            setup(&mut f);
            let r = evaluate(&f);
            let c = get(&r, CHECK_FIREWALL_RULE);
            assert_eq!((c.status, c.reason), (Status::Warn, "local_only_rule"));
            let hint = c.fix_hint.as_deref().unwrap();
            assert!(
                hint.contains("Доступ из интернета") && hint.contains("Помощь по локальной сети"),
                "{hint}"
            );
            assert_ne!(r.network_condition, "normal");
            // Внешнее правило (любые адреса, все профили) исправляет.
            let mut f = f.clone();
            f.firewall = fw(vec![lan_rule.clone(), rule(true, None)]);
            let r = evaluate(&f);
            assert_eq!(get(&r, CHECK_FIREWALL_RULE).reason, "allowed");
            assert_eq!(r.network_condition, "normal");
        }
    }

    #[test]
    fn block_all_default_action_and_group_policy() {
        let allow = rule(true, None);
        let mut f = base();
        // «Блокировать все входящие подключения» (DoNotAllowExceptions=1): разрешения не действуют.
        let mut profiles = [FwProfile::default(); 3];
        profiles[1].block_all = true;
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![allow.clone()],
        };
        let c = fw_check(&f);
        assert_eq!((c.status, c.reason), (Status::Warn, "block_all"));
        assert!(c.fix_hint.as_deref().unwrap().contains("Блокировать все"));
        profiles[1].block_all_by_policy = true;
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![allow.clone()],
        };
        assert!(fw_check(&f).fix_hint.unwrap().contains("администратор"));
        assert_eq!(evaluate(&f).network_condition, "restricted");

        // DefaultInboundAction=Allow: без правила подключения проходят, но запрет сильнее.
        let mut profiles = [FwProfile::default(); 3];
        profiles[1].default_allow = true;
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![],
        };
        let c = fw_check(&f);
        assert_eq!((c.status, c.reason), (Status::Ok, "default_allow"));
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![rule(false, None)],
        };
        assert_eq!(fw_check(&f).reason, "blocked");

        // Политика AllowLocalPolicyMerge=0: локальное разрешение не действует, правило политики — действует.
        let mut profiles = [FwProfile::default(); 3];
        profiles[1].local_rules_ignored = true;
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![allow.clone()],
        };
        let c = fw_check(&f);
        assert_eq!((c.status, c.reason), (Status::Warn, "local_rules_ignored"));
        assert!(c.fix_hint.unwrap().contains("администратор"));
        let policy_allow = FwRule {
            policy: true,
            ..allow.clone()
        };
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![policy_allow],
        };
        assert_eq!(fw_check(&f).reason, "allowed");
        // Локальный запрет при игнорируемых локальных правилах тоже не действует.
        let parsed = parse_fw_rule(
            r"v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=4061|Name=gpo|",
            None,
            true,
            OWN,
        )
        .unwrap();
        assert!(parsed.policy);
        f.firewall = FirewallFacts::Read {
            profiles,
            rules: vec![parsed, rule(false, None)],
        };
        assert_eq!(fw_check(&f).reason, "allowed");
    }

    /// Все тексты при разных фактах: без кодов HTTP, слов «ошибка»/«сбой», текста ОС, ключей и адресов.
    #[test]
    fn texts_are_calm_and_free_of_addresses_and_codes() {
        let mut scenarios = vec![base()];
        let mut f = base();
        f.listening = false;
        f.dual_stack = false;
        f.port_probe = PortProbe::NotRun;
        f.local_ip = None;
        f.lan_ip = None;
        f.advertise_url = "http://127.0.0.1:4061".into();
        f.profile = ProfileFacts::Unavailable;
        f.firewall = FirewallFacts::Unavailable;
        f.discovery_state = crate::discovery::STATE_BIND_FAILED;
        f.reach_enabled = true;
        f.upnp_state = "not_public".into();
        f.client_enabled = true;
        f.in_family = true;
        f.family = vec![FamilyDevice {
            reachable_now: Some(false),
            last_success_ago: None,
        }];
        f.contacts = 1;
        f.contacts_queued = 1;
        scenarios.push(f);
        let mut f = base();
        f.dual_stack = false;
        f.fallback_reason = Some("Access denied (os error 10013)".into());
        f.port_probe = PortProbe::NoAnswer;
        f.local_ip = None;
        f.profile = net(Category::Public);
        f.firewall = fw(vec![]);
        f.reach_enabled = true;
        f.upnp_state = "failed".into();
        f.in_family = true;
        f.family_unavailable = true;
        f.contacts_unavailable = true;
        scenarios.push(f);
        let mut f = base();
        f.reach_enabled = true;
        f.firewall = fw(vec![FwRule {
            remote: RemoteScope {
                lan: true,
                internet: false,
            },
            ..rule(true, None)
        }]);
        scenarios.push(f);
        for f in &scenarios {
            let text = serde_json::to_string(&evaluate(f)).unwrap();
            for bad in [
                "401",
                "403",
                "500",
                "error",
                "Error",
                "ошибк",
                "Ошибк",
                "сбой",
                "panic",
                "os error",
                "private_key",
                "token",
                "192.168",
                "127.0.0.1",
                "169.254",
            ] {
                assert!(!text.contains(bad), "«{bad}» в ответе: {text}");
            }
        }
    }

    #[test]
    fn family_probe_urls_are_http_only() {
        assert_eq!(
            health_url("http://192.168.1.9:4000/").as_deref(),
            Some("http://192.168.1.9:4000/api/peer/health")
        );
        assert_eq!(
            health_url(" https://node.example.org ").as_deref(),
            Some("https://node.example.org/api/peer/health")
        );
        assert_eq!(
            health_url("http://[fd00::5]:4000").as_deref(),
            Some("http://[fd00::5]:4000/api/peer/health")
        );
        for bad in [
            "file:///etc/passwd",
            "ftp://192.168.1.9:21",
            "javascript:alert(1)",
            "192.168.1.9:4000",
            "не адрес",
            "",
        ] {
            assert!(health_url(bad).is_none(), "{bad}");
        }
    }

    fn open_node(dir: &std::path::Path, port: u16) -> Arc<Node> {
        Node::open(crate::NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "diag".into(),
            local_port: 0,
            peer_port: port,
            advertise_url: Some(format!("http://192.168.1.5:{port}")),
        })
        .unwrap()
    }

    fn serve_peer(node: &Arc<Node>, listener: tokio::net::TcpListener) {
        let router = crate::api::peer_router(Arc::clone(node));
        tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });
    }

    /// Настоящие сокеты: слушатель peer-порта узла A (порт выдаёт ОС), узел B отвечает, у C порт закрыт, у D адреса
    /// нет, но была синхронизация 2 ч назад; E отвечает редиректом на «правильный» ответ (по редиректу не идём);
    /// у F адрес не http (не проверяется).
    #[tokio::test]
    async fn real_listener_port_probe_and_family_devices() {
        let bound = crate::server::bind_peer_listener(0).await.unwrap();
        let port = bound.listener.local_addr().unwrap().port();
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), port);

        // Слушатель занят, но узел о нём ещё не знает (record_peer_bind не вызывался) — честное «не запущен».
        let r = diagnose(&node).await;
        assert_eq!(get(&r, CHECK_PEER_LISTENER).reason, "not_listening");
        assert_eq!(get(&r, CHECK_PORT_LOCAL).reason, "not_checked");
        assert!(r.checked_at > 0);

        crate::server::record_peer_bind(&node, bound.dual_stack, bound.fallback_reason.as_deref());
        serve_peer(&node, bound.listener);

        let b_bound = crate::server::bind_peer_listener(0).await.unwrap();
        let b_port = b_bound.listener.local_addr().unwrap().port();
        let dir_b = tempfile::tempdir().unwrap();
        let node_b = open_node(dir_b.path(), b_port);
        serve_peer(&node_b, b_bound.listener);
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let redirect = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let e_port = redirect.local_addr().unwrap().port();
        let app = axum::Router::new()
            .route(
                "/api/peer/health",
                axum::routing::get(|| async { axum::response::Redirect::temporary("/real") }),
            )
            .route(
                "/real",
                axum::routing::get(|| async { Json(serde_json::json!({"device_id": "device-e"})) }),
            );
        tokio::spawn(async move {
            let _ = axum::serve(redirect, app).await;
        });

        crate::sync::create_network(&node, "Семья").unwrap();
        let net = node.network_id().unwrap();
        let b_id = node_b.identity().device_id;
        {
            let conn = node.db.lock().unwrap();
            let add = |id: &str, address: Option<String>| {
                conn.execute(
                    "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at)
                     VALUES(?1, ?2, ?1, 'pk', 'active', ?3, '2026-12-23T00:00:00Z')",
                    rusqlite::params![id, net, address],
                )
                .unwrap();
            };
            add(&b_id, Some(format!("http://127.0.0.1:{b_port}")));
            add("device-c", Some(format!("http://127.0.0.1:{closed}")));
            add("device-d", None);
            add("device-e", Some(format!("http://127.0.0.1:{e_port}")));
            add("device-f", Some(format!("ftp://127.0.0.1:{b_port}")));
            let two_hours_ago = (chrono::Utc::now() - chrono::Duration::hours(2)).to_rfc3339();
            conn.execute(
                "INSERT INTO peer_sync(peer_device_id, last_attempt_at, last_success_at, last_error) VALUES('device-d', ?1, ?1, NULL)",
                [two_hours_ago],
            )
            .unwrap();
        }

        let started = std::time::Instant::now();
        let r = diagnose(&node).await;
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "пробы идут параллельно и с пределом: {:?}",
            started.elapsed()
        );
        let listener = get(&r, CHECK_PEER_LISTENER);
        // На машине со сторонним брандмауэром (ESET и подобные) честный ответ — «внимание: проверить нельзя».
        if listener.reason == "third_party_firewall" {
            assert_eq!(listener.status, Status::Warn, "{listener:?}");
        } else if bound.dual_stack {
            assert_eq!(
                (listener.status, listener.reason),
                (Status::Ok, "dual_stack")
            );
        } else {
            assert!(listener.reason.starts_with("ipv4_only"), "{listener:?}");
        }
        let c = get(&r, CHECK_PORT_LOCAL);
        assert_eq!(
            (c.status, c.reason),
            (Status::Ok, "answers"),
            "на порту отвечает именно этот узел"
        );
        let c = get(&r, CHECK_FAMILY_DEVICES);
        assert_eq!(
            (c.status, c.reason),
            (Status::Ok, "some_reachable"),
            "{c:?}"
        );
        assert!(
            c.detail.contains("1 из 5"),
            "редирект и не-http адрес не считаются ответом: {}",
            c.detail
        );

        let text = serde_json::to_string(&r).unwrap();
        let identity = node.identity();
        for secret in [
            node.local_token.as_str(),
            identity.private_key_b64.as_str(),
            b_id.as_str(),
            "127.0.0.1",
            "192.168.1.5",
        ] {
            assert!(!text.contains(secret), "в ответе не должно быть «{secret}»");
        }
    }

    #[tokio::test]
    async fn diagnose_route_requires_local_token() {
        use tower::ServiceExt;
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path(), 4000);
        let router = crate::api::local_router(Arc::clone(&node));
        let request = |token: Option<&str>| {
            let mut b = axum::http::Request::builder().uri("/api/network/diagnose");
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
        let codes: Vec<&str> = v["checks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["code"].as_str().unwrap())
            .collect();
        assert_eq!(codes, ALL_CHECKS.to_vec());
        assert!(
            ["ok", "warn", "fail", "unknown"].contains(&v["condition"].as_str().unwrap()),
            "{v}"
        );
        for c in v["checks"].as_array().unwrap() {
            assert!(
                ["ok", "warn", "fail", "unknown"].contains(&c["status"].as_str().unwrap()),
                "{c}"
            );
            assert!(
                c["title"].is_string() && c["detail"].is_string() && c.get("fix_hint").is_some(),
                "{c}"
            );
        }
        if !cfg!(windows) {
            assert_eq!(v["checks"][3]["status"], "unknown");
            assert_eq!(v["checks"][4]["status"], "unknown");
        }
        assert!(!String::from_utf8_lossy(&body).contains(&node.local_token));
    }

    #[test]
    fn ago_is_human() {
        assert_eq!(ago(5), "только что");
        assert_eq!(ago(600), "10 мин назад");
        assert_eq!(ago(3 * 3600), "3 ч назад");
        assert_eq!(ago(5 * 86400), "5 дн. назад");
    }

    #[test]
    fn third_party_firewall_is_named_and_peer_listener_is_not_ok() {
        let mut f = base();
        f.third_party_firewall = vec!["ESET Security".to_string()];
        let r = evaluate(&f);
        let c = get(&r, CHECK_PEER_LISTENER);
        assert_eq!((c.status, c.reason), (Status::Warn, "third_party_firewall"));
        assert!(c.detail.contains("ESET Security"), "{}", c.detail);
        assert!(c.fix_hint.is_some(), "подсказка, что делать");
        // Слушателя нет — причина по-прежнему «не запущен», а не про сторонний брандмауэр.
        f.listening = false;
        let r = evaluate(&f);
        assert_eq!(get(&r, CHECK_PEER_LISTENER).reason, "not_listening");
    }

    #[test]
    fn explicit_check_is_asked_for_with_fresh_flag() {
        let q = |v: Option<&str>| DiagnoseQuery {
            fresh: v.map(str::to_string),
        };
        assert!(query_fresh(&q(Some("1"))));
        assert!(query_fresh(&q(Some(" true "))));
        assert!(!query_fresh(&q(Some("0"))));
        assert!(!query_fresh(&q(Some(""))));
        assert!(!query_fresh(&q(None)));
        assert!(
            !query_fresh(&DiagnoseQuery::default()),
            "старый интерфейс без параметра"
        );
    }
}
