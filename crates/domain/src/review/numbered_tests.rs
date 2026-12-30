use super::numbered::{ClaimedIssue, NamingPull, NumberedItem, claim_named_by};
use crate::claim::Claim;
use crate::ids::{ItemId, MemberId};
use crate::item::ExternalRef;
use crate::radar::{BranchName, BranchSource, RecordedBranch};
use crate::repo::RepoId;
use crate::run::foreign_line::ForeignLine;
use crate::testing::{ALICE, BOB, claim, two_repo_settings};
use crate::tracker::TrackerRepo;

/// A claim on item `item`, whose reference in the tracker is `reference`.
fn on(item: u64, member: MemberId, reference: Option<&str>) -> (Claim, Option<ExternalRef>) {
    let reference = reference.map(|text| ExternalRef::parse(text).unwrap());
    (claim(item, member, &["api:billing"], 0), reference)
}

/// The claim on work that is on `branch` of the repository `repo`.
fn works_on(repo: &str, branch: &str, claim: Claim) -> Claim {
    let branch = BranchName::parse(branch).unwrap();
    let recorded = RecordedBranch::new(branch, BranchSource::Checkout);
    Claim {
        branches: [(RepoId::parse(repo).unwrap(), recorded)].into(),
        ..claim
    }
}

/// The item that bob's pull request in `acme/api` is for, as `branch` and `title` say, in a project
/// whose other open items have numbers of their own.
fn named(
    claims: &[(Claim, Option<ExternalRef>)],
    branch: &str,
    title: Option<&str>,
) -> Option<u64> {
    named_among(&[], claims, branch, title)
}

/// As [`named`], where these items are open, each by its number and its reference in the tracker.
fn named_among(
    open: &[(u64, Option<&str>)],
    claims: &[(Claim, Option<ExternalRef>)],
    branch: &str,
    title: Option<&str>,
) -> Option<u64> {
    let claimed: Vec<ClaimedIssue<'_>> = claims
        .iter()
        .map(|(claim, reference)| ClaimedIssue {
            claim,
            reference: reference.as_ref(),
        })
        .collect();
    let title = title.map(ForeignLine::of);
    let pull = NamingPull {
        author: BOB,
        listed: &RepoId::parse("api").unwrap(),
        repo: &TrackerRepo::parse("acme/api").unwrap(),
        branch: &BranchName::parse(branch).unwrap(),
        title: title.as_ref(),
        default: Some(&BranchName::parse("main").unwrap()),
    };
    let naming = claim_named_by(&claimed, &pull, &two_repo_settings())?;
    let open: Vec<(ItemId, Option<ExternalRef>)> = open
        .iter()
        .map(|(item, reference)| {
            let reference = reference.map(|text| ExternalRef::parse(text).unwrap());
            (ItemId(*item), reference)
        })
        .collect();
    let open = open.iter().map(|(item, reference)| NumberedItem {
        item: *item,
        reference: reference.as_ref(),
    });
    naming.is_meant_among(open).then(|| naming.claim.item.get())
}

#[test]
fn a_branch_names_a_number_that_starts_it_or_a_part_of_it_and_stands_alone() {
    let claims = [on(42, BOB, None)];
    for branch in ["42", "42-rates", "bob/42-rates", "bob/x/42_y"] {
        assert_eq!(named(&claims, branch, None), Some(42), "{branch}");
    }
    let too_long = format!("{}-rates", "42".repeat(20));
    for branch in ["rates-42", "v42-x", "4242-x", "42rates", &too_long] {
        assert_eq!(named(&claims, branch, None), None, "{branch}");
    }
}

#[test]
fn a_number_in_a_branch_is_an_items_own_or_an_issues_and_one_in_a_title_an_issue_of_the_repository()
{
    for (reference, in_branch, in_title) in [
        ("gh:acme/api#42", Some(7), Some(7)),
        ("gh:acme/web#42", Some(7), None),
    ] {
        let claims = [on(7, BOB, Some(reference))];
        assert_eq!(named(&claims, "42-rates", None), in_branch, "{reference}");
        assert_eq!(
            named(&claims, "rates", Some("Rates (#42)")),
            in_title,
            "{reference}"
        );
    }
    let own = [on(42, BOB, None)];
    assert_eq!(named(&own, "rates", Some("#42")), None, "no issue");
}

#[test]
fn a_title_names_an_issue_by_its_sign_and_number_alone() {
    let claims = [on(7, BOB, Some("gh:acme/api#42"))];
    for (title, item) in [
        ("#41 and #42", Some(7)),
        ("acme/web#42", None),
        ("acme/api#42", None),
        ("42 rates", None),
    ] {
        assert_eq!(named(&claims, "rates", Some(title)), item, "{title}");
    }
}

#[test]
fn a_pull_request_is_for_the_only_claim_its_numbers_fit_when_its_author_holds_it_without_a_run() {
    let bobs = || on(42, BOB, None);
    let of_a_run = || {
        let (mut claim, reference) = bobs();
        claim.run = Some("r-0123456789ab".to_owned());
        (claim, reference)
    };
    let issue = |member| on(7, member, Some("gh:acme/api#42"));
    let both = || on(42, BOB, Some("gh:acme/api#42"));
    let bobs_on = |repo, branch| {
        let (claim, reference) = bobs();
        (works_on(repo, branch, claim), reference)
    };
    for (claims, item, why) in [
        (vec![bobs(), on(8, ALICE, None)], Some(42), "it alone fits"),
        (vec![both()], Some(42), "one claim, however often it fits"),
        (vec![bobs(), issue(BOB)], None, "two of bob's fit"),
        (vec![on(42, ALICE, None)], None, "alice's"),
        (vec![bobs(), issue(ALICE)], None, "bob's or alice's"),
        (vec![of_a_run()], None, "the run records its own"),
        (
            vec![bobs_on("api", "bob/totals")],
            None,
            "its work is on another branch",
        ),
        (
            vec![bobs_on("web", "bob/totals")],
            Some(42),
            "it has no branch here",
        ),
        (
            vec![bobs_on("api", "main")],
            Some(42),
            "it has no branch of its own yet",
        ),
    ] {
        let title = Some("Rates (#42)");
        assert_eq!(named(&claims, "bob/42-rates", title), item, "{why}");
    }
}

#[test]
fn a_number_says_nothing_of_a_pull_request_from_a_branch_a_claim_is_on() {
    let (claim, reference) = on(8, BOB, None);
    let works_there = works_on("api", "bob/42-rates", claim);
    let claims = [on(42, BOB, None), (works_there, reference)];
    assert_eq!(named(&claims, "bob/42-rates", None), None);
    assert_eq!(named(&claims, "bob/42-totals", None), Some(42));
}

#[test]
fn a_number_in_a_branch_that_two_open_items_go_by_says_nothing_of_either() {
    let issue = Some("gh:acme/api#42");
    let claims = [on(7, BOB, issue)];
    for (open, branch, title, item, why) in [
        ((7, issue), "42-rates", None, Some(7), "it alone goes by it"),
        ((42, None), "42-rates", None, None, "another one is item 42"),
        (
            (9, Some("gh:acme/web#42")),
            "42-rates",
            None,
            None,
            "another one has an issue 42",
        ),
        (
            (42, None),
            "42-rates",
            Some("Rates (#42)"),
            Some(7),
            "the title names the issue",
        ),
        (
            (42, None),
            "42-rates/7-half",
            None,
            Some(7),
            "the branch names the item by a number of its own as well",
        ),
    ] {
        let named = named_among(&[open], &claims, branch, title);
        assert_eq!(named, item, "{why}");
    }
}
