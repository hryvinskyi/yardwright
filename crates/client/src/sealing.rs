//! The seal over what a page and a machine of the same member write to each other, so that whoever
//! carries it between them neither reads nor changes it.
//!
//! The machine shows a code and the person types it into the page. Both derive one key of it and of
//! the checkout, with HKDF-SHA-256, and seal with AES-256-GCM. A sealed text is base64url without
//! padding over the nonce, the ciphertext and the tag. What it was sealed for is authenticated with
//! it: an ask of the page for a checkout, or the machine's answer to one ask. The page does the same
//! in JavaScript, so any change here has to be made there as well.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, Salt};
use ring::rand::SecureRandom;
use thiserror::Error;
use zeroize::Zeroizing;

use yw_domain::session::CheckoutToken;

/// The signs of a code, by the five bits each stands for: no `0`, `1`, `I` or `O`, which are read
/// for one another.
const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

/// How many random bytes a code is made of, five bits a sign.
const CODE_BYTES: usize = 10;

/// What a key is derived for, so that the same code gives another key to any other use.
const KEY_INFO: &[u8] = b"yw commands from the browser, 1";

/// The secret a machine shows and a person types into the page: 16 signs, 80 random bits. It is
/// wiped from memory when it is dropped, and its `Debug` form shows none of it.
pub struct Code(Zeroizing<[u8; Code::SIGNS]>);

/// Why a typed text is not a code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a code is 16 of the signs 2 to 9 and A to Z without I and O")]
pub struct NotACode;

impl Code {
    /// How many signs a code has.
    pub const SIGNS: usize = 16;

    /// How many signs are shown together.
    const GROUP: usize = 4;

    /// A new code.
    ///
    /// # Errors
    /// [`SealingError::NoRandomBytes`] when `random` gives none.
    pub fn draw(random: &dyn SecureRandom) -> Result<Self, SealingError> {
        let mut bytes = Zeroizing::new([0; CODE_BYTES]);
        fill(random, bytes.as_mut_slice())?;
        Ok(Self::of(&bytes))
    }

    fn of(bytes: &[u8; CODE_BYTES]) -> Self {
        let mut rest = bytes
            .iter()
            .fold(0_u128, |bits, byte| (bits << 8) | u128::from(*byte));
        let mut signs = Zeroizing::new([0; Self::SIGNS]);
        for sign in signs.iter_mut().rev() {
            *sign = ALPHABET[(rest % 32) as usize];
            rest /= 32;
        }
        Self(signs)
    }

    /// Reads a code as a person types it: spaces and `-` anywhere, in capitals or not.
    ///
    /// # Errors
    /// [`NotACode`] when what remains is not exactly 16 signs of the alphabet.
    pub fn parse(typed: &str) -> Result<Self, NotACode> {
        let mut typed = typed
            .bytes()
            .filter(|byte| !matches!(byte, b' ' | b'-'))
            .map(|byte| byte.to_ascii_uppercase());
        let mut signs = Zeroizing::new([0; Self::SIGNS]);
        for sign in signs.iter_mut() {
            *sign = typed
                .next()
                .filter(|byte| ALPHABET.contains(byte))
                .ok_or(NotACode)?;
        }
        match typed.next() {
            None => Ok(Self(signs)),
            Some(_) => Err(NotACode),
        }
    }

    /// The code itself, in groups joined with `-`, for the terminal of the machine only.
    #[must_use]
    pub fn grouped(&self) -> Zeroizing<String> {
        // The whole length at once: text that grows leaves copies of itself that nobody wipes.
        let length = Self::SIGNS + Self::SIGNS / Self::GROUP - 1;
        let mut text = Zeroizing::new(String::with_capacity(length));
        for (at, sign) in self.0.iter().enumerate() {
            if at > 0 && at % Self::GROUP == 0 {
                text.push('-');
            }
            text.push(char::from(*sign));
        }
        text
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Code(..)")
    }
}

/// What names one ask of the page: random bytes that lie under its seal. The answer is sealed to
/// them, so it answers no other ask. Shown as lowercase hexadecimal characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AskNumber([u8; AskNumber::BYTES]);

impl AskNumber {
    /// How many bytes a number has.
    pub const BYTES: usize = 16;
}

impl fmt::Display for AskNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// Why something could not be sealed. It tells nothing of what it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SealingError {
    /// The source of randomness gave no bytes.
    #[error("the system gave no random bytes")]
    NoRandomBytes,
    /// The cipher took neither the key nor the text, which is so only for a text of many gigabytes.
    #[error("the cipher refused to seal")]
    Refused,
}

/// A sealed text did not open. Whether it was cut, changed, or sealed with another code, for another
/// checkout or for something else is not told, so that nobody learns it by trying.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the sealed text does not open")]
pub struct NotOpened;

/// The key of one code and one checkout. The cipher keeps the key to itself, so it cannot be wiped
/// from here: a seal is to live no longer than its code is good for.
pub struct Seal {
    key: LessSafeKey,
    checkout: CheckoutToken,
}

impl Seal {
    /// Derives the key of `code` for `checkout`.
    ///
    /// # Errors
    /// [`SealingError::Refused`] when no key can be derived, which no code and checkout bring about.
    pub fn new(code: &Code, checkout: &CheckoutToken) -> Result<Self, SealingError> {
        let secret = Salt::new(HKDF_SHA256, checkout.as_str().as_bytes()).extract(&*code.0);
        let key = secret
            .expand(&[KEY_INFO], &AES_256_GCM)
            .map_err(|_| SealingError::Refused)?;
        Ok(Self {
            key: LessSafeKey::new(UnboundKey::from(key)),
            checkout: checkout.clone(),
        })
    }

    /// Seals an ask of the page, under a new number.
    ///
    /// # Errors
    /// [`SealingError`] when `random` gives no bytes or the body is too long for the cipher.
    pub fn seal_ask(
        &self,
        body: &[u8],
        random: &dyn SecureRandom,
    ) -> Result<(AskNumber, String), SealingError> {
        let mut number = AskNumber([0; AskNumber::BYTES]);
        fill(random, &mut number.0)?;
        let sealed = self.ask_with(&number, new_nonce(random)?, body)?;
        Ok((number, sealed))
    }

    /// Opens an ask of the page: its number and its body.
    ///
    /// # Errors
    /// [`NotOpened`] when the text is not an ask sealed with this code for this checkout.
    pub fn open_ask(&self, sealed: &str) -> Result<(AskNumber, Vec<u8>), NotOpened> {
        let plain = self.open(&self.of_ask(), sealed)?;
        let (number, body) = plain.split_first_chunk().ok_or(NotOpened)?;
        Ok((AskNumber(*number), body.to_vec()))
    }

    /// Seals the machine's answer to the ask with this number.
    ///
    /// # Errors
    /// [`SealingError`] when `random` gives no bytes or the body is too long for the cipher.
    pub fn seal_answer(
        &self,
        number: &AskNumber,
        body: &[u8],
        random: &dyn SecureRandom,
    ) -> Result<String, SealingError> {
        self.answer_with(number, new_nonce(random)?, body)
    }

    /// Opens the machine's answer to the ask with this number.
    ///
    /// # Errors
    /// [`NotOpened`] when the text is not an answer to that ask, sealed with this code for this
    /// checkout.
    pub fn open_answer(&self, number: &AskNumber, sealed: &str) -> Result<Vec<u8>, NotOpened> {
        self.open(&self.of_answer(number), sealed)
    }

    fn ask_with(
        &self,
        number: &AskNumber,
        nonce: [u8; NONCE_LEN],
        body: &[u8],
    ) -> Result<String, SealingError> {
        let plain = [number.0.as_slice(), body].concat();
        self.seal(&self.of_ask(), nonce, &plain)
    }

    fn answer_with(
        &self,
        number: &AskNumber,
        nonce: [u8; NONCE_LEN],
        body: &[u8],
    ) -> Result<String, SealingError> {
        self.seal(&self.of_answer(number), nonce, body)
    }

    fn of_ask(&self) -> String {
        format!("ask\n{}", self.checkout)
    }

    fn of_answer(&self, number: &AskNumber) -> String {
        format!("answer\n{}\n{number}", self.checkout)
    }

    /// Seals `plain` for `purpose`. A nonce given twice under one key gives the key's secrets away,
    /// so every caller outside this module gets a new one drawn for it.
    fn seal(
        &self,
        purpose: &str,
        nonce: [u8; NONCE_LEN],
        plain: &[u8],
    ) -> Result<String, SealingError> {
        let mut text = plain.to_vec();
        let tag = self
            .key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(purpose.as_bytes()),
                &mut text,
            )
            .map_err(|_| SealingError::Refused)?;
        Ok(URL_SAFE_NO_PAD.encode([nonce.as_slice(), &text, tag.as_ref()].concat()))
    }

    fn open(&self, purpose: &str, sealed: &str) -> Result<Vec<u8>, NotOpened> {
        let mut bytes = URL_SAFE_NO_PAD.decode(sealed).map_err(|_| NotOpened)?;
        let (nonce, text) = bytes.split_first_chunk_mut().ok_or(NotOpened)?;
        let nonce = Nonce::assume_unique_for_key(*nonce);
        self.key
            .open_in_place(nonce, Aad::from(purpose.as_bytes()), text)
            .map(|plain| plain.to_vec())
            .map_err(|_| NotOpened)
    }
}

fn new_nonce(random: &dyn SecureRandom) -> Result<[u8; NONCE_LEN], SealingError> {
    let mut nonce = [0; NONCE_LEN];
    fill(random, &mut nonce)?;
    Ok(nonce)
}

fn fill(random: &dyn SecureRandom, bytes: &mut [u8]) -> Result<(), SealingError> {
    random.fill(bytes).map_err(|_| SealingError::NoRandomBytes)
}

#[cfg(test)]
#[path = "sealing_tests.rs"]
mod tests;
