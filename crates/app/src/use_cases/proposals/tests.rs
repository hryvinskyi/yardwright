use time::Duration;

use yw_domain::ids::{MemberId, ThreadId};
use yw_domain::member::Role;
use yw_domain::message::{Author, Importance, Recipients};
use yw_domain::proposal::{
    Asking, CandidateDigest, Hand, ProposalWords, ProposedCandidate, PublicationFact, Standing,
    WayDigest, WhatItIsCalled, Withdrawal,
};
use yw_domain::recipient::RecipientName;
use yw_domain::session::HostName;

use super::*;
use crate::use_cases::testing::proposals::candidate;
use crate::use_cases::testing::{Env, document};
use crate::use_cases::{ApplySettings, DeleteThread, ListThreads, ReadThread, RemoveMember};

mod looks;
mod moves;

const ONE_APPROVER: &str = r#"{"recipients": [
    {"name": "production", "approvers": ["carol"], "publishers": ["bob"]}
]}"#;

fn words(text: &str) -> ProposalWords {
    ProposalWords::parse(text).unwrap()
}

/// Takes a proposal back whose publication did not begin.
fn taking_back(why: Option<ProposalWords>) -> Withdrawal {
    Withdrawal { why, outside: None }
}

fn called(text: &str) -> WhatItIsCalled {
    WhatItIsCalled::parse(text).unwrap()
}

fn handles(texts: &[&str]) -> Vec<Handle> {
    let handle = |text: &&str| Handle::parse(text).unwrap();
    texts.iter().map(handle).collect()
}

fn host() -> HostName {
    HostName::parse("bob-mac").unwrap()
}

/// A process that would publish in the way of [`candidate`].
fn process(name: &str) -> Leads {
    Leads {
        hand: Hand::parse(name).unwrap(),
        way: WayDigest::parse(&"d".repeat(64)).unwrap(),
    }
}

fn live(version: &str) -> PublicationFact {
    PublicationFact::Live {
        version: called(version),
        names_commit: true,
    }
}

/// The stable code of a refusal, with its words.
fn refused<T: std::fmt::Debug>(result: Result<T, AppError>) -> (&'static str, String) {
    let error = result.unwrap_err();
    (error.code(), error.to_string())
}

async fn proposed(env: &Env, by: &Actor, one: ProposedCandidate) -> Proposal {
    let proposals = Proposals::new(&env.deps);
    let answer = proposals.propose(by, one).await.unwrap();
    assert_eq!(answer.decided, Decided::Now);
    answer.shown.named.proposal
}

/// The number of a proposal of bob's that alice approved.
async fn approved(env: &Env, one: ProposedCandidate) -> ProposalId {
    let id = proposed(env, &env.bob.actor, one).await.id;
    let proposals = Proposals::new(&env.deps);
    proposals.approve(&env.alice.actor, id).await.unwrap();
    id
}

/// Bob's process publishes the approved proposal, and the program tells `fact`.
async fn publishes(env: &Env, id: ProposalId, fact: PublicationFact) {
    let proposals = Proposals::new(&env.deps);
    let bob = &env.bob.actor;
    let leads = process("publishing");
    proposals.begin(bob, id, &leads, host()).await.unwrap();
    proposals.ask(bob, id, &leads).await.unwrap();
    let hand = &leads.hand;
    proposals.record(bob, id, hand, fact).await.unwrap();
}

/// What yw wrote in the conversation, with how much each asks for attention.
async fn told(env: &Env, reader: &Actor, thread: ThreadId) -> Vec<(Importance, String)> {
    let view = ReadThread::new(&env.deps);
    let view = view.execute(reader, thread).await.unwrap();
    let messages = view.messages.into_iter().map(|one| one.record);
    messages
        .inspect(|one| assert_eq!(one.author, Author::System))
        .map(|one| (one.importance, one.body.as_str().to_owned()))
        .collect()
}

async fn conversations(env: &Env, reader: &Actor) -> usize {
    let threads = ListThreads::new(&env.deps);
    threads.execute(reader, None).await.unwrap().len()
}

async fn applies(env: &Env, settings: &str) {
    let apply = ApplySettings::new(&env.deps);
    let settings = document(settings);
    apply.execute(&env.alice.actor, settings).await.unwrap();
}

#[tokio::test]
async fn those_who_may_approve_are_told_of_a_candidate_and_then_of_what_became_of_it() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let proposal = proposed(&env, bob, candidate('1')).await;
    let thread = proposal.thread.unwrap();
    let mut tx = env.deps.store.read().await.unwrap();
    let record = tx.thread(env.project, thread).await.unwrap().unwrap();
    drop(tx);
    let to = Recipients::members([alice.member].into()).unwrap();
    assert_eq!(
        (record.author, record.recipients),
        (Author::Member(bob.member), to)
    );

    let id = proposal.id;
    proposals.approve(alice, id).await.unwrap();
    let again = proposals.approve(alice, id).await.unwrap();
    assert_eq!(again.decided, Decided::Before);
    publishes(&env, id, live("1.4.0")).await;
    let hand = process("publishing").hand;
    let repeated = proposals.record(bob, id, &hand, live("1.4.0")).await;
    assert!(repeated.is_ok(), "the answer was lost: {repeated:?}");

    let messages = told(&env, bob, thread).await;
    let [(first, asks), rest @ ..] = messages.as_slice() else {
        panic!("nobody was told");
    };
    assert_eq!(*first, Importance::High);
    assert!(
        asks.starts_with(
            "bob proposes candidate 111111111111 ('release') for 'production': 1 change on 'main', \
             checked on alice-mac.\nLook at it and decide on the page Candidates.\n"
        ) && asks.contains("yw candidate approve 111111111111\n"),
        "{asks}"
    );
    let rest: Vec<&str> = rest.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(
        rest,
        [
            "alice approved it. Publish it with: yw candidate publish 111111111111",
            "bob published it: version '1.4.0' works at 'production'.",
        ]
    );
}

#[tokio::test]
async fn a_server_that_knows_its_address_leads_whoever_approves_to_the_proposal() {
    let mut env = Env::new().await;
    env.deps.public_url = Some(PublicUrl::parse("https://yw.example.com").unwrap());
    let proposal = proposed(&env, &env.bob.actor, candidate('1')).await;
    let messages = told(&env, &env.alice.actor, proposal.thread.unwrap()).await;
    let address = format!("https://yw.example.com/ui/candidates/{}\n", proposal.id);
    assert!(messages[0].1.contains(&address), "{}", messages[0].1);
}

#[tokio::test]
async fn words_on_a_proposal_reach_its_conversation() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);

    let declined = proposed(&env, bob, candidate('1')).await;
    let why = words("Not on a Friday");
    proposals.decline(alice, declined.id, why).await.unwrap();
    let withdrawn = proposed(&env, bob, candidate('2')).await;
    let why = Some(words("A fix is missing"));
    proposals
        .withdraw(bob, withdrawn.id, taking_back(why))
        .await
        .unwrap();
    let failed = proposed(&env, bob, candidate('3')).await;
    proposals.approve(alice, failed.id).await.unwrap();
    let why = words("The health check failed");
    publishes(&env, failed.id, PublicationFact::Failed { why }).await;
    let given_up = approved(&env, candidate('4')).await;
    let begun = words("Half of it is there");
    publishes(&env, given_up, PublicationFact::Begun { why: begun }).await;
    env.advance(Duration::minutes(6));
    let known = proposals.show(alice, given_up).await.unwrap();
    let withdrawal = Withdrawal {
        outside: known.named.proposal.done_outside(),
        ..taking_back(Some(words("The server is gone")))
    };
    let given_up = proposals
        .withdraw(alice, given_up, withdrawal)
        .await
        .unwrap();

    let expected = [
        (declined.thread, "alice declined it.\nWhy: Not on a Friday"),
        (
            withdrawn.thread,
            "bob withdrew it before anything was published.\nWhy: A fix is missing",
        ),
        (
            failed.thread,
            "Its publication to 'production' failed. bob led it.\nWhat the program says: The health \
             check failed",
        ),
        (
            given_up.shown.named.proposal.thread,
            "alice closed it. Its publication began, and whether it came out is not known.\nWhy: The \
             server is gone",
        ),
    ];
    for (thread, text) in expected {
        let messages = told(&env, bob, thread.unwrap()).await;
        assert_eq!(messages.last().unwrap().1, text);
    }
}

#[tokio::test]
async fn a_candidate_is_published_without_a_conversation_when_nobody_else_is_there_to_tell() {
    let env = Env::new().await;
    let alice = &env.alice.actor;
    let proposals = Proposals::new(&env.deps);
    let own = proposed(&env, alice, candidate('1')).await;
    assert_eq!((own.thread, conversations(&env, alice).await), (None, 0));
    proposals.approve(alice, own.id).await.unwrap();
    publishes(&env, own.id, live("1.4.0")).await;

    let told_of = proposed(&env, &env.bob.actor, candidate('2')).await;
    let delete = DeleteThread::new(&env.deps);
    delete
        .execute(alice, told_of.thread.unwrap())
        .await
        .unwrap();
    proposals.approve(alice, told_of.id).await.unwrap();
    publishes(&env, told_of.id, live("1.5.0")).await;
    let start = CandidateStart::parse("2").unwrap();
    let shown = proposals.find(alice, &start).await.unwrap();
    assert!(!shown.named.proposal.is_open());
    assert_eq!(conversations(&env, alice).await, 0);
}

#[tokio::test]
async fn a_candidate_that_is_proposed_already_stays_as_it_is_until_that_proposal_closed() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let first = proposed(&env, bob, candidate('1')).await;
    let again = proposals.propose(bob, candidate('1')).await.unwrap();
    assert_eq!(again.decided, Decided::Before);
    assert_eq!(again.shown.named.proposal, first);
    assert_eq!(conversations(&env, alice).await, 1);

    let another_way = ProposedCandidate {
        way_back: Some(words("Deploy the version before it")),
        ..candidate('1')
    };
    let (code, _) = refused(proposals.propose(bob, another_way).await);
    assert_eq!(code, "proposal_differs");

    let why = words("Not on a Friday");
    proposals.decline(alice, first.id, why).await.unwrap();
    let second = proposed(&env, bob, candidate('1')).await;
    assert_ne!(second.key(), first.key());
    let start = CandidateStart::parse("111").unwrap();
    let found = proposals.find(bob, &start).await.unwrap();
    assert_eq!(found.named.proposal, second, "the open one");
}

#[tokio::test]
async fn the_settings_say_who_decides_and_a_refusal_tells_who_that_is() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let id = proposed(&env, bob, candidate('1')).await.id;
    let (code, text) = refused(proposals.approve(bob, id).await);
    assert_eq!(code, "not_an_approver");
    assert!(text.ends_with("; who may: alice"), "{text}");

    applies(&env, ONE_APPROVER).await;
    let (code, text) = refused(proposals.approve(alice, id).await);
    assert_eq!(code, "not_an_approver");
    assert!(text.contains("; nobody in the project may: "), "{text}");
    let carol = env.signed_in("carol", Role::Member).await;
    let approved = proposals.approve(&carol, id).await.unwrap().shown;
    assert_eq!(approved.approvers, Some(handles(&["carol"])));
    assert_eq!(
        approved.named.approved_by,
        Some(handles(&["carol"])[0].clone())
    );
    let begun = proposals.begin(alice, id, &process("one"), host()).await;
    let (code, text) = refused(begun);
    assert_eq!(code, "not_a_publisher");
    assert!(text.ends_with("; who may: bob"), "{text}");

    let staging = ProposedCandidate {
        recipient: RecipientName::parse("staging").unwrap(),
        ..candidate('2')
    };
    let (code, text) = refused(proposals.propose(bob, staging).await);
    assert_eq!(code, "unknown_recipient");
    assert!(text.contains("'production'"), "{text}");
    let (code, _) = refused(proposals.propose(&env.importer, candidate('3')).await);
    assert_eq!(code, "forbidden");
}

#[tokio::test]
async fn a_recipient_is_written_as_it_was_before_whatever_the_settings_name() {
    let env = Env::new().await;
    let bob = &env.bob.actor;
    let proposals = Proposals::new(&env.deps);
    let to = |digit, name: &str| ProposedCandidate {
        recipient: RecipientName::parse(name).unwrap(),
        ..candidate(digit)
    };
    let mistyped = proposed(&env, bob, to('1', "Production")).await.id;
    proposals
        .withdraw(bob, mistyped, taking_back(None))
        .await
        .unwrap();
    proposed(&env, bob, to('2', "production")).await;
    let (code, text) = refused(proposals.propose(bob, to('3', "Production")).await);
    assert_eq!(code, "recipient_written_otherwise");
    assert!(text.contains("write it as 'production'"), "{text}");

    let named = r#"{"recipients": [{"name": "Production", "approvers": ["alice"]}]}"#;
    applies(&env, named).await;
    let (code, _) = refused(proposals.propose(bob, to('3', "Production")).await);
    assert_eq!(code, "recipient_written_otherwise");
}

#[tokio::test]
async fn a_recipient_that_the_settings_name_no_more_keeps_no_proposal_open() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let taken_back = proposed(&env, bob, candidate('1')).await.id;
    let declined = proposed(&env, bob, candidate('2')).await.id;
    let elsewhere = r#"{"recipients": [{"name": "staging", "approvers": ["bob"]}]}"#;
    applies(&env, elsewhere).await;
    let (code, _) = refused(proposals.approve(alice, declined).await);
    assert_eq!(code, "unknown_recipient");
    let start = CandidateStart::parse("2").unwrap();
    let shown = proposals.find(bob, &start).await.unwrap();
    assert_eq!(shown.approvers, None);

    proposals
        .withdraw(bob, taken_back, taking_back(None))
        .await
        .unwrap();
    let why = words("Nothing goes there any more");
    proposals.decline(alice, declined, why).await.unwrap();
    let open = proposals.list(bob, ProposalsListed::Open).await.unwrap();
    assert_eq!(open, []);
}

#[tokio::test]
async fn an_approval_that_lapsed_lets_nobody_publish_until_somebody_else_approves() {
    let env = Env::new().await;
    let bob = &env.bob.actor;
    let proposals = Proposals::new(&env.deps);
    let carol = env.signed_in("carol", Role::Member).await;
    let id = approved(&env, candidate('1')).await;
    let leads = process("one");
    proposals.begin(bob, id, &leads, host()).await.unwrap();
    applies(&env, ONE_APPROVER).await;

    let (code, text) = refused(proposals.ask(bob, id, &leads).await);
    assert_eq!(code, "approval_lapsed");
    assert_eq!(
        text,
        "alice approved it and may not do that any more: somebody else has to approve it; who may: carol"
    );
    let start = CandidateStart::parse("1").unwrap();
    let shown = proposals.find(bob, &start).await.unwrap();
    assert!(!shown.is_approval_standing);
    proposals.approve(&carol, id).await.unwrap();
    let asking = proposals.ask(bob, id, &leads).await.unwrap();
    assert_eq!(asking, Asking::Allowed);
}

#[tokio::test]
async fn one_process_at_a_time_publishes_to_a_recipient() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let first = approved(&env, candidate('1')).await;
    let second = approved(&env, candidate('2')).await;
    let (ours, theirs) = (process("ours"), process("theirs"));
    proposals.begin(bob, first, &ours, host()).await.unwrap();
    let begun = proposals.begin(alice, second, &theirs, host()).await;
    let (code, text) = refused(begun);
    assert_eq!(code, "publication_runs");
    assert_eq!(
        text,
        "bob publishes candidate 111111111111 to this recipient, on bob-mac, since 1970-01-01 00:00 UTC"
    );

    env.advance(Duration::minutes(2));
    let standing = proposals.begin(alice, second, &theirs, host()).await;
    assert_eq!(standing.unwrap(), Standing::Unasked);
    let (code, _) = refused(proposals.ask(bob, first, &ours).await);
    assert_eq!(
        code, "publication_led_elsewhere",
        "its process slept and woke"
    );

    proposals.ask(alice, second, &theirs).await.unwrap();
    env.advance(Duration::minutes(7));
    let (code, text) = refused(proposals.begin(bob, first, &ours, host()).await);
    assert_eq!(code, "publication_runs");
    assert!(
        text.starts_with("candidate 222222222222 began to be published"),
        "{text}"
    );
    let hand = &theirs.hand;
    let recorded = proposals.record(alice, second, hand, live("2.0.0")).await;
    assert!(recorded.is_ok(), "it only was silent: {recorded:?}");
    let (code, _) = refused(proposals.begin(bob, first, &ours, host()).await);
    assert_eq!(code, "recipient_moved", "it was proposed before that");
}

#[tokio::test]
async fn what_was_approved_before_a_publication_failed_there_is_not_published() {
    let env = Env::new().await;
    let proposals = Proposals::new(&env.deps);
    let first = approved(&env, candidate('1')).await;
    let second = approved(&env, candidate('2')).await;
    env.advance(Duration::minutes(1));
    let why = words("It did not start");
    publishes(&env, first, PublicationFact::Failed { why }).await;
    let leads = process("one");
    let begun = proposals
        .begin(&env.bob.actor, second, &leads, host())
        .await;
    assert_eq!(refused(begun).0, "recipient_moved");
}

#[tokio::test]
async fn a_process_that_ends_by_itself_leaves_the_publication_to_others_at_once() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let id = approved(&env, candidate('1')).await;
    let (ours, theirs) = (process("ours"), process("theirs"));
    proposals.begin(bob, id, &ours, host()).await.unwrap();
    proposals.let_go(bob, id, &ours.hand).await.unwrap();
    let standing = proposals.begin(alice, id, &theirs, host()).await.unwrap();
    assert_eq!(standing, Standing::Unasked);
    let (code, _) = refused(proposals.sign(bob, id, &ours.hand).await);
    assert_eq!(code, "publication_led_elsewhere");
}

#[tokio::test]
async fn somebody_else_goes_on_with_what_a_member_published_who_left() {
    let env = Env::new().await;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let proposals = Proposals::new(&env.deps);
    let id = approved(&env, candidate('1')).await;
    let (ours, theirs) = (process("ours"), process("theirs"));
    proposals.begin(bob, id, &ours, host()).await.unwrap();
    proposals.ask(bob, id, &ours).await.unwrap();
    let remove = RemoveMember::new(&env.deps);
    remove.execute(alice, &handles(&["bob"])[0]).await.unwrap();

    env.advance(Duration::minutes(1));
    let standing = proposals.begin(alice, id, &theirs, host()).await.unwrap();
    assert_eq!(standing, Standing::Asked { seconds_left: 300 });
    let asking = proposals.ask(alice, id, &theirs).await.unwrap();
    assert_eq!(asking, Asking::NotYet { seconds_left: 300 });
    env.advance(Duration::minutes(5));
    let asking = proposals.ask(alice, id, &theirs).await.unwrap();
    assert_eq!(asking, Asking::Allowed);
}

#[tokio::test]
async fn a_proposal_shows_what_worked_at_its_recipient_before_it() {
    let env = Env::new().await;
    let bob = &env.bob.actor;
    let proposals = Proposals::new(&env.deps);
    let way_back = async |start: &str| {
        let start = CandidateStart::parse(start).unwrap();
        let shown = proposals.find(bob, &start).await.unwrap();
        let candidate = |one: Option<NamedProposal>| one.map(|one| one.proposal.proposed.candidate);
        (candidate(shown.last_live), candidate(shown.failed_since))
    };
    let digest = |digit| Some(candidate(digit).candidate);
    let fails = || PublicationFact::Failed {
        why: words("It did not start"),
    };

    let first = approved(&env, candidate('1')).await;
    assert_eq!(way_back("1").await, (None, None));
    publishes(&env, first, fails()).await;
    env.advance(Duration::minutes(1));
    let second = approved(&env, candidate('2')).await;
    assert_eq!(way_back("2").await, (None, digest('1')));
    publishes(&env, second, live("2.0.0")).await;
    env.advance(Duration::minutes(1));
    let third = approved(&env, candidate('3')).await;
    assert_eq!(way_back("3").await, (digest('2'), None));
    publishes(&env, third, fails()).await;
    env.advance(Duration::minutes(1));
    proposed(&env, bob, candidate('4')).await;
    assert_eq!(way_back("4").await, (digest('2'), digest('3')));
    assert_eq!(way_back("2").await, (None, digest('1')), "as it was then");
    let to = candidate('2').recipient;
    let last = proposals.last_live(bob, &to).await.unwrap();
    assert_eq!(last, Some(candidate('2')));
}

#[tokio::test]
async fn a_beginning_that_several_candidates_share_names_none_of_them() {
    let env = Env::new().await;
    let bob = &env.bob.actor;
    let proposals = Proposals::new(&env.deps);
    let mut similar = candidate('1');
    let digest = format!("1111{}", "2".repeat(60));
    similar.candidate = CandidateDigest::parse(&digest).unwrap();
    proposed(&env, bob, candidate('1')).await;
    proposed(&env, bob, similar).await;
    let find = async |start: &str| {
        let start = CandidateStart::parse(start).unwrap();
        proposals.find(bob, &start).await
    };
    let (code, text) = refused(find("1111").await);
    assert_eq!(code, "ambiguous_candidate");
    assert!(text.contains("111111111111, 111122222222"), "{text}");
    let found = find("11112").await.unwrap().named.proposal;
    assert_eq!(found.proposed.candidate.as_str(), digest);
    assert_eq!(refused(find("2").await).0, "not_found");
}
