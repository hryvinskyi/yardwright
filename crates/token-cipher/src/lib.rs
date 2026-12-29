//! Encryption at rest of the tracker tokens members store: XChaCha20-Poly1305 under one key of 32
//! bytes, a fresh 24-byte nonce for every seal, the project and the member as associated data so a
//! row opens for its owner alone, and the key's id on every row so a row of another key is told
//! apart without trying it.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

use std::fmt;
use std::sync::Arc;

use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use thiserror::Error;
use zeroize::Zeroizing;

use yw_app::ports::{KeyId, SealError, SealedToken, TokenOwner, TokenSealer};
use yw_app::tracker_token::TrackerToken;

/// The length of a key, in bytes.
pub const KEY_BYTES: usize = 32;

/// The length of a nonce, in bytes.
pub const NONCE_BYTES: usize = 24;

/// What every associated data starts with, so a ciphertext of this crate opens as nothing else.
const CONTEXT: &[u8] = b"yw tracker token v1\0";

/// Why a key could not be taken or a token sealed.
#[derive(Debug, Error)]
pub enum CipherError {
    /// The key is not exactly 32 bytes.
    #[error("a token key is exactly 32 bytes; this one is {length}")]
    KeyLength {
        /// Its length.
        length: usize,
    },
    /// No nonce could be drawn.
    #[error("no random nonce could be drawn")]
    Nonce(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The cipher failed.
    #[error("the token could not be encrypted")]
    Seal,
}

/// The key tokens are sealed under. Its bytes are wiped when it is dropped, and it never prints.
pub struct TokenKey(Zeroizing<[u8; KEY_BYTES]>);

impl TokenKey {
    /// The key these bytes are.
    ///
    /// # Errors
    /// [`CipherError::KeyLength`] unless there are exactly [`KEY_BYTES`] of them.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CipherError> {
        let key: [u8; KEY_BYTES] = bytes.try_into().map_err(|_| CipherError::KeyLength {
            length: bytes.len(),
        })?;
        Ok(Self(Zeroizing::new(key)))
    }

    /// Its id: the first eight bytes of its SHA-256.
    pub fn id(&self) -> KeyId {
        let digest = Sha256::digest(self.0.as_slice());
        let mut id = [0; 8];
        id.copy_from_slice(&digest[..8]);
        KeyId::from_bytes(id)
    }
}

impl fmt::Debug for TokenKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TokenKey(***)")
    }
}

/// Where the nonces come from.
pub trait NonceSource: Send + Sync {
    /// A nonce never drawn before.
    ///
    /// # Errors
    /// [`CipherError::Nonce`] when none can be drawn.
    fn nonce(&self) -> Result<[u8; NONCE_BYTES], CipherError>;
}

/// Nonces from the operating system's random source.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsNonces;

impl NonceSource for OsNonces {
    fn nonce(&self) -> Result<[u8; NONCE_BYTES], CipherError> {
        let nonce = XNonce::try_generate().map_err(|error| CipherError::Nonce(Box::new(error)))?;
        Ok(nonce.into())
    }
}

/// Seals tokens with XChaCha20-Poly1305 under one key.
pub struct XChaChaSealer {
    cipher: XChaCha20Poly1305,
    key: KeyId,
    nonces: Arc<dyn NonceSource>,
}

impl XChaChaSealer {
    /// A sealer under `key`, drawing its nonces from `nonces`.
    pub fn new(key: TokenKey, nonces: Arc<dyn NonceSource>) -> Self {
        Self {
            cipher: XChaCha20Poly1305::new(<&Key>::from(&*key.0)),
            key: key.id(),
            nonces,
        }
    }
}

/// The associated data of a token of `owner`.
fn associated(owner: TokenOwner) -> Vec<u8> {
    [
        CONTEXT,
        &owner.project.get().to_be_bytes(),
        &owner.member.get().to_be_bytes(),
    ]
    .concat()
}

impl TokenSealer for XChaChaSealer {
    fn key(&self) -> KeyId {
        self.key
    }

    fn seal(&self, token: &TrackerToken, owner: TokenOwner) -> Result<SealedToken, SealError> {
        let nonce = XNonce::from(
            self.nonces
                .nonce()
                .map_err(|error| SealError(Box::new(error)))?,
        );
        let aad = associated(owner);
        let ciphertext = self
            .cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: token.expose().as_bytes(),
                    aad: &aad,
                },
            )
            .map_err(|_| SealError(Box::new(CipherError::Seal)))?;
        Ok(SealedToken {
            key: self.key,
            nonce: nonce.to_vec(),
            ciphertext,
        })
    }

    fn open(&self, sealed: &SealedToken, owner: TokenOwner) -> Option<TrackerToken> {
        if sealed.key != self.key {
            return None;
        }
        let nonce: [u8; NONCE_BYTES] = sealed.nonce.as_slice().try_into().ok()?;
        let aad = associated(owner);
        let opened = Zeroizing::new(
            self.cipher
                .decrypt(
                    &XNonce::from(nonce),
                    Payload {
                        msg: &sealed.ciphertext,
                        aad: &aad,
                    },
                )
                .ok()?,
        );
        TrackerToken::from_bytes(&opened).ok()
    }
}

#[cfg(test)]
mod tests;
