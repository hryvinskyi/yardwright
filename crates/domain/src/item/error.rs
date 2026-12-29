//! Why a value of an item is invalid, or why a change to an item is refused.

use thiserror::Error;

use super::ItemStatus;
use super::hold::ItemMilestone;
use super::stage::Stage;
use crate::ids::{HoldId, ItemId};
use crate::settings::ListKind;

/// Why a value of an item is invalid, or why a change to an item is refused. Each has a stable
/// code ([`ItemError::code`]).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ItemError {
    /// The text is not a severity.
    #[error("a severity is S1 (the most severe), S2, S3 or S4")]
    Severity,
    /// The name is not on the list the project's settings declare for its field.
    #[error("{}", not_in_list(*list, name, allowed))]
    NotInList {
        /// The list.
        list: ListKind,
        /// The name as given.
        name: String,
        /// Every name the list holds, in the order the settings write them; empty when the
        /// settings declare no such list.
        allowed: Vec<String>,
    },
    /// A stored name of a list is not 1 to 40 lowercase letters, digits or dashes.
    #[error("a module, environment or work type is 1 to 40 lowercase letters, digits or dashes")]
    ListedName,
    /// The text is not a summary.
    #[error(
        "a summary is at most 8000 characters, with no control characters but line breaks and tabs"
    )]
    Summary,
    /// The item's summary is not the one the change was made from.
    #[error("the item's summary was changed after you opened it: read it again, then change it")]
    SummaryEditedMeanwhile,
    /// The text is not a note.
    #[error("a note is 1 to 2000 characters, with no control characters but line breaks and tabs")]
    Note,
    /// The text is not a reaction to a note.
    #[error("a reaction is agree, done, looking or thanks")]
    Reaction,
    /// The text is not the name of a file.
    #[error(
        "a file's name is 1 to 200 bytes, not a path, with no control characters, line separators or invisible characters"
    )]
    FileName,
    /// The text does not name a sending.
    #[error("the key of a sending is 1 to 64 lowercase letters, digits or dashes")]
    SendingKey,
    /// The text is not a kind of file.
    #[error("a file is png, jpeg, gif, webp, text or other")]
    FileKind,
    /// The text is not a reason.
    #[error("a reason is one line of 1 to 300 characters")]
    Reason,
    /// The text is not evidence.
    #[error("evidence is 1 to 60000 bytes of text")]
    Evidence,
    /// The text is not the digest of evidence.
    #[error("the digest of evidence is 64 lowercase hexadecimal digits")]
    EvidenceDigest,
    /// The text is not an environment's name.
    #[error("an environment is 1 to 32 lowercase letters, digits or dashes")]
    Environment,
    /// The text is not a hold's text.
    #[error("a hold's text is one line of 1 to 200 characters")]
    HoldText,
    /// The text is not what a check came to.
    #[error("a QA result is passed, failed or blocked")]
    QaResult,
    /// The text is not the summary of a check.
    #[error("a QA summary is one line of 1 to 280 characters")]
    QaSummary,
    /// The text names no point another item's work reaches.
    #[error("an item is waited for until it is 'done', 'merged' or 'deployed:<environment>'")]
    Milestone,
    /// The text is not a kind of link.
    #[error("a link is same, follow_up, sibling, twin, found_at or differs")]
    LinkKind,
    /// The text is not an answer about a similar item.
    #[error("an answer about a similar item is same, follow_up, sibling, twin or differs")]
    SimilarAnswer,
    /// The text is not a stage.
    #[error("a stage is open, claimed, in_review, ready_for_qa or closed")]
    StageName,
    /// The text is not a rank.
    #[error("a rank is base-62 digits (0-9, A-Z, a-z) that do not end in 0")]
    Rank,
    /// The neighbours a rank was asked between are not in order.
    #[error("the item cannot be placed: '{lower}' does not come before '{upper}'")]
    RanksOutOfOrder {
        /// The lower neighbour.
        lower: String,
        /// The upper neighbour.
        upper: String,
    },
    /// A stored item's stage does not go with its claim state.
    #[error("a stored item at stage {stage} does not go with its claim state")]
    StageMismatch {
        /// The stage.
        stage: Stage,
        /// The claim state.
        status: ItemStatus,
    },
    /// An item cannot be linked to itself.
    #[error("an item cannot be linked to itself")]
    LinkToItself,
    /// The link says why an item was closed.
    #[error("a 'same' link stays: it closed one of the two items, which would not open again")]
    LinkStays,
    /// Dropping the item would leave a claim on a dropped item.
    #[error("the item is claimed: its holder releases it before it can be dropped")]
    ClaimedItemCannotBeDropped,
    /// Only an open item can be dropped.
    #[error("the item is already done or dropped")]
    ItemNotOpen {
        /// Where the item stands.
        status: ItemStatus,
    },
    /// The stage cannot be moved there.
    #[error(
        "a claimed item's stage moves only between claimed, in_review and ready_for_qa; this one is {from}"
    )]
    InvalidStageMove {
        /// The stage the item is at.
        from: Stage,
        /// The stage asked for.
        to: Stage,
    },
    /// The item holds no such hold.
    #[error("the item has no hold {hold}")]
    HoldNotFound {
        /// The hold asked for.
        hold: HoldId,
    },
    /// Evidence is given on a claimed item at its completion or on a done item.
    #[error("evidence is given on a claimed item as it is completed, or on a done item")]
    EvidenceNotAccepted {
        /// Where the item stands.
        status: ItemStatus,
    },
    /// The outcome of a check is told of work somebody holds, or that is done.
    #[error("the outcome of QA is recorded on an item somebody holds, or on a done one")]
    QaNotAccepted {
        /// Where the item stands.
        status: ItemStatus,
    },
    /// The item a hold would wait for already got as far as the hold asks, so nothing still to
    /// come would lift it.
    #[error(
        "item {item} already got as far as the hold waits for ({reaches}), so the hold would never lift"
    )]
    HoldAlreadyMet {
        /// The item waited for.
        item: ItemId,
        /// How far the hold asked its work to get.
        reaches: ItemMilestone,
    },
}

impl ItemError {
    /// The stable code.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Severity => "invalid_severity",
            Self::NotInList { list, .. } => match list {
                ListKind::Modules => "unknown_module",
                ListKind::Environments => "unknown_environment",
                ListKind::WorkTypes => "unknown_work_type",
            },
            Self::ListedName => "invalid_name",
            Self::Summary => "invalid_summary",
            Self::SummaryEditedMeanwhile => "item_edited_meanwhile",
            Self::Note => "invalid_note",
            Self::Reaction => "invalid_reaction",
            Self::FileName => "invalid_file_name",
            Self::SendingKey => "invalid_sending_key",
            Self::FileKind => "invalid_file_kind",
            Self::Reason => "invalid_reason",
            Self::Evidence | Self::EvidenceDigest => "invalid_evidence",
            Self::Environment => "invalid_environment",
            Self::HoldText => "invalid_hold_text",
            Self::QaResult => "invalid_qa_result",
            Self::QaSummary => "invalid_qa_summary",
            Self::Milestone => "invalid_milestone",
            Self::LinkKind => "invalid_link_kind",
            Self::SimilarAnswer => "invalid_answer",
            Self::StageName => "invalid_stage",
            Self::Rank => "invalid_rank",
            Self::RanksOutOfOrder { .. } => "ranks_out_of_order",
            Self::StageMismatch { .. } => "stage_mismatch",
            Self::LinkToItself => "link_to_itself",
            Self::LinkStays => "link_stays",
            Self::ClaimedItemCannotBeDropped => "claimed_item_cannot_be_dropped",
            Self::ItemNotOpen { .. } => "item_not_open",
            Self::InvalidStageMove { .. } => "invalid_stage_move",
            Self::HoldNotFound { .. } => "hold_not_found",
            Self::EvidenceNotAccepted { .. } => "evidence_not_accepted",
            Self::QaNotAccepted { .. } => "qa_not_accepted",
            Self::HoldAlreadyMet { .. } => "hold_already_met",
        }
    }
}

fn not_in_list(list: ListKind, name: &str, allowed: &[String]) -> String {
    if allowed.is_empty() {
        format!(
            "the project's settings declare no {}, so an item's {} cannot be set",
            list.plural(),
            list.field()
        )
    } else {
        format!(
            "'{name}' is not one of the project's {}: {}",
            list.plural(),
            allowed.join(", ")
        )
    }
}
