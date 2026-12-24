use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Lan,
    Ygg,
    Onion,
    Https,
    Bundle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payload {
    Text,
    Photo,
    Video,
    Call,
}

impl Payload {
    pub fn parse(s: &str) -> Option<Payload> {
        match s {
            "text" | "message" => Some(Payload::Text),
            "photo" | "image" => Some(Payload::Photo),
            "video" | "file" => Some(Payload::Video),
            "call" | "audio" | "video_call" => Some(Payload::Call),
            _ => None,
        }
    }
}

/// Пригоден ли транспорт для данного типа данных.
pub fn suitable(transport: Transport, payload: Payload) -> bool {
    match transport {
        Transport::Lan => true,
        Transport::Ygg => true,
        Transport::Onion => matches!(payload, Payload::Text | Payload::Photo),
        Transport::Https => true,
        Transport::Bundle => matches!(payload, Payload::Text | Payload::Photo),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Attempt {
    pub transport: Transport,
    pub rank: u8,
    pub reason: &'static str,
}

const LATENCY_NOTE: &str = "";

/// Цепочка попыток: сначала быстрые и локальные, затем через интернет,
/// последним — пакетный перенос (bundle) как гарантированный резерв.
pub fn plan(payload: Payload, available: &[Transport]) -> Vec<Attempt> {
    let order = [
        (Transport::Lan, "локальная сеть — быстрее всего"),
        (
            Transport::Ygg,
            "шифрованная mesh-сеть, устойчива к блокировкам",
        ),
        (
            Transport::Onion,
            "Tor: проходит при блокировке IP, но медленный",
        ),
        (Transport::Https, "прямой HTTPS до узла"),
        (Transport::Bundle, "пакетный перенос файлом/USB — без сети"),
    ];
    let mut out = Vec::new();
    for (rank, (t, reason)) in order.iter().enumerate() {
        if available.contains(t) && suitable(*t, payload) {
            let note = match (*t, payload) {
                (Transport::Onion, Payload::Video) | (Transport::Onion, Payload::Call) => "",
                _ => reason,
            };
            if note.is_empty() {
                continue;
            }
            out.push(Attempt {
                transport: *t,
                rank: rank as u8 + 1,
                reason: note,
            });
        }
    }
    let _ = LATENCY_NOTE;
    out
}

/// Следующая попытка после отказа: индекс в плане; None — вариантов больше нет.
pub fn next_after<'a>(plan: &'a [Attempt], failed: &[Transport]) -> Option<&'a Attempt> {
    plan.iter().find(|a| !failed.contains(&a.transport))
}

/// Классификация адреса устройства в транспорт.
pub fn transport_for_host(host: &str) -> Transport {
    if host.ends_with(".onion") {
        Transport::Onion
    } else if is_ygg(host) {
        Transport::Ygg
    } else if is_lan(host) {
        Transport::Lan
    } else {
        Transport::Https
    }
}

fn is_ygg(host: &str) -> bool {
    host.trim_matches(|c| c == '[' || c == ']')
        .parse::<std::net::IpAddr>()
        .map(|ip| match ip {
            std::net::IpAddr::V6(v6) => v6.segments()[0] & 0xfe00 == 0x0200,
            std::net::IpAddr::V4(_) => false,
        })
        .unwrap_or(false)
}

fn is_lan(host: &str) -> bool {
    if host == "localhost" || host.ends_with(".local") || host.ends_with(".lan") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .map(|ip| match ip {
            std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
            std::net::IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xffc0) == 0xfe80,
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Transport; 5] = [
        Transport::Lan,
        Transport::Ygg,
        Transport::Onion,
        Transport::Https,
        Transport::Bundle,
    ];

    #[test]
    fn text_prefers_lan_then_ygg_then_onion_then_https_then_bundle() {
        let p = plan(Payload::Text, &ALL);
        let t: Vec<Transport> = p.iter().map(|a| a.transport).collect();
        assert_eq!(
            t,
            vec![
                Transport::Lan,
                Transport::Ygg,
                Transport::Onion,
                Transport::Https,
                Transport::Bundle
            ]
        );
        assert_eq!(p[0].rank, 1);
    }

    #[test]
    fn call_never_uses_onion_or_bundle() {
        let p = plan(Payload::Call, &ALL);
        let t: Vec<Transport> = p.iter().map(|a| a.transport).collect();
        assert_eq!(t, vec![Transport::Lan, Transport::Ygg, Transport::Https]);
    }

    #[test]
    fn photo_allows_onion_but_not_video() {
        assert!(plan(Payload::Photo, &ALL)
            .iter()
            .any(|a| a.transport == Transport::Onion));
        assert!(!plan(Payload::Video, &ALL)
            .iter()
            .any(|a| a.transport == Transport::Onion));
    }

    #[test]
    fn unavailable_transports_are_skipped_and_next_is_chosen() {
        let avail = [Transport::Lan, Transport::Onion, Transport::Bundle];
        let p = plan(Payload::Photo, &avail);
        assert_eq!(p.len(), 3);
        let next = next_after(&p, &[Transport::Lan, Transport::Onion]).unwrap();
        assert_eq!(next.transport, Transport::Bundle);
        assert!(next_after(&p, &[Transport::Lan, Transport::Onion, Transport::Bundle]).is_none());
    }

    #[test]
    fn host_classification() {
        assert_eq!(transport_for_host("192.168.1.5"), Transport::Lan);
        assert_eq!(transport_for_host("200::1"), Transport::Ygg);
        assert_eq!(transport_for_host("abc.onion"), Transport::Onion);
        assert_eq!(transport_for_host("example.org"), Transport::Https);
    }
}
