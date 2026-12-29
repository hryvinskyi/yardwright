//! How a refusal about an item's value or its files is answered.

use axum::http::StatusCode;

use yw_domain::item::{FileRefused, ItemError};

/// The HTTP status of a refusal of an item's value or change: a value the request got wrong is
/// unprocessable, a hold the item does not have is not found, and a change the item's state does
/// not allow conflicts with it; a stored item whose stage does not go with its claim state is the
/// service's failure.
pub(super) fn item_status(refused: &ItemError) -> StatusCode {
    match refused {
        ItemError::HoldNotFound { .. } => StatusCode::NOT_FOUND,
        ItemError::ClaimedItemCannotBeDropped
        | ItemError::ItemNotOpen { .. }
        | ItemError::InvalidStageMove { .. }
        | ItemError::EvidenceNotAccepted { .. }
        | ItemError::QaNotAccepted { .. }
        | ItemError::HoldAlreadyMet { .. }
        | ItemError::SummaryEditedMeanwhile
        | ItemError::LinkStays => StatusCode::CONFLICT,
        ItemError::StageMismatch { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        ItemError::Severity
        | ItemError::NotInList { .. }
        | ItemError::ListedName
        | ItemError::Summary
        | ItemError::Note
        | ItemError::Reaction
        | ItemError::FileName
        | ItemError::SendingKey
        | ItemError::FileKind
        | ItemError::Reason
        | ItemError::Evidence
        | ItemError::EvidenceDigest
        | ItemError::Environment
        | ItemError::HoldText
        | ItemError::QaResult
        | ItemError::QaSummary
        | ItemError::Milestone
        | ItemError::LinkKind
        | ItemError::SimilarAnswer
        | ItemError::StageName
        | ItemError::Rank
        | ItemError::RanksOutOfOrder { .. }
        | ItemError::LinkToItself => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// The HTTP status of a file that is not attached, not sent with a note or not removed: one that is
/// too large has a status of its own, one there is no room for and one that is not waiting for the
/// note conflict with what is there, another member's is forbidden, and one that holds nothing or
/// reuses a key is unprocessable.
pub(super) const fn file_status(refused: &FileRefused) -> StatusCode {
    match refused {
        FileRefused::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        FileRefused::TooMany { .. }
        | FileRefused::TooManyOnNote
        | FileRefused::Gone { .. }
        | FileRefused::Full { .. } => StatusCode::CONFLICT,
        FileRefused::NotYours => StatusCode::FORBIDDEN,
        FileRefused::Empty | FileRefused::KeyTaken => StatusCode::UNPROCESSABLE_ENTITY,
    }
}
