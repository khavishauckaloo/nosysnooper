//! PIN hashing, sealing of evidence and relay envelopes, and random tokens.

use aes_gcm::{Aes256Gcm, KeyInit};
use anyhow::{anyhow, Result};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use chacha20poly1305::{aead::{Aead, Payload}, XChaCha20Poly1305};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

/// URL-safe random token with `N` bytes of entropy.
pub fn token<const N: usize>() -> String {
    B64.encode(random_bytes::<N>())
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Comparison whose timing does not depend on where the inputs differ.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn hash_secret(secret: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default().hash_password(secret.as_bytes(), &salt).map_err(|e| anyhow!("{e}"))?.to_string())
}

pub fn verify_secret(secret: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(secret.as_bytes(), &h).is_ok())
}

/// Ten characters without look-alikes, shown once when a PIN is set.
pub fn recovery_code() -> String {
    const A: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"; // 32 symbols, so no modulo bias
    let c: String = random_bytes::<10>().iter().map(|b| A[*b as usize % 32] as char).collect();
    format!("{}-{}", &c[..5], &c[5..])
}

/// Evidence at rest: XChaCha20-Poly1305, output is nonce || ciphertext.
/// `aad` binds the blob to its incident so files cannot be swapped.
pub fn seal(key: &[u8; 32], aad: &str, data: &[u8]) -> Result<Vec<u8>> {
    let nonce = random_bytes::<24>();
    let ct = XChaCha20Poly1305::new(key.into())
        .encrypt(&nonce.into(), Payload { msg: data, aad: aad.as_bytes() })
        .map_err(|_| anyhow!("encryption failed"))?;
    Ok([nonce.to_vec(), ct].concat())
}

pub fn open(key: &[u8; 32], aad: &str, blob: &[u8]) -> Result<Vec<u8>> {
    if blob.len() < 24 {
        return Err(anyhow!("sealed data is truncated"));
    }
    let (nonce, ct) = blob.split_at(24);
    let nonce: [u8; 24] = nonce.try_into()?;
    XChaCha20Poly1305::new(key.into())
        .decrypt(&nonce.into(), Payload { msg: ct, aad: aad.as_bytes() })
        .map_err(|_| anyhow!("data is corrupt or was tampered with"))
}

/// Relay envelopes: AES-256-GCM because Android ships it natively.
/// Output is a 12 byte nonce || ciphertext.
pub fn seal_gcm(key: &[u8; 32], aad: &str, data: &[u8]) -> Result<Vec<u8>> {
    let nonce = random_bytes::<12>();
    let ct = Aes256Gcm::new(key.into())
        .encrypt(&nonce.into(), Payload { msg: data, aad: aad.as_bytes() })
        .map_err(|_| anyhow!("encryption failed"))?;
    Ok([nonce.to_vec(), ct].concat())
}

pub fn open_gcm(key: &[u8; 32], aad: &str, blob: &[u8]) -> Result<Vec<u8>> {
    if blob.len() < 12 {
        return Err(anyhow!("envelope is truncated"));
    }
    let (nonce, ct) = blob.split_at(12);
    let nonce: [u8; 12] = nonce.try_into()?;
    Aes256Gcm::new(key.into())
        .decrypt(&nonce.into(), Payload { msg: ct, aad: aad.as_bytes() })
        .map_err(|_| anyhow!("envelope failed authentication"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_round_trip() {
        let h = hash_secret("4821").unwrap();
        assert!(verify_secret("4821", &h));
        assert!(!verify_secret("4822", &h));
        assert!(!h.contains("4821"));
    }

    #[test]
    fn sealing_detects_tampering_and_swapping() {
        let k = random_bytes::<32>();
        for (s, o) in [(seal as fn(&[u8; 32], &str, &[u8]) -> Result<Vec<u8>>, open as fn(&[u8; 32], &str, &[u8]) -> Result<Vec<u8>>), (seal_gcm, open_gcm)] {
            let mut b = s(&k, "a", b"photo").unwrap();
            assert_eq!(o(&k, "a", &b).unwrap(), b"photo");
            assert!(o(&k, "b", &b).is_err());
            *b.last_mut().unwrap() ^= 1;
            assert!(o(&k, "a", &b).is_err());
        }
    }
}
