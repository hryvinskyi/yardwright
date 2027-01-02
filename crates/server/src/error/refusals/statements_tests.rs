use serde_json::json;

use yw_app::AppError;
use yw_app::error::ShownParagraphs;

use super::*;
use crate::error::ApiError;
use crate::error::tests::body_of;

#[tokio::test]
async fn every_refusal_of_a_check_has_its_status_and_names_what_is_to_be_done() {
    let address = AddressText::parse("Fees::total").unwrap();
    let of = |lack| (address.clone(), lack);
    let lacking = vec![
        of(Lack::Gone(GoneReason::LetterCase)),
        of(Lack::NotFound),
        of(Lack::NoCall),
        of(Lack::Unknown(DoubtReason::NoGraph)),
        of(Lack::Levels([CheckLevel::Exists, CheckLevel::Text].into())),
    ];
    let named = json!({"address": "Fees::total"});
    for (refused, status, code, details) in [
        (
            StatementRefused::ParagraphUnknown {
                there: ShownParagraphs::default(),
            },
            409,
            "paragraph_unknown",
            json!({"paragraphs": [], "left_out": 0}),
        ),
        (
            StatementRefused::EvidenceIncomplete { lacking },
            409,
            "evidence_incomplete",
            json!({"lacking": [
                {"address": "Fees::total", "lacks": "gone", "reason": "letter_case"},
                {"address": "Fees::total", "lacks": "not_found"},
                {"address": "Fees::total", "lacks": "no_call"},
                {"address": "Fees::total", "lacks": "unknown", "reason": "no_graph"},
                {"address": "Fees::total", "lacks": "level", "levels": ["exists", "text"]},
            ]}),
        ),
        (
            StatementRefused::EvidenceDiffers {
                address: address.clone(),
            },
            409,
            "evidence_differs",
            named.clone(),
        ),
        (
            StatementRefused::RepositoryClosed {
                address: address.clone(),
            },
            403,
            "repository_closed",
            named,
        ),
        (
            StatementRefused::AddressInvalid {
                address,
                fault: AddressFault::Apart,
            },
            422,
            "address_invalid",
            json!({"address": "Fees::total", "fault": "apart"}),
        ),
        (
            StatementRefused::NoCode,
            422,
            "statement_without_code",
            json!({}),
        ),
        (
            StatementRefused::TooMany { count: 9, most: 8 },
            422,
            "statement_too_large",
            json!({"count": 9, "most": 8}),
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
