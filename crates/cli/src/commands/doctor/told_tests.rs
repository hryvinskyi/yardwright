//! What a machine tells of its sign-in to the server.

use yw_client::credentials::{CredentialError, TokenLookup};

use super::*;

#[test]
fn only_a_machine_without_a_token_it_can_use_is_said_to_be_signed_out() {
    let told = |found| {
        let part = SignIn::of(found).part();
        (part.standing, part.why)
    };
    assert_eq!(told(Ok(TokenLookup::Missing)), (PartStanding::Amiss, None));
    let refused = CredentialError::Store("it is locked".to_owned());
    let (standing, why) = told(Err(refused));
    assert_eq!(standing, PartStanding::Amiss);
    assert!(why.unwrap().contains("it is locked"));
    let (standing, why) = told(Ok(TokenLookup::StoreUnavailable));
    assert_eq!(standing, PartStanding::Unseen);
    assert!(why.unwrap().contains("credential store"));
}
