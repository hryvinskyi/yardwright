use super::*;

#[test]
fn a_managed_claim_that_returns_to_work_is_available_for_an_ordinary_renewal() {
    let mut managed = in_review(1, ALICE, &["acme/api#7"], false, 0);
    managed.run = Some("r-000000000001".to_owned());
    let Some(PrSettled::Working { claim }) =
        decide_pr_end(&managed, &pr("acme/api#7"), PrEnd::Closed, at(1))
    else {
        panic!("the closed pull request should return the claim to work");
    };
    let mut renewal = crate::testing::request(1, ALICE, &["api:billing"]);
    renewal.session = crate::ids::SessionId(99);
    let renewed =
        crate::claim::decide_claim(Some(&claim), &[], &renewal, at(1), &two_repo_settings())
            .unwrap();
    assert_eq!(renewed.claim().session, renewal.session);
}
