//! What a paragraph of a document says about the code, who checked it against the code, and whether the code is
//! still the same.
//!
//! A statement is a paragraph by what it says, wherever it stands in its document. Where an address of it leads,
//! and the proof of what is there, others find out; here it is said what follows from that.

mod address;
mod check;
mod ruling;
mod verdict;

pub use address::{
    AddressText, AddressTextError, CheckLevel, CheckedAddress, CodeProof, KnownAddress, ProofRules,
    ProofRulesError, ProofSource,
};
pub use check::{
    CheckWords, CheckWordsError, InForce, KeptCheck, ParagraphDigest, ParagraphDigestError,
    StatementCheck,
};
pub use ruling::{JudgedCheck, Ruling, takes_force};
pub use verdict::{AddressVerdict, ChangeReason, CodeNow, DoubtReason, GoneReason, StatementState};
