use serde_json::{Value, json};

use super::super::testing::{proposed, shown};
use super::*;

#[test]
fn a_proposal_that_showed_other_settings_than_its_way_to_publish_has_is_not_published() {
    let here: ProposedCandidate = serde_json::from_value(proposed()).unwrap();
    let approved = |way: Value| {
        let refused = is_as_checked(&shown(&json!({"proposed": {"way": way}})), &here);
        refused.map_err(|failure| (failure.code.clone(), failure.message))
    };
    assert_eq!(approved(json!({})), Ok(()));
    let (code, told) = approved(json!({"settings": {"service": "\"test shop\""}})).unwrap_err();
    assert_eq!(code, "proposal_differs");
    assert!(told.contains("These differ: way to publish."), "{told}");

    let another = json!({"settings": {"service": "\"test shop\""}, "digest": "e".repeat(64)});
    assert_eq!(approved(another), Ok(()), "the server refuses it");
}
