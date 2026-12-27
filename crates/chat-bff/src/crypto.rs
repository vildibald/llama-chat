//! Encryption of credentials at rest, with a key derived from `security.secret`.

use anyhow::{Context, Result, anyhow};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use hkdf::Hkdf;
use sha2::Sha256;

use crate::config::Secret;

const NONCE_LEN: usize = 12;

/// Not the secret itself: another use of it gets its own label, so that a weakness in one does not
/// affect the other.
const LABEL: &[u8] = b"llama-chat encryption v1";

pub struct Keys {
    cipher: ChaCha20Poly1305,
}

impl Keys {
    /// # Errors
    ///
    /// When the secret is not base64, which the validation of the config rules out.
    pub fn derive(secret: &Secret) -> Result<Self> {
        let secret = STANDARD
            .decode(secret.expose())
            .context("security.secret is not valid base64")?;
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(None, &secret)
            .expand(LABEL, &mut key)
            .map_err(|_| anyhow!("deriving the encryption key"))?;
        Ok(Self {
            cipher: ChaCha20Poly1305::new(&key.into()),
        })
    }

    /// `owner` names what the secret belongs to. Decrypting needs the same name, so a value copied
    /// to another row is rejected.
    ///
    /// # Errors
    ///
    /// When the secret is too long for the cipher.
    pub fn encrypt(&self, owner: &str, secret: &Secret) -> Result<Vec<u8>> {
        let nonce: [u8; NONCE_LEN] = rand::random();
        let payload = Payload {
            msg: secret.expose().as_bytes(),
            aad: owner.as_bytes(),
        };
        let sealed = self
            .cipher
            .encrypt(&Nonce::from(nonce), payload)
            .map_err(|_| anyhow!("encrypting the key of {owner}"))?;
        Ok([&nonce[..], &sealed].concat())
    }

    /// # Errors
    ///
    /// When the data was changed, or encrypted for another owner or with another secret.
    pub fn decrypt(&self, owner: &str, data: &[u8]) -> Result<Secret> {
        let failed =
            || anyhow!("cannot decrypt the API key; it was saved with another security.secret");
        let (nonce, sealed) = data.split_first_chunk::<NONCE_LEN>().ok_or_else(failed)?;
        let payload = Payload {
            msg: sealed,
            aad: owner.as_bytes(),
        };
        let plain = self
            .cipher
            .decrypt(&Nonce::from(*nonce), payload)
            .map_err(|_| failed())?;
        Ok(Secret::new(String::from_utf8(plain).map_err(|_| failed())?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(byte: u8) -> Keys {
        Keys::derive(&Secret::new(STANDARD.encode([byte; 32]))).unwrap()
    }

    #[test]
    fn decrypts_what_it_encrypted() {
        let secret = Secret::new("sk-llb-0123456789");
        let data = keys(1).encrypt("user/1", &secret).unwrap();
        // A second instance: the keys depend only on the configured secret.
        assert_eq!(keys(1).decrypt("user/1", &data).unwrap(), secret);
        assert!(!data.windows(8).any(|w| w == b"sk-llb-0"));
    }

    #[test]
    fn encrypting_twice_gives_different_data() {
        let secret = Secret::new("x");
        let keys = keys(1);
        assert_ne!(
            keys.encrypt("a", &secret).unwrap(),
            keys.encrypt("a", &secret).unwrap()
        );
    }

    #[test]
    fn rejects_tampering_a_wrong_secret_and_a_wrong_owner() {
        let data = keys(1).encrypt("a", &Secret::new("x")).unwrap();
        for i in 0..data.len() {
            let mut bad = data.clone();
            bad[i] ^= 1;
            assert!(keys(1).decrypt("a", &bad).is_err(), "byte {i}");
        }
        assert!(keys(1).decrypt("a", &data[..5]).is_err());
        assert!(keys(2).decrypt("a", &data).is_err());
        assert!(keys(1).decrypt("b", &data).is_err());
    }
}
