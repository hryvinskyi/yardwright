//! The contract of signing in by mail: whom a link sent to a mailbox signs in, and that allowing it
//! changes nothing else of the channel.

use super::*;

use yw_app::records::Moved;
use yw_domain::notify::MailAddress;
use yw_domain::project::Ends;

contract!(
    a_mailbox_names_its_members_in_every_project_that_is_still_here,
    allowing_the_sign_in_keeps_what_the_channel_is_asked_to_carry,
    a_session_keeps_when_its_person_last_proved_who_they_are,
);

fn mailbox(member: MemberId, address: &str, signs_in: bool) -> ChannelRecord {
    ChannelRecord {
        member,
        kind: ChannelKind::Email,
        state: ChannelState::Confirmed {
            address: address_of(address),
            at: at(20),
            signs_in,
        },
        created_at: at(19),
    }
}

fn address_of(text: &str) -> ChannelAddress {
    ChannelAddress::parse(ChannelKind::Email, text).unwrap()
}

async fn put(store: &Arc<dyn Store>, channels: &[(ProjectId, &ChannelRecord)]) {
    let mut tx = store.begin().await.unwrap();
    for (project, channel) in channels {
        tx.put_channel(*project, channel).await.unwrap();
    }
    tx.commit().await.unwrap();
}

async fn named_by(store: &Arc<dyn Store>, address: &str) -> Vec<InProject<ChannelRecord>> {
    let mut tx = store.read().await.unwrap();
    tx.channels_signing_in(&MailAddress::parse(address).unwrap())
        .await
        .unwrap()
}

async fn a_mailbox_names_its_members_in_every_project_that_is_still_here(store: Arc<dyn Store>) {
    seed(&store).await;
    let alice = mailbox(ALICE, "Office@example.com", true);
    let bob = mailbox(BOB, "office@example.com", false);
    let dave = mailbox(DAVE, "office@example.com", true);
    put(&store, &[(A, &alice), (A, &bob), (B, &dave)]).await;
    let both = [
        InProject {
            project: A,
            record: alice.clone(),
        },
        InProject {
            project: B,
            record: dave.clone(),
        },
    ];
    assert_eq!(named_by(&store, "OFFICE@example.com").await, both);
    assert!(named_by(&store, "office@example.org").await.is_empty());

    let ends = Ends {
        at: at(500),
        by: Some(ALICE),
        erasing_since: None,
    };
    let moved = Moved {
        at: at(100),
        to: None,
    };
    let mut tx = store.begin().await.unwrap();
    tx.set_project_ends(A, Some(&ends)).await.unwrap();
    tx.set_project_moved(B, Some(&moved)).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        named_by(&store, "office@example.com").await,
        both[..1],
        "a project that waits for its deletion can still be kept by whoever signs in"
    );

    let broken = ChannelRecord {
        state: ChannelState::Broken {
            address: address_of("Office@example.com"),
            at: at(30),
            reason: "refused address".to_owned(),
        },
        ..alice
    };
    put(&store, &[(A, &broken)]).await;
    assert!(named_by(&store, "office@example.com").await.is_empty());
}

async fn allowing_the_sign_in_keeps_what_the_channel_is_asked_to_carry(store: Arc<dyn Store>) {
    seed(&store).await;
    let quiet = mailbox(ALICE, "alice@example.com", false);
    let open = mailbox(ALICE, "alice@example.com", true);
    put(&store, &[(A, &quiet)]).await;
    let mut tx = store.begin().await.unwrap();
    tx.set_run_question_opt_in(A, ALICE, ChannelKind::Email, true)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let asked = [(ALICE, ChannelKind::Email)];
    for channel in [&open, &quiet] {
        put(&store, &[(A, channel)]).await;
        let mut tx = store.read().await.unwrap();
        assert_eq!(
            tx.channels_of(A, ALICE).await.unwrap(),
            std::slice::from_ref(channel)
        );
        assert_eq!(tx.run_question_opt_ins(A).await.unwrap(), asked);
    }
    put(&store, &[(A, &mailbox(ALICE, "other@example.com", false))]).await;
    let mut tx = store.read().await.unwrap();
    assert!(
        tx.run_question_opt_ins(A).await.unwrap().is_empty(),
        "another address was never asked to carry the questions"
    );
}

async fn a_session_keeps_when_its_person_last_proved_who_they_are(store: Arc<dyn Store>) {
    seed(&store).await;
    let session = UiSessionRecord {
        hash: TokenHash::new("ui:alice".to_owned()),
        member: ALICE,
        token: TokenHash::new("hash:alice".to_owned()),
        proved_at: at(10),
        expires_at: at(100),
    };
    let mut tx = store.begin().await.unwrap();
    tx.insert_token(A, &token("hash:alice", "AAAAAAAA", ALICE, 1))
        .await
        .unwrap();
    tx.insert_ui_session(A, &session).await.unwrap();
    tx.extend_ui_session(A, &session.hash, at(200))
        .await
        .unwrap();
    let used = tx.ui_session(&session.hash).await.unwrap().unwrap().record;
    assert_eq!((used.proved_at, used.expires_at), (at(10), at(200)));
    tx.renew_ui_session(B, &session.hash, at(50), at(300))
        .await
        .unwrap();
    let elsewhere = tx.ui_session(&session.hash).await.unwrap().unwrap().record;
    assert_eq!(elsewhere, used, "the session of another project");
    tx.renew_ui_session(A, &session.hash, at(50), at(300))
        .await
        .unwrap();
    let renewed = tx.ui_session(&session.hash).await.unwrap().unwrap().record;
    assert_eq!((renewed.proved_at, renewed.expires_at), (at(50), at(300)));
}
