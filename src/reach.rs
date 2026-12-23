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
    Mapped { external_ip: String, external_port: u16 },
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
    if let UpnpState::Mapped { external_ip, external_port } = &st.upnp {
        out.push(format!("http://{external_ip}:{external_port}"));
    }
    if node.peer_dual_stack.load(std::sync::atomic::Ordering::Relaxed) {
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
    let dual_stack = node.peer_dual_stack.load(std::sync::atomic::Ordering::Relaxed);
    let ipv6: Vec<String> = if dual_stack { st.ipv6.clone() } else { Vec::new() };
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
        "lan": node.advertise_url,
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

/// Публичный ли IPv4: не частный, не loopback, не link-local, не CGNAT 100.64.0.0/10.
pub fn is_public_v4(ip: &std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || (o[0] == 100 && (o[1] & 0xc0) == 64))
}

/// Источник из своей сети, которому peer-порт отвечает всегда: loopback, частные IPv4 (RFC 1918), link-local,
/// CGNAT 100.64.0.0/10, IPv6 loopback, link-local `fe80::/10`, ULA `fc00::/7`; IPv4 из dual-stack сокета
/// (`::ffff:a.b.c.d`) оценивается как IPv4. Остальное (глобальные IPv4/IPv6) — «снаружи».
pub fn is_local_source(ip: &IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => !is_public_v4(&v4),
        IpAddr::V6(v6) => {
            let s0 = v6.segments()[0];
            v6.is_loopback() || v6.is_unspecified() || (s0 & 0xffc0) == 0xfe80 || (s0 & 0xfe00) == 0xfc00
        }
    }
}

/// Принимает ли узел запросы peer API из интернета: владелец включил «Доступ снаружи» (`reach_enabled`),
/// узел — посредник семьи или контактов (`tunnel_hub`, `tunnel_hub_contacts`) либо объявлен по публичному адресу
/// (`advertise_url` с публичным IP или доменом: VPS, ручной проброс, Yggdrasil). Читается при каждом запросе
/// извне, поэтому переключение действует сразу.
pub fn external_allowed(node: &Node) -> bool {
    enabled(node)
        || advertised_publicly(&node.advertise_url)
        || crate::tunnel::hub_enabled(node)
        || crate::tunnel::hub_contacts_enabled(node)
}

/// Суффиксы имён своей сети (mDNS, роутеры, RFC 8375 `home.arpa`, ICANN `internal`): такие имена из интернета не
/// разрешаются, поэтому интернет они не открывают.
const LOCAL_NAME_SUFFIXES: [&str; 7] = ["local", "lan", "home.arpa", "home", "internal", "localdomain", "localhost"];

/// Объявленный адрес узла публичный: публичный IP или публичное доменное имя. Не публичны loopback, частные,
/// link-local, ULA и имена своей сети: без точки (`mypc`) или с локальным суффиксом (`mypc.lan`, `nas.local`,
/// `router.home.arpa`; регистр не важен).
pub fn advertised_publicly(advertise_url: &str) -> bool {
    let rest = advertise_url.split("://").nth(1).unwrap_or(advertise_url);
    let authority = rest.split('/').next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.rsplit_once(':').map(|(h, _)| h).unwrap_or(authority),
    };
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return !is_local_source(&ip);
    }
    let local_name = !host.contains('.')
        || LOCAL_NAME_SUFFIXES.iter().any(|s| host == *s || host.ends_with(&format!(".{s}")));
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
    let upnp = map_at(node, location, lan_ip).await.unwrap_or_else(UpnpState::Failed);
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
    let (control_url, service) = find_control(&desc, &location).ok_or("в описании роутера нет службы WANIPConnection")?;
    let ext = soap(node, &control_url, &service, "GetExternalIPAddress", "").await?;
    let external_ip = parse_tag(&ext, "NewExternalIPAddress").ok_or("роутер не вернул внешний адрес")?;
    match external_ip.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) if is_public_v4(&v4) => {}
        _ => return Ok(UpnpState::NotPublic(external_ip)),
    }
    let internal = node.peer_port;
    let mut last_err = String::new();
    for port in candidate_ports(internal) {
        let args = add_mapping_args(port, internal, lan_ip);
        match soap(node, &control_url, &service, "AddPortMapping", &args).await {
            Ok(_) => return Ok(UpnpState::Mapped { external_ip, external_port: port }),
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
    let Some(location) = discover_igd().await else { return };
    let Ok(resp) = node.http.get(&location).timeout(Duration::from_secs(5)).send().await else { return };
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
        let (n, _) = tokio::time::timeout(left, sock.recv_from(&mut buf)).await.ok()?.ok()?;
        if let Some(loc) = parse_ssdp_location(&String::from_utf8_lossy(&buf[..n])) {
            return Some(loc);
        }
    }
}

async fn soap(node: &Arc<Node>, control_url: &str, service: &str, action: &str, args: &str) -> Result<String, String> {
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
        Err(parse_tag(&text, "errorDescription").unwrap_or_else(|| format!("{action}: отказ роутера")))
    }
}

// ---------- Разбор XML без сторонних библиотек ----------

pub fn parse_ssdp_location(resp: &str) -> Option<String> {
    resp.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("location").then(|| v.trim().to_string())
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
        if let (Some(kind), Some(ctrl)) = (parse_tag(block, "serviceType"), parse_tag(block, "controlURL")) {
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
    let end = url[after..].find('/').map(|i| i + after).unwrap_or(url.len());
    Some(url[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssdp_location_is_found_case_insensitively() {
        let r = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=120\r\nLocation: http://192.168.1.1:5000/rootDesc.xml\r\nST: x\r\n\r\n";
        assert_eq!(parse_ssdp_location(r).as_deref(), Some("http://192.168.1.1:5000/rootDesc.xml"));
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
        assert!(is_global_v6(&"2a00:1450::1".parse().unwrap()));
        assert!(!is_global_v6(&"fe80::1".parse().unwrap()));
        assert!(!is_global_v6(&"fd00::1".parse().unwrap()));
        assert!(!is_global_v6(&"200::1".parse().unwrap()), "Yggdrasil — отдельная ступень");
    }

    #[test]
    fn local_sources_are_lan_link_local_ula_and_mapped_lan() {
        for s in ["127.0.0.1", "::1", "10.1.2.3", "172.16.0.9", "192.168.1.5", "169.254.3.4", "100.64.1.1", "fe80::1", "fd12:3456::7", "fc00::1", "::ffff:192.168.1.5", "::ffff:127.0.0.1"] {
            assert!(is_local_source(&s.parse().unwrap()), "{s} — своя сеть");
        }
        for s in ["8.8.8.8", "2001:db8::1", "2a00:1450::1", "::ffff:8.8.8.8", "200::1", "64:ff9b::808:808"] {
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
        node.peer_dual_stack.store(true, std::sync::atomic::Ordering::Relaxed);
        let st = status(&node);
        assert_eq!(st["dual_stack"], json!(true));
        assert_eq!(st["ipv6"], json!(["2001:db8::5"]));
        assert_eq!(extra_addresses(&node), vec!["http://[2001:db8::5]:4000".to_string()]);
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
        assert!(advertised_publicly("http://[200:dead::1]:4000"), "Yggdrasil объявлен владельцем");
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
        for public in ["https://node.example.org", "http://lan.example.com:4000", "http://local.example.net", "https://my.home.example.org"] {
            assert!(advertised_publicly(public), "{public} — публичный домен");
        }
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

    /// `dos_guard`: узел, объявленный по имени своей сети, интернет не пускает; по публичному домену — пускает.
    #[tokio::test]
    async fn dos_guard_keeps_internet_out_for_local_host_names() {
        use tower::ServiceExt;
        async fn health_from(node: &Arc<Node>, from: &str) -> u16 {
            let mut req = axum::http::Request::builder().uri("/api/peer/health").body(axum::body::Body::empty()).unwrap();
            let addr: SocketAddr = from.parse().unwrap();
            req.extensions_mut().insert(axum::extract::ConnectInfo(addr));
            crate::api::peer_router(Arc::clone(node)).oneshot(req).await.unwrap().status().as_u16()
        }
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
            assert_eq!(health_from(&node, "192.168.1.20:5000").await, 200, "своя сеть отвечает всегда: {advertise}");
            let expected = if internet { 200 } else { 403 };
            assert_eq!(health_from(&node, "203.0.113.9:5000").await, expected, "{advertise}");
            assert_eq!(health_from(&node, "[2001:db8::1]:5000").await, expected, "{advertise}");
            // «Доступ снаружи» по-прежнему открывает интернет и узлу с локальным именем.
            node.set_setting(ENABLED_SETTING, "1").unwrap();
            assert!(external_allowed(&node));
            assert_eq!(health_from(&node, "203.0.113.9:5000").await, 200, "{advertise}");
        }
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
