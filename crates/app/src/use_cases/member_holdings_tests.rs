use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::member::{PersonRole, Role};
use yw_domain::report::MachineId;
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};
use yw_domain::saved_text::{SavedText, SavedWords, TextName};
use yw_domain::slot::Purpose;
use yw_domain::worktree::{HoldItem, PoolId, WorktreeName};

use super::*;
use crate::use_cases::testing::{Env, Person};
use crate::use_cases::{
    ClaimItem, ClaimItemInput, HoldMode, Invitations, InviteInput, RemoveMember, ReportedRuns,
    SavedTexts, TakeSlot, TakeSlotInput, TakeWorktree, TakeWorktreeInput,
};

const SETTINGS: &str = r#"{
    "areas": [{"name": "billing", "paths": ["packages/billing/**"]}],
    "slots": [{"name": "deploy:prod", "max_hold": "30m"}]
}"#;

fn handle(text: &str) -> Handle {
    Handle::parse(text).unwrap()
}

/// `who` claims the item, takes the slot and a worktree, and saves a text.
async fn takes_everything(env: &Env, who: &Person, item: ItemId) {
    let claim = ClaimItemInput {
        branches: Default::default(),
        item,
        session: who.session,
        areas: vec!["billing".to_owned()],
        wide: None,
        kind: None,
    };
    let claims = ClaimItem::new(&env.deps);
    claims.execute(&who.actor, claim).await.unwrap();
    let slot = TakeSlotInput {
        slot: SlotName::parse("deploy:prod").unwrap(),
        session: who.session,
        purpose: Purpose::parse("ship").unwrap(),
        item: None,
        mode: HoldMode::Session,
    };
    let slots = TakeSlot::new(&env.deps);
    slots.execute(&who.actor, slot).await.unwrap();
    let worktree = TakeWorktreeInput {
        session: who.session,
        machine: MachineId::parse("0123456789abcdef0123456789abcdef").unwrap(),
        pool: PoolId::parse("a1b2c3").unwrap(),
        names: vec![WorktreeName::parse("worktree1").unwrap()],
        agent: None,
        purpose: Purpose::parse("fix the search index").unwrap(),
        item: HoldItem::Unknown,
    };
    let worktrees = TakeWorktree::new(&env.deps);
    worktrees.execute(&who.actor, worktree).await.unwrap();
    let text = SavedText {
        name: TextName::parse("bug-report").unwrap(),
        words: SavedWords::parse("Steps, expected, actual").unwrap(),
    };
    let texts = SavedTexts::new(&env.deps);
    texts.save(&who.actor, &text, None).await.unwrap();
}

/// A run of `who` on the item is in this state.
async fn runs(env: &Env, who: &Person, key: &str, item: ItemId, state: RunState) {
    let report = RunReport {
        seq: 1,
        standing: RunStanding {
            state,
            held_up: false,
            round: 1,
            checks: None,
        },
        reason: None,
        items: RunItems::new(vec![RunItem {
            item,
            claimed_at: None,
        }])
        .unwrap(),
        machine: None,
        spending: None,
        story: None,
        pipeline: None,
        sessions: None,
        began: None,
        drift: None,
    };
    let reported = ReportedRuns::new(&env.deps);
    let key = RunKey::parse(key).unwrap();
    reported.report(&who.actor, key, report).await.unwrap();
}

#[tokio::test]
async fn an_admin_is_told_what_goes_with_a_member_and_nothing_that_is_theirs_alone() {
    let env = Env::with_settings(SETTINGS).await;
    let first = env.item("gh:acme/widgets#1").await;
    let second = env.item("gh:acme/widgets#2").await;
    takes_everything(&env, &env.alice, first).await;
    runs(
        &env,
        &env.alice,
        "r-0123456789ab",
        first,
        RunState::Implementing,
    )
    .await;
    let waits = RunState::WaitingForPerson;
    runs(&env, &env.alice, "r-0123456789ac", second, waits).await;
    let invitations = Invitations::new(&env.deps);
    for withdrawn in [false, true] {
        let input = InviteInput {
            role: PersonRole::Member,
            mail_to: None,
        };
        let made = invitations.make(&env.alice.actor, input).await.unwrap();
        if withdrawn {
            let id = made.invitation.record.id;
            invitations.withdraw(&env.alice.actor, id).await.unwrap();
        }
    }

    let holdings = MemberHoldings::new(&env.deps);
    let hers = holdings.execute(&env.operator(), &handle("alice")).await;
    let expected = Holdings {
        items: 1,
        slots: vec![SlotName::parse("deploy:prod").unwrap()],
        worktrees: 1,
        runs_at_work: 1,
        saved_texts: 1,
        invitations: 1,
    };
    assert_eq!(hers.unwrap(), expected);
    let bobs = holdings.execute(&env.alice.actor, &handle("bob")).await;
    let nothing = Holdings {
        items: 0,
        slots: Vec::new(),
        worktrees: 0,
        runs_at_work: 0,
        saved_texts: 0,
        invitations: 0,
    };
    assert_eq!(bobs.unwrap(), nothing);
}

#[tokio::test]
async fn only_an_admin_is_told_and_only_of_a_member_who_is_there() {
    let env = Env::new().await;
    env.signed_in("carol", Role::Member).await;
    let holdings = MemberHoldings::new(&env.deps);
    let by_bob = holdings.execute(&env.bob.actor, &handle("carol")).await;
    assert_eq!(by_bob.unwrap_err().code(), "forbidden");
    let remove = RemoveMember::new(&env.deps);
    let alice = &env.alice.actor;
    remove.execute(alice, &handle("carol")).await.unwrap();
    for gone in ["carol", "nobody"] {
        let refused = holdings.execute(alice, &handle(gone)).await.unwrap_err();
        assert_eq!(refused.code(), "not_found", "{gone}");
    }
}
