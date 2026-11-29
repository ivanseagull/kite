//! Master password and encryption at rest.
//!
//! Argon2id turns the password into 64 bytes. The first 32 are the AES-256-GCM
//! key, the last 32 are stored as a verifier, so a wrong password fails before
//! anything is decrypted.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::Rng;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const SALT_LEN: usize = 16;
const KEY_LEN: usize = 32;
const VERIFIER_LEN: usize = 32;
const NONCE_LEN: usize = 12;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("the master password is wrong")]
    WrongPassword,
    #[error("the stored data is not something this vault wrote")]
    Malformed,
    #[error("decryption failed, the data was changed or belongs to another vault")]
    Decrypt,
    #[error("deriving the key failed: {0}")]
    Kdf(String),
}

/// Cost of stretching the password. Stored with the vault, so raising the
/// defaults later does not lock anyone out of an older one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    /// Roughly half a second on a laptop, paid once per unlock.
    fn default() -> Self {
        Self {
            memory_kib: 64 * 1024,
            iterations: 3,
            parallelism: 4,
        }
    }
}

/// The part of a vault that is safe to store in the clear.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultHeader {
    pub salt: [u8; SALT_LEN],
    pub params: KdfParams,
    pub verifier: [u8; VERIFIER_LEN],
}

/// An unlocked vault. Holding one means the password was right.
pub struct Vault {
    cipher: Aes256Gcm,
}

impl Vault {
    /// Returns the vault unlocked, plus the header to store next to it.
    pub fn create(password: &str) -> Result<(Self, VaultHeader), VaultError> {
        Self::create_with(password, KdfParams::default())
    }

    /// Same, with explicit cost. Tests use it to stay fast.
    pub fn create_with(
        password: &str,
        params: KdfParams,
    ) -> Result<(Self, VaultHeader), VaultError> {
        let mut salt = [0u8; SALT_LEN];
        rand::rng().fill_bytes(&mut salt);

        let derived = derive(password, &salt, params)?;
        let header = VaultHeader {
            salt,
            params,
            verifier: verifier_of(&derived),
        };
        Ok((Self::from_derived(&derived), header))
    }

    pub fn unlock(password: &str, header: &VaultHeader) -> Result<Self, VaultError> {
        let derived = derive(password, &header.salt, header.params)?;
        let verifier = verifier_of(&derived);
        if verifier.ct_eq(&header.verifier).unwrap_u8() != 1 {
            return Err(VaultError::WrongPassword);
        }
        Ok(Self::from_derived(&derived))
    }

    /// Returns the nonce followed by the ciphertext.
    ///
    /// `context` goes into the AAD, so bytes sealed as a session will not open
    /// as an api_hash. Pass whatever names the slot they live in.
    pub fn seal(&self, context: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, VaultError> {
        let mut nonce = [0u8; NONCE_LEN];
        rand::rng().fill_bytes(&mut nonce);

        let payload = Payload {
            msg: plaintext,
            aad: context,
        };
        let ciphertext = self
            .cipher
            .encrypt(&Nonce::from(nonce), payload)
            .map_err(|_| VaultError::Decrypt)?;

        let mut sealed = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&ciphertext);
        Ok(sealed)
    }

    /// Reverses [`Vault::seal`]. The plaintext is wiped when it drops.
    pub fn open(&self, context: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        if sealed.len() <= NONCE_LEN {
            return Err(VaultError::Malformed);
        }
        let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
        let nonce = Nonce::try_from(nonce).map_err(|_| VaultError::Malformed)?;

        let payload = Payload {
            msg: ciphertext,
            aad: context,
        };
        let plaintext = self
            .cipher
            .decrypt(&nonce, payload)
            .map_err(|_| VaultError::Decrypt)?;
        Ok(Zeroizing::new(plaintext))
    }

    fn from_derived(derived: &Zeroizing<[u8; KEY_LEN + VERIFIER_LEN]>) -> Self {
        Self {
            cipher: Aes256Gcm::new_from_slice(&derived[..KEY_LEN])
                .expect("a 32 byte slice is a valid AES-256 key"),
        }
    }
}

impl std::fmt::Debug for Vault {
    /// Never the key, so it cannot reach a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Vault { unlocked }")
    }
}

fn derive(
    password: &str,
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN + VERIFIER_LEN]>, VaultError> {
    let params = Params::new(
        params.memory_kib,
        params.iterations,
        params.parallelism,
        Some(KEY_LEN + VERIFIER_LEN),
    )
    .map_err(|e| VaultError::Kdf(e.to_string()))?;

    let mut derived = Zeroizing::new([0u8; KEY_LEN + VERIFIER_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, derived.as_mut())
        .map_err(|e| VaultError::Kdf(e.to_string()))?;
    Ok(derived)
}

fn verifier_of(derived: &Zeroizing<[u8; KEY_LEN + VERIFIER_LEN]>) -> [u8; VERIFIER_LEN] {
    let mut verifier = [0u8; VERIFIER_LEN];
    verifier.copy_from_slice(&derived[KEY_LEN..]);
    verifier
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cheapest Argon2 accepts. The real cost would add half a second to
    /// every test and prove nothing.
    fn test_params() -> KdfParams {
        KdfParams {
            memory_kib: 8,
            iterations: 1,
            parallelism: 1,
        }
    }

    fn vault() -> (Vault, VaultHeader) {
        Vault::create_with("correct horse", test_params()).unwrap()
    }

    #[test]
    fn sealed_data_comes_back_unchanged() {
        let (vault, _) = vault();
        let sealed = vault.seal(b"session", b"telegram session blob").unwrap();
        let opened = vault.open(b"session", &sealed).unwrap();
        assert_eq!(opened.as_slice(), b"telegram session blob");
    }

    #[test]
    fn the_plaintext_is_not_in_the_sealed_bytes() {
        let (vault, _) = vault();
        let sealed = vault.seal(b"session", b"telegram session blob").unwrap();
        assert!(!sealed.windows(8).any(|w| w == b"telegram"));
    }

    #[test]
    fn the_same_plaintext_seals_differently_every_time() {
        let (vault, _) = vault();
        let first = vault.seal(b"session", b"same").unwrap();
        let second = vault.seal(b"session", b"same").unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn the_right_password_unlocks_an_existing_vault() {
        let (first, header) = vault();
        let sealed = first.seal(b"session", b"payload").unwrap();

        let second = Vault::unlock("correct horse", &header).unwrap();
        assert_eq!(
            second.open(b"session", &sealed).unwrap().as_slice(),
            b"payload"
        );
    }

    #[test]
    fn a_wrong_password_is_rejected() {
        let (_, header) = vault();
        assert!(matches!(
            Vault::unlock("correct hose", &header),
            Err(VaultError::WrongPassword)
        ));
    }

    #[test]
    fn two_vaults_with_the_same_password_do_not_share_a_key() {
        let (first, _) = vault();
        let (second, _) = vault();
        let sealed = first.seal(b"session", b"payload").unwrap();
        assert!(second.open(b"session", &sealed).is_err());
    }

    #[test]
    fn a_changed_byte_is_caught() {
        let (vault, _) = vault();
        let mut sealed = vault.seal(b"session", b"payload").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(matches!(
            vault.open(b"session", &sealed),
            Err(VaultError::Decrypt)
        ));
    }

    #[test]
    fn another_context_does_not_open_the_record() {
        let (vault, _) = vault();
        let sealed = vault.seal(b"session", b"payload").unwrap();
        assert!(matches!(
            vault.open(b"api_hash", &sealed),
            Err(VaultError::Decrypt)
        ));
    }

    #[test]
    fn truncated_data_is_rejected_before_decryption() {
        let (vault, _) = vault();
        assert!(matches!(
            vault.open(b"session", &[0u8; NONCE_LEN]),
            Err(VaultError::Malformed)
        ));
    }

    #[test]
    fn the_header_survives_a_round_trip_through_storage() {
        let (_, header) = vault();
        let json = serde_json::to_string(&header).unwrap();
        assert_eq!(serde_json::from_str::<VaultHeader>(&json).unwrap(), header);
    }

    #[test]
    fn the_key_is_not_printed() {
        let (vault, _) = vault();
        assert_eq!(format!("{vault:?}"), "Vault { unlocked }");
    }
}
