use yw_domain::ids::ItemId;
use yw_domain::item::{ExternalRef, Title};
use yw_domain::radar::MergeMark;
use yw_domain::review::PrRef;

use super::*;
use crate::use_cases::testing::START;

fn path(text: &str) -> RepoPath {
    RepoPath::parse(&format!("default:{text}")).unwrap()
}

/// A claim as the messages name it: `gh:acme/widgets#<n>` with a title, its holder and branches.
fn side(n: u64, holder: &str, branches: &[&str]) -> Side {
    Side {
        item: ItemName {
            id: ItemId(n),
            external_ref: Some(ExternalRef::parse(&format!("gh:acme/widgets#{n}")).unwrap()),
            title: Title::parse("Refund rounding").unwrap(),
            link: None,
        },
        holder: holder.parse().unwrap(),
        branches: branches
            .iter()
            .map(|branch| BranchName::parse(branch).unwrap())
            .collect(),
    }
}

fn collision(kind: OverlapKind) -> Overlap {
    Overlap::new(
        kind,
        [ItemId(1), ItemId(2)].into(),
        None,
        [path("config/app.yaml")].into(),
    )
    .unwrap()
}

const ARBITERS_ASKED: Standing = Standing::Tied {
    in_review: false,
    settling: TieSettling::Arbiters,
};

#[test]
fn a_same_file_message_tells_the_claim_landing_first_to_go_on_and_the_other_to_rebase_after_it() {
    let overlap = collision(OverlapKind::SameFile);
    let alice = side(1, "alice", &["alice/1-x"]);
    let bob = side(2, "bob", &["bob/2-y"]);
    assert_eq!(
        wording(
            &overlap,
            &alice,
            &[&bob],
            Standing::First(OrderRule::InReview)
        ),
        "Overlap: your branch alice/1-x and the branch of work item gh:acme/widgets#2 \"Refund rounding\" (bob, on bob/2-y) change the same files: default:config/app.yaml. Yours lands first, because it is in review. Work item gh:acme/widgets#2 rebases onto it once it merges; go on with your work."
    );
    assert_eq!(
        wording(
            &overlap,
            &bob,
            &[&alice],
            Standing::Second(OrderRule::InReview)
        ),
        "Overlap: your branch bob/2-y and the branch of work item gh:acme/widgets#1 \"Refund rounding\" (alice, on alice/1-x) change the same files: default:config/app.yaml. Work item gh:acme/widgets#1 lands first, because it is in review. Once it merges, rebase onto the base and resolve these files, then say in this conversation that you rebased."
    );
    let unrecorded = wording(
        &overlap,
        &side(2, "bob", &[]),
        &[&side(1, "alice", &[])],
        Standing::Second(OrderRule::Older),
    );
    assert!(
        unrecorded.starts_with(
            "Overlap: your branch and the branch of work item gh:acme/widgets#1 \"Refund rounding\" (alice) change"
        ),
        "{unrecorded}"
    );
}

#[test]
fn a_tie_says_why_the_rule_cannot_decide_and_who_decides() {
    let overlap = collision(OverlapKind::SameFile);
    let alice = side(1, "alice", &["alice/1-x"]);
    let bob = side(2, "bob", &["bob/2-y"]);
    let asked = wording(
        &overlap,
        &alice,
        &[&bob],
        Standing::Tied {
            in_review: true,
            settling: TieSettling::Arbiters,
        },
    );
    assert!(
        asked.ends_with(
            "change the same files: default:config/app.yaml. The order rule cannot decide which lands first: both are in review, their work has the same priority and was claimed at the same time. yw asked the project's arbiters."
        ),
        "{asked}"
    );
    assert!(!asked.contains("yw send"), "{asked}");
    let elsewhere = wording(
        &overlap,
        &alice,
        &[&bob],
        Standing::Tied {
            in_review: false,
            settling: TieSettling::ArbitersWriting,
        },
    );
    assert!(
        elsewhere.ends_with(
            "was claimed at the same time. yw asked the project's arbiters in an escalation you do not read, and asked them to write their answer to you."
        ),
        "{elsewhere}"
    );
    let agree = wording(
        &overlap,
        &alice,
        &[&bob],
        Standing::Tied {
            in_review: false,
            settling: TieSettling::Holders,
        },
    );
    assert!(
        agree.ends_with(
            "both are at work, their work has the same priority and was claimed at the same time. No arbiter can be asked, so write to bob (yw send bob) and agree on the order."
        ),
        "{agree}"
    );
    let tied = |settling| {
        wording(
            &overlap,
            &alice,
            &[&bob],
            Standing::Tied {
                in_review: false,
                settling,
            },
        )
    };
    for (settling, ending) in [
        (
            TieSettling::AskedBefore { reads: true },
            "was claimed at the same time. yw already asked the project's arbiters about these two claims.",
        ),
        (
            TieSettling::AskedBefore { reads: false },
            "was claimed at the same time. yw already asked the project's arbiters about these two claims, in an escalation you do not read.",
        ),
        (
            TieSettling::HolderArbitrates,
            "was claimed at the same time. An escalation about one of these work items already stands and one of you is among its arbiters, so write to bob (yw send bob) and agree on the order.",
        ),
    ] {
        let text = tied(settling);
        assert!(text.ends_with(ending), "{settling:?}: {text}");
    }
}

#[test]
fn a_contract_message_keeps_its_sentence_and_asks_the_second_to_build_on_the_first() {
    let overlap = collision(OverlapKind::Contract);
    let alice = side(1, "alice", &["alice/1"]);
    let bob = side(2, "bob", &["bob/2"]);
    let second = wording(
        &overlap,
        &bob,
        &[&alice],
        Standing::Second(OrderRule::Priority),
    );
    assert_eq!(
        second,
        "Overlap: your branch bob/2 and the branch of work item gh:acme/widgets#1 \"Refund rounding\" (alice, on alice/1) meet at a published contract: one changes default:config/app.yaml, and the other works where that contract is used. Work item gh:acme/widgets#1 lands first, because its work has the higher priority. Read the other change and build on it once it merges, then say in this conversation that you rebased."
    );
    let first = wording(
        &overlap,
        &alice,
        &[&bob],
        Standing::First(OrderRule::Priority),
    );
    assert!(
        first.ends_with(
            "Yours lands first, because its work has the higher priority. Work item gh:acme/widgets#2 builds on it once it merges; go on with your work."
        ),
        "{first}"
    );
    let tied = wording(&overlap, &alice, &[&bob], ARBITERS_ASKED);
    assert!(
        tied.contains("meet at a published contract")
            && tied.ends_with("yw asked the project's arbiters."),
        "{tied}"
    );
    for text in [&first, &second, &tied] {
        assert!(!text.contains("Rebase onto the base now"), "{text}");
    }
}

#[test]
fn a_collision_with_no_order_yet_asks_its_holders_to_agree() {
    let text = wording(
        &collision(OverlapKind::SameFile),
        &side(1, "alice", &[]),
        &[&side(2, "bob", &[])],
        Standing::Unordered,
    );
    assert!(
        text.ends_with(
            "default:config/app.yaml. Write to bob (yw send bob) to agree which lands first."
        ),
        "{text}"
    );
}

#[test]
fn a_moved_base_message_names_the_merged_pull_request_and_asks_for_a_rebase_next_time() {
    let moved = Overlap::new(
        OverlapKind::MainMoved,
        [ItemId(2)].into(),
        Some(MergeMark {
            pr: PrRef::parse("acme/widgets#7").unwrap(),
            at: START,
        }),
        [path("b.rs")].into(),
    )
    .unwrap();
    assert_eq!(
        wording(
            &moved,
            &side(2, "bob", &["bob/2"]),
            &[],
            Standing::Unordered
        ),
        "Base moved: pull request acme/widgets#7 was merged into the base after your branch bob/2 took its base, and it changed files that branch changes too: default:b.rs. Rebase onto the base when you next work on this claim."
    );
}

#[test]
fn an_order_that_changed_says_who_lands_first_now_and_what_to_do() {
    let overlap = collision(OverlapKind::SameFile);
    let alice = side(1, "alice", &["alice/1-x"]);
    let bob = side(2, "bob", &["bob/2-y"]);
    assert_eq!(
        reordered_wording(
            &SAME_FILE_WORDS,
            &overlap,
            &[&bob],
            Standing::First(OrderRule::InReview)
        ),
        "The order changed: yours now lands first, because it is in review. Work item gh:acme/widgets#2 rebases onto it once it merges; go on with your work."
    );
    assert_eq!(
        reordered_wording(
            &SAME_FILE_WORDS,
            &overlap,
            &[&alice],
            Standing::Second(OrderRule::InReview)
        ),
        "The order changed: work item gh:acme/widgets#1 now lands first, because it is in review. Once it merges, rebase onto the base and resolve the shared files (default:config/app.yaml), then say in this conversation that you rebased."
    );
    assert_eq!(
        reordered_wording(&SAME_FILE_WORDS, &overlap, &[&bob], ARBITERS_ASKED),
        "The order changed: the order rule cannot decide whether yours or work item gh:acme/widgets#2 lands first: both are at work, their work has the same priority and was claimed at the same time. yw asked the project's arbiters."
    );
}

#[test]
fn a_ties_escalation_names_both_items_where_they_meet_and_why_the_rule_cannot_decide() {
    let names = [side(1, "alice", &[]).item, side(2, "bob", &[]).item];
    let reason = tie_reason(&collision(OverlapKind::Contract), &names, true).unwrap();
    assert_eq!(
        reason.as_str(),
        "Work items gh:acme/widgets#1 \"Refund rounding\" and gh:acme/widgets#2 \"Refund rounding\" meet at a published contract: one changes default:config/app.yaml, and the other works where that contract is used. The order rule cannot decide which lands first: both are in review, their work has the same priority and was claimed at the same time."
    );
    let long = Overlap::new(
        OverlapKind::SameFile,
        [ItemId(1), ItemId(2)].into(),
        None,
        [path(&format!("{}.rs", "a".repeat(2100)))].into(),
    )
    .unwrap();
    let counted = tie_reason(&long, &names, false).unwrap();
    assert!(
        counted
            .as_str()
            .contains("change the same files: one path, too long to name here."),
        "{}",
        counted.as_str()
    );
}
