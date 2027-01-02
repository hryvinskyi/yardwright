use serde_json::json;

use yw_app::AppError;
use yw_app::error::ShownParagraph;
use yw_domain::document::{ConflictEnd, DocumentKind, DocumentPath};
use yw_domain::ids::VersionId;
use yw_notes::{Fingerprint, ParagraphKind};

use super::*;
use crate::error::ApiError;
use crate::error::tests::body_of;

#[tokio::test]
async fn every_refusal_about_a_document_has_its_status_and_names_what_is_there() {
    let path = DocumentPath::parse("Notes/Plan.md").unwrap();
    let version = VersionId(7);
    let digits = "0123456789abcdef".repeat(4);
    let there = ShownParagraphs {
        paragraphs: vec![ShownParagraph {
            fingerprint: Fingerprint::parse(&digits).unwrap(),
            headings: vec!["Plan".to_owned(), "Steps".to_owned()],
            nth: 1,
            kind: ParagraphKind::Item,
            text: "- first".to_owned(),
        }],
        left_out: 4,
    };
    let paragraphs = json!({
        "edit": 2,
        "paragraphs": [{
            "fingerprint": digits,
            "headings": ["Plan", "Steps"],
            "nth": 1,
            "kind": "item",
            "text": "- first",
        }],
        "left_out": 4,
    });
    let latest = json!({"path": "Notes/Plan.md", "version": 7});
    let edit = 2;
    for (refused, status, code, details) in [
        (DocumentRefused::Off, 409, "knowledge_off", json!({})),
        (
            DocumentRefused::Exists {
                path: path.clone(),
                version,
            },
            409,
            "document_exists",
            latest.clone(),
        ),
        (
            DocumentRefused::Removed {
                path: path.clone(),
                version,
            },
            409,
            "document_removed",
            latest.clone(),
        ),
        (
            DocumentRefused::NotANote { path: path.clone() },
            422,
            "not_a_note",
            json!({"path": "Notes/Plan.md"}),
        ),
        (
            DocumentRefused::TooLarge {
                kind: DocumentKind::Note,
            },
            413,
            "document_too_large",
            json!({"most": 1_048_576}),
        ),
        (DocumentRefused::NotText, 422, "not_text", json!({})),
        (DocumentRefused::Full, 409, "documents_full", json!({})),
        (
            DocumentRefused::FilesFull { limit: 9, used: 8 },
            409,
            "files_full",
            json!({"limit": 9, "used": 8}),
        ),
        (DocumentRefused::KeyTaken, 409, "key_taken", json!({})),
        (
            DocumentRefused::VersionElsewhere {
                version,
                path: path.clone(),
            },
            422,
            "version_elsewhere",
            latest.clone(),
        ),
        (
            DocumentRefused::Outdated {
                path: path.clone(),
                version,
            },
            409,
            "version_outdated",
            latest,
        ),
        (
            DocumentRefused::Latest { version },
            409,
            "version_latest",
            json!({"version": 7}),
        ),
        (
            DocumentRefused::KindChanged { path: path.clone() },
            422,
            "kind_changed",
            json!({"path": "Notes/Plan.md"}),
        ),
        (
            DocumentRefused::NotRemoved { path: path.clone() },
            409,
            "document_not_removed",
            json!({"path": "Notes/Plan.md"}),
        ),
        (
            DocumentRefused::PathLinked {
                asked: DocumentPath::parse("Plan.md").unwrap(),
                path: path.clone(),
                within: vec![DocumentPath::parse("Index.md").unwrap()],
            },
            409,
            "path_linked",
            json!({"path": "Notes/Plan.md", "within": ["Index.md"]}),
        ),
        (
            DocumentRefused::TextErased { version },
            410,
            "text_erased",
            json!({"version": 7}),
        ),
        (
            DocumentRefused::TextLost { gone: 5, had: 8 },
            409,
            "text_lost",
            json!({"gone": 5, "had": 8}),
        ),
        (DocumentRefused::AllLost, 409, "text_lost", json!({})),
        (DocumentRefused::Busy, 409, "document_busy", json!({})),
        (
            DocumentRefused::BeingRewritten {
                asked: DocumentPath::parse("Plan.md").unwrap(),
                path,
                left: 3,
            },
            409,
            "path_being_rewritten",
            json!({"path": "Notes/Plan.md", "left": 3}),
        ),
        (
            DocumentRefused::ParagraphUnknown {
                edit,
                there: there.clone(),
            },
            409,
            "paragraph_unknown",
            paragraphs.clone(),
        ),
        (
            DocumentRefused::ParagraphAmbiguous { edit, there },
            409,
            "paragraph_ambiguous",
            paragraphs,
        ),
        (
            DocumentRefused::HeadingUnknown { edit },
            409,
            "heading_unknown",
            json!({"edit": 2}),
        ),
        (
            DocumentRefused::HeadingAmbiguous {
                edit,
                headings: vec![vec!["Plan".to_owned(), "Steps".to_owned()]],
            },
            409,
            "heading_ambiguous",
            json!({"edit": 2, "headings": [["Plan", "Steps"]]}),
        ),
        (
            DocumentRefused::EditEmpty { edit },
            422,
            "edit_empty",
            json!({"edit": 2}),
        ),
        (
            DocumentRefused::EditTwice { edit },
            422,
            "edit_twice",
            json!({"edit": 2}),
        ),
        (DocumentRefused::EditSpills, 422, "edit_spills", json!({})),
        (
            DocumentRefused::ConflictSettled {
                end: ConflictEnd::Dropped,
            },
            409,
            "conflict_settled",
            json!({"end": "dropped"}),
        ),
        (
            DocumentRefused::PlaceChanged,
            409,
            "place_changed",
            json!({}),
        ),
    ] {
        let (answered, body, _) = body_of(ApiError::from(AppError::from(refused))).await;
        assert_eq!(
            (answered.as_u16(), &body["error"]["code"]),
            (status, &json!(code))
        );
        let told = body["error"].get("details").cloned();
        assert_eq!(told.unwrap_or_else(|| json!({})), details, "{code}");
    }
}
