//! How a refusal about a document is answered, and what it names.

use axum::http::StatusCode;

use yw_app::DocumentRefused;
use yw_app::error::ShownParagraphs;

use super::Details;
use crate::views::documents::ParagraphView;

/// The HTTP status of a change of a document that is not made: what was sent is no document, or would never
/// fit, cannot be processed, what is too large and what was erased have statuses of their own, and all else
/// conflicts with what the project keeps now.
pub(super) const fn document_status(refused: &DocumentRefused) -> StatusCode {
    match refused {
        DocumentRefused::TooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
        DocumentRefused::TextErased { .. } => StatusCode::GONE,
        DocumentRefused::NotANote { .. }
        | DocumentRefused::NotText
        | DocumentRefused::VersionElsewhere { .. }
        | DocumentRefused::KindChanged { .. }
        | DocumentRefused::EditEmpty { .. }
        | DocumentRefused::EditTwice { .. }
        | DocumentRefused::EditSpills => StatusCode::UNPROCESSABLE_ENTITY,
        DocumentRefused::Off
        | DocumentRefused::Exists { .. }
        | DocumentRefused::Removed { .. }
        | DocumentRefused::Full
        | DocumentRefused::FilesFull { .. }
        | DocumentRefused::KeyTaken
        | DocumentRefused::TextLost { .. }
        | DocumentRefused::AllLost
        | DocumentRefused::Busy
        | DocumentRefused::Outdated { .. }
        | DocumentRefused::NotRemoved { .. }
        | DocumentRefused::Latest { .. }
        | DocumentRefused::BeingRewritten { .. }
        | DocumentRefused::PathLinked { .. }
        | DocumentRefused::ParagraphUnknown { .. }
        | DocumentRefused::ParagraphAmbiguous { .. }
        | DocumentRefused::HeadingUnknown { .. }
        | DocumentRefused::HeadingAmbiguous { .. }
        | DocumentRefused::ConflictSettled { .. }
        | DocumentRefused::PlaceChanged => StatusCode::CONFLICT,
    }
}

/// What it names.
pub(super) fn document_details(refused: &DocumentRefused, details: &mut Details) {
    match refused {
        DocumentRefused::Exists { path, version }
        | DocumentRefused::Removed { path, version }
        | DocumentRefused::VersionElsewhere { version, path }
        | DocumentRefused::Outdated { path, version } => {
            details.put("path", path);
            details.put("version", version);
        }
        DocumentRefused::NotANote { path }
        | DocumentRefused::KindChanged { path }
        | DocumentRefused::NotRemoved { path } => details.put("path", path),
        DocumentRefused::TooLarge { kind } => details.put("most", kind.most_bytes()),
        DocumentRefused::FilesFull { limit, used } => {
            details.put("limit", limit);
            details.put("used", used);
        }
        DocumentRefused::TextErased { version } | DocumentRefused::Latest { version } => {
            details.put("version", version);
        }
        DocumentRefused::TextLost { gone, had } => {
            details.put("gone", gone);
            details.put("had", had);
        }
        DocumentRefused::BeingRewritten { path, left, .. } => {
            details.put("path", path);
            details.put("left", left);
        }
        DocumentRefused::PathLinked { path, within, .. } => {
            details.put("path", path);
            details.put("within", within);
        }
        DocumentRefused::ParagraphUnknown { edit, there }
        | DocumentRefused::ParagraphAmbiguous { edit, there } => {
            details.put("edit", edit);
            put_paragraphs(there, details);
        }
        DocumentRefused::HeadingAmbiguous { edit, headings } => {
            details.put("edit", edit);
            details.put("headings", headings);
        }
        DocumentRefused::HeadingUnknown { edit }
        | DocumentRefused::EditEmpty { edit }
        | DocumentRefused::EditTwice { edit } => details.put("edit", edit),
        DocumentRefused::ConflictSettled { end } => details.put("end", end),
        DocumentRefused::Off
        | DocumentRefused::NotText
        | DocumentRefused::Full
        | DocumentRefused::KeyTaken
        | DocumentRefused::AllLost
        | DocumentRefused::Busy
        | DocumentRefused::EditSpills
        | DocumentRefused::PlaceChanged => {}
    }
}

pub(super) fn put_paragraphs(there: &ShownParagraphs, details: &mut Details) {
    let paragraphs: Vec<ParagraphView<'_>> =
        there.paragraphs.iter().map(ParagraphView::of).collect();
    details.put("paragraphs", paragraphs);
    details.put("left_out", there.left_out);
}

#[cfg(test)]
#[path = "documents_tests.rs"]
mod tests;
