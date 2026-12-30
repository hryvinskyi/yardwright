//! The contract of the invitations into a project: each is kept whole and found by its secret in
//! whichever project it is; it ends once, and its address goes when nobody can join with it any more,
//! while when it was mailed stays; and it is removed some time after that.

use super::*;

use yw_domain::ids::InvitationId;
use yw_domain::invitation::{Invitation, InvitationEnd, Mailed};
use yw_domain::member::PersonRole;
use yw_domain::notify::MailAddress;

contract!(
    an_invitation_is_kept_whole_and_found_by_its_secret_in_whichever_project,
    an_invitation_ends_once_and_its_address_goes_with_it,
    a_members_open_invitations_are_withdrawn_together_and_nobody_elses,
    invitations_are_counted_while_open_and_by_when_they_were_mailed,
    an_invitation_loses_its_address_when_its_time_runs_out_and_goes_a_month_later,
    an_invitation_naming_a_missing_member_fails_the_commit,
);

const HOUR: i64 = 3_600;
const DAY: i64 = 24 * HOUR;

fn invitation(id: u64, by: MemberId, mail_to: Option<&str>, made: i64) -> Invitation {
    let address = mail_to.map(|address| MailAddress::parse(address).unwrap());
    let id = InvitationId(id);
    Invitation::new(id, PersonRole::Member, by, address, at(made))
}

fn secret(id: u64) -> TokenHash {
    TokenHash::new(format!("secret:{id}"))
}

async fn invite(store: &Arc<dyn Store>, project: ProjectId, invitations: &[&Invitation]) {
    let mut tx = store.begin().await.unwrap();
    for invitation in invitations {
        let secret = secret(invitation.id.get());
        tx.insert_invitation(project, invitation, &secret)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

/// The invitation without its address, and with this end.
fn closed(invitation: &Invitation, end: Option<InvitationEnd>) -> Invitation {
    Invitation {
        mailed: (invitation.mailed.as_ref()).map(|mailed| Mailed {
            at: mailed.at,
            to: None,
        }),
        end,
        ..invitation.clone()
    }
}

async fn an_invitation_is_kept_whole_and_found_by_its_secret_in_whichever_project(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mailed = Invitation {
        role: PersonRole::Admin,
        ..invitation(1, ALICE, Some("erin@example.com"), 10)
    };
    let bobs = invitation(2, BOB, None, 20);
    let daves = invitation(1, DAVE, None, 15);
    invite(&store, A, &[&mailed, &bobs]).await;
    let mut tx = store.begin().await.unwrap();
    tx.insert_invitation(B, &daves, &secret(9)).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let id = InvitationId(1);
    assert_eq!(tx.invitation(A, id).await.unwrap().as_ref(), Some(&mailed));
    assert_eq!(tx.invitation(B, id).await.unwrap().as_ref(), Some(&daves));
    assert_eq!(tx.invitation(B, InvitationId(2)).await.unwrap(), None);
    assert_eq!(
        tx.invitations(A).await.unwrap(),
        [bobs, mailed],
        "the newest comes first"
    );
    assert_eq!(
        tx.invitation_by_secret(&secret(9)).await.unwrap(),
        Some(InProject {
            project: B,
            record: daves,
        })
    );
    assert_eq!(tx.invitation_by_secret(&secret(3)).await.unwrap(), None);
    let twice = invitation(3, BOB, None, 30);
    let taken = tx.insert_invitation(A, &twice, &secret(9)).await;
    assert!(is_duplicate(taken), "one secret is one invitation's");
}

async fn an_invitation_ends_once_and_its_address_goes_with_it(store: Arc<dyn Store>) {
    seed(&store).await;
    let used = invitation(1, ALICE, Some("erin@example.com"), 10);
    let withdrawn = invitation(2, BOB, None, 20);
    invite(&store, A, &[&used, &withdrawn]).await;
    let joined = InvitationEnd::Used {
        at: at(30),
        member: BOB,
    };
    let taken_back = InvitationEnd::Withdrawn { at: at(40) };

    let mut tx = store.begin().await.unwrap();
    for (id, end) in [
        (used.id, joined),
        (withdrawn.id, taken_back),
        (used.id, taken_back),
    ] {
        tx.end_invitation(A, id, &end).await.unwrap();
    }
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.invitations(A).await.unwrap(),
        [
            closed(&withdrawn, Some(taken_back)),
            closed(&used, Some(joined)),
        ]
    );
}

async fn a_members_open_invitations_are_withdrawn_together_and_nobody_elses(store: Arc<dyn Store>) {
    seed(&store).await;
    let now = 8 * DAY;
    let expired = invitation(1, ALICE, Some("erin@example.com"), 0);
    let first = invitation(2, ALICE, Some("frank@example.com"), 2 * DAY);
    let second = invitation(3, ALICE, None, 3 * DAY);
    let used = invitation(4, ALICE, None, 4 * DAY);
    let bobs = invitation(5, BOB, Some("grace@example.com"), 5 * DAY);
    invite(&store, A, &[&expired, &first, &second, &used, &bobs]).await;
    let joined = InvitationEnd::Used {
        at: at(5 * DAY),
        member: BOB,
    };
    let mut tx = store.begin().await.unwrap();
    tx.end_invitation(A, used.id, &joined).await.unwrap();
    assert_eq!(
        tx.withdraw_invitations_of(A, ALICE, at(now)).await.unwrap(),
        2
    );
    tx.commit().await.unwrap();

    let taken_back = Some(InvitationEnd::Withdrawn { at: at(now) });
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.invitations(A).await.unwrap(),
        [
            bobs,
            closed(&used, Some(joined)),
            closed(&second, taken_back),
            closed(&first, taken_back),
            expired,
        ]
    );
}

async fn invitations_are_counted_while_open_and_by_when_they_were_mailed(store: Arc<dyn Store>) {
    seed(&store).await;
    let now = 7 * DAY;
    let runs_out_now = invitation(1, ALICE, Some("erin@example.com"), 0);
    let mailed = invitation(2, ALICE, Some("frank@example.com"), now - HOUR);
    let withdrawn = invitation(3, BOB, Some("grace@example.com"), now - 1);
    let given_by_hand = invitation(4, BOB, None, now - 1);
    invite(
        &store,
        A,
        &[&runs_out_now, &mailed, &withdrawn, &given_by_hand],
    )
    .await;
    let mut tx = store.begin().await.unwrap();
    let taken_back = InvitationEnd::Withdrawn { at: at(now - 1) };
    tx.end_invitation(A, withdrawn.id, &taken_back)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.open_invitations(A, at(now)).await.unwrap(), 2);
    assert_eq!(tx.open_invitations(A, at(now - 1)).await.unwrap(), 3);
    assert_eq!(tx.open_invitations(B, at(now)).await.unwrap(), 0);
    for (since, count) in [(now - HOUR, 2), (now - HOUR + 1, 1)] {
        let sent = tx.mailed_invitations_since(A, at(since)).await.unwrap();
        assert_eq!(sent, count, "a withdrawn one was sent all the same");
    }
    assert_eq!(tx.mailed_invitations_since(B, at(0)).await.unwrap(), 0);
}

async fn an_invitation_loses_its_address_when_its_time_runs_out_and_goes_a_month_later(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    // The day each of them stopped being one to join with: the 7th, the 8th, the 9th and the 10th.
    let expired = invitation(1, ALICE, Some("erin@example.com"), 0);
    let withdrawn = invitation(2, ALICE, None, 6 * DAY);
    let used = invitation(3, ALICE, None, 5 * DAY);
    let open = invitation(4, ALICE, Some("frank@example.com"), 3 * DAY);
    invite(&store, A, &[&expired, &withdrawn, &used, &open]).await;
    let taken_back = InvitationEnd::Withdrawn { at: at(8 * DAY) };
    let joined = InvitationEnd::Used {
        at: at(9 * DAY),
        member: BOB,
    };
    let mut tx = store.begin().await.unwrap();
    for (id, end) in [(withdrawn.id, taken_back), (used.id, joined)] {
        tx.end_invitation(A, id, &end).await.unwrap();
    }
    tx.commit().await.unwrap();

    let expired = closed(&expired, None);
    let withdrawn = closed(&withdrawn, Some(taken_back));
    let used = closed(&used, Some(joined));
    let without_address = closed(&open, None);
    for (day, removed, left) in [
        (7, 0, vec![&withdrawn, &used, &open, &expired]),
        (36, 0, vec![&withdrawn, &used, &without_address, &expired]),
        (37, 1, vec![&withdrawn, &used, &without_address]),
        (38, 1, vec![&used, &without_address]),
        (39, 1, vec![&without_address]),
        (40, 1, vec![]),
    ] {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.clear_old_invitations(B, at(day * DAY)).await.unwrap(), 0);
        let went = tx.clear_old_invitations(A, at(day * DAY)).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(went, removed, "on day {day}");
        let mut tx = store.read().await.unwrap();
        let kept = tx.invitations(A).await.unwrap();
        assert_eq!(kept.iter().collect::<Vec<_>>(), left, "on day {day}");
    }
}

async fn an_invitation_naming_a_missing_member_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let by_a_stranger = invitation(1, DAVE, None, 10);
    tx.insert_invitation(A, &by_a_stranger, &secret(1))
        .await
        .unwrap();
    assert!(matches!(tx.commit().await, Err(StoreError::Backend(_))));
}
