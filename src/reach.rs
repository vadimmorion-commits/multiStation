//! Достижимость узла снаружи: ступень 1 «лесенки связи» (docs/plans/work-split-2026-12-21.md).
//!
//! Чем меньше внешнего, тем лучше: узел сам выясняет, по каким адресам до него можно достучаться
//! без чьих-либо серверов: глобальный IPv6 и автоматический проброс порта на роутере (UPnP IGD).
//! Всё выключено по умолчанию: открытие порта на роутере владелец включает сам (`reach_enabled`).
//! Peer-порт и без этого защищён подписями и чёрным списком «стуков».

use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::db::Node;
use crate::error::AppResult;

const ENABLED_SETTING: &str = "reach_enabled";
const LEASE_SECS: u32 = 3600;
const SSDP_ADDR: &str = "239.255.255.250:1900";
const SSDP_TARGET: &str = "urn:schemas-upnp-org:device:InternetGatewayDevice:1";

#[derive(Default)]
pub struct ReachState {
    inner: Mutex<Inner>,
    /// Адрес в сети, на который автоадрес не перешёл, потому что он публичный (решение за владельцем): запись в
    /// журнал — один раз на адрес, а не каждые 30 с.
    advertise_held: Mutex<Option<IpAddr>>,
}

#[derive(Default, Clone)]
struct Inner {
    checked_at: i64,
    ipv6: Vec<String>,
    upnp: UpnpState,
}

#[derive(Default, Clone)]
enum UpnpState {
    #[default]
    Unknown,
    NoGateway,
    Failed(String),
    /// Внешний адрес роутера не публичный (CGNAT/двойной NAT): проброс бесполезен.
    NotPublic(String),
    Mapped {
        external_ip: String,
        external_port: u16,
    },
}

pub fn enabled(node: &Node) -> bool {
    matches!(node.get_setting(ENABLED_SETTING), Ok(Some(v)) if v == "1")
}

/// Дополнительные адреса для контактов и семьи (после основного `advertise_url`).
pub fn extra_addresses(node: &Node) -> Vec<String> {
    if !enabled(node) {
        return Vec::new();
    }
    let st = node.reach.inner.lock().expect("reach lock").clone();
    let mut out = Vec::new();
    if let UpnpState::Mapped {
        external_ip,
        external_port,
    } = &st.upnp
    {
        out.push(format!("http://{external_ip}:{external_port}"));
    }
    if node
        .peer_dual_stack
        .load(std::sync::atomic::Ordering::Relaxed)
    {
        for ip in &st.ipv6 {
            out.push(format!("http://[{ip}]:{}", node.peer_port));
        }
    }
    out
}

pub fn status(node: &Node) -> Value {
    let on = enabled(node);
    let st = node.reach.inner.lock().expect("reach lock").clone();
    let (state, detail) = match &st.upnp {
        UpnpState::Unknown => ("unknown", String::new()),
        UpnpState::NoGateway => ("no_gateway", "Роутер не отвечает на UPnP (выключен или не поддерживается)".to_string()),
        UpnpState::Failed(e) => ("failed", e.clone()),
        UpnpState::NotPublic(ip) => (
            "not_public",
            format!("Внешний адрес роутера {ip} не публичный (оператор за общим NAT): прямой доступ невозможен, нужна следующая ступень"),
        ),
        UpnpState::Mapped { .. } => ("mapped", String::new()),
    };
    // IPv6-адреса показываются только когда peer-порт действительно слушает IPv6 (dual-stack `[::]`).
    let dual_stack = node
        .peer_dual_stack
        .load(std::sync::atomic::Ordering::Relaxed);
    let ipv6: Vec<String> = if dual_stack {
        st.ipv6.clone()
    } else {
        Vec::new()
    };
    json!({
        "enabled": on,
        "dual_stack": dual_stack,
        "checked_at": st.checked_at,
        "ipv6": ipv6,
        "upnp": {
            "state": state,
            "detail": detail,
            "external": match &st.upnp {
                UpnpState::Mapped { external_ip, external_port } => json!(format!("{external_ip}:{external_port}")),
                _ => Value::Null,
            },
        },
        "addresses": extra_addresses(node),
        "lan": node.advertise_url(),
    })
}

pub async fn set_enabled(node: &Arc<Node>, on: bool) -> AppResult<Value> {
    node.set_setting(ENABLED_SETTING, if on { "1" } else { "0" })?;
    if on {
        refresh(node).await;
    } else {
        remove_mapping(node).await;
        *node.reach.inner.lock().expect("reach lock") = Inner::default();
    }
    Ok(status(node))
}

/// Фоновая проверка: раз в полчаса продлевает аренду порта и обновляет адреса.
pub async fn maintenance(node: &Arc<Node>) {
    if !enabled(node) {
        return;
    }
    let due = {
        let st = node.reach.inner.lock().expect("reach lock");
        crate::crypto::now_unix() - st.checked_at >= 1800
    };
    if due {
        refresh(node).await;
    }
}

pub async fn refresh(node: &Arc<Node>) {
    let ipv6 = global_ipv6();
    let upnp = match map_port(node).await {
        Ok(s) => s,
        Err(e) => UpnpState::Failed(e),
    };
    let mut st = node.reach.inner.lock().expect("reach lock");
    st.ipv6 = ipv6;
    st.upnp = upnp;
    st.checked_at = crate::crypto::now_unix();
}

// ---------- Объявленный адрес при смене сети ----------

/// Как часто узел проверяет, не сменилась ли сеть (секунды; не чаще раза в 30 с).
pub const ADVERTISE_REFRESH_SECS: u64 = 30;

/// Адрес этого компьютера в своей сети — по маршруту к роутеру, как при запуске узла (`server::detect_lan_ip`;
/// пакеты не отправляются). `None` — сети нет (остался только сам компьютер).
pub fn current_lan_ip() -> Option<IpAddr> {
    crate::server::detect_lan_ip()
        .parse::<IpAddr>()
        .ok()
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

/// Назначен ли адрес какому-либо интерфейсу этого компьютера: к адресу, которого на машине нет, сокет не привязать
/// (`EADDRNOTAVAIL`). Пакеты не отправляются; новых зависимостей не нужно.
pub fn ip_assigned_locally(ip: IpAddr) -> bool {
    std::net::UdpSocket::bind(SocketAddr::new(ip, 0)).is_ok()
}

/// Что делать с автоматически определённым адресом при очередной проверке сети ([`next_advertise`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdvertiseStep {
    /// Без изменений: та же сеть или сети нет.
    Same,
    /// Маршрут ушёл на другой адаптер (VPN, второй адаптер), но прежний адрес по-прежнему назначен этому компьютеру:
    /// по нему семья и достучится, менять не нужно.
    KeepAssigned,
    /// Новый адрес публичный, а прежний — нет: без решения владельца узел на публичный адрес сам не переходит.
    HoldPublic,
    /// Перейти на новый адрес.
    Change(String),
}

/// Решение о смене автоматически определённого адреса (чистая функция). `current` — объявленный сейчас адрес,
/// `detected` — адрес в сети по маршруту к роутеру, `still_assigned` — назначен ли адрес интерфейсу этого компьютера
/// ([`ip_assigned_locally`]). Новый адрес — `<схема>://<detected>:<peer_port>` (IPv6 в скобках, `https` сохраняется).
/// Прежний адрес loopback (узел запускался без сети) считается ушедшим всегда.
pub fn next_advertise(
    current: &str,
    detected: Option<IpAddr>,
    peer_port: u16,
    still_assigned: &dyn Fn(IpAddr) -> bool,
) -> AdvertiseStep {
    let Some(ip) = detected else {
        return AdvertiseStep::Same;
    };
    let scheme = current
        .split_once("://")
        .map(|(s, _)| s)
        .filter(|s| *s == "https")
        .unwrap_or("http");
    let host = match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    let new = format!("{scheme}://{host}:{peer_port}");
    if new == current {
        return AdvertiseStep::Same;
    }
    if let Some(old) = url_host_ip(current).map(|ip| ip.to_canonical()) {
        if !old.is_loopback()
            && !old.is_unspecified()
            && old != ip.to_canonical()
            && still_assigned(old)
        {
            return AdvertiseStep::KeepAssigned;
        }
    }
    if advertised_publicly(&new) && !advertised_publicly(current) {
        return AdvertiseStep::HoldPublic;
    }
    AdvertiseStep::Change(new)
}

/// IP-адрес из `http://host:port` (IPv6 — в скобках, зона `%25eth0`/`%eth0` отбрасывается); имя — `None`.
pub fn url_host_ip(address: &str) -> Option<IpAddr> {
    let address = without_ipv6_zone(address);
    let rest = address.split("://").nth(1).unwrap_or(&address);
    let authority = rest.split('/').next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority
            .rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(authority),
    };
    host.trim().parse().ok()
}

/// Убирает зону IPv6 (`[fe80::1%25eth0]`, `[fe80::1%eth0]`) из адреса: `url` и `IpAddr` её не разбирают, а для вида
/// адреса и сравнения она не важна.
pub fn without_ipv6_zone(address: &str) -> std::borrow::Cow<'_, str> {
    if let (Some(open), Some(pct)) = (address.find('['), address.find('%')) {
        if let Some(close) = address[open..].find(']').map(|i| i + open) {
            if open < pct && pct < close {
                return std::borrow::Cow::Owned(format!(
                    "{}{}",
                    &address[..pct],
                    &address[close..]
                ));
            }
        }
    }
    std::borrow::Cow::Borrowed(address)
}

/// Обновляет объявленный адрес после смены сети, если он определён узлом сам (`Node::advertise_auto`); адрес,
/// заданный владельцем, не трогается никогда. Решение — [`next_advertise`] с настоящей проверкой адресов
/// интерфейсов ([`ip_assigned_locally`]). Возвращает новый адрес, если он сменился.
pub fn refresh_advertise_to(node: &Node, lan_ip: Option<IpAddr>) -> Option<String> {
    refresh_advertise_with(node, lan_ip, &ip_assigned_locally)
}

/// [`refresh_advertise_to`] с подменяемой проверкой «адрес ещё назначен этому компьютеру» (для тестов).
/// Без сети (`None`) остаётся прежний адрес: до узла всё равно никто не достучится, а при возвращении в ту же сеть
/// адрес не «мигает». Прежний адрес ещё на машине (VPN, второй адаптер) — тоже остаётся. На публичный адрес с
/// частного узел сам не переходит (запись в журнал «network» без адреса, один раз). При смене своя строка в `devices`
/// всегда приводится к новому адресу (даже если там был устаревший чужой): семья узнаёт его при ближайшей
/// синхронизации — из `listen_url` запроса и из списка `peers` ответа. Синхронная функция: замок базы берётся и
/// отпускается здесь же.
pub fn refresh_advertise_with(
    node: &Node,
    lan_ip: Option<IpAddr>,
    still_assigned: &dyn Fn(IpAddr) -> bool,
) -> Option<String> {
    if !node
        .advertise_auto
        .load(std::sync::atomic::Ordering::Relaxed)
    {
        return None;
    }
    match next_advertise(
        &node.advertise_url(),
        lan_ip,
        node.peer_port,
        still_assigned,
    ) {
        AdvertiseStep::Same | AdvertiseStep::KeepAssigned => {
            // Сеть вернулась: следующий переход на публичный адрес снова попадёт в журнал.
            if lan_ip.is_some() {
                *node.reach.advertise_held.lock().expect("reach lock") = None;
            }
            None
        }
        AdvertiseStep::HoldPublic => {
            let first = node
                .reach
                .advertise_held
                .lock()
                .expect("reach lock")
                .replace(lan_ip?)
                != lan_ip;
            if first {
                crate::applog::important(
                    node,
                    "warn",
                    "network",
                    "Сеть сменилась на публичный адрес: узел оставил прежний адрес",
                    "Публичный адрес открывает узел интернету — задайте его вручную (--advertise-url) или включите «Доступ снаружи».",
                );
            }
            None
        }
        AdvertiseStep::Change(new) => {
            node.set_advertise_url(new.clone());
            *node.reach.advertise_held.lock().expect("reach lock") = None;
            let me = node.identity().device_id;
            if let Ok(conn) = node.db.lock() {
                let _ = conn.execute(
                    "UPDATE devices SET address=?2 WHERE device_id=?1 AND COALESCE(address, '')<>?2",
                    rusqlite::params![me, new],
                );
            }
            crate::applog::temp(node, "network", "Сеть сменилась: адрес узла обновлён", "");
            Some(new)
        }
    }
}

/// Фоновая проверка смены сети: раз в `every` спрашивает `detect` и пересчитывает автоматически определённый адрес
/// ([`refresh_advertise_to`]); после смены адреса при включённом «Доступе снаружи» заново пробрасывает порт на роутере
/// ([`refresh`]: UPnP для нового адреса в сети). Первая проверка — через `every` после запуска (при запуске адрес только
/// что определён). Задача держит только слабую ссылку на узел: закрытый узел её завершает; `RunningNode::abort`
/// снимает её сразу. Замок базы во время ожидания не держится.
pub fn spawn_advertise_refresh<F>(
    node: &Arc<Node>,
    every: Duration,
    detect: F,
) -> tokio::task::JoinHandle<()>
where
    F: Fn() -> Option<IpAddr> + Send + 'static,
{
    spawn_advertise_refresh_with(
        node,
        every,
        detect,
        ip_assigned_locally,
        |node: Arc<Node>| async move { refresh(&node).await },
    )
}

/// [`spawn_advertise_refresh`] с подменяемыми проверкой адресов интерфейсов и действием после смены (для тестов:
/// без настоящего UPnP на роутере разработчика).
fn spawn_advertise_refresh_with<F, A, C, Fut>(
    node: &Arc<Node>,
    every: Duration,
    detect: F,
    still_assigned: A,
    on_change: C,
) -> tokio::task::JoinHandle<()>
where
    F: Fn() -> Option<IpAddr> + Send + 'static,
    A: Fn(IpAddr) -> bool + Send + 'static,
    C: Fn(Arc<Node>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let weak = Arc::downgrade(node);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tick.tick().await;
        loop {
            tick.tick().await;
            let Some(node) = weak.upgrade() else { return };
            if !node
                .advertise_auto
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                continue;
            }
            // Замки базы и состояния берутся и отпускаются внутри синхронных функций — до `await`.
            let changed = refresh_advertise_with(&node, detect(), &still_assigned).is_some();
            if changed && enabled(&node) {
                on_change(Arc::clone(&node)).await;
            }
        }
    })
}

// ---------- IPv6 ----------

/// Глобальный адрес IPv6 этого компьютера (если есть). Пакеты не отправляются: UDP `connect` только выбирает маршрут.
pub fn global_ipv6() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(sock) = std::net::UdpSocket::bind("[::]:0") {
        if sock.connect("[2001:4860:4860::8888]:80").is_ok() {
            if let Ok(SocketAddr::V6(a)) = sock.local_addr() {
                if is_global_v6(a.ip()) {
                    out.push(a.ip().to_string());
                }
            }
        }
    }
    out
}

/// Глобальный одноадресный адрес 2000::/3, но не Yggdrasil (0200::/7 — другая ступень).
pub fn is_global_v6(ip: &Ipv6Addr) -> bool {
    ip.segments()[0] & 0xe000 == 0x2000
}

/// Адрес Yggdrasil (0200::/7).
pub fn is_ygg_v6(ip: &Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xfe00) == 0x0200
}

/// Адрес Yggdrasil этого компьютера, если демон Yggdrasil запущен: маршрут к 0200::/7 идёт через его интерфейс, и ОС
/// выбирает источником его адрес. Пакеты не отправляются: UDP `connect` только выбирает маршрут.
pub fn yggdrasil_address() -> Option<Ipv6Addr> {
    let sock = std::net::UdpSocket::bind("[::]:0").ok()?;
    sock.connect("[200::1]:9").ok()?;
    match sock.local_addr().ok()? {
        SocketAddr::V6(a) if is_ygg_v6(a.ip()) => Some(*a.ip()),
        _ => None,
    }
}

/// IPv4 своей сети: частный (RFC 1918), loopback, link-local, CGNAT 100.64.0.0/10, `0.0.0.0`.
fn is_local_v4(ip: &std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || (o[0] == 100 && (o[1] & 0xc0) == 64)
}

/// Публичный ли IPv4: не своей сети ([`is_local_v4`]) и не зарезервированный — `0.0.0.0/8`, `192.0.0.0/24` (служебные,
/// в том числе CLAT 464XLAT `192.0.0.4`), `198.18.0.0/15` (испытательные), `224.0.0.0/4` (групповые),
/// `240.0.0.0/4` (резерв и широковещательный). Документационные сети (`192.0.2.0/24`, `198.51.100.0/24`,
/// `203.0.113.0/24`) считаются публичными: в настоящей сети их не бывает, а тесты изображают ими интернет.
pub fn is_public_v4(ip: &std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    let reserved = o[0] == 0
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] & 0xfe) == 18)
        || o[0] >= 224;
    !(is_local_v4(ip) || reserved)
}

/// Источник из своей сети, которому peer-порт отвечает всегда: loopback, частные IPv4 (RFC 1918), link-local,
/// CGNAT 100.64.0.0/10, IPv6 loopback, link-local `fe80::/10`, ULA `fc00::/7`; IPv4 из dual-stack сокета
/// (`::ffff:a.b.c.d`) оценивается как IPv4. Остальное (глобальные и зарезервированные IPv4, IPv6) — «снаружи».
pub fn is_local_source(ip: &IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => is_local_v4(&v4),
        IpAddr::V6(v6) => {
            let s0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || (s0 & 0xffc0) == 0xfe80
                || (s0 & 0xfe00) == 0xfc00
        }
    }
}

/// Принимает ли узел запросы peer API из интернета: владелец включил «Доступ снаружи» (`reach_enabled`),
/// узел — посредник семьи или контактов (`tunnel_hub`, `tunnel_hub_contacts`) либо владелец сам задал публичный
/// адрес ([`owner_advertised_publicly`]: `--advertise-url` с публичным IP или доменом — VPS, ручной проброс,
/// Yggdrasil). Публичный адрес, который узел определил сам (`advertise_auto`), интернет не открывает. Читается при
/// каждом запросе извне, поэтому переключение действует сразу.
pub fn external_allowed(node: &Node) -> bool {
    enabled(node)
        || owner_advertised_publicly(
            &node.advertise_url(),
            node.advertise_auto
                .load(std::sync::atomic::Ordering::Relaxed),
        )
        || crate::tunnel::hub_enabled(node)
        || crate::tunnel::hub_contacts_enabled(node)
}

/// Публичный адрес задан владельцем (не определён узлом сам): только такой открывает приём из интернета.
pub fn owner_advertised_publicly(advertise_url: &str, advertise_auto: bool) -> bool {
    !advertise_auto && advertised_publicly(advertise_url)
}

/// Суффиксы имён своей сети (mDNS, роутеры, RFC 8375 `home.arpa`, ICANN `internal`): такие имена из интернета не
/// разрешаются, поэтому интернет они не открывают.
const LOCAL_NAME_SUFFIXES: [&str; 7] = [
    "local",
    "lan",
    "home.arpa",
    "home",
    "internal",
    "localdomain",
    "localhost",
];

/// Объявленный адрес узла публичный: публичный IP или публичное доменное имя. Не публичны loopback, частные,
/// link-local, ULA и имена своей сети: без точки (`mypc`) или с локальным суффиксом (`mypc.lan`, `nas.local`,
/// `router.home.arpa`; регистр не важен).
pub fn advertised_publicly(advertise_url: &str) -> bool {
    let advertise_url = without_ipv6_zone(advertise_url);
    let rest = advertise_url.split("://").nth(1).unwrap_or(&advertise_url);
    let authority = rest.split('/').next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority
            .rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(authority),
    };
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip.to_canonical() {
            IpAddr::V4(v4) => is_public_v4(&v4),
            IpAddr::V6(v6) => !is_local_source(&IpAddr::V6(v6)) && !v6.is_multicast(),
        };
    }
    let local_name = !host.contains('.')
        || LOCAL_NAME_SUFFIXES
            .iter()
            .any(|s| host == *s || host.ends_with(&format!(".{s}")));
    !local_name
}

// ---------- UPnP IGD ----------

async fn map_port(node: &Arc<Node>) -> Result<UpnpState, String> {
    let lan_ip = crate::server::detect_lan_ip();
    if lan_ip == "127.0.0.1" {
        return Ok(UpnpState::NoGateway);
    }
    let Some(location) = discover_igd().await else {
        return Ok(UpnpState::NoGateway);
    };
    map_at(node, &location, &lan_ip).await
}

/// Проброс порта через роутер с известным адресом описания (для проверки без настоящего роутера).
pub async fn apply_gateway(node: &Arc<Node>, location: &str, lan_ip: &str) {
    let upnp = map_at(node, location, lan_ip)
        .await
        .unwrap_or_else(UpnpState::Failed);
    let mut st = node.reach.inner.lock().expect("reach lock");
    st.upnp = upnp;
    st.checked_at = crate::crypto::now_unix();
}

async fn map_at(node: &Arc<Node>, location: &str, lan_ip: &str) -> Result<UpnpState, String> {
    let location = location.to_string();
    let desc = node
        .http
        .get(&location)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| format!("описание роутера не получено: {e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let (control_url, service) =
        find_control(&desc, &location).ok_or("в описании роутера нет службы WANIPConnection")?;
    let ext = soap(node, &control_url, &service, "GetExternalIPAddress", "").await?;
    let external_ip =
        parse_tag(&ext, "NewExternalIPAddress").ok_or("роутер не вернул внешний адрес")?;
    match external_ip.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) if is_public_v4(&v4) => {}
        _ => return Ok(UpnpState::NotPublic(external_ip)),
    }
    let internal = node.peer_port;
    let mut last_err = String::new();
    for port in candidate_ports(internal) {
        let args = add_mapping_args(port, internal, lan_ip);
        match soap(node, &control_url, &service, "AddPortMapping", &args).await {
            Ok(_) => {
                return Ok(UpnpState::Mapped {
                    external_ip,
                    external_port: port,
                })
            }
            Err(e) => last_err = e,
        }
    }
    Err(format!("роутер не принял проброс порта: {last_err}"))
}

async fn remove_mapping(node: &Arc<Node>) {
    let port = match node.reach.inner.lock().expect("reach lock").upnp.clone() {
        UpnpState::Mapped { external_port, .. } => external_port,
        _ => return,
    };
    let Some(location) = discover_igd().await else {
        return;
    };
    let Ok(resp) = node
        .http
        .get(&location)
        .timeout(Duration::from_secs(5))
        .send()
        .await
    else {
        return;
    };
    let Ok(desc) = resp.text().await else { return };
    if let Some((control_url, service)) = find_control(&desc, &location) {
        let args = format!(
            "<NewRemoteHost></NewRemoteHost><NewExternalPort>{port}</NewExternalPort><NewProtocol>TCP</NewProtocol>"
        );
        let _ = soap(node, &control_url, &service, "DeletePortMapping", &args).await;
    }
}

/// Сначала тот же порт, затем несколько случайных из высокого диапазона.
fn candidate_ports(internal: u16) -> Vec<u16> {
    let mut v = vec![internal];
    let seed = uuid::Uuid::new_v4().as_u128();
    for i in 0..3u128 {
        v.push(40000 + ((seed >> (i * 16)) % 20000) as u16);
    }
    v
}

fn add_mapping_args(external: u16, internal: u16, lan_ip: &str) -> String {
    format!(
        "<NewRemoteHost></NewRemoteHost><NewExternalPort>{external}</NewExternalPort><NewProtocol>TCP</NewProtocol>\
         <NewInternalPort>{internal}</NewInternalPort><NewInternalClient>{lan_ip}</NewInternalClient>\
         <NewEnabled>1</NewEnabled><NewPortMappingDescription>MultiStation</NewPortMappingDescription>\
         <NewLeaseDuration>{LEASE_SECS}</NewLeaseDuration>"
    )
}

async fn discover_igd() -> Option<String> {
    let sock = tokio::net::UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let req = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {SSDP_ADDR}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {SSDP_TARGET}\r\n\r\n"
    );
    sock.send_to(req.as_bytes(), SSDP_ADDR).await.ok()?;
    let mut buf = [0u8; 2048];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let left = deadline.checked_duration_since(tokio::time::Instant::now())?;
        let (n, _) = tokio::time::timeout(left, sock.recv_from(&mut buf))
            .await
            .ok()?
            .ok()?;
        if let Some(loc) = parse_ssdp_location(&String::from_utf8_lossy(&buf[..n])) {
            return Some(loc);
        }
    }
}

async fn soap(
    node: &Arc<Node>,
    control_url: &str,
    service: &str,
    action: &str,
    args: &str,
) -> Result<String, String> {
    let body = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{action} xmlns:u=\"{service}\">{args}</u:{action}></s:Body></s:Envelope>"
    );
    let resp = node
        .http
        .post(control_url)
        .timeout(Duration::from_secs(6))
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPAction", format!("\"{service}#{action}\""))
        .body(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let ok = resp.status().is_success();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if ok {
        Ok(text)
    } else {
        Err(parse_tag(&text, "errorDescription")
            .unwrap_or_else(|| format!("{action}: отказ роутера")))
    }
}

// ---------- Разбор XML без сторонних библиотек ----------

pub fn parse_ssdp_location(resp: &str) -> Option<String> {
    resp.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("location")
            .then(|| v.trim().to_string())
    })
}

pub fn parse_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{tag}>"))? + start;
    Some(xml[start..end].trim().to_string())
}

/// Адрес управления службой подключения к интернету: (полный URL, тип службы).
pub fn find_control(desc: &str, location: &str) -> Option<(String, String)> {
    let base = url_origin(location)?;
    let mut rest = desc;
    while let Some(pos) = rest.find("<service>") {
        let block_end = rest[pos..].find("</service>")? + pos;
        let block = &rest[pos..block_end];
        if let (Some(kind), Some(ctrl)) = (
            parse_tag(block, "serviceType"),
            parse_tag(block, "controlURL"),
        ) {
            if kind.contains("WANIPConnection") || kind.contains("WANPPPConnection") {
                let url = if ctrl.starts_with("http") {
                    ctrl
                } else if ctrl.starts_with('/') {
                    format!("{base}{ctrl}")
                } else {
                    format!("{base}/{ctrl}")
                };
                return Some((url, kind));
            }
        }
        rest = &rest[block_end + "</service>".len()..];
    }
    None
}

fn url_origin(url: &str) -> Option<String> {
    let after = url.find("://")? + 3;
    let end = url[after..]
        .find('/')
        .map(|i| i + after)
        .unwrap_or(url.len());
    Some(url[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssdp_location_is_found_case_insensitively() {
        let r = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=120\r\nLocation: http://192.168.1.1:5000/rootDesc.xml\r\nST: x\r\n\r\n";
        assert_eq!(
            parse_ssdp_location(r).as_deref(),
            Some("http://192.168.1.1:5000/rootDesc.xml")
        );
        assert_eq!(parse_ssdp_location("HTTP/1.1 200 OK\r\n\r\n"), None);
    }

    #[test]
    fn control_url_is_resolved_for_wan_ip_service() {
        let desc = "<root><device><serviceList>\
            <service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3f</controlURL></service>\
            <service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/IPConn</controlURL></service>\
            </serviceList></device></root>";
        let (url, kind) = find_control(desc, "http://192.168.1.1:5000/rootDesc.xml").unwrap();
        assert_eq!(url, "http://192.168.1.1:5000/ctl/IPConn");
        assert!(kind.ends_with("WANIPConnection:1"));
        assert!(find_control("<root></root>", "http://x/").is_none());
    }

    #[test]
    fn public_address_checks() {
        assert!(is_public_v4(&"8.8.8.8".parse().unwrap()));
        assert!(!is_public_v4(&"192.168.0.5".parse().unwrap()));
        assert!(!is_public_v4(&"100.64.3.1".parse().unwrap()), "CGNAT");
        assert!(is_public_v4(&"100.128.0.1".parse().unwrap()));
        for reserved in [
            "0.1.2.3",
            "192.0.0.4",
            "192.0.0.170",
            "198.18.0.1",
            "198.19.255.1",
            "224.0.0.251",
            "239.255.255.250",
            "240.0.0.1",
            "255.255.255.255",
        ] {
            assert!(
                !is_public_v4(&reserved.parse().unwrap()),
                "{reserved} — зарезервированный, не публичный"
            );
        }
        for public in [
            "192.0.1.1",
            "192.0.2.1",
            "198.17.0.1",
            "198.20.0.1",
            "223.255.255.1",
            "203.0.113.7",
        ] {
            assert!(is_public_v4(&public.parse().unwrap()), "{public}");
        }
        assert!(
            !advertised_publicly("http://192.0.0.4:4000"),
            "CLAT 464XLAT — не публичный"
        );
        assert!(!advertised_publicly("http://198.18.0.5:4000"));
        assert!(!advertised_publicly("http://240.0.0.1:4000"));
        assert!(
            !advertised_publicly("http://[ff02::1]:4000"),
            "групповой IPv6"
        );
        assert!(is_ygg_v6(&"200::1".parse().unwrap()) && is_ygg_v6(&"3ff:1::1".parse().unwrap()));
        assert!(!is_ygg_v6(&"2001:db8::1".parse().unwrap()));
        assert!(is_global_v6(&"2a00:1450::1".parse().unwrap()));
        assert!(!is_global_v6(&"fe80::1".parse().unwrap()));
        assert!(!is_global_v6(&"fd00::1".parse().unwrap()));
        assert!(
            !is_global_v6(&"200::1".parse().unwrap()),
            "Yggdrasil — отдельная ступень"
        );
    }

    #[test]
    fn local_sources_are_lan_link_local_ula_and_mapped_lan() {
        for s in [
            "127.0.0.1",
            "::1",
            "10.1.2.3",
            "172.16.0.9",
            "192.168.1.5",
            "169.254.3.4",
            "100.64.1.1",
            "fe80::1",
            "fd12:3456::7",
            "fc00::1",
            "::ffff:192.168.1.5",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_local_source(&s.parse().unwrap()), "{s} — своя сеть");
        }
        for s in [
            "8.8.8.8",
            "2001:db8::1",
            "2a00:1450::1",
            "::ffff:8.8.8.8",
            "200::1",
            "64:ff9b::808:808",
            "192.0.0.4",
            "198.18.0.1",
            "240.0.0.1",
        ] {
            assert!(!is_local_source(&s.parse().unwrap()), "{s} — снаружи");
        }
    }

    #[test]
    fn ipv6_is_reported_only_with_dual_stack() {
        let dir = tempfile::tempdir().unwrap();
        let node = Node::open(crate::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "reach".into(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: Some("http://192.168.1.5:4000".into()),
        })
        .unwrap();
        node.set_setting(ENABLED_SETTING, "1").unwrap();
        node.reach.inner.lock().unwrap().ipv6 = vec!["2001:db8::5".into()];
        let st = status(&node);
        assert_eq!(st["dual_stack"], json!(false));
        assert_eq!(st["ipv6"], json!([]), "без dual-stack IPv6 не обещается");
        assert!(extra_addresses(&node).is_empty());
        node.peer_dual_stack
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let st = status(&node);
        assert_eq!(st["dual_stack"], json!(true));
        assert_eq!(st["ipv6"], json!(["2001:db8::5"]));
        assert_eq!(
            extra_addresses(&node),
            vec!["http://[2001:db8::5]:4000".to_string()]
        );
    }

    #[test]
    fn advertised_public_address_detection() {
        assert!(!advertised_publicly("http://192.168.1.5:4000"));
        assert!(!advertised_publicly("http://127.0.0.1:4000"));
        assert!(!advertised_publicly("http://[fd00::5]:4000"));
        assert!(!advertised_publicly("http://my-pc.local:4000"));
        assert!(!advertised_publicly(""));
        assert!(advertised_publicly("http://203.0.113.7:4100"));
        assert!(advertised_publicly("https://node.example.org"));
        assert!(advertised_publicly("http://[2001:db8::5]:4000"));
        assert!(
            advertised_publicly("http://[200:dead::1]:4000"),
            "Yggdrasil объявлен владельцем"
        );
        // Имена своей сети интернет не открывают (решение владельца: публичный домен/IP — да, локальные суффиксы — нет).
        for local in [
            "http://mypc.lan:4000",
            "http://MYPC.LAN:4000",
            "http://mypc.lan.:4000",
            "http://my-pc.local:4000",
            "http://My-PC.Local",
            "http://router.home.arpa:4000",
            "http://nas.home:4000",
            "http://nas.internal:4000",
            "http://pc.localdomain:4000",
            "http://mypc:4000",
            "http://localhost:4000",
            "http://app.localhost:4000",
        ] {
            assert!(!advertised_publicly(local), "{local} — имя своей сети");
        }
        for public in [
            "https://node.example.org",
            "http://lan.example.com:4000",
            "http://local.example.net",
            "https://my.home.example.org",
        ] {
            assert!(advertised_publicly(public), "{public} — публичный домен");
        }
        // IPv6 с зоной: зона отбрасывается, вид адреса — по самому адресу.
        assert!(!advertised_publicly("http://[fe80::1%25eth0]:4000"));
        assert!(!advertised_publicly("http://[fe80::1%eth0]:4000"));
        assert!(advertised_publicly("http://[2001:db8::5%25eth0]:4000"));
        assert_eq!(
            url_host_ip("http://[fe80::1%25eth0]:4000"),
            Some("fe80::1".parse().unwrap())
        );
        assert_eq!(
            url_host_ip("http://[fe80::1%eth0]/x"),
            Some("fe80::1".parse().unwrap())
        );
        assert_eq!(
            url_host_ip("https://192.168.1.5:4000/t/a"),
            Some("192.168.1.5".parse().unwrap())
        );
        assert_eq!(url_host_ip("https://node.example.org"), None);
        assert_eq!(
            without_ipv6_zone("http://a%25b.example"),
            "http://a%25b.example",
            "зона только внутри скобок"
        );
    }

    fn node_advertised(dir: &std::path::Path, advertise: &str) -> Arc<Node> {
        Node::open(crate::NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "reach".into(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: Some(advertise.to_string()),
        })
        .unwrap()
    }

    async fn health_from(node: &Arc<Node>, from: &str) -> u16 {
        use tower::ServiceExt;
        let mut req = axum::http::Request::builder()
            .uri("/api/peer/health")
            .body(axum::body::Body::empty())
            .unwrap();
        let addr: SocketAddr = from.parse().unwrap();
        req.extensions_mut()
            .insert(axum::extract::ConnectInfo(addr));
        crate::api::peer_router(Arc::clone(node))
            .oneshot(req)
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    /// Публичный адрес, который узел определил сам (`advertise_auto`), интернет не открывает; тот же адрес, заданный
    /// владельцем, — открывает. При автоадресе интернет открывают только «Доступ снаружи» и роль посредника.
    #[tokio::test]
    async fn auto_detected_public_address_does_not_open_internet() {
        for advertise in ["http://203.0.113.7:4000", "http://[2001:db8::5]:4000"] {
            // Задан владельцем: интернет пускается.
            let dir = tempfile::tempdir().unwrap();
            let manual = node_advertised(dir.path(), advertise);
            assert!(external_allowed(&manual), "{advertise}");
            assert_eq!(
                health_from(&manual, "198.51.100.9:5000").await,
                200,
                "{advertise}"
            );

            // Определён узлом сам: только своя сеть.
            let dir = tempfile::tempdir().unwrap();
            let auto = node_advertised(dir.path(), advertise);
            auto.advertise_auto
                .store(true, std::sync::atomic::Ordering::Relaxed);
            assert!(!external_allowed(&auto), "{advertise}");
            assert_eq!(
                health_from(&auto, "192.168.1.20:5000").await,
                200,
                "своя сеть отвечает всегда"
            );
            assert_eq!(
                health_from(&auto, "198.51.100.9:5000").await,
                403,
                "{advertise}"
            );
            assert_eq!(
                health_from(&auto, "[2001:db8::1]:5000").await,
                403,
                "{advertise}"
            );
            // Посредник семьи / друзей — решение владельца.
            for key in ["tunnel_hub", "tunnel_hub_contacts"] {
                auto.set_setting(key, "1").unwrap();
                assert!(external_allowed(&auto), "{key}");
                assert_eq!(health_from(&auto, "198.51.100.9:5000").await, 200, "{key}");
                auto.set_setting(key, "0").unwrap();
                assert!(!external_allowed(&auto), "{key} выключен");
            }
            // «Доступ снаружи».
            auto.set_setting(ENABLED_SETTING, "1").unwrap();
            assert!(external_allowed(&auto));
            assert_eq!(health_from(&auto, "198.51.100.9:5000").await, 200);
        }
        assert!(owner_advertised_publicly("https://node.example.org", false));
        assert!(!owner_advertised_publicly("https://node.example.org", true));
        assert!(!owner_advertised_publicly("http://192.168.1.5:4000", false));
    }

    /// `dos_guard`: узел, объявленный по имени своей сети, интернет не пускает; по публичному домену — пускает.
    #[tokio::test]
    async fn dos_guard_keeps_internet_out_for_local_host_names() {
        for (advertise, internet) in [
            ("http://mypc.lan:4000", false),
            ("http://my-pc.local:4000", false),
            ("http://router.home.arpa:4000", false),
            ("http://mypc:4000", false),
            ("https://node.example.org", true),
            ("http://203.0.113.7:4000", true),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let node = node_advertised(dir.path(), advertise);
            assert_eq!(external_allowed(&node), internet, "{advertise}");
            assert_eq!(
                health_from(&node, "192.168.1.20:5000").await,
                200,
                "своя сеть отвечает всегда: {advertise}"
            );
            let expected = if internet { 200 } else { 403 };
            assert_eq!(
                health_from(&node, "203.0.113.9:5000").await,
                expected,
                "{advertise}"
            );
            assert_eq!(
                health_from(&node, "[2001:db8::1]:5000").await,
                expected,
                "{advertise}"
            );
            // «Доступ снаружи» по-прежнему открывает интернет и узлу с локальным именем.
            node.set_setting(ENABLED_SETTING, "1").unwrap();
            assert!(external_allowed(&node));
            assert_eq!(
                health_from(&node, "203.0.113.9:5000").await,
                200,
                "{advertise}"
            );
        }
    }

    fn own_device_address(node: &Node) -> Option<String> {
        let me = node.identity().device_id;
        node.db
            .lock()
            .unwrap()
            .query_row(
                "SELECT address FROM devices WHERE device_id=?1",
                [me],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn ip(s: &str) -> Option<IpAddr> {
        Some(s.parse().unwrap())
    }

    #[test]
    fn startup_advertise_is_auto_only_without_owner_address() {
        assert_eq!(
            crate::server::initial_advertise(None, 4061, "192.168.1.5"),
            ("http://192.168.1.5:4061".to_string(), true)
        );
        assert_eq!(
            crate::server::initial_advertise(Some("  ".into()), 4061, "10.0.0.2").1,
            true
        );
        assert_eq!(
            crate::server::initial_advertise(
                Some("https://node.example.org".into()),
                4061,
                "192.168.1.5"
            ),
            ("https://node.example.org".to_string(), false)
        );
        assert!(
            ADVERTISE_REFRESH_SECS >= 30,
            "проверка смены сети не чаще раза в 30 с"
        );
    }

    /// Адрес, заданный владельцем, не перезаписывается никогда — ни функцией, ни фоновой задачей.
    #[test]
    fn manual_advertise_url_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let node = node_advertised(dir.path(), "http://192.168.1.5:4000");
        crate::sync::create_network(&node, "Семья").unwrap();
        assert!(
            !node
                .advertise_auto
                .load(std::sync::atomic::Ordering::Relaxed),
            "Node::open — адрес из конфигурации"
        );
        assert_eq!(refresh_advertise_to(&node, ip("192.168.7.7")), None);
        assert_eq!(refresh_advertise_to(&node, ip("10.0.0.9")), None);
        assert_eq!(node.advertise_url(), "http://192.168.1.5:4000");
        assert_eq!(
            own_device_address(&node).as_deref(),
            Some("http://192.168.1.5:4000")
        );
    }

    /// Решение о смене автоадреса — чистая функция: та же сеть, нет сети, VPN/второй адаптер (прежний адрес ещё на
    /// машине), прежний адрес ушёл, переход на публичный, loopback при запуске без сети.
    #[test]
    fn next_advertise_decisions() {
        let none = |_: IpAddr| false;
        let old_here = |ip: IpAddr| ip == "192.168.1.5".parse::<IpAddr>().unwrap();
        let cur = "http://192.168.1.5:4000";
        assert_eq!(
            next_advertise(cur, ip("192.168.1.5"), 4000, &none),
            AdvertiseStep::Same
        );
        assert_eq!(
            next_advertise(cur, None, 4000, &none),
            AdvertiseStep::Same,
            "сети нет — прежний адрес"
        );
        // VPN подключён: маршрут к роутеру ушёл на адрес туннеля, но адрес Wi-Fi ещё назначен — не меняем.
        assert_eq!(
            next_advertise(cur, ip("10.8.0.2"), 4000, &old_here),
            AdvertiseStep::KeepAssigned
        );
        assert_eq!(
            next_advertise(cur, ip("100.96.1.2"), 4000, &old_here),
            AdvertiseStep::KeepAssigned
        );
        // Прежнего адреса на машине больше нет — переходим.
        assert_eq!(
            next_advertise(cur, ip("10.8.0.2"), 4000, &none),
            AdvertiseStep::Change("http://10.8.0.2:4000".into())
        );
        // Частный → публичный: без владельца не переходим; публичный → публичный и публичный → частный — да.
        assert_eq!(
            next_advertise(cur, ip("203.0.113.50"), 4000, &none),
            AdvertiseStep::HoldPublic
        );
        assert_eq!(
            next_advertise(cur, ip("2001:db8::5"), 4000, &none),
            AdvertiseStep::HoldPublic
        );
        assert_eq!(
            next_advertise("http://127.0.0.1:4000", ip("203.0.113.50"), 4000, &none),
            AdvertiseStep::HoldPublic
        );
        assert_eq!(
            next_advertise("http://203.0.113.7:4000", ip("203.0.113.50"), 4000, &none),
            AdvertiseStep::Change("http://203.0.113.50:4000".into())
        );
        assert_eq!(
            next_advertise("http://203.0.113.7:4000", ip("192.168.1.9"), 4000, &none),
            AdvertiseStep::Change("http://192.168.1.9:4000".into())
        );
        // CLAT 192.0.0.4 — не публичный: переход разрешён.
        assert_eq!(
            next_advertise(cur, ip("192.0.0.4"), 4000, &none),
            AdvertiseStep::Change("http://192.0.0.4:4000".into())
        );
        // Запуск без сети (loopback назначен всегда) — при появлении сети адрес меняется.
        let all = |_: IpAddr| true;
        assert_eq!(
            next_advertise("http://127.0.0.1:4000", ip("192.168.1.9"), 4000, &all),
            AdvertiseStep::Change("http://192.168.1.9:4000".into())
        );
        // IPv6 в скобках, https сохраняется, зона прежнего адреса не мешает разбору.
        assert_eq!(
            next_advertise("https://192.168.1.5:4000", ip("fd00::5"), 4000, &none),
            AdvertiseStep::Change("https://[fd00::5]:4000".into())
        );
        let ll_here = |ip: IpAddr| ip == "fe80::1".parse::<IpAddr>().unwrap();
        assert_eq!(
            next_advertise(
                "http://[fe80::1%25eth0]:4000",
                ip("192.168.1.9"),
                4000,
                &ll_here
            ),
            AdvertiseStep::KeepAssigned
        );
        // Настоящая проверка адресов интерфейсов: loopback назначен всегда, документационный адрес — нет.
        assert!(ip_assigned_locally("127.0.0.1".parse().unwrap()));
        assert!(!ip_assigned_locally("203.0.113.254".parse().unwrap()));
    }

    #[test]
    fn auto_advertise_follows_network_change() {
        let gone = |_: IpAddr| false;
        let dir = tempfile::tempdir().unwrap();
        let node = node_advertised(dir.path(), "http://192.168.1.5:4000");
        node.advertise_auto
            .store(true, std::sync::atomic::Ordering::Relaxed);
        crate::sync::create_network(&node, "Семья").unwrap();
        assert_eq!(
            own_device_address(&node).as_deref(),
            Some("http://192.168.1.5:4000")
        );
        assert_eq!(
            refresh_advertise_with(&node, ip("192.168.1.5"), &gone),
            None,
            "та же сеть — без изменений"
        );
        assert_eq!(
            refresh_advertise_with(&node, ip("192.168.7.7"), &gone).as_deref(),
            Some("http://192.168.7.7:4000")
        );
        assert_eq!(node.advertise_url(), "http://192.168.7.7:4000");
        assert_eq!(
            own_device_address(&node).as_deref(),
            Some("http://192.168.7.7:4000"),
            "своя строка для семьи"
        );
        assert_eq!(status(&node)["lan"], "http://192.168.7.7:4000");
        // Сети нет — прежний адрес остаётся.
        assert_eq!(refresh_advertise_with(&node, None, &gone), None);
        assert_eq!(node.advertise_url(), "http://192.168.7.7:4000");
        // VPN: прежний адрес ещё на машине — остаётся.
        let still_here = |ip: IpAddr| ip == "192.168.7.7".parse::<IpAddr>().unwrap();
        assert_eq!(
            refresh_advertise_with(&node, ip("10.8.0.2"), &still_here),
            None
        );
        assert_eq!(node.advertise_url(), "http://192.168.7.7:4000");
        // IPv6 — в скобках; схема https сохраняется.
        assert_eq!(
            refresh_advertise_with(&node, ip("fd00::5"), &gone).as_deref(),
            Some("http://[fd00::5]:4000")
        );
        node.set_advertise_url("https://192.168.7.7:4000".into());
        assert_eq!(
            refresh_advertise_with(&node, ip("10.1.2.3"), &gone).as_deref(),
            Some("https://10.1.2.3:4000")
        );
        // В своей строке остался устаревший адрес (не равный прежнему): после смены она всё равно приводится к новому.
        let me = node.identity().device_id;
        node.db
            .lock()
            .unwrap()
            .execute(
                "UPDATE devices SET address='http://10.0.0.77:4000' WHERE device_id=?1",
                [&me],
            )
            .unwrap();
        assert!(refresh_advertise_with(&node, ip("10.9.9.9"), &gone).is_some());
        assert_eq!(
            own_device_address(&node).as_deref(),
            Some("https://10.9.9.9:4000")
        );
        // Частный → публичный: адрес остаётся, в журнале одна запись без адреса.
        for _ in 0..3 {
            assert_eq!(
                refresh_advertise_with(&node, ip("203.0.113.50"), &gone),
                None
            );
        }
        assert_eq!(node.advertise_url(), "https://10.9.9.9:4000");
        assert_eq!(
            own_device_address(&node).as_deref(),
            Some("https://10.9.9.9:4000")
        );
        assert!(!external_allowed(&node));
        let log = crate::applog::list(&node, 50, false, None, Some("network")).unwrap();
        let text = log.to_string();
        assert!(text.contains("адрес узла обновлён"), "{text}");
        assert_eq!(
            text.matches("узел оставил прежний адрес").count(),
            1,
            "одна запись, а не на каждой проверке: {text}"
        );
        for addr in ["10.9.9.9", "203.0.113.50", "192.168.7.7"] {
            assert!(!text.contains(addr), "журнал без адресов ({addr}): {text}");
        }
    }

    async fn wait_until(mut ok: impl FnMut() -> bool, limit: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + limit;
        while tokio::time::Instant::now() < deadline {
            if ok() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        ok()
    }

    /// Фоновая задача: подхватывает смену сети без перезапуска, не трогает ручной адрес, после смены при включённом
    /// «Доступе снаружи» заново пробрасывает порт (здесь — подменное действие вместо UPnP на настоящем роутере),
    /// снимается `abort` и сама завершается, когда узел закрыт.
    #[tokio::test]
    async fn background_refresh_follows_network_and_stops_with_node() {
        let detected = Arc::new(Mutex::new(ip("192.168.1.5")));
        let detector = |d: &Arc<Mutex<Option<IpAddr>>>| {
            let d = Arc::clone(d);
            move || *d.lock().unwrap()
        };
        let remapped = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let on_change = |c: &Arc<std::sync::atomic::AtomicUsize>| {
            let c = Arc::clone(c);
            move |node: Arc<Node>| {
                let c = Arc::clone(&c);
                async move {
                    // Замок базы на `await` не держится: узел доступен для чтения настроек и записи в это время.
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    assert!(enabled(&node));
                    c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        };
        let gone = |_: IpAddr| false;
        let every = Duration::from_millis(40);
        let dir = tempfile::tempdir().unwrap();
        let auto = node_advertised(dir.path(), "http://192.168.1.5:4000");
        auto.advertise_auto
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let dir_m = tempfile::tempdir().unwrap();
        let manual = node_advertised(dir_m.path(), "http://192.168.1.5:4000");
        let task = spawn_advertise_refresh_with(
            &auto,
            every,
            detector(&detected),
            gone,
            on_change(&remapped),
        );
        let task_m = spawn_advertise_refresh_with(
            &manual,
            every,
            detector(&detected),
            gone,
            on_change(&remapped),
        );

        *detected.lock().unwrap() = ip("10.20.30.40");
        assert!(
            wait_until(
                || auto.advertise_url() == "http://10.20.30.40:4000",
                Duration::from_secs(5)
            )
            .await,
            "новый адрес без перезапуска: {}",
            auto.advertise_url()
        );
        tokio::time::sleep(every * 3).await;
        assert_eq!(
            manual.advertise_url(),
            "http://192.168.1.5:4000",
            "ручной адрес не меняется"
        );
        assert_eq!(
            remapped.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "«Доступ снаружи» выключен — UPnP не трогается"
        );

        // «Доступ снаружи» включён: после смены адреса — новый проброс порта, ровно один раз на смену.
        auto.set_setting(ENABLED_SETTING, "1").unwrap();
        *detected.lock().unwrap() = ip("10.20.30.41");
        assert!(
            wait_until(
                || remapped.load(std::sync::atomic::Ordering::SeqCst) == 1,
                Duration::from_secs(5)
            )
            .await,
            "проброс порта заново после смены адреса"
        );
        tokio::time::sleep(every * 3).await;
        assert_eq!(
            remapped.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "без смены адреса — без нового проброса"
        );
        *detected.lock().unwrap() = ip("10.20.30.40");
        assert!(
            wait_until(
                || auto.advertise_url() == "http://10.20.30.40:4000",
                Duration::from_secs(5)
            )
            .await
        );

        task.abort();
        let _ = task.await;
        *detected.lock().unwrap() = ip("10.20.30.99");
        tokio::time::sleep(every * 4).await;
        assert_eq!(
            auto.advertise_url(),
            "http://10.20.30.40:4000",
            "после остановки адрес не меняется"
        );

        drop(manual);
        assert!(
            tokio::time::timeout(Duration::from_secs(5), task_m)
                .await
                .is_ok(),
            "закрытый узел завершает задачу"
        );
    }

    #[test]
    fn mapping_args_contain_lease_and_ports() {
        let a = add_mapping_args(4000, 4000, "192.168.1.5");
        assert!(a.contains("<NewExternalPort>4000</NewExternalPort>"));
        assert!(a.contains("<NewInternalClient>192.168.1.5</NewInternalClient>"));
        assert!(a.contains("<NewLeaseDuration>3600</NewLeaseDuration>"));
        assert_eq!(candidate_ports(4000)[0], 4000);
        assert!(candidate_ports(4000)[1..].iter().all(|p| *p >= 40000));
    }
}
