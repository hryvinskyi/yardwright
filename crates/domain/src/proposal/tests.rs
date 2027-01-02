use time::{Duration, OffsetDateTime};

use super::*;
use crate::item::ExternalRef;
use crate::paths::RelPath;
use crate::recipient::RecipientName;
use crate::run::foreign_line::ForeignLine;
use crate::session::HostName;
use crate::settings::Recipients;
use crate::testing::{ALICE, BOB, CAROL, at, on_the_wire, settings};

const SECOND: Duration = Duration::SECOND;

/// Something done to a candidate that is proposed.
type Changed = fn(&mut ProposedCandidate);

/// Alice proposes, bob approves, and carol is there too.
fn handle(member: MemberId) -> Handle {
    let name = match member {
        ALICE => "alice",
        BOB => "bob",
        _ => "carol",
    };
    Handle::parse(name).unwrap()
}

/// The recipients of a project with this one, `production`.
fn recipients(production: &str) -> Recipients {
    let written = format!(r#"{{"recipients":[{{"name":"production",{production}}}]}}"#);
    settings(&written).recipients().clone()
}

fn bob_approves() -> Recipients {
    recipients(r#""approvers":["bob"]"#)
}

fn rule(of: &Recipients) -> &RecipientRule {
    of.rule_for(&RecipientName::parse("production").unwrap())
        .unwrap()
}

fn words(text: &str) -> ProposalWords {
    ProposalWords::parse(text).unwrap()
}

fn called(text: &str) -> WhatItIsCalled {
    WhatItIsCalled::parse(text).unwrap()
}

fn commit(digit: char) -> CommitSha {
    CommitSha::parse_full(&digit.to_string().repeat(40)).unwrap()
}

fn way(digit: char) -> WayDigest {
    WayDigest::parse(&digit.to_string().repeat(64)).unwrap()
}

fn change(name: &str, revision: char) -> ProposedChange {
    ProposedChange {
        name: ProposedName::parse(name).unwrap(),
        revision: commit(revision),
        title: ForeignLine::of("Tax rates"),
        item: Some(ExternalRef::parse("gh:acme/widgets#42").unwrap()),
        adds: 1,
    }
}

fn by_hand(files: usize) -> ByHand {
    let file = |number| ByHandFile {
        path: RelPath::parse(&format!("migrations/{number}.sql")).unwrap(),
        change: ProposedName::parse("12").unwrap(),
    };
    ByHand {
        what: words("restore the backup"),
        files: (0..files).map(file).collect(),
        more: 0,
    }
}

/// So many changes of the version before are missing.
fn left_out(changes: usize) -> LeftOut {
    let left = LeftChange {
        name: ProposedName::parse("11").unwrap(),
        revision: commit('9'),
        title: ForeignLine::of("Gift cards"),
        how: HowLeft::Missing,
    };
    LeftOut {
        since: CandidateDigest::parse(&"7".repeat(64)).unwrap(),
        base: None,
        changes: vec![left; changes],
    }
}

fn candidate() -> ProposedCandidate {
    let name = |text| ProposedName::parse(text).unwrap();
    ProposedCandidate {
        candidate: CandidateDigest::parse(&"0a1b2c3d4e5f6789".repeat(4)).unwrap(),
        name: name("release"),
        recipient: RecipientName::parse("production").unwrap(),
        base: ProposedBase {
            name: name("main"),
            commit: commit('b'),
        },
        commit: commit('c'),
        changes: vec![change("12", '1'), change("14", '2')],
        check: ProposedCheck {
            by: vec![name("tests")],
            at: at(-10),
            host: HostName::parse("alice-mac").unwrap(),
        },
        way: WayToPublish {
            program: name("deploy"),
            version: name("1.0.0"),
            settings: [(name("service"), ProposedSetting::parse("\"shop\"").unwrap())].into(),
            variables: vec![name("SHOP_TOKEN")],
            digest: way('d'),
        },
        way_back: Some(words("deploy the version before it")),
        by_hand: vec![by_hand(1)],
        leaves_out: Some(left_out(1)),
    }
}

/// Alice's proposal, made at 0.
fn proposed() -> Proposal {
    Proposal::new(ProposalId(7), candidate(), ALICE, at(0)).unwrap()
}

fn acting(member: MemberId, handle: &Handle) -> ActingMember<'_> {
    ActingMember {
        member,
        handle,
        role: Role::Member,
    }
}

/// What is asked of a proposal by members of a project with these recipients.
struct Project {
    recipients: Recipients,
    /// Whoever approved, when they still are a member.
    approver: Option<MemberId>,
}

impl Project {
    fn new(recipients: Recipients) -> Self {
        Self {
            recipients,
            approver: Some(BOB),
        }
    }

    fn with<R>(&self, act: impl FnOnce(&Rights<'_>) -> R) -> R {
        let handle = self.approver.map(handle);
        let approver = self.approver.zip(handle.as_ref());
        act(&Rights {
            rule: rule(&self.recipients),
            approver: approver.map(|(member, handle)| acting(member, handle)),
        })
    }

    fn approve(
        &self,
        proposal: &mut Proposal,
        by: MemberId,
        now: OffsetDateTime,
    ) -> Result<Decided, ProposalRefused> {
        self.approve_after(proposal, by, None, now)
    }

    fn approve_after(
        &self,
        proposal: &mut Proposal,
        by: MemberId,
        last_end: Option<&LastEnd>,
        now: OffsetDateTime,
    ) -> Result<Decided, ProposalRefused> {
        self.with(|rights| proposal.approve(&acting(by, &handle(by)), rights, last_end, now))
    }

    fn decline(&self, proposal: &mut Proposal, by: MemberId) -> Result<Decided, ProposalRefused> {
        let rule = rule(&self.recipients);
        proposal.decline(
            &acting(by, &handle(by)),
            rule,
            words("not on Friday"),
            at(2),
        )
    }

    fn withdraw(
        &self,
        proposal: &mut Proposal,
        by: MemberId,
        why: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<Decided, ProposalRefused> {
        let rule = rule(&self.recipients);
        let withdrawal = Withdrawal {
            why: why.map(words),
            outside: proposal.done_outside(),
        };
        proposal.withdraw(&acting(by, &handle(by)), rule, withdrawal, now)
    }

    fn begin_in(
        &self,
        proposal: &mut Proposal,
        by: MemberId,
        around: &Around,
        now: OffsetDateTime,
    ) -> Result<Standing, ProposalRefused> {
        let (handle, hand, way) = (handle(by), hand(by), way('d'));
        let caller = Caller {
            hand: &hand,
            member: acting(by, &handle),
            way: &way,
        };
        let host = HostName::parse("alice-mac").unwrap();
        self.with(|rights| proposal.begin(&caller, host, rights, around, now))
    }

    fn begin(
        &self,
        proposal: &mut Proposal,
        by: MemberId,
        now: OffsetDateTime,
    ) -> Result<Standing, ProposalRefused> {
        self.begin_in(proposal, by, &Around::default(), now)
    }

    fn ask(
        &self,
        proposal: &mut Proposal,
        by: MemberId,
        now: OffsetDateTime,
    ) -> Result<Asking, ProposalRefused> {
        let (handle, hand, way) = (handle(by), hand(by), way('d'));
        let caller = Caller {
            hand: &hand,
            member: acting(by, &handle),
            way: &way,
        };
        self.with(|rights| proposal.ask(&caller, rights, now))
    }

    /// A proposal that bob approved at 1.
    fn approved(&self) -> Proposal {
        let mut proposal = proposed();
        assert_eq!(self.approve(&mut proposal, BOB, at(1)), Ok(Decided::Now));
        proposal
    }

    /// One whose publication alice leads since 10.
    fn led(&self) -> Proposal {
        let mut proposal = self.approved();
        let begun = self.begin(&mut proposal, ALICE, at(10));
        assert_eq!(begun, Ok(Standing::Unasked));
        proposal
    }

    /// One whose program alice was allowed to ask at 10.
    fn asked(&self) -> Proposal {
        let mut proposal = self.led();
        let asked = self.ask(&mut proposal, ALICE, at(10));
        assert_eq!(asked, Ok(Asking::Allowed));
        proposal
    }
}

/// The process that a member publishes with.
fn hand(of: MemberId) -> Hand {
    Hand::parse(&format!("process-{of}")).unwrap()
}

fn record(
    proposal: &mut Proposal,
    by: MemberId,
    fact: PublicationFact,
    now: OffsetDateTime,
) -> Result<(), ProposalRefused> {
    proposal.record(&hand(by), by, fact, now)
}

fn taken() -> PublicationFact {
    PublicationFact::Taken {
        reference: called("run 12"),
    }
}

fn live() -> PublicationFact {
    PublicationFact::Live {
        version: called("1.4.0"),
        names_commit: true,
    }
}

fn refused() -> PublicationFact {
    PublicationFact::Refused {
        why: words("the window is closed"),
    }
}

fn begun() -> PublicationFact {
    PublicationFact::Begun {
        why: words("the tag is there, the image is not"),
    }
}

fn is_approved(proposal: &Proposal) -> bool {
    matches!(proposal.state, ProposalState::Approved { .. })
}

fn end(proposal: &Proposal) -> &ProposalEnd {
    match &proposal.state {
        ProposalState::Closed(closing) => &closing.end,
        open => panic!("it is open: {open:?}"),
    }
}

/// Who leads the publication that a refusal names.
fn led_by(refused: Result<impl std::fmt::Debug, ProposalRefused>) -> Option<Leader> {
    match refused {
        Err(ProposalRefused::Runs(running)) => running.led_by,
        other => panic!("no other publication is named: {other:?}"),
    }
}

#[test]
fn a_candidate_is_proposed_once_while_nothing_that_was_shown_of_it_changed() {
    let proposal = proposed();
    let but = |changed: Changed| {
        let mut other = candidate();
        changed(&mut other);
        proposal.is_same_as(&other)
    };
    let same: [Changed; 3] = [
        |_| (),
        |other| other.check.at = at(5),
        |other| other.changes[0].title = ForeignLine::of("Tax rates, again"),
    ];
    for changed in same {
        assert_eq!(but(changed), Ok(()));
    }
    let another: [(ProposedPart, Changed); 9] = [
        (ProposedPart::Candidate, |other| {
            other.candidate = CandidateDigest::parse(&"f".repeat(64)).unwrap();
        }),
        (ProposedPart::Recipient, |other| {
            other.recipient = RecipientName::parse("staging").unwrap();
        }),
        (ProposedPart::Base, |other| other.base.commit = commit('e')),
        (ProposedPart::Changes, |other| other.changes.reverse()),
        (ProposedPart::Changes, |other| {
            other.changes[1].revision = commit('3');
        }),
        (ProposedPart::Commit, |other| other.commit = commit('e')),
        (ProposedPart::Way, |other| other.way.digest = way('e')),
        (ProposedPart::Way, |other| other.way.settings.clear()),
        (ProposedPart::WayBack, |other| other.by_hand.clear()),
    ];
    for (part, changed) in another {
        let parts = vec![part];
        assert_eq!(but(changed), Err(ProposalRefused::Differs { parts }));
    }
}

#[test]
fn a_proposal_holds_what_there_is_to_approve_and_no_more_than_it_may() {
    let made = |changed: Changed| {
        let mut proposed = candidate();
        changed(&mut proposed);
        Proposal::new(ProposalId(7), proposed, ALICE, at(0)).err()
    };
    let rows: [(Option<NotAProposal>, Changed); 14] = [
        (Some(NotAProposal::NoChanges), |one| one.changes.clear()),
        (None, |one| one.changes = vec![change("12", '1'); 500]),
        (Some(NotAProposal::TooManyChanges), |one| {
            one.changes = vec![change("12", '1'); 501];
        }),
        (Some(NotAProposal::NoChecks), |one| one.check.by.clear()),
        (None, |one| one.check.by = vec![one.name.clone(); 100]),
        (Some(NotAProposal::TooManyChecks), |one| {
            one.check.by = vec![one.name.clone(); 101];
        }),
        (None, |one| {
            one.way.variables = vec![one.name.clone(); 99];
        }),
        (Some(NotAProposal::TooManySettings), |one| {
            one.way.variables = vec![one.name.clone(); 100];
        }),
        (None, |one| one.by_hand = vec![by_hand(50); 2]),
        (Some(NotAProposal::TooMuchByHand), |one| {
            one.by_hand = vec![by_hand(50), by_hand(51)];
        }),
        (None, |one| one.by_hand = vec![by_hand(0); 20]),
        (Some(NotAProposal::TooMuchByHand), |one| {
            one.by_hand = vec![by_hand(0); 21];
        }),
        (None, |one| one.leaves_out = Some(left_out(500))),
        (Some(NotAProposal::TooMuchLeftOut), |one| {
            one.leaves_out = Some(left_out(501));
        }),
    ];
    for (place, (refused, changed)) in rows.into_iter().enumerate() {
        assert_eq!(made(changed), refused, "row {place}");
    }
}

#[test]
fn what_is_proposed_is_read_as_it_was_told_and_its_commits_only_in_full() {
    let told = on_the_wire(&candidate());
    for commit in [
        "/commit",
        "/base/commit",
        "/changes/0/revision",
        "/leaves_out/changes/0/revision",
    ] {
        let mut short = told.clone();
        *short.pointer_mut(commit).unwrap() = "abc1234".into();
        assert!(serde_json::from_value::<ProposedCandidate>(short).is_err());
    }
}

#[test]
fn no_machine_and_no_item_of_a_proposal_is_named_with_what_nobody_sees() {
    let told = on_the_wire(&candidate());
    for (place, text) in [
        ("/check/host", "alice\u{202e}-mac"),
        ("/changes/0/item", "desk:7\u{200b}"),
    ] {
        let mut hidden = told.clone();
        *hidden.pointer_mut(place).unwrap() = text.into();
        assert!(serde_json::from_value::<ProposedCandidate>(hidden).is_err());
    }
}

#[test]
fn a_publication_goes_by_the_beginning_of_its_candidate_and_the_number_of_its_proposal() {
    assert_eq!(proposed().key(), "0a1b2c3d4e5f-7");
}

#[test]
fn a_candidate_is_named_by_the_digits_its_id_begins_with() {
    let whole = "0a1b2c3d4e5f6789".repeat(4);
    for start in ["0", &whole] {
        assert_eq!(CandidateStart::parse(start).unwrap().as_str(), start);
    }
    for none in ["", "0A", "0x", "%", &format!("{whole}0")] {
        assert_eq!(CandidateStart::parse(none), Err(NotAStart), "{none}");
    }
}

#[test]
fn only_a_member_that_the_recipient_names_decides_on_a_proposal() {
    let project = Project::new(bob_approves());
    let mut proposal = proposed();
    for stranger in [ALICE, CAROL] {
        let refused = Err(ProposalRefused::NotAnApprover);
        assert_eq!(project.approve(&mut proposal, stranger, at(1)), refused);
        assert_eq!(project.decline(&mut proposal, stranger), refused);
    }
    assert_eq!(proposal, proposed());

    assert_eq!(project.decline(&mut proposal, BOB), Ok(Decided::Now));
    let why = words("not on Friday");
    assert_eq!(*end(&proposal), ProposalEnd::Declined { why });
}

#[test]
fn whoever_proposed_approves_too_unless_the_recipient_asks_for_a_second_person() {
    let alone = Project::new(recipients(r#""approvers":["alice"]"#));
    assert_eq!(
        alone.approve(&mut proposed(), ALICE, at(1)),
        Ok(Decided::Now)
    );

    let two = Project::new(recipients(
        r#""approvers":["alice","bob"],"second_person":true"#,
    ));
    let mut proposal = proposed();
    let refused = Err(ProposalRefused::OwnProposal);
    assert_eq!(two.approve(&mut proposal, ALICE, at(1)), refused);
    assert_eq!(two.approve(&mut proposal, BOB, at(1)), Ok(Decided::Now));
}

#[test]
fn a_decision_that_is_told_again_changes_nothing() {
    let project = Project::new(recipients(r#""approvers":["bob","carol"]"#));
    let approved = project.approved();
    let mut proposal = approved.clone();
    for again in [BOB, CAROL] {
        let told = project.approve(&mut proposal, again, at(5));
        assert_eq!(told, Ok(Decided::Before));
    }
    assert_eq!(proposal, approved);

    let mut declined = proposed();
    project.decline(&mut declined, BOB).unwrap();
    let mut withdrawn = proposed();
    project
        .withdraw(&mut withdrawn, ALICE, None, at(2))
        .unwrap();
    assert_eq!(project.decline(&mut declined, BOB), Ok(Decided::Before));
    assert_eq!(
        project.withdraw(&mut withdrawn, ALICE, None, at(3)),
        Ok(Decided::Before)
    );

    let closed = Err(ProposalRefused::IsClosed);
    assert_eq!(project.decline(&mut declined, CAROL), closed);
    assert_eq!(project.withdraw(&mut declined, BOB, None, at(3)), closed);
    assert_eq!(project.decline(&mut withdrawn, BOB), closed);
    assert_eq!(project.approve(&mut withdrawn, BOB, at(3)), closed);
}

#[test]
fn nothing_is_published_that_is_not_approved() {
    let project = Project::new(bob_approves());
    let mut declined = proposed();
    project.decline(&mut declined, BOB).unwrap();
    let mut withdrawn = project.approved();
    project.withdraw(&mut withdrawn, BOB, None, at(2)).unwrap();

    let rows = [
        (proposed(), ProposalRefused::NotApproved),
        (declined, ProposalRefused::IsClosed),
        (withdrawn, ProposalRefused::IsClosed),
    ];
    for (mut proposal, refused) in rows {
        let begun = project.begin(&mut proposal, ALICE, at(10));
        assert_eq!(begun, Err(refused.clone()));
        let asked = project.ask(&mut proposal, ALICE, at(10));
        assert_eq!(asked, Err(refused));
        assert_eq!(proposal.hand, None);
    }
}

#[test]
fn an_approval_counts_no_longer_than_whoever_gave_it_may_give_it() {
    let project = Project::new(recipients(r#""approvers":["alice","bob"]"#));
    let gone = Project {
        recipients: recipients(r#""approvers":["alice","bob"]"#),
        approver: None,
    };
    let lapsed = Err(ProposalRefused::ApprovalLapsed { by: BOB });
    for now in [gone, Project::new(recipients(r#""approvers":["alice"]"#))] {
        let mut waits = project.approved();
        assert_eq!(now.begin(&mut waits, CAROL, at(10)).map(|_| ()), lapsed);
        let mut led = project.led();
        assert_eq!(now.ask(&mut led, ALICE, at(11)).map(|_| ()), lapsed);
        assert!(is_approved(&led));

        assert_eq!(now.approve(&mut led, ALICE, at(12)), Ok(Decided::Now));
        let by_alice = Project {
            approver: Some(ALICE),
            ..now
        };
        let asked = by_alice.ask(&mut led, ALICE, at(12));
        assert_eq!(asked, Ok(Asking::Allowed));
    }
}

#[test]
fn an_approval_of_ones_own_proposal_lapses_when_a_second_person_is_asked_for() {
    let mut proposal = proposed();
    let mut project = Project {
        recipients: recipients(r#""approvers":["alice","bob"]"#),
        approver: Some(ALICE),
    };
    project.approve(&mut proposal, ALICE, at(1)).unwrap();
    project.recipients = recipients(r#""approvers":["alice","bob"],"second_person":true"#);
    let lapsed = Err(ProposalRefused::ApprovalLapsed { by: ALICE });
    assert_eq!(project.begin(&mut proposal, ALICE, at(10)), lapsed);
}

#[test]
fn an_approval_that_lapsed_midway_is_replaced_and_what_was_done_stays() {
    let project = Project::new(recipients(r#""approvers":["bob","carol"]"#));
    let mut proposal = project.asked();
    record(&mut proposal, ALICE, taken(), at(11)).unwrap();

    let now = Project::new(recipients(r#""approvers":["carol"]"#));
    assert_eq!(now.approve(&mut proposal, CAROL, at(12)), Ok(Decided::Now));
    assert_eq!(
        proposal.approval(),
        Some(Approval {
            by: CAROL,
            at: at(12)
        })
    );
    let signed = proposal.sign(&hand(ALICE), ALICE, at(12));
    assert_eq!(signed, Ok(Standing::Taken));
}

#[test]
fn whoever_may_not_publish_gets_neither_the_lead_nor_leave_to_ask() {
    let project = Project::new(bob_approves());
    let now = Project::new(recipients(r#""approvers":["bob"],"publishers":["carol"]"#));
    let refused = ProposalRefused::NotAPublisher;
    let begun = now.begin(&mut project.approved(), ALICE, at(10));
    assert_eq!(begun, Err(refused.clone()));
    let asked = now.ask(&mut project.led(), ALICE, at(11));
    assert_eq!(asked, Err(refused));
}

#[test]
fn a_candidate_is_published_in_the_approved_way_only() {
    let project = Project::new(bob_approves());
    let (alice, hand, other) = (handle(ALICE), hand(ALICE), way('e'));
    let caller = Caller {
        hand: &hand,
        member: acting(ALICE, &alice),
        way: &other,
    };
    let (mut waits, mut led) = (project.approved(), project.led());
    let host = HostName::parse("alice-mac").unwrap();
    let begun =
        project.with(|rights| waits.begin(&caller, host, rights, &Around::default(), at(10)));
    assert_eq!(begun, Err(ProposalRefused::AnotherWay));
    let asked = project.with(|rights| led.ask(&caller, rights, at(11)));
    assert_eq!(asked, Err(ProposalRefused::AnotherWay));
}

#[test]
fn one_process_leads_a_publication_until_it_is_silent_for_two_minutes() {
    let project = Project::new(bob_approves());
    let mut proposal = project.led();
    proposal.sign(&hand(ALICE), ALICE, at(20)).unwrap();

    let second = project.begin(&mut proposal, CAROL, at(22) - SECOND);
    let alice = Leader {
        member: ALICE,
        host: HostName::parse("alice-mac").unwrap(),
        since: at(10),
    };
    assert_eq!(led_by(second), Some(alice));

    let second = project.begin(&mut proposal, CAROL, at(22));
    assert_eq!(second, Ok(Standing::Unasked));
    let lost = Err(ProposalRefused::HandLost);
    assert_eq!(project.ask(&mut proposal, ALICE, at(22)).map(|_| ()), lost);
    assert_eq!(record(&mut proposal, ALICE, live(), at(22)), lost);
    let signed = proposal.sign(&hand(ALICE), ALICE, at(22));
    assert_eq!(signed.map(|_| ()), lost);

    proposal.let_go(&hand(ALICE), ALICE);
    assert_eq!(
        project.ask(&mut proposal, CAROL, at(22)),
        Ok(Asking::Allowed)
    );
}

#[test]
fn a_process_leads_on_after_an_answer_that_was_lost_and_after_a_silence_nobody_used() {
    let project = Project::new(bob_approves());
    let mut proposal = project.led();
    let again = project.begin(&mut proposal, ALICE, at(11));
    assert_eq!(again, Ok(Standing::Unasked));
    assert_eq!(proposal.hand.as_ref().map(|held| held.since), Some(at(10)));
    assert_eq!(
        project.ask(&mut proposal, ALICE, at(30)),
        Ok(Asking::Allowed)
    );
}

#[test]
fn another_member_does_not_speak_for_a_process_whose_name_they_know() {
    let mut proposal = Project::new(bob_approves()).led();
    let recorded = proposal.record(&hand(ALICE), CAROL, live(), at(11));
    assert_eq!(recorded, Err(ProposalRefused::HandLost));
}

#[test]
fn one_candidate_at_a_time_goes_to_a_recipient() {
    let project = Project::new(bob_approves());
    let running = project.led().running(at(11));
    assert!(running.is_some());
    let around = Around {
        running,
        last_end: None,
    };
    let refused = project.begin_in(&mut project.approved(), CAROL, &around, at(11));
    assert_eq!(led_by(refused).map(|one| one.member), Some(ALICE));
}

#[test]
fn a_recipient_is_kept_by_a_live_process_and_by_a_request_whose_end_is_not_known() {
    let project = Project::new(bob_approves());
    assert_eq!(project.approved().running(at(11)), None);
    assert_eq!(project.led().running(at(12)), None);

    let mut asked = project.asked();
    let kept = Running {
        proposal: ProposalId(7),
        led_by: None,
    };
    assert_eq!(asked.running(at(500)), Some(kept));
    record(&mut asked, ALICE, live(), at(500)).unwrap();
    assert_eq!(asked.running(at(500)), None);
}

#[test]
fn what_was_approved_before_another_publication_ended_there_is_proposed_again() {
    let project = Project::new(bob_approves());
    let ends = |end, minutes| {
        let last_end = LastEnd::of(&Closing {
            by: CAROL,
            at: at(minutes),
            approval: None,
            taken: None,
            end,
        });
        Around {
            running: None,
            last_end,
        }
    };
    let went_out = || ProposalEnd::Published {
        version: called("1.3.0"),
        names_commit: true,
    };
    let failed = |fault| ProposalEnd::Failed { fault };
    let why = words("nobody knows");
    let other = PublicationFault::OtherCommit {
        version: called("1.3.0"),
        commit: commit('9'),
    };
    for (end, version) in [
        (went_out(), Some(called("1.3.0"))),
        (failed(other), Some(called("1.3.0"))),
        (failed(PublicationFault::Told { why: why.clone() }), None),
        (
            failed(PublicationFault::NotKnown { why: why.clone() }),
            None,
        ),
    ] {
        let around = ends(end, 5);
        let moved = project.begin_in(&mut project.approved(), ALICE, &around, at(10));
        let refused = ProposalRefused::RecipientMoved { version, at: at(5) };
        assert_eq!(moved, Err(refused));
    }
    for nothing in [
        ProposalEnd::Declined { why },
        ProposalEnd::Withdrawn { why: None },
    ] {
        assert_eq!(ends(nothing, 5).last_end, None);
    }

    let since = |minutes| ends(went_out(), minutes);

    let last = since(5).last_end;
    let refused = ProposalRefused::from(last.clone().unwrap());
    let approve = |mut proposal| project.approve_after(&mut proposal, BOB, last.as_ref(), at(6));
    assert_eq!(approve(proposed()), Err(refused));
    assert_eq!(approve(project.approved()), Ok(Decided::Before));

    let before = project.begin_in(&mut project.approved(), ALICE, &since(-5), at(10));
    assert_eq!(before, Ok(Standing::Unasked));
    // Half of it is out already, and that is not undone by a refusal.
    let midway = project.begin_in(&mut project.asked(), ALICE, &since(5), at(10));
    assert_eq!(midway, Ok(Standing::Asked { seconds_left: 360 }));
}

#[test]
fn a_program_is_asked_again_only_when_the_one_asked_before_cannot_work_any_more() {
    let project = Project::new(bob_approves());
    let mut proposal = project.asked();
    let nearly = at(16) - Duration::milliseconds(500);
    for (now, seconds_left) in [(at(10), 360), (nearly, 1)] {
        let again = project.ask(&mut proposal, ALICE, now);
        assert_eq!(again, Ok(Asking::NotYet { seconds_left }));
    }
    assert_eq!(
        project.ask(&mut proposal, ALICE, at(16)),
        Ok(Asking::Allowed)
    );
    let again = project.ask(&mut proposal, ALICE, at(17));
    assert_eq!(again, Ok(Asking::NotYet { seconds_left: 300 }));
}

#[test]
fn a_request_that_was_accepted_is_never_made_again() {
    let project = Project::new(bob_approves());
    let mut proposal = project.asked();
    record(&mut proposal, ALICE, taken(), at(11)).unwrap();
    let refused = Err(ProposalRefused::WasTaken);
    assert_eq!(
        project.ask(&mut proposal, ALICE, at(500)).map(|_| ()),
        refused
    );
    for denied in [PublicationFact::Absent, self::refused()] {
        assert_eq!(record(&mut proposal, ALICE, denied, at(500)), refused);
    }
}

#[test]
fn nothing_was_done_is_believed_when_no_program_can_do_it_any_more() {
    let project = Project::new(bob_approves());
    let mut proposal = project.asked();
    let early = record(
        &mut proposal,
        ALICE,
        PublicationFact::Absent,
        at(16) - SECOND,
    );
    assert_eq!(early, Err(ProposalRefused::StillAsked { seconds_left: 1 }));

    record(&mut proposal, ALICE, PublicationFact::Absent, at(16)).unwrap();
    assert!(is_approved(&proposal));
    assert_eq!(
        project.ask(&mut proposal, ALICE, at(16)),
        Ok(Asking::Allowed)
    );
}

#[test]
fn a_program_that_refused_did_nothing_and_its_words_stay() {
    let project = Project::new(bob_approves());
    let mut proposal = project.asked();
    for now in [at(11), at(12)] {
        record(&mut proposal, ALICE, refused(), now).unwrap();
    }
    let ProposalState::Approved { refused, .. } = &proposal.state else {
        panic!("it is not approved: {:?}", proposal.state);
    };
    assert_eq!(*refused, Some(words("the window is closed")));
    assert_eq!(
        project.ask(&mut proposal, ALICE, at(12)),
        Ok(Asking::Allowed)
    );
}

#[test]
fn what_is_found_half_done_is_finished_by_whoever_may_publish() {
    let project = Project::new(bob_approves());
    let mut proposal = project.led();
    record(&mut proposal, ALICE, begun(), at(10)).unwrap();
    let begins = project.begin(&mut proposal, ALICE, at(11));
    assert_eq!(begins, Ok(Standing::Asked { seconds_left: 0 }));

    let not_alice = Project::new(recipients(r#""approvers":["bob"],"publishers":["carol"]"#));
    let refused = not_alice.ask(&mut proposal, ALICE, at(11));
    assert_eq!(refused, Err(ProposalRefused::NotAPublisher));
    assert_eq!(
        project.ask(&mut proposal, ALICE, at(11)),
        Ok(Asking::Allowed)
    );
}

#[test]
fn what_works_there_closes_the_proposal_whoever_asked_for_it() {
    let project = Project::new(bob_approves());
    let mut asked = project.asked();
    record(&mut asked, ALICE, taken(), at(11)).unwrap();
    record(&mut asked, ALICE, live(), at(12)).unwrap();
    let closing = Closing {
        by: ALICE,
        at: at(12),
        approval: Some(Approval { by: BOB, at: at(1) }),
        taken: Some(called("run 12")),
        end: ProposalEnd::Published {
            version: called("1.4.0"),
            names_commit: true,
        },
    };
    assert_eq!(asked.state, ProposalState::Closed(closing));

    let mut found = project.led();
    record(&mut found, ALICE, live(), at(12)).unwrap();
    assert!(!found.is_open());
}

#[test]
fn an_end_is_told_twice_and_no_other_end_after_it() {
    let facts = [
        live(),
        PublicationFact::Failed {
            why: words("the health check failed"),
        },
        PublicationFact::OtherCommit {
            version: called("1.4.0"),
            commit: commit('9'),
        },
    ];
    for (told, fact) in facts.iter().enumerate() {
        let mut proposal = Project::new(bob_approves()).asked();
        record(&mut proposal, ALICE, fact.clone(), at(12)).unwrap();
        let closed = proposal.state.clone();
        for (place, again) in facts.iter().enumerate() {
            let is_same = place == told;
            let answer = record(&mut proposal, ALICE, again.clone(), at(13));
            let expected = is_same.then_some(()).ok_or(ProposalRefused::IsClosed);
            assert_eq!(answer, expected, "{again:?} after {fact:?}");
        }
        assert_eq!(proposal.state, closed);
        let late = record(&mut proposal, ALICE, taken(), at(13));
        assert_eq!(late, Err(ProposalRefused::IsClosed));
    }
}

#[test]
fn a_process_that_was_replaced_hears_that_it_is_over_and_may_tell_the_same_end() {
    let project = Project::new(bob_approves());
    let mut proposal = project.asked();
    project.begin(&mut proposal, CAROL, at(22)).unwrap();
    record(&mut proposal, CAROL, live(), at(23)).unwrap();
    let closed = proposal.state.clone();

    assert_eq!(record(&mut proposal, ALICE, live(), at(24)), Ok(()));
    let failed = PublicationFact::Failed {
        why: words("the health check failed"),
    };
    let over = Err(ProposalRefused::IsClosed);
    assert_eq!(record(&mut proposal, ALICE, failed, at(24)), over);
    let signed = proposal.sign(&hand(ALICE), ALICE, at(24));
    assert_eq!(signed.map(|_| ()), over);
    assert_eq!(proposal.state, closed);
}

#[test]
fn a_proposal_is_taken_back_by_whoever_made_it_or_may_approve_it() {
    let project = Project::new(bob_approves());
    for (by, taken_back) in [
        (ALICE, Ok(Decided::Now)),
        (BOB, Ok(Decided::Now)),
        (CAROL, Err(ProposalRefused::NotToWithdraw)),
    ] {
        for mut proposal in [proposed(), project.approved()] {
            let answer = project.withdraw(&mut proposal, by, None, at(3));
            assert_eq!(answer, taken_back);
            assert_eq!(proposal.is_open(), answer.is_err());
        }
    }
}

#[test]
fn what_is_approved_is_taken_back_and_not_declined() {
    let project = Project::new(bob_approves());
    let refused = Err(ProposalRefused::IsApproved { by: BOB });
    assert_eq!(project.decline(&mut project.approved(), BOB), refused);
}

#[test]
fn a_publication_that_is_led_is_not_taken_back() {
    let project = Project::new(bob_approves());
    let mut proposal = project.led();
    let answer = project.withdraw(&mut proposal, BOB, None, at(11));
    assert_eq!(led_by(answer).map(|one| one.member), Some(ALICE));

    proposal.let_go(&hand(ALICE), ALICE);
    let answer = project.withdraw(&mut proposal, BOB, None, at(11));
    assert_eq!(answer, Ok(Decided::Now));
}

#[test]
fn a_publication_that_began_is_given_up_only_by_somebody_who_knows_that_it_did() {
    let project = Project::new(bob_approves());
    let rule = rule(&project.recipients);
    let give_up = |proposal: &mut Proposal, by, outside: Option<DoneOutside>| {
        let withdrawal = Withdrawal {
            why: Some(words("it waits for the accountants")),
            outside,
        };
        proposal.withdraw(&acting(by, &handle(by)), rule, withdrawal, at(30))
    };
    let mut asked = project.asked();
    let before = asked.clone();
    for (by, refused) in [
        (ALICE, ProposalRefused::NotToWithdraw),
        (BOB, ProposalRefused::HasBegun),
    ] {
        assert_eq!(give_up(&mut asked, by, None), Err(refused));
        assert_eq!(asked, before);
    }
    let untouched = give_up(&mut project.approved(), ALICE, None);
    assert_eq!(untouched, Ok(Decided::Now));

    let known = asked.done_outside();
    let on = |act: &dyn Fn(&mut Proposal)| {
        let mut proposal = before.clone();
        act(&mut proposal);
        proposal.let_go(&hand(ALICE), ALICE);
        proposal
    };
    let asked_again = on(&|proposal| {
        let again = project.ask(proposal, ALICE, at(20));
        assert_eq!(again, Ok(Asking::Allowed));
    });
    let half_done = on(&|proposal| record(proposal, ALICE, begun(), at(11)).unwrap());
    let accepted = on(&|proposal| record(proposal, ALICE, taken(), at(11)).unwrap());
    let nothing_done = on(&|proposal| record(proposal, ALICE, refused(), at(11)).unwrap());
    for mut gone_on in [asked_again, half_done, accepted, nothing_done] {
        let answer = give_up(&mut gone_on, BOB, known.clone());
        assert_eq!(answer, Err(ProposalRefused::HasGoneOn));
        assert!(gone_on.is_open());
    }
    assert_eq!(give_up(&mut asked, BOB, known), Ok(Decided::Now));
}

#[test]
fn a_publication_nobody_can_tell_the_end_of_is_closed_by_an_approver_with_words() {
    let project = Project::new(bob_approves());
    let mut proposal = project.asked();
    let why = Some("the program is gone");

    let refused = Err(ProposalRefused::NotToWithdraw);
    assert_eq!(project.withdraw(&mut proposal, ALICE, why, at(20)), refused);
    let early = project.withdraw(&mut proposal, BOB, why, at(13));
    assert_eq!(
        early,
        Err(ProposalRefused::StillAsked { seconds_left: 180 })
    );
    let silent = project.withdraw(&mut proposal, BOB, None, at(16));
    assert_eq!(silent, Err(ProposalRefused::NoWords));

    let closed = project.withdraw(&mut proposal, BOB, why, at(16));
    assert_eq!(closed, Ok(Decided::Now));
    let fault = PublicationFault::NotKnown {
        why: words("the program is gone"),
    };
    assert_eq!(*end(&proposal), ProposalEnd::Failed { fault });
    assert_eq!(proposal.running(at(16)), None);
}

#[test]
fn a_member_who_is_gone_leads_nothing_and_the_program_they_asked_may_still_work() {
    let project = Project::new(bob_approves());
    let mut proposal = project.asked();
    proposal.let_go_of_member(CAROL);
    assert!(proposal.hand.is_some());
    proposal.let_go_of_member(ALICE);

    let goes_on = project.begin(&mut proposal, CAROL, at(11));
    assert_eq!(goes_on, Ok(Standing::Asked { seconds_left: 300 }));
}

#[test]
fn what_whoever_approves_reads_holds_nothing_that_is_not_shown_or_changes_the_rest() {
    for hidden in ["\u{202e}", "\u{200b}", "\u{2028}", "\u{1b}"] {
        let text = format!("1.4{hidden}.0");
        assert_eq!(ProposedName::parse(&text), Err(NotAProposedName));
        assert_eq!(WhatItIsCalled::parse(&text), Err(NotWhatItIsCalled));
        assert_eq!(ProposedSetting::parse(&text), Err(NotASetting));
    }
    let said = "1.4\u{202e}.0";
    assert_eq!(WhatItIsCalled::of(said), Some(called("1.4.0")));
    assert_eq!(ProposalWords::of(said), Some(words("1.4.0")));
}

#[test]
fn a_setting_is_told_with_the_number_of_what_would_not_be_seen() {
    let told = |json: &str| ProposedSetting::of(json).map(|one| one.as_str().to_owned());
    for (json, seen) in [
        ("[\"a\",\"é\"]", "[\"a\",\"é\"]"),
        ("\"a\u{202e}b\u{7f}\"", "\"a\\u202eb\\u007f\""),
        ("\"\u{e0041}\"", "\"\\udb40\\udc41\""),
    ] {
        assert_eq!(told(json), Ok(seen.to_owned()));
    }
    assert_eq!(told(&"1".repeat(2001)), Err(NotASetting));
}

#[test]
fn what_a_program_says_is_kept_without_what_cannot_be_shown_and_no_longer_than_it_may_be() {
    assert_eq!(
        ProposalWords::of(" \u{1b}[31mno\r\n room \u{7} "),
        Some(words("[31mno\n room"))
    );
    assert_eq!(ProposalWords::of(" \u{0} "), None);
    let long = ProposalWords::of(&"é".repeat(2001)).unwrap();
    assert_eq!(long.as_str().chars().count(), 2000);
}

#[test]
fn a_member_is_offered_the_decisions_that_would_not_be_refused() {
    let project = Project::new(bob_approves());
    let nothing = Choices {
        approve: false,
        decline: false,
        publish: false,
        take_back: TakingBack::No,
    };
    let withdraw = Choices {
        take_back: TakingBack::Withdraw,
        ..nothing
    };
    let give_up = Choices {
        take_back: TakingBack::GiveUp,
        ..nothing
    };
    let until = |minutes: i64| Choices {
        take_back: TakingBack::NotYet { until: at(minutes) },
        ..nothing
    };
    let all = Choices {
        approve: true,
        decline: true,
        ..withdraw
    };
    let mut declined = proposed();
    project.decline(&mut declined, BOB).unwrap();
    for (what, proposal, now, alices, bobs) in [
        ("it waits", proposed(), at(1), withdraw, all),
        (
            "it is approved",
            project.approved(),
            at(2),
            withdraw,
            withdraw,
        ),
        ("it is led", project.led(), at(11), until(12), until(12)),
        (
            "its process is silent",
            project.led(),
            at(12),
            withdraw,
            withdraw,
        ),
        (
            "it was asked for",
            project.asked(),
            at(12),
            nothing,
            until(16),
        ),
        (
            "nothing works on it",
            project.asked(),
            at(16),
            nothing,
            give_up,
        ),
        ("it is closed", declined, at(16), nothing, nothing),
    ] {
        for (member, expected) in [(ALICE, alices), (BOB, bobs), (CAROL, nothing)] {
            let handle = handle(member);
            let member = acting(member, &handle);
            let offered = project.with(|rights| proposal.choices(&member, rights, true, now));
            let decisions = Choices {
                publish: false,
                ..offered
            };
            assert_eq!(decisions, expected, "{what}, to {}", member.handle);
        }
    }
}

#[test]
fn a_publication_is_offered_to_a_publisher_who_may_begin_it_or_go_on_with_it_now() {
    let project = Project::new(recipients(r#""approvers":["bob"],"publishers":["alice"]"#));
    let left = Project {
        approver: None,
        ..Project::new(project.recipients.clone())
    };
    let mut declined = proposed();
    project.decline(&mut declined, BOB).unwrap();
    for (what, project, proposal, can_go_out, now, to_alice) in [
        ("it waits", &project, proposed(), true, at(2), false),
        (
            "it is approved",
            &project,
            project.approved(),
            true,
            at(2),
            true,
        ),
        (
            "its approver left",
            &left,
            project.approved(),
            true,
            at(2),
            false,
        ),
        (
            "something else ended there since",
            &project,
            project.approved(),
            false,
            at(2),
            false,
        ),
        ("it is led", &project, project.led(), true, at(11), false),
        (
            "it began and nobody leads it",
            &project,
            project.asked(),
            true,
            at(12),
            true,
        ),
        ("it is closed", &project, declined, true, at(16), false),
    ] {
        for (member, expected) in [(ALICE, to_alice), (BOB, false)] {
            let handle = handle(member);
            let member = acting(member, &handle);
            let choices = project.with(|rights| proposal.choices(&member, rights, can_go_out, now));
            assert_eq!(choices.publish, expected, "{what}, to {}", member.handle);
        }
    }
}

#[test]
fn a_proposal_waits_for_those_who_may_give_it_an_approval_that_counts() {
    let everybody = r#""approvers":["alice","bob"]"#;
    let left = Project {
        approver: None,
        ..Project::new(recipients(everybody))
    };
    let second = Project::new(recipients(&format!(r#"{everybody},"second_person":true"#)));
    let both = Project::new(recipients(everybody));
    let waiting = proposed();
    let approved = both.approved();
    for (what, project, proposal, is_named, expected) in [
        (
            "nobody approved it",
            &both,
            &waiting,
            true,
            [true, true, false],
        ),
        (
            "a second person is asked for",
            &second,
            &waiting,
            true,
            [false, true, false],
        ),
        (
            "it is approved",
            &both,
            &approved,
            true,
            [false, false, false],
        ),
        (
            "its approver left",
            &left,
            &approved,
            true,
            [true, true, false],
        ),
        (
            "its recipient is not named",
            &both,
            &waiting,
            false,
            [false, false, false],
        ),
    ] {
        let offered = [ALICE, BOB, CAROL].map(|member| {
            let handle = handle(member);
            let member = acting(member, &handle);
            project.with(|rights| proposal.choices(&member, rights, is_named, at(2)).approve)
        });
        assert_eq!(offered, expected, "{what}");
    }
}
