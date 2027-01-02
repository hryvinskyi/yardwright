use super::*;
use crate::use_cases::documents::statements::testing::{Code, base, confirm, input, repo};
use crate::use_cases::documents::testing::fingerprint;

const TEXT: &str = "`Fees::total` and `web::total` agree.\n\nRules of `Fees::total`.\n";

#[tokio::test]
async fn a_member_sees_who_checked_and_nothing_of_a_repository_that_is_closed_to_them() {
    let base = base().await;
    let id = base.begin("a.md", TEXT).await;
    let code = Code::published("aaaa", &[("Fees::total", 1), ("web::total", 1)]);
    for paragraph in [0, 1, 0] {
        let asked = input(&base, id, TEXT, paragraph);
        confirm(&base, &code, base.alice(), asked).await.unwrap();
    }
    let list = ListStatementChecks::new(&base.env.deps);
    let at = DocumentAt::Id(id);
    let of_first = Some(fingerprint(TEXT, 0));
    let page = list.execute(base.bob(), &at, of_first, None, 1).await;
    let page = page.unwrap().checks;
    let shown = &page.rows[0];
    assert_eq!(shown.by.as_str(), "alice");
    assert!(shown.kept.check.addresses.is_empty());
    let [ShownAddress::Open(fees), ShownAddress::Closed { level }] = &shown.addresses[..] else {
        panic!("{:?}", shown.addresses);
    };
    assert_eq!(fees.repo, repo("api"));
    assert_eq!(*level, CheckLevel::Definition);
    let commits = &shown.kept.in_force.as_ref().unwrap().commits;
    assert_eq!(commits.keys().collect::<Vec<_>>(), [&repo("api")]);

    let rest = list.execute(base.alice(), &at, of_first, page.next, 9);
    let rest = rest.await.unwrap().checks;
    let [first] = &rest.rows[..] else {
        panic!("{rest:?}");
    };
    let is_open = |one: &ShownAddress| matches!(one, ShownAddress::Open(_));
    assert!(first.addresses.iter().all(is_open));
    let all = list.execute(base.bob(), &at, None, None, 9).await;
    assert_eq!(all.unwrap().checks.rows.len(), 3);
}
