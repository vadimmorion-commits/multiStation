//! Канал сеанса удалённого управления.
//!
//! Каждый сеанс: свежая пара X25519 с обеих сторон, общий секрет → HKDF-SHA256 → два ключа AES-256-GCM (к
//! управляемому и обратно). Подлинность сторон: запрос `hello` подписан ключом устройства управляющего (вместе с его
//! одноразовым открытым ключом), ответ управляемого подписан ключом его устройства по всей стенограмме обмена.
//! Номер сообщения входит в nonce: в каждом канале он только растёт, поэтому повтор и перестановка отклоняются, а
//! пара «ключ + nonce» не повторяется. Канал не зависит от TLS peer-порта (с ним он идёт поверх TLS).

use crate::crypto;
use crate::error::{AppError, AppResult};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, X25519};
use ring::hkdf;
use ring::rand::SystemRandom;

/// Каналы сообщений: у каждого свой счётчик.
pub const OPEN: u8 = 1;
pub const FRAME: u8 = 2;
pub const INPUT: u8 = 3;
pub const BYE: u8 = 4;

/// Ключи сеанса одной стороны.
pub struct Keys {
    sid: String,
    to_host: LessSafeKey,
    to_controller: LessSafeKey,
}

/// Одноразовая пара этой стороны: закрытый ключ используется один раз.
pub struct Ephemeral {
    private: EphemeralPrivateKey,
    pub public: String,
}

pub fn ephemeral() -> AppResult<Ephemeral> {
    let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new())
        .map_err(|_| AppError::internal("rng failure"))?;
    let public = private
        .compute_public_key()
        .map_err(|_| AppError::internal("key generation failed"))?;
    Ok(Ephemeral {
        public: crypto::b64_encode(public.as_ref()),
        private,
    })
}

/// Кто с кем и какими одноразовыми ключами договаривается: подписывается управляемым и входит в вывод ключей.
pub fn transcript(
    network_id: &str,
    controller_id: &str,
    host_id: &str,
    sid: &str,
    eph_controller: &str,
    eph_host: &str,
) -> String {
    format!(
        "dpp-remote-v1|{network_id}|{controller_id}|{host_id}|{sid}|{eph_controller}|{eph_host}"
    )
}

/// То же для пароля к файлам: подпись и ключи одного назначения не годятся для другого.
pub fn files_transcript(
    network_id: &str,
    guest_id: &str,
    host_id: &str,
    sid: &str,
    eph_guest: &str,
    eph_host: &str,
) -> String {
    format!("dpp-files-v1|{network_id}|{guest_id}|{host_id}|{sid}|{eph_guest}|{eph_host}")
}

fn expand(prk: &hkdf::Prk, transcript: &str, side: &[u8]) -> AppResult<LessSafeKey> {
    let mut key = [0u8; 32];
    prk.expand(&[transcript.as_bytes(), side], hkdf::HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut key))
        .map_err(|_| AppError::internal("key derivation failed"))?;
    Ok(LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &key).map_err(|_| AppError::internal("invalid key"))?,
    ))
}

/// Ключи сеанса из своей одноразовой пары и открытого ключа другой стороны.
pub fn derive(mine: Ephemeral, theirs: &str, sid: &str, transcript: &str) -> AppResult<Keys> {
    let theirs =
        crypto::b64_decode(theirs).map_err(|_| AppError::bad_request("bad session key"))?;
    if theirs.len() != 32 {
        return Err(AppError::bad_request("bad session key"));
    }
    let prk = agree_ephemeral(
        mine.private,
        &UnparsedPublicKey::new(&X25519, theirs),
        |shared| hkdf::Salt::new(hkdf::HKDF_SHA256, sid.as_bytes()).extract(shared),
    )
    .map_err(|_| AppError::bad_request("bad session key"))?;
    Ok(Keys {
        sid: sid.to_string(),
        to_host: expand(&prk, transcript, b"to-host")?,
        to_controller: expand(&prk, transcript, b"to-controller")?,
    })
}

fn nonce(channel: u8, seq: u64) -> Nonce {
    let mut n = [0u8; 12];
    n[0] = channel;
    n[4..].copy_from_slice(&seq.to_be_bytes());
    Nonce::assume_unique_for_key(n)
}

impl Keys {
    fn aad(&self, channel: u8) -> String {
        format!("dpp-remote|{}|{channel}", self.sid)
    }

    fn seal(
        &self,
        key: &LessSafeKey,
        channel: u8,
        seq: u64,
        mut data: Vec<u8>,
    ) -> AppResult<Vec<u8>> {
        key.seal_in_place_append_tag(nonce(channel, seq), Aad::from(self.aad(channel)), &mut data)
            .map_err(|_| AppError::internal("encryption failed"))?;
        Ok(data)
    }

    fn open(&self, key: &LessSafeKey, channel: u8, seq: u64, sealed: &[u8]) -> AppResult<Vec<u8>> {
        let mut data = sealed.to_vec();
        let len = key
            .open_in_place(nonce(channel, seq), Aad::from(self.aad(channel)), &mut data)
            .map_err(|_| AppError::bad_request("cannot decrypt the session message"))?
            .len();
        data.truncate(len);
        Ok(data)
    }

    pub fn seal_to_host(&self, channel: u8, seq: u64, data: Vec<u8>) -> AppResult<Vec<u8>> {
        self.seal(&self.to_host, channel, seq, data)
    }
    pub fn open_from_controller(&self, channel: u8, seq: u64, sealed: &[u8]) -> AppResult<Vec<u8>> {
        self.open(&self.to_host, channel, seq, sealed)
    }
    pub fn seal_to_controller(&self, channel: u8, seq: u64, data: Vec<u8>) -> AppResult<Vec<u8>> {
        self.seal(&self.to_controller, channel, seq, data)
    }
    pub fn open_from_host(&self, channel: u8, seq: u64, sealed: &[u8]) -> AppResult<Vec<u8>> {
        self.open(&self.to_controller, channel, seq, sealed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(sid: &str) -> (Keys, Keys) {
        let a = ephemeral().unwrap();
        let b = ephemeral().unwrap();
        let (pa, pb) = (a.public.clone(), b.public.clone());
        let t = transcript("n", "a", "b", sid, &pa, &pb);
        (
            derive(a, &pb, sid, &t).unwrap(),
            derive(b, &pa, sid, &t).unwrap(),
        )
    }

    #[test]
    fn both_sides_agree_and_messages_are_bound_to_channel_and_number() {
        let (controller, host) = pair("s1");
        let sealed = controller
            .seal_to_host(INPUT, 1, b"password".to_vec())
            .unwrap();
        assert!(!sealed.windows(8).any(|w| w == b"password"));
        assert_eq!(
            host.open_from_controller(INPUT, 1, &sealed).unwrap(),
            b"password"
        );
        // Другой номер, другой канал, другое направление и другой сеанс не открываются.
        assert!(host.open_from_controller(INPUT, 2, &sealed).is_err());
        assert!(host.open_from_controller(FRAME, 1, &sealed).is_err());
        assert!(controller.open_from_host(INPUT, 1, &sealed).is_err());
        let (_, other) = pair("s1");
        assert!(other.open_from_controller(INPUT, 1, &sealed).is_err());
    }
}
