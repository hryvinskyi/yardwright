//! Why what a document says about the code is not taken for checked.

use std::collections::BTreeSet;

use thiserror::Error;

use yw_domain::statement::{AddressText, CheckLevel, DoubtReason, GoneReason};

use super::document::ShownParagraphs;

/// Why a check of a statement is not stored. Nothing of the request was done.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StatementRefused {
    /// The document has no such paragraph.
    #[error("the document has no such paragraph now; read it again, and check what it says")]
    ParagraphUnknown {
        /// Those that it has.
        there: ShownParagraphs,
    },
    /// Some addresses have no proof.
    #[error(
        "what the paragraph says cannot be checked for {}; correct the paragraph, name a level that there is, or leave the address out when the statement does not rest on it",
        listed(lacking)
    )]
    EvidenceIncomplete {
        /// They, with what is lacking. Never empty.
        lacking: Vec<(AddressText, Lack)>,
    },
    /// The machine saw something else in the same commit than the server.
    #[error(
        "'{address}' is another one in the code graph of this commit than on your machine; check the commit as it is, without changes that are in no commit"
    )]
    EvidenceDiffers {
        /// The address.
        address: AddressText,
    },
    /// Whoever asks does not read the repository, or the project has none of this name. No difference is made
    /// between the two.
    #[error(
        "'{address}' leads to a repository that is not open to you, so somebody else has to check the paragraph"
    )]
    RepositoryClosed {
        /// The address.
        address: AddressText,
    },
    /// An address is asked for in a way that nothing can answer.
    #[error("'{address}': {fault}")]
    AddressInvalid {
        /// The address.
        address: AddressText,
        /// What is wrong.
        fault: AddressFault,
    },
    /// The paragraph names no code, and the request names none either.
    #[error("the paragraph names no code that it could be checked against; name what it rests on")]
    NoCode,
    /// The paragraph rests on more than one check can hold.
    #[error("the paragraph has {count} addresses, and a check holds at most {most}")]
    TooMany {
        /// How many there are.
        count: usize,
        /// How many there may be.
        most: usize,
    },
}

/// What is wrong with the way in which an address is asked for.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AddressFault {
    /// It is to be left out, and is not there.
    #[error("the paragraph has no such address to leave out")]
    NotInParagraph,
    /// It is to be left out and to be checked.
    #[error("it cannot be both checked and left out")]
    LeftOutToo,
    /// It is given twice.
    #[error("it is given twice")]
    Twice,
    /// Only a call is looked at on the level of behaviour, and a call on no other.
    #[error("what code does is checked with the function that it calls, and only that is")]
    LevelOfCall,
    /// Its proof is on another level than it is asked for on.
    #[error("its proof is not on the level that is asked for")]
    OtherLevel,
    /// It comes with a proof and without the commit that the proof is of.
    #[error("a proof needs its repository and the commit that it was made in")]
    NoCommit,
    /// Its ends are in two repositories.
    #[error("the two functions are in different repositories")]
    Apart,
}

/// What is lacking for a proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lack {
    /// Nothing is there.
    Gone(GoneReason),
    /// Nothing of this name was ever there.
    NotFound,
    /// One function does not call the other.
    NoCall,
    /// Nothing sure is known of it.
    Unknown(DoubtReason),
    /// It has no proof on the level that is asked for, and has one on these.
    Levels(BTreeSet<CheckLevel>),
}

impl StatementRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::ParagraphUnknown { .. } => "paragraph_unknown",
            Self::EvidenceIncomplete { .. } => "evidence_incomplete",
            Self::EvidenceDiffers { .. } => "evidence_differs",
            Self::RepositoryClosed { .. } => "repository_closed",
            Self::AddressInvalid { .. } => "address_invalid",
            Self::NoCode => "statement_without_code",
            Self::TooMany { .. } => "statement_too_large",
        }
    }
}

/// The first ones of these addresses, in quotes.
fn listed(lacking: &[(AddressText, Lack)]) -> String {
    const MOST: usize = 5;
    let first = lacking.iter().take(MOST);
    let first: Vec<String> = first.map(|(address, _)| format!("'{address}'")).collect();
    let rest = match lacking.len().saturating_sub(MOST) {
        0 => "",
        _ => " and others",
    };
    format!("{}{rest}", first.join(", "))
}
