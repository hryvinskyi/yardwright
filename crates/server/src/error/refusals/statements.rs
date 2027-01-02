//! How a refusal to take a statement for checked is answered, and what it names.

use std::collections::BTreeSet;

use axum::http::StatusCode;
use serde::Serialize;

use yw_app::StatementRefused;
use yw_app::error::{AddressFault, Lack};
use yw_domain::statement::{AddressText, CheckLevel, DoubtReason, GoneReason};

use super::Details;
use super::documents::put_paragraphs;

pub(super) const fn statement_status(refused: &StatementRefused) -> StatusCode {
    match refused {
        StatementRefused::AddressInvalid { .. }
        | StatementRefused::NoCode
        | StatementRefused::TooMany { .. } => StatusCode::UNPROCESSABLE_ENTITY,
        StatementRefused::RepositoryClosed { .. } => StatusCode::FORBIDDEN,
        StatementRefused::ParagraphUnknown { .. }
        | StatementRefused::EvidenceIncomplete { .. }
        | StatementRefused::EvidenceDiffers { .. } => StatusCode::CONFLICT,
    }
}

/// An address without a proof.
#[derive(Serialize)]
struct LackingView<'a> {
    address: &'a AddressText,
    #[serde(flatten)]
    lack: LackView<'a>,
}

#[derive(Serialize)]
#[serde(tag = "lacks", rename_all = "snake_case")]
enum LackView<'a> {
    Gone { reason: GoneReason },
    NotFound,
    NoCall,
    Unknown { reason: DoubtReason },
    Level { levels: &'a BTreeSet<CheckLevel> },
}

impl<'a> LackingView<'a> {
    fn of((address, lack): &'a (AddressText, Lack)) -> Self {
        let lack = match lack {
            Lack::Gone(reason) => LackView::Gone { reason: *reason },
            Lack::NotFound => LackView::NotFound,
            Lack::NoCall => LackView::NoCall,
            Lack::Unknown(reason) => LackView::Unknown { reason: *reason },
            Lack::Levels(levels) => LackView::Level { levels },
        };
        Self { address, lack }
    }
}

const fn fault_code(fault: &AddressFault) -> &'static str {
    match fault {
        AddressFault::NotInParagraph => "not_in_paragraph",
        AddressFault::LeftOutToo => "left_out_too",
        AddressFault::Twice => "twice",
        AddressFault::LevelOfCall => "level_of_call",
        AddressFault::OtherLevel => "other_level",
        AddressFault::NoCommit => "no_commit",
        AddressFault::Apart => "apart",
    }
}

/// What it names.
pub(super) fn statement_details(refused: &StatementRefused, details: &mut Details) {
    match refused {
        StatementRefused::ParagraphUnknown { there } => put_paragraphs(there, details),
        StatementRefused::EvidenceIncomplete { lacking } => {
            let lacking: Vec<LackingView<'_>> = lacking.iter().map(LackingView::of).collect();
            details.put("lacking", lacking);
        }
        StatementRefused::EvidenceDiffers { address }
        | StatementRefused::RepositoryClosed { address } => details.put("address", address),
        StatementRefused::AddressInvalid { address, fault } => {
            details.put("address", address);
            details.put("fault", fault_code(fault));
        }
        StatementRefused::TooMany { count, most } => {
            details.put("count", count);
            details.put("most", most);
        }
        StatementRefused::NoCode => {}
    }
}

#[cfg(test)]
#[path = "statements_tests.rs"]
mod tests;
