//! TLS между узлами: самоподписанный сертификат узла (ECDSA P-256, X.509 DER
//! собирается на месте), отпечаток для сверки и конфигурации rustls.
//! Ключи и сертификат лежат в `<data_dir>/tls/`.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn der_len(len: usize) -> Vec<u8> {
    if len < 0x80 {
        vec![len as u8]
    } else if len < 0x100 {
        vec![0x81, len as u8]
    } else {
        vec![0x82, (len >> 8) as u8, (len & 0xff) as u8]
    }
}

fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(der_len(content.len()));
    out.extend_from_slice(content);
    out
}

fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(p);
    }
    tlv(0x30, &body)
}

fn oid(bytes: &[u8]) -> Vec<u8> {
    tlv(0x06, bytes)
}

fn utc_time(days_from_epoch: i64) -> Vec<u8> {
    // civil_from_days (Howard Hinnant): дата из числа дней от 1970-01-01.
    let z = days_from_epoch + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let s = format!("{:02}{:02}{:02}000000Z", y.rem_euclid(100), m, d);
    tlv(0x17, s.as_bytes())
}

fn now_days() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64 / 86400)
        .unwrap_or(0)
}

/// Собирает самоподписанный X.509 v3 сертификат для ECDSA P-256.
pub fn build_self_signed_cert(
    common_name: &str,
    spki: &[u8],
    attestation: &[u8],
    sign: impl Fn(&[u8]) -> Vec<u8>,
) -> Vec<u8> {
    let ecdsa_sha256 = seq(&[oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02])]);
    let name = seq(&[tlv(
        0x31,
        &seq(&[oid(&[0x55, 0x04, 0x03]), tlv(0x0c, common_name.as_bytes())]),
    )]);
    let rng = ring::rand::SystemRandom::new();
    let mut serial = [0u8; 16];
    let _ = ring::rand::SecureRandom::fill(&rng, &mut serial);
    let mut serial_tlv_content = vec![0x00];
    serial_tlv_content.extend_from_slice(&serial[..]);
    let serial_int = tlv(0x02, &serial_tlv_content);
    let validity = seq(&[utc_time(now_days() - 1), utc_time(now_days() + 3650)]);
    let spki_tlv = spki.to_vec();
    let tbs = seq(&[
        tlv(0xa0, &tlv(0x02, &[0x02])),
        serial_int,
        ecdsa_sha256.clone(),
        name.clone(),
        validity,
        name,
        spki_tlv,
        // extensions: подпись SPKI ключом устройства.
        tlv(
            0xa3,
            &seq(&[seq(&[oid(ATTESTATION_OID), tlv(0x04, attestation)])]),
        ),
    ]);
    let signature = sign(&tbs);
    let mut sig_bits = vec![0x00];
    sig_bits.extend_from_slice(&signature);
    seq(&[tbs, ecdsa_sha256, tlv(0x03, &sig_bits)])
}

fn tls_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("tls")
}

fn pem_wrap(label: &str, der: &[u8]) -> String {
    let b64 = base64_encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Частный OID расширения: подпись SubjectPublicKeyInfo ключом устройства (Ed25519).
const ATTESTATION_OID: &[u8] = &[0x2b, 0x06, 0x01, 0x04, 0x01, 0x86, 0x8d, 0x1f, 0x01];

fn attestation_input(spki: &[u8]) -> Vec<u8> {
    let mut out = b"dpp-tls-v1:".to_vec();
    out.extend_from_slice(spki);
    out
}

/// Один элемент DER: (тег, содержимое, весь элемент, остаток).
#[allow(clippy::type_complexity)]
fn read_tlv(data: &[u8]) -> Option<(u8, &[u8], &[u8], &[u8])> {
    let tag = *data.first()?;
    let first = *data.get(1)? as usize;
    let (len, head): (usize, usize) = match first {
        0..=0x7f => (first, 2),
        0x81 => (*data.get(2)? as usize, 3),
        0x82 => (((*data.get(2)? as usize) << 8) | *data.get(3)? as usize, 4),
        _ => return None,
    };
    let end = head.checked_add(len)?;
    Some((tag, data.get(head..end)?, &data[..end], &data[end..]))
}

/// SPKI и подпись устройства из сертификата узла.
fn spki_and_attestation(cert: &[u8]) -> Option<(&[u8], &[u8])> {
    let (_, cert_body, _, _) = read_tlv(cert)?;
    let (_, mut rest, _, _) = read_tlv(cert_body)?; // tbsCertificate
    for _ in 0..6 {
        rest = read_tlv(rest)?.3; // version, serial, alg, issuer, validity, subject
    }
    let (_, _, spki, rest) = read_tlv(rest)?;
    let (tag, wrapper, _, _) = read_tlv(rest)?;
    if tag != 0xa3 {
        return None;
    }
    let (_, mut list, _, _) = read_tlv(wrapper)?;
    while let Some((_, ext, _, next)) = read_tlv(list) {
        let (_, id, _, value) = read_tlv(ext)?;
        if id == ATTESTATION_OID {
            return Some((spki, read_tlv(value)?.1));
        }
        list = next;
    }
    None
}

/// Подписан ли ключ сертификата устройством с этим открытым ключом (base64 Ed25519).
pub fn cert_matches_device(cert: &[u8], device_public_key: &str) -> bool {
    let Some((spki, sig)) = spki_and_attestation(cert) else {
        return false;
    };
    std::str::from_utf8(sig)
        .is_ok_and(|sig| crate::crypto::verify(device_public_key, &attestation_input(spki), sig))
}

struct NodeTls {
    cert_der: Vec<u8>,
    pkcs8: Vec<u8>,
    fingerprint: String,
}

/// Загружает или создаёт ключ и сертификат узла. Сертификат без подписи нынешнего ключа устройства
/// (прежние версии) пересобирается на том же TLS-ключе.
fn load_or_create(node: &Node) -> AppResult<NodeTls> {
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
    let identity = node.identity();
    let dir = tls_dir(&node.data_dir);
    let cert_path = dir.join("cert.der");
    let key_path = dir.join("key.pkcs8");
    let stored_key = std::fs::read(&key_path).ok();
    if let (Ok(cert_der), Some(pkcs8)) = (std::fs::read(&cert_path), &stored_key) {
        if cert_matches_device(&cert_der, &identity.public_key) {
            let fingerprint = crate::crypto::sha256_hex(&cert_der);
            return Ok(NodeTls {
                cert_der,
                pkcs8: pkcs8.clone(),
                fingerprint,
            });
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(format!("tls dir: {e}")))?;
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = match stored_key {
        Some(k) => k,
        None => EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
            .map_err(|e| AppError::internal(format!("tls key gen: {e}")))?
            .as_ref()
            .to_vec(),
    };
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &pkcs8, &rng)
        .map_err(|e| AppError::internal(format!("tls key load: {e}")))?;
    let spki = ec_spki(key_pair.public_key().as_ref());
    let device_key = crate::db::signing_key(&identity)?;
    let attestation = crate::crypto::sign(&device_key, &attestation_input(&spki));
    let name = format!("MultiStation {}", identity.device_id);
    let cert_der = build_self_signed_cert(&name, &spki, attestation.as_bytes(), |tbs| {
        key_pair
            .sign(&rng, tbs)
            .map(|s| s.as_ref().to_vec())
            .unwrap_or_default()
    });
    std::fs::write(&key_path, &pkcs8)
        .map_err(|e| AppError::internal(format!("tls key save: {e}")))?;
    std::fs::write(&cert_path, &cert_der)
        .map_err(|e| AppError::internal(format!("tls cert save: {e}")))?;
    let fingerprint = crate::crypto::sha256_hex(&cert_der);
    Ok(NodeTls {
        cert_der,
        pkcs8,
        fingerprint,
    })
}

/// SubjectPublicKeyInfo: id-ecPublicKey + prime256v1 + BIT STRING (04||X||Y).
fn ec_spki(public: &[u8]) -> Vec<u8> {
    let alg = seq(&[
        oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01]),
        oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07]),
    ]);
    let mut pub_bits = vec![0x00];
    pub_bits.extend_from_slice(public);
    seq(&[alg, tlv(0x03, &pub_bits)])
}

fn common_name(node: &Arc<Node>) -> String {
    format!("MultiStation {}", node.identity().device_id)
}

#[allow(deprecated)] // ring выбран явно; смена криптопровайдера — отдельное решение
pub fn server_config(node: &Arc<Node>) -> AppResult<Arc<rustls::ServerConfig>> {
    let tls = load_or_create(node)?;
    let cert = rustls::pki_types::CertificateDer::from(tls.cert_der);
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
        tls.pkcs8,
    ));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| AppError::internal(format!("tls versions: {e}")))?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|e| AppError::internal(format!("tls config: {e}")))?;
    Ok(Arc::new(config))
}

#[allow(deprecated)] // ring выбран явно; смена криптопровайдера — отдельное решение
pub fn client_config() -> AppResult<Arc<rustls::ClientConfig>> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| AppError::internal(format!("tls versions: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(SkipServerVerification(
            rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )))
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Сертификат узла проверяется приложением по отпечатку (pin), а не цепочкой CA.
#[derive(Debug)]
struct SkipServerVerification(rustls::crypto::WebPkiSupportedAlgorithms);

impl rustls::client::danger::ServerCertVerifier for SkipServerVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.supported_schemes()
    }
}

/// Публичное описание сертификата узла (без приватного ключа).
/// Клиент, принимающий только сертификат, подписанный одним из устройств `keys`; в `matched` — каким именно.
#[allow(deprecated)]
pub fn pinned_client_config(
    keys: Vec<String>,
    matched: Arc<std::sync::Mutex<Option<String>>>,
) -> AppResult<rustls::ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = PinnedVerifier {
        keys,
        matched,
        algorithms: rustls::crypto::ring::default_provider().signature_verification_algorithms,
    };
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| AppError::internal(format!("tls versions: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth())
}

#[derive(Debug)]
struct PinnedVerifier {
    keys: Vec<String>,
    matched: Arc<std::sync::Mutex<Option<String>>>,
    algorithms: rustls::crypto::WebPkiSupportedAlgorithms,
}

impl rustls::client::danger::ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        let Some(key) = self
            .keys
            .iter()
            .find(|k| cert_matches_device(end_entity.as_ref(), k))
        else {
            return Err(rustls::Error::General(
                "certificate does not belong to the expected device".into(),
            ));
        };
        if let Ok(mut m) = self.matched.lock() {
            *m = Some(key.clone());
        }
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

pub fn status(node: &Arc<Node>) -> AppResult<Value> {
    let tls = load_or_create(node)?;
    Ok(json!({
        "enabled": is_enabled(node),
        "algorithm": "ECDSA P-256",
        "fingerprint": tls.fingerprint,
        "cert_pem": pem_wrap("CERTIFICATE", &tls.cert_der),
        "common_name": common_name(node),
    }))
}

/// TLS между устройствами семьи включён всегда: выключить его нельзя.
pub fn set_enabled(node: &Arc<Node>, enabled: bool) -> AppResult<Value> {
    if !enabled {
        return Err(AppError::bad_request(
            "encryption between family devices is always on",
        ));
    }
    status(node)
}

pub fn is_enabled(_node: &Arc<Node>) -> bool {
    true
}

/// Предел времени TLS-рукопожатия одного входящего соединения.
pub const HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
/// Сколько рукопожатий может идти одновременно; сверх этого новые соединения ждут в очереди ОС.
pub const MAX_PENDING_HANDSHAKES: usize = 256;

type Handshake = Option<(PeerStream, std::net::SocketAddr)>;

/// Адреса открытых сейчас TLS-соединений peer-порта: по ним запрос отличают от простого HTTP.
pub type TlsConns = Arc<std::sync::Mutex<std::collections::HashSet<std::net::SocketAddr>>>;

enum Wire {
    Tls(Box<tokio_rustls::server::TlsStream<tokio::net::TcpStream>>),
    Plain(tokio::net::TcpStream),
}

pub struct PeerStream {
    wire: Wire,
    registered: Option<(TlsConns, std::net::SocketAddr)>,
}

impl Drop for PeerStream {
    fn drop(&mut self) {
        if let Some((conns, addr)) = &self.registered {
            if let Ok(mut set) = conns.lock() {
                set.remove(addr);
            }
        }
    }
}

macro_rules! delegate {
    ($self:ident, $method:ident, $($arg:expr),*) => {
        match &mut $self.get_mut().wire {
            Wire::Tls(s) => std::pin::Pin::new(s.as_mut()).$method($($arg),*),
            Wire::Plain(s) => std::pin::Pin::new(s).$method($($arg),*),
        }
    };
}

impl tokio::io::AsyncRead for PeerStream {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        delegate!(self, poll_read, cx, buf)
    }
}

impl tokio::io::AsyncWrite for PeerStream {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        delegate!(self, poll_write, cx, buf)
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        delegate!(self, poll_flush, cx)
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        delegate!(self, poll_shutdown, cx)
    }
}

/// Принимает на одном порту и TLS, и простой HTTP (по первому байту: прежние версии и контакты).
/// Выполняет TLS-рукопожатие со стороны узла. Рукопожатия идут параллельно и
/// с пределом времени: молчащий клиент не останавливает приём остальных соединений.
pub struct TlsListener {
    inner: tokio::net::TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    pending: tokio::task::JoinSet<Handshake>,
    conns: TlsConns,
}

impl TlsListener {
    pub fn new(
        inner: tokio::net::TcpListener,
        config: Arc<rustls::ServerConfig>,
        conns: TlsConns,
    ) -> Self {
        Self {
            inner,
            acceptor: tokio_rustls::TlsAcceptor::from(config),
            pending: tokio::task::JoinSet::new(),
            conns,
        }
    }
}

impl axum::serve::Listener for TlsListener {
    type Io = PeerStream;
    type Addr = std::net::SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            // Обе ветви отменяемы без потерь: `TcpListener::accept` и `JoinSet::join_next` cancel-safe.
            tokio::select! {
                res = self.inner.accept(), if self.pending.len() < MAX_PENDING_HANDSHAKES => match res {
                    Ok((stream, addr)) => {
                        let acceptor = self.acceptor.clone();
                        let conns = self.conns.clone();
                        self.pending.spawn(async move {
                            let accept = async {
                                let mut first = [0u8; 1];
                                if stream.peek(&mut first).await.ok()? == 0 {
                                    return None;
                                }
                                // 0x16 — запись TLS Handshake.
                                if first[0] != 0x16 {
                                    return Some(PeerStream { wire: Wire::Plain(stream), registered: None });
                                }
                                let tls = acceptor.accept(stream).await.ok()?;
                                conns.lock().ok()?.insert(addr);
                                Some(PeerStream { wire: Wire::Tls(Box::new(tls)), registered: Some((conns, addr)) })
                            };
                            let stream = tokio::time::timeout(HANDSHAKE_TIMEOUT, accept).await.ok()??;
                            Some((stream, addr))
                        });
                    }
                    Err(_) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
                },
                Some(done) = self.pending.join_next(), if !self.pending.is_empty() => {
                    if let Ok(Some((tls, addr))) = done {
                        return (tls, addr);
                    }
                }
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.inner.local_addr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_signed_cert_is_signed_der() {
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        let public = kp.public_key().as_ref().to_vec();
        let alg = seq(&[
            oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01]),
            oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07]),
        ]);
        let mut pub_bits = vec![0x00];
        pub_bits.extend_from_slice(&public);
        let spki = seq(&[alg, tlv(0x03, &pub_bits)]);
        let device = crate::crypto::generate_signing_key();
        let attestation = crate::crypto::sign(&device, &attestation_input(&spki));
        let cert =
            build_self_signed_cert("MultiStation test", &spki, attestation.as_bytes(), |tbs| {
                kp.sign(&rng, tbs).unwrap().as_ref().to_vec()
            });
        assert!(cert_matches_device(
            &cert,
            &crate::crypto::public_key_b64(&device)
        ));
        let other = crate::crypto::public_key_b64(&crate::crypto::generate_signing_key());
        assert!(!cert_matches_device(&cert, &other));
        assert_eq!(cert[0], 0x30);
        assert!(cert.len() > 200);
        assert_eq!(base64_encode(b"abc"), "YWJj");
    }
}
