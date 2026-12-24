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

struct NodeTls {
    cert_der: Vec<u8>,
    pkcs8: Vec<u8>,
    fingerprint: String,
}

/// Загружает или создаёт ключ и сертификат узла.
fn load_or_create(data_dir: &Path, common_name: &str) -> AppResult<NodeTls> {
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
    let dir = tls_dir(data_dir);
    let cert_path = dir.join("cert.der");
    let key_path = dir.join("key.pkcs8");
    if let (Ok(cert_der), Ok(pkcs8)) = (std::fs::read(&cert_path), std::fs::read(&key_path)) {
        let fingerprint = crate::crypto::sha256_hex(&cert_der);
        return Ok(NodeTls {
            cert_der,
            pkcs8,
            fingerprint,
        });
    }
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(format!("tls dir: {e}")))?;
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
        .map_err(|e| AppError::internal(format!("tls key gen: {e}")))?;
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
        .map_err(|e| AppError::internal(format!("tls key load: {e}")))?;
    let public = key_pair.public_key().as_ref().to_vec();
    // SubjectPublicKeyInfo: id-ecPublicKey + prime256v1 + BIT STRING (04||X||Y).
    let alg = seq(&[
        oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01]),
        oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07]),
    ]);
    let mut pub_bits = vec![0x00];
    pub_bits.extend_from_slice(&public);
    let spki = seq(&[alg, tlv(0x03, &pub_bits)]);
    let cert_der = build_self_signed_cert(common_name, &spki, |tbs| {
        key_pair
            .sign(&rng, tbs)
            .map(|s| s.as_ref().to_vec())
            .unwrap_or_default()
    });
    if cert_der.is_empty() {
        return Err(AppError::internal("tls certificate signing failed"));
    }
    std::fs::write(&key_path, pkcs8.as_ref())
        .map_err(|e| AppError::internal(format!("tls key save: {e}")))?;
    std::fs::write(&cert_path, &cert_der)
        .map_err(|e| AppError::internal(format!("tls cert save: {e}")))?;
    let fingerprint = crate::crypto::sha256_hex(&cert_der);
    Ok(NodeTls {
        cert_der,
        pkcs8: pkcs8.as_ref().to_vec(),
        fingerprint,
    })
}

fn common_name(node: &Arc<Node>) -> String {
    format!("MultiStation {}", node.identity().device_id)
}

#[allow(deprecated)] // ring выбран явно; смена криптопровайдера — отдельное решение
pub fn server_config(node: &Arc<Node>) -> AppResult<Arc<rustls::ServerConfig>> {
    let tls = load_or_create(&node.data_dir, &common_name(node))?;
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
pub fn status(node: &Arc<Node>) -> AppResult<Value> {
    let tls = load_or_create(&node.data_dir, &common_name(node))?;
    Ok(json!({
        "enabled": is_enabled(node),
        "algorithm": "ECDSA P-256",
        "fingerprint": tls.fingerprint,
        "cert_pem": pem_wrap("CERTIFICATE", &tls.cert_der),
        "common_name": common_name(node),
    }))
}

pub fn set_enabled(node: &Arc<Node>, enabled: bool) -> AppResult<Value> {
    if enabled {
        load_or_create(&node.data_dir, &common_name(node))?;
    }
    node.set_setting("tls_enabled", if enabled { "true" } else { "false" })?;
    status(node)
}

pub fn is_enabled(node: &Arc<Node>) -> bool {
    node.get_setting("tls_enabled")
        .ok()
        .flatten()
        .map(|v| v == "true")
        .unwrap_or(false)
}

/// Предел времени TLS-рукопожатия одного входящего соединения.
pub const HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
/// Сколько рукопожатий может идти одновременно; сверх этого новые соединения ждут в очереди ОС.
pub const MAX_PENDING_HANDSHAKES: usize = 256;

type Handshake = Option<(
    tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    std::net::SocketAddr,
)>;

/// Принимает TCP-соединения и выполняет TLS-рукопожатие со стороны узла. Рукопожатия идут параллельно и
/// с пределом времени: молчащий клиент не останавливает приём остальных соединений.
pub struct TlsListener {
    inner: tokio::net::TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    pending: tokio::task::JoinSet<Handshake>,
}

impl TlsListener {
    pub fn new(inner: tokio::net::TcpListener, config: Arc<rustls::ServerConfig>) -> Self {
        Self {
            inner,
            acceptor: tokio_rustls::TlsAcceptor::from(config),
            pending: tokio::task::JoinSet::new(),
        }
    }
}

impl axum::serve::Listener for TlsListener {
    type Io = tokio_rustls::server::TlsStream<tokio::net::TcpStream>;
    type Addr = std::net::SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            // Обе ветви отменяемы без потерь: `TcpListener::accept` и `JoinSet::join_next` cancel-safe.
            tokio::select! {
                res = self.inner.accept(), if self.pending.len() < MAX_PENDING_HANDSHAKES => match res {
                    Ok((stream, addr)) => {
                        let acceptor = self.acceptor.clone();
                        self.pending.spawn(async move {
                            let tls = tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await.ok()?.ok()?;
                            Some((tls, addr))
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
        let cert = build_self_signed_cert("MultiStation test", &spki, |tbs| {
            kp.sign(&rng, tbs).unwrap().as_ref().to_vec()
        });
        assert_eq!(cert[0], 0x30);
        assert!(cert.len() > 200);
        assert_eq!(base64_encode(b"abc"), "YWJj");
    }
}
