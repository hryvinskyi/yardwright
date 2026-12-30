//! The form in which a run is written down that began from other work than its base.

use serde::Deserialize;
use yw_run::{AsItIs, Run, StartCommit, TakenUp, Workplace};

use super::*;
use crate::commands::run::journal::record::{AgreedCode, NewBase};
use crate::commands::run::sample::{asked_for_in_a_pull, begun_in_a_pull, place, record_at};

/// What the yw before this contract makes of a journal: it knows contracts 1 and 2, and a run that stands
/// alone.
#[derive(Deserialize)]
struct ReadBefore {
    contract: Option<u64>,
    run: Option<RunKey>,
}

impl ReadBefore {
    /// The code by which it refuses to do anything with the run; none when it goes on with it.
    fn refuses(&self) -> Option<&'static str> {
        assert_eq!(self.run.is_some(), self.contract.is_some());
        let is_known = self
            .contract
            .is_none_or(|contract| (1..=2).contains(&contract));
        (!is_known).then_some("newer_yw_needed")
    }
}

/// A yw that knows no such run would count the work of others as its own, end the run with its item not
/// done, or say that it had checked what it never saw.
#[test]
fn a_run_that_began_from_other_work_is_left_alone_by_a_yw_that_knows_only_runs_from_a_base() {
    let from_others = || Workplace {
        from: Some(StartCommit::Shown(place().base)),
        ..place()
    };
    let from = || record_at(from_others(), "widgets", vec![], true);
    let mut being_made = record(vec![], true);
    being_made.preparing_tree = Some(from_others());
    let mut shown_there = published(CiOutcome::Accepted, false);
    let phase = begun_in_a_pull().publication.unwrap().phase;
    shown_there.publication.as_mut().unwrap().phase = phase;
    let mut behind_its_work = shown_there.clone();
    behind_its_work.standing = behind_its_work.publication.take();
    let mut owes = begun_in_a_pull();
    owes.publication = None;
    let in_a_tree = Step::AssignedIn {
        place: Box::new(place()),
        pull: "acme/widgets#7".parse().unwrap(),
    };
    let run = &owes.progress.run;
    owes.progress.run = Run::new(run.key().clone(), run.item(), run.limits())
        .after(in_a_tree, Spent::default())
        .unwrap();
    let mut asked_to = record(vec![], true);
    asked_to.beginning = Some(asked_for_in_a_pull());
    let asked = asked_to.clone();
    let mut of_a_fork = record(vec![], true);
    let base = "release/2".to_owned();
    of_a_fork.agreed_fork_code = Some(AgreedCode { base, run: None });
    let mut named = record(vec![], true);
    let run = &named.progress.run;
    named.progress.run = Run::new(run.key().clone(), run.item(), run.limits());
    named.branch = Some("alice/rates".parse().unwrap());
    let mut has_it = named.clone();
    has_it.preparing_tree = Some(place());
    let mut gets_a_base = published(CiOutcome::Accepted, false);
    gets_a_base.new_base = Some(NewBase {
        base: "release/2".to_owned(),
        branch: "release/2".parse().unwrap(),
        is_there: false,
        began: place().base,
        counted_from: place().base,
    });
    let mut is_judged = published(CiOutcome::Accepted, false);
    let up = Step::TakenUp(Box::new(TakenUp {
        place: place(),
        said: None,
        brings: None,
        goes_back: None,
        as_it_is: Some(AsItIs::OrNotAtAll),
    }));
    let run = &is_judged.progress.run;
    is_judged.progress.run = run.after(up, Spent::default()).unwrap();
    for (what, record, refused) in [
        ("is to get another base", gets_a_base, true),
        ("has its work judged as it is", is_judged, true),
        ("begun in a pull request", begun_in_a_pull(), true),
        ("goes on from work of others", from(), true),
        ("also of several sessions", in_session(from(), 2, 40), true),
        ("its tree is being made", being_made, true),
        ("shown there", shown_there, true),
        ("behind its work", behind_its_work, true),
        ("owes its item", owes, true),
        ("is only asked to", asked_to, true),
        ("with the consent to such code", of_a_fork, true),
        ("is to have a branch of a chosen name", named, true),
        ("has that branch", has_it, false),
        ("from a base", record(vec![], true), false),
        ("from a base with a pipeline", followed(vec![]), false),
    ] {
        let dir = TempDir::new().unwrap();
        let journal = journal(&dir, None);
        journal.write(&record).unwrap();
        let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
        let before: ReadBefore = serde_json::from_str(&text).unwrap();
        let expected = refused.then_some("newer_yw_needed");
        assert_eq!(before.refuses(), expected, "{what}: {text}");
        assert_eq!(journal.read().unwrap(), record, "{what}");
    }
    let there = begun_in_a_pull();
    let mut over = there.clone();
    let closed = there.progress.run.after(Step::Closed, Spent::default());
    over.progress.run = closed.unwrap();
    for (what, record, pull) in [
        ("there", there, json!("acme/widgets#7")),
        ("is to begin there", asked, json!("acme/widgets#7")),
        ("is over", over, Value::Null),
    ] {
        let written = serde_json::to_value(Written::of(&record)).unwrap();
        assert_eq!(written["pull"], pull, "{what}");
    }
    let written = serde_json::to_value(begun_in_a_pull().publication).unwrap();
    let phase = json!({"began_in": {"pull": "acme/widgets#7"}});
    assert_eq!(written["phase"], phase);
}
