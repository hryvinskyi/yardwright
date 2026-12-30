use serde_json::{Value, json};

use super::drift::{PullDrift, ToldDrift};

fn drift(told: Value) -> Option<PullDrift> {
    serde_json::from_value::<ToldDrift>(told).unwrap().drift()
}

#[test]
fn a_pull_request_went_apart_from_its_run_when_one_difference_is_told_and_only_what_differs_is_written()
 {
    for told in [
        json!({"target": "release/2"}),
        json!({"head": "0123456789abcdef0123456789abcdef01234567"}),
        json!({"unpublished": true}),
        json!({"goes_back": true}),
        json!({"without_files": true}),
    ] {
        let drift = drift(told.clone());
        assert_eq!(serde_json::to_value(&drift).unwrap(), told);
    }
    for nothing in [
        json!({}),
        json!({"unpublished": false}),
        json!({"a_newer_difference": 1}),
    ] {
        assert_eq!(drift(nothing.clone()), None, "{nothing}");
    }
}

#[test]
fn the_commit_that_others_pushed_is_told_by_its_full_name() {
    let short = json!({"head": "0123456789ab"});
    assert!(serde_json::from_value::<ToldDrift>(short).is_err());
}
