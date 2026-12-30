//! What happened, in words.

use std::collections::BTreeMap;

use super::*;
use crate::colour::Colour;
use crate::handle::Handle;
use crate::ids::{FileId, NoteId};
use crate::item::{ChangeReason, FileName, QaResult, QaSummary, Stage};
use crate::label::{LabelChange, LabelName};
use crate::member::{PersonRole, Role};
use crate::project::ProjectName;
use crate::run::RunKey;

#[test]
fn what_was_done_to_a_claim_names_whose_it_was_and_what_yw_did_is_not_told_as_a_members_act() {
    let (item, member) = (ItemId(42), MemberId(2));
    let names = BTreeMap::from([(member, Handle::parse("bob").unwrap())]);
    let stale = EventKind::ReleasedStale(ReleasedStale {
        item,
        member,
        last_seen: OffsetDateTime::UNIX_EPOCH,
    });
    let forced = EventKind::ForceReleased(ForceReleased {
        item,
        member,
        by: None,
    });
    let merged = EventKind::CompletedByMerge(CompletedByMerge { item, member });
    let from_tracker = EventKind::NoteAdded(NoteAdded {
        item,
        note: NoteId(7),
        by: member,
        publish: false,
        from_tracker: true,
    });
    let file = EventKind::FileRemoved(HandledFile {
        item,
        file: FileId(21),
        by: member,
        name: FileName::parse("totals.png").unwrap(),
    });
    let on_the_board = EventKind::StageChanged(StageChanged {
        item,
        by: member,
        reason: ChangeReason::parse("ready").unwrap(),
        from: Stage::InReview,
        to: Stage::ReadyForQa,
        from_tracker: true,
    });
    let checked = |result| {
        EventKind::QaTold(QaTold {
            item,
            by: member,
            result,
            commit: None,
            summary: QaSummary::parse("The totals were compared.").unwrap(),
            needs_person: None,
            hold: None,
            lifted: None,
        })
    };
    let label = |change| {
        EventKind::LabelChanged(LabelChanged {
            by: member,
            label: LabelName::parse("bug").unwrap(),
            change,
        })
    };
    let passed = |to| {
        EventKind::ClaimPassed(ClaimPassed {
            item,
            member,
            run: RunKey::parse("r-0123456789ab").unwrap(),
            to,
        })
    };
    let (gray, red) = (Colour::Gray, Colour::Red);
    let defect = LabelName::parse("defect").unwrap();
    for (event, words) in [
        (
            label(LabelChange::Created { colour: red }),
            "created the label bug",
        ),
        (
            label(LabelChange::Renamed { before: defect }),
            "renamed the label defect to bug",
        ),
        (
            label(LabelChange::Recoloured {
                before: gray,
                after: red,
            }),
            "changed the label bug from gray to red",
        ),
        (
            label(LabelChange::Deleted { items: 0 }),
            "deleted the label bug, which no item had",
        ),
        (
            label(LabelChange::Deleted { items: 1 }),
            "deleted the label bug, which 1 item had",
        ),
        (
            label(LabelChange::Deleted { items: 2 }),
            "deleted the label bug, which 2 items had",
        ),
        (checked(QaResult::Passed), "recorded that QA passed"),
        (checked(QaResult::Failed), "recorded that QA failed"),
        (checked(QaResult::Blocked), "recorded that QA is blocked"),
        (on_the_board, "took its stage from the tracker's board"),
        (stale, "released the claim of bob, which had gone silent"),
        (forced, "released the claim of bob by force"),
        (merged, "completed it: its pull request was merged"),
        (from_tracker, "brought in a note from the tracker"),
        (file, "removed the file totals.png"),
        (
            passed(ClaimOwner::Run),
            "passed the claim to run r-0123456789ab",
        ),
        (
            passed(ClaimOwner::Member),
            "has the claim back from run r-0123456789ab",
        ),
    ] {
        assert_eq!(event.words(&names), words);
    }
    let unnamed = EventKind::ForceReleased(ForceReleased {
        item,
        member: MemberId(9),
        by: None,
    });
    assert_eq!(unnamed.words(&names), "released a claim by force");
}

#[test]
fn what_was_done_to_a_project_and_its_people_is_told_in_words() {
    let (alice, bob) = (MemberId(1), MemberId(2));
    let names = BTreeMap::from([(bob, Handle::parse("bob").unwrap())]);
    let changed = |name: Option<&str>| {
        EventKind::ProjectChanged(ProjectChanged {
            name: name.map(|name| ProjectName::parse(name).unwrap()),
            colour: Colour::Teal,
            by: Some(alice),
        })
    };
    let role = |member, from, to| {
        EventKind::MemberRoleChanged(MemberRoleChanged {
            member,
            from,
            to,
            by: alice,
        })
    };
    let joined = |role| {
        EventKind::MemberJoined(MemberJoined {
            member: bob,
            role,
            invited_by: None,
        })
    };
    let invited = |role| EventKind::InvitationMade(InvitationMade { role, by: alice });
    let (admin, member) = (PersonRole::Admin, PersonRole::Member);
    for (event, words) in [
        (
            changed(Some("The widgets shop")),
            "named the project The widgets shop, with the colour teal",
        ),
        (
            changed(None),
            "left the project without a name, with the colour teal",
        ),
        (role(bob, member, admin), "made bob an admin"),
        (
            role(bob, admin, member),
            "took the role of an admin from bob",
        ),
        (role(MemberId(9), member, admin), "made a member an admin"),
        (joined(Role::Member), "joined the project"),
        (joined(Role::Admin), "joined the project as an admin"),
        (
            joined(Role::Importer),
            "joined the project as an integration",
        ),
        (invited(member), "invited somebody into the project"),
        (
            invited(admin),
            "invited somebody into the project as an admin",
        ),
        (
            EventKind::InvitationWithdrawn(InvitationWithdrawn { by: alice }),
            "took an invitation back",
        ),
        (
            EventKind::ProjectEnding(ProjectEnding {
                at: OffsetDateTime::UNIX_EPOCH,
                by: Some(alice),
            }),
            "asked for the project to be deleted",
        ),
        (
            EventKind::ProjectKept(ProjectKept { by: Some(alice) }),
            "kept the project from being deleted",
        ),
    ] {
        assert_eq!(event.words(&names), words);
    }
}
