//! Сквозное шифрование запросов между семьями-контактами.
//!
//! Раньше запросы контактов (сообщения, файлы, обновления) были только подписаны, но не зашифрованы: их видел любой
//! посредник по пути (устройство друга или соседа, роутер, провайдер). Теперь тело запроса и ответа зашифровано ключом,
//! который знают только две семьи.
//!
//! Ключ: статический обмен X25519 между ключами контактов семей (ключи Ed25519 пересчитываются в кривую Montgomery),
//! затем SHA-256 с привязкой к обеим открытым ключам. Шифр: AES-256-GCM. Подпись запроса остаётся и считается по
//! открытому телу, поэтому проверка подлинности не меняется. Видны только путь запроса и размер.
//!
//! Совместимость: старые версии шлют без шифрования. Пока контакт ни разу не ответил зашифрованно, отправитель
//! пробует шифрованный запрос и при ответе «400» без признака шифрования повторяет открытым. После первого
//! успешного шифрованного обмена открытые запросы от этого контакта отклоняются (защита от понижения).

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use curve25519_dalek::edwards::CompressedEdwardsY;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256, Sha512};

use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};

pub const HEADER_ENC: &str = "x-dpp-enc";
pub const HEADER_RECIPIENT: &str = "x-dpp-recipient";
const NONCE_LEN: usize = 12;
const MAX_BODY: usize = 32 * 1024 * 1024;
/// Сколько к открытому телу добавляет шифрование (nonce и тег).
pub const SEAL_OVERHEAD: usize = NONCE_LEN + 16;

/// Свой предел зашифрованного тела запроса: слой читает тело сам, `DefaultBodyLimit` на это не действует.
#[derive(Clone, Copy)]
pub struct MaxSealed(pub usize);
pub const CONTACT_PREFIX: &str = "/api/peer/contact/";
const TUNNEL_CONTACT_PREFIX: &str = "/api/peer/tunnel/contact/";

/// Общий ключ двух семей. `my_private` — начальное значение (seed) ключа Ed25519 нашей семьи.
pub fn shared_key(
    my_private_b64: &str,
    my_public_b64: &str,
    their_public_b64: &str,
) -> AppResult<[u8; 32]> {
    let seed = crypto::b64_decode(my_private_b64)?;
    let seed: [u8; 32] = seed
        .as_slice()
        .try_into()
        .map_err(|_| AppError::internal("bad contact key"))?;
    let their = crypto::b64_decode(their_public_b64)?;
    let their: [u8; 32] = their
        .as_slice()
        .try_into()
        .map_err(|_| AppError::bad_request("bad contact public key"))?;
    let point = CompressedEdwardsY(their)
        .decompress()
        .ok_or_else(|| AppError::bad_request("bad contact public key"))?
        .to_montgomery();
    let h = Sha512::digest(seed);
    let mut scalar = [0u8; 32];
    scalar.copy_from_slice(&h[..32]);
    let shared = point.mul_clamped(scalar);
    if shared.0 == [0u8; 32] {
        return Err(AppError::bad_request("bad contact public key"));
    }
    let (a, b) = if my_public_b64 <= their_public_b64 {
        (my_public_b64, their_public_b64)
    } else {
        (their_public_b64, my_public_b64)
    };
    let mut hasher = Sha256::new();
    hasher.update(b"dpp-contact-enc-v1");
    hasher.update(shared.0);
    hasher.update(a.as_bytes());
    hasher.update(b"|");
    hasher.update(b.as_bytes());
    Ok(hasher.finalize().into())
}

pub fn request_aad(path: &str, sender: &str, recipient: &str) -> String {
    format!("dpp-req|{path}|{sender}|{recipient}")
}

pub fn response_aad(path: &str, request_nonce: &[u8]) -> String {
    format!("dpp-resp|{path}|{}", crypto::b64_encode(request_nonce))
}

/// Шифрует: nonce (12 байт) || шифртекст с тегом.
pub fn seal(key: &[u8; 32], aad: &str, plain: &[u8]) -> AppResult<Vec<u8>> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| AppError::internal("rng failure"))?;
    let k = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, key).map_err(|_| AppError::internal("invalid key"))?,
    );
    let mut buf = plain.to_vec();
    k.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(aad.as_bytes()),
        &mut buf,
    )
    .map_err(|_| AppError::internal("encryption failed"))?;
    let mut out = Vec::with_capacity(NONCE_LEN + buf.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&buf);
    Ok(out)
}

pub fn open(key: &[u8; 32], aad: &str, sealed: &[u8]) -> AppResult<Vec<u8>> {
    if sealed.len() < NONCE_LEN + 16 {
        return Err(AppError::bad_request("encrypted body is too short"));
    }
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&sealed[..NONCE_LEN]);
    let k = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, key).map_err(|_| AppError::internal("invalid key"))?,
    );
    let mut buf = sealed[NONCE_LEN..].to_vec();
    let plain = k
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad.as_bytes()),
            &mut buf,
        )
        .map_err(|_| AppError::bad_request("cannot decrypt the request"))?;
    Ok(plain.to_vec())
}

fn flag_key(peer_public: &str) -> String {
    format!("contact_enc:{peer_public}")
}

/// Контакт уже отвечал или присылал зашифрованно: дальше принимаем и шлём только так.
pub fn peer_supports(node: &Node, peer_public: &str) -> bool {
    matches!(node.get_setting(&flag_key(peer_public)), Ok(Some(v)) if v == "1")
}

pub fn mark_supported(node: &Node, peer_public: &str) {
    if !peer_supports(node, peer_public) {
        let _ = node.set_setting(&flag_key(peer_public), "1");
    }
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

struct Pending {
    key: [u8; 32],
    path: String,
    request_nonce: Vec<u8>,
}

/// Слой peer API: расшифровывает запросы контактов и шифрует ответы на них.
pub async fn middleware(State(node): State<Arc<Node>>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    if !path.starts_with(CONTACT_PREFIX) && !path.starts_with(TUNNEL_CONTACT_PREFIX) {
        return next.run(req).await;
    }
    let sender = header_str(req.headers(), crate::sync::HEADER_DEVICE).unwrap_or_default();
    let encrypted = header_str(req.headers(), HEADER_ENC).as_deref() == Some("1");
    if !encrypted {
        if !sender.is_empty() && peer_supports(&node, &sender) {
            return AppError::bad_request("encryption is required for this contact")
                .into_response();
        }
        return next.run(req).await;
    }
    let (mut parts, body) = req.into_parts();
    let limit = parts
        .extensions
        .get::<MaxSealed>()
        .map_or(MAX_BODY, |m| m.0);
    let sealed = match axum::body::to_bytes(body, limit).await {
        Ok(b) => b,
        Err(_) => {
            return AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "body is too large")
                .into_response()
        }
    };
    let Some(recipient) = header_str(&parts.headers, HEADER_RECIPIENT) else {
        return AppError::bad_request("missing recipient key").into_response();
    };
    let Some((private_key, public_key)) = crate::contacts::own_key_pair(&node, &recipient) else {
        return AppError::bad_request("cannot decrypt the request").into_response();
    };
    let key = match shared_key(&private_key, &public_key, &sender) {
        Ok(k) => k,
        Err(e) => return e.into_response(),
    };
    let plain = match open(&key, &request_aad(&path, &sender, &recipient), &sealed) {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    mark_supported(&node, &sender);
    let pending = Pending {
        key,
        path,
        request_nonce: sealed[..NONCE_LEN].to_vec(),
    };
    parts.headers.remove(HEADER_ENC);
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    let req = Request::from_parts(parts, Body::from(plain));
    let res = next.run(req).await;
    let (mut rparts, rbody) = res.into_parts();
    let bytes = match axum::body::to_bytes(rbody, MAX_BODY).await {
        Ok(b) => b,
        Err(_) => {
            return AppError::new(StatusCode::BAD_GATEWAY, "answer is too large").into_response()
        }
    };
    let sealed_reply = match seal(
        &pending.key,
        &response_aad(&pending.path, &pending.request_nonce),
        &bytes,
    ) {
        Ok(s) => s,
        Err(e) => return e.into_response(),
    };
    rparts.headers.remove(axum::http::header::CONTENT_LENGTH);
    rparts.headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    rparts
        .headers
        .insert(HEADER_ENC, HeaderValue::from_static("1"));
    Response::from_parts(rparts, Body::from(sealed_reply))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (String, String) {
        let sk = crypto::generate_signing_key();
        (
            crypto::b64_encode(&sk.to_bytes()),
            crypto::b64_encode(sk.verifying_key().as_bytes()),
        )
    }

    #[test]
    fn both_sides_derive_the_same_key_and_third_party_cannot() {
        let (a_priv, a_pub) = pair();
        let (b_priv, b_pub) = pair();
        let (c_priv, c_pub) = pair();
        let k_ab = shared_key(&a_priv, &a_pub, &b_pub).unwrap();
        let k_ba = shared_key(&b_priv, &b_pub, &a_pub).unwrap();
        assert_eq!(k_ab, k_ba);
        assert_ne!(k_ab, shared_key(&c_priv, &c_pub, &a_pub).unwrap());
        assert_ne!(k_ab, shared_key(&c_priv, &c_pub, &b_pub).unwrap());
    }

    #[test]
    fn seal_open_round_trip_and_tamper_detection() {
        let key = [7u8; 32];
        let sealed = seal(&key, "aad", b"hello family").unwrap();
        assert_eq!(open(&key, "aad", &sealed).unwrap(), b"hello family");
        assert!(open(&key, "other", &sealed).is_err(), "aad is bound");
        let mut bad = sealed.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(open(&key, "aad", &bad).is_err());
        assert!(open(&[8u8; 32], "aad", &sealed).is_err());
        assert!(!String::from_utf8_lossy(&sealed).contains("hello"));
    }
}
