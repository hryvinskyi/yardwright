use yw_domain::commit::CommitSha;

use crate::{ForgeBranch, HeadRepository, PullRequest};

fn pull() -> PullRequest {
    PullRequest {
        reference: "acme/widgets#42".parse().unwrap(),
        title: "Round the re\u{200b}funds".parse().unwrap(),
        author: Some("alice".parse().unwrap()),
        head: ForgeBranch::Named("rates/half-up".parse().unwrap()),
        head_repository: HeadRepository::Own,
        commit: CommitSha::parse(&"a".repeat(40)).unwrap(),
        base: ForgeBranch::Named("main".parse().unwrap()),
        draft: false,
        is_of_default: false,
    }
}

#[test]
fn a_pull_request_is_a_persons_own_by_its_author_in_any_case_and_nobodys_without_one() {
    let mut pull = pull();
    let is_by = |pull: &PullRequest, login: &str| pull.is_by(&login.parse().unwrap());
    assert!(is_by(&pull, "Alice"));
    assert!(!is_by(&pull, "bob"));
    pull.author = None;
    assert!(!is_by(&pull, "alice"));
}

#[test]
fn a_pull_request_is_found_by_its_number_title_author_or_branch() {
    let pull = pull();
    for (sought, is_found) in [
        ("", true),
        ("42", true),
        ("#42", true),
        ("4", false),
        (" THE  refunds", true),
        ("Alice", true),
        ("half-UP", true),
        ("main", false),
    ] {
        assert_eq!(pull.is_sought_by(sought), is_found, "{sought:?}");
    }
}
