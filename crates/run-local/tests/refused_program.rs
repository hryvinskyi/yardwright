#![cfg(unix)]

use yw_run_local::{ProgramError, choose};

#[test]
fn a_named_unverified_reviewer_explains_its_blocker_even_without_a_default_implementer() {
    let refused = [("held", "its hooks have not been verified")];
    let selection = choose(&[], &refused, None, Some("held"), &|_| false);

    assert!(matches!(selection, Err(ProgramError::Refused { name, why })
        if name == "held" && why == "its hooks have not been verified"));
}
