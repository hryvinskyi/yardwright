//! What a run says of itself to the server: where it stands and what it took, under a number that
//! grows with each report.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use yw_domain::run::listener::RunMachine;
use yw_domain::run::sessions::RunSessions;
use yw_domain::run::spending::{Amount, Measure, RunSpending};
use yw_domain::run::{ChecksTally, RunItem, RunItems, RunReason, RunReport, RunStanding};
use yw_run_local::wishes_done;

use super::super::journal::record::Record;
use super::super::journal::{Journal, LastReport, ReportFate};
use super::super::order::without_folders;
use super::super::wording::why;

/// Whether the server has yet to hear of the run or to get a picture of its story.
pub(in crate::commands::run) fn is_due(journal: &Journal, record: &Record) -> bool {
    is_unheard(journal, record) || journal.wants_pictures()
}

/// Whether the server has yet to hear where the run stands, what it did or what it changed. A run
/// that was over before anything was reported of it is no news. One that goes on and whose machine
/// was not named is due, as this may be the time it can be.
pub(in crate::commands::run) fn is_unheard(journal: &Journal, record: &Record) -> bool {
    let goes_on = || !record.known_state().is_over();
    match journal.last_report() {
        Some(last) => {
            let machine = last.report.machine.as_ref();
            last.fate == ReportFate::Unheard
                || (machine.is_none() && goes_on())
                || news(Some(&last), record, machine, &places_of(journal, record)).is_some()
                || journal.steps().is_due()
                || journal.unheard_changes().is_some()
        }
        None => goes_on(),
    }
}

/// The next report of the run, when it says anything `last` did not. The server waits for the same
/// pictures until it answers this one. What the run took goes with it and is no news alone; how
/// large its session is changes once a turn of its agent, and is. The machine alone is no news of a
/// run that is over, as nobody asks anything more of it there, and neither is what it was started with.
/// The reason names no path of the machine; the names of the `hidden` directories can hold a space.
pub(super) fn news(
    last: Option<&LastReport>,
    record: &Record,
    machine: Option<&RunMachine>,
    hidden: &[PathBuf],
) -> Option<LastReport> {
    let said = last.map(|last| &last.report);
    let mut report = report(record, said.map_or(0, |said| said.seq), machine, hidden)?;
    let heard = said.is_some_and(|said| {
        let mut said = said.clone();
        said.spending = report.spending;
        if report.standing.state.is_over() {
            said.machine.clone_from(&report.machine);
            said.began.clone_from(&report.began);
        }
        said == report
    });
    if heard {
        return None;
    }
    report.seq += 1;
    Some(LastReport {
        report,
        fate: ReportFate::Unheard,
        wanted: last.map(|last| last.wanted.clone()).unwrap_or_default(),
    })
}

/// The directories that the reason of the run in `record` can name.
pub(super) fn places_of(journal: &Journal, record: &Record) -> Vec<PathBuf> {
    // The tree of the run lies beside its checkout.
    let beside = record.checkout.parent().map(Path::to_owned);
    let mut places = vec![journal.records(), record.checkout.clone()];
    places.extend(beside);
    places
}

/// What `machine`, when it can be named, says of the run under the number `seq`.
pub(super) fn report(
    record: &Record,
    seq: u64,
    machine: Option<&RunMachine>,
    hidden: &[PathBuf],
) -> Option<RunReport> {
    let run = &record.progress.run;
    let first = RunItem {
        item: run.item(),
        claimed_at: record.primary.as_ref().map(|claim| claim.claimed_at),
    };
    let mut named = BTreeSet::new();
    let items = std::iter::once(first)
        .chain(record.related.iter().map(|claim| RunItem {
            item: claim.item,
            claimed_at: Some(claim.claimed_at),
        }))
        .filter(|item| named.insert(item.item))
        .take(RunItems::MAX)
        .collect();
    let checks = run.last_checks().and_then(|checks| {
        let count = |checks: usize| u32::try_from(checks).unwrap_or(u32::MAX);
        let all = checks.all();
        let passed = all.iter().filter(|check| check.passed).count();
        ChecksTally::new(count(passed), count(all.len())).ok()
    });
    Some(RunReport {
        seq,
        standing: RunStanding {
            state: record.known_state(),
            held_up: run.held_up().is_some(),
            round: run.fixes().saturating_add(1),
            checks,
        },
        reason: why(record).and_then(|why| RunReason::of(&without_folders(&why, hidden))),
        items: RunItems::new(items).ok()?,
        machine: machine.cloned(),
        spending: Some(spending(record)),
        story: record.published_story(),
        pipeline: run.place_in_pipeline(),
        sessions: sessions(record),
        began: Some(record.began()),
        drift: record.drift(),
    })
}

/// The sessions of the run with its turns and its returns, with what its person may ask of this yw together
/// with their words, and which words it left waiting: neither of the last two once the run is over.
fn sessions(record: &Record) -> Option<RunSessions> {
    let sessions = record.progress.sessions.clone()?;
    let sessions = sessions.with_turns(record.progress.run.turns());
    Some(if record.known_state().is_over() {
        sessions.putting_off(None)
    } else {
        sessions.taking(wishes_done())
    })
}

/// What the run took so far of what it may take.
fn spending(record: &Record) -> RunSpending {
    let run = &record.progress.run;
    let (spent, limits) = (run.accounted(), run.limits());
    let ms = |time: time::Duration| {
        Amount::from(u64::try_from(time.whole_milliseconds()).unwrap_or_default())
    };
    RunSpending {
        time_ms: Measure {
            taken: ms(spent.worked()),
            partial: false,
            limit: Some(ms(limits.time())),
        },
        cost_micros: Measure {
            taken: spent.known_cost().micros().into(),
            partial: spent.cost().is_none(),
            limit: limits.budget().map(|budget| budget.micros().into()),
        },
        tokens: Measure {
            taken: spent.known_tokens().into(),
            partial: spent.tokens_unknown() || !record.safe_diagnostics,
            limit: limits.tokens().map(Amount::from),
        },
        fixes: Measure {
            taken: u64::from(run.fixes()).into(),
            partial: false,
            limit: Some(u64::from(limits.fix_rounds()).into()),
        },
    }
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod pipeline_tests;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use yw_client::private_file::Principal;
    use yw_domain::commit::CommitSha;
    use yw_domain::ids::ItemId;
    use yw_domain::item::SendingKey;
    use yw_domain::radar::BranchName;
    use yw_domain::report::MachineId;
    use yw_domain::run::RunState;
    use yw_domain::run::sessions::{PutOff, WhyPutOff};
    use yw_domain::run::turns::{FilesWentBack, GoBack, GoBackTo, TurnNumber};
    use yw_domain::run::wishes::{WishKind, WishKinds};
    use yw_run::{Failure, Money, RunKey, Spent, Step};

    use crate::commands::run::journal::record::tests::{attempt, found};
    use crate::commands::run::journal::record::{
        Beginning, CiOutcome, Destination, KeptWork, RunThen, SeenApart,
    };
    use crate::commands::run::sample::{
        after_turns, asked_for_in_a_pull, checked, in_session, published, record, to_go_back,
        went_back, with_settings,
    };

    use super::super::pictures::tests::{journal_in, showing, taken};
    use super::*;

    #[test]
    fn work_the_checks_sent_back_is_on_its_second_round_with_the_tally_that_sent_it_back() {
        let sent_back = record(vec![Step::Implemented, checked(&[true, false, true])], true);
        let report = report(&sent_back, 4, None, &[]).unwrap();
        assert_eq!(report.seq, 4);
        assert_eq!(report.standing.state, RunState::Implementing);
        assert_eq!(report.standing.round, 2);
        assert_eq!(report.standing.checks, ChecksTally::new(2, 3).ok());
        assert_eq!(report.reason, None);
        let items: Vec<_> = report.items.all().iter().map(|item| item.item).collect();
        assert_eq!(items, [ItemId(1), ItemId(2)]);
        assert!(
            report
                .items
                .all()
                .iter()
                .all(|item| item.claimed_at.is_some())
        );
    }

    #[test]
    fn a_machine_named_for_the_first_time_is_news_of_a_run_that_goes_on_and_not_of_one_over() {
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        let machine = RunMachine {
            id: MachineId::from_bits(7),
            host: "alice-mac".parse().unwrap(),
        };
        let broken = Step::Failed(Failure::Broken("the disk is full".to_owned()));
        for (step, goes_on) in [(Step::Implemented, true), (broken, false)] {
            let record = record(vec![step], true);
            let unnamed = LastReport {
                fate: ReportFate::Taken,
                ..news(None, &record, None, &[]).unwrap()
            };
            journal.write_report(&unnamed).unwrap();
            assert_eq!(is_due(&journal, &record), goes_on);
            let named = news(Some(&unnamed), &record, Some(&machine), &[]);
            let named = named.map(|news| (news.report.seq, news.report.machine));
            assert_eq!(named, goes_on.then(|| (2, Some(machine.clone()))));
        }
    }

    #[test]
    fn a_run_that_is_over_is_due_until_the_server_waits_for_none_of_its_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let journal = journal_in(dir.path());
        let broken = Step::Failed(Failure::Broken("the disk is full".to_owned()));
        let record = showing(record(vec![broken], true), "before", "after");
        for (wanted, due) in [(&["after"][..], true), (&[], false)] {
            journal.write_report(&taken(&record, wanted)).unwrap();
            assert_eq!(is_due(&journal, &record), due);
        }
    }

    #[test]
    fn a_story_the_server_was_not_told_is_news_by_itself() {
        let mut record = record(vec![], true);
        record.publication = Some(attempt("Bills were a cent off.", found()));
        let mut told = news(None, &record, None, &[]).unwrap();
        assert!(news(Some(&told), &record, None, &[]).is_none());
        let story = told.report.story.take();
        assert!(story.is_some());
        let again = news(Some(&told), &record, None, &[]);
        assert_eq!(again.map(|news| news.report.story), Some(story));
    }

    /// A person is asked to act on each of them, so none outlasts the difference or stands in for work.
    #[test]
    fn a_run_tells_how_its_pull_request_went_apart_only_while_it_does_and_waits_for_its_person() {
        let commit = |digit: &str| CommitSha::parse(&digit.repeat(40)).unwrap();
        let branch = |name: &str| BranchName::parse(name).unwrap();
        let left = |owed| KeptWork {
            head: commit("d"),
            on: commit("b"),
            owed,
            goes_along: false,
        };
        let waits = || published(CiOutcome::Accepted, false);
        let apart = |base: Option<&str>, head: Option<&str>| {
            let mut record = waits();
            record.apart = SeenApart {
                base: base.map(branch),
                head: head.map(commit),
                without_files: false,
            };
            record
        };
        let leaves = |owed| {
            let mut record = waits();
            record.kept = Some(left(owed));
            record
        };
        let mut at_work = apart(Some("release/2"), Some("c"));
        at_work.standing = at_work.publication.take();
        at_work.kept = Some(left(false));
        for (what, record, told) in [
            ("nothing", waits(), json!(null)),
            (
                "another base",
                apart(Some("release/2"), None),
                json!({"target": "release/2"}),
            ),
            (
                "commits of others",
                apart(None, Some("c")),
                json!({"head": "c".repeat(40)}),
            ),
            (
                "what the run knows by now",
                apart(Some("main"), Some("b")),
                json!(null),
            ),
            ("work it left", leaves(false), json!({"unpublished": true})),
            ("work it goes on with by itself", leaves(true), json!(null)),
            ("all of it, at work", at_work, json!(null)),
        ] {
            let drift = report(&record, 1, None, &[]).unwrap().drift;
            assert_eq!(json!(drift), told, "{what}");
        }
    }

    /// The base of a run that goes on in a pull request is that of the pull request: nobody chose it.
    #[test]
    fn a_run_tells_what_was_chosen_for_it_when_it_started() {
        let began = |record: &Record| {
            let began = report(record, 1, None, &[]).unwrap().began;
            serde_json::to_value(began).unwrap()
        };
        let mut record = with_settings(record(vec![], true), "");
        record.destination = Some(Destination::new("acme/widgets", "release/2"));
        assert_eq!(began(&record), json!({}), "the settings chose all of it");

        record.policy.as_mut().unwrap().base_chosen = true;
        record.profile = Some("quick".parse().unwrap());
        let chosen = json!({"base": "release/2", "profile": "quick"});
        assert_eq!(began(&record), chosen);
        let mut nowhere = record.clone();
        nowhere.base_here = nowhere.destination.take().map(|to| to.base);
        assert_eq!(began(&nowhere), chosen, "its work goes nowhere");

        record.beginning = Some(asked_for_in_a_pull());
        let from = json!({"pull": {"pr": "acme/widgets#7", "way": "go_on"}});
        assert_eq!(began(&record), json!({"profile": "quick", "from": from}));

        record.beginning = Some(Beginning::Run(RunThen {
            run: "r-00000000000b".parse().unwrap(),
            from: None,
            fork_code: false,
        }));
        let from = json!({"run": "r-00000000000b"});
        assert_eq!(began(&record), json!({"profile": "quick", "from": from}));
    }

    /// A yw that told of a run which is over now did not say this of it, and nobody waits for it.
    #[test]
    fn what_was_chosen_for_a_run_that_is_over_is_no_news() {
        let broken = Step::Failed(Failure::Broken("the disk is full".to_owned()));
        for (steps, is_news) in [(vec![], true), (vec![broken], false)] {
            let record = record(steps, true);
            let mut told = news(None, &record, None, &[]).unwrap();
            assert!(told.report.began.take().is_some());
            assert_eq!(news(Some(&told), &record, None, &[]).is_some(), is_news);
        }
    }

    #[test]
    fn what_a_run_took_goes_with_what_else_is_told_of_it_and_is_no_news_alone() {
        let measure = |taken: u64, partial, limit: Option<u64>| Measure {
            taken: taken.into(),
            partial,
            limit: limit.map(Amount::from),
        };
        for (cost, tokens) in [(Some(40), None), (None, Some(7))] {
            let mut record = record(vec![], true);
            let took = Spent::agent(time::Duration::MINUTE, cost.map(Money::from_micros), tokens);
            let run = &record.progress.run;
            record.progress.run = run.after(Step::Implemented, took).unwrap();
            let mut told = news(None, &record, None, &[]).unwrap();
            let spending = RunSpending {
                time_ms: measure(60_000, false, Some(3_600_000)),
                cost_micros: measure(cost.unwrap_or_default(), cost.is_none(), None),
                tokens: measure(tokens.unwrap_or_default(), tokens.is_none(), None),
                fixes: measure(0, false, Some(3)),
            };
            assert_eq!(told.report.spending, Some(spending));

            told.report.spending = None;
            assert!(news(Some(&told), &record, None, &[]).is_none());

            record.progress.run.mark_agent_in_flight();
            let at_work = news(None, &record, None, &[]).unwrap().report.spending;
            assert_eq!(
                at_work,
                Some(spending),
                "an agent at work kept nothing back yet"
            );
        }
    }

    #[test]
    fn how_large_a_session_grew_is_news_by_itself_and_that_none_was_kept_is_no_news() {
        let told = news(None, &in_session(record(vec![], true), 2, 40), None, &[]).unwrap();
        let grown = news(
            Some(&told),
            &in_session(record(vec![], true), 2, 50),
            None,
            &[],
        )
        .unwrap();
        let sessions = grown.report.sessions.unwrap();
        assert_eq!((sessions.current().get(), sessions.all().len()), (2, 2));
        let used = sessions.all()[1].context.map(|context| context.used());
        assert_eq!(used, Some(Amount::from(50)));

        // A yw that kept no sessions told of this one before it ended.
        let broken = Step::Failed(Failure::Broken("the disk is full".to_owned()));
        let over = record(vec![broken], true);
        let told = news(None, &over, None, &[]).unwrap();
        assert_eq!(told.report.sessions, None);
        assert!(news(Some(&told), &over, None, &[]).is_none());
    }

    #[test]
    fn a_run_that_goes_on_says_which_wishes_this_yw_does_and_which_words_wait_and_one_that_is_over_neither()
     {
        let broken = Step::Failed(Failure::Broken("the disk is full".to_owned()));
        let put_off = PutOff {
            key: SendingKey::parse("w-1").unwrap(),
            why: WhyPutOff::NotReady,
        };
        let done = WishKind::all().collect::<WishKinds>();
        for (steps, does, waits) in [
            (vec![], done, Some(&put_off)),
            (vec![broken], WishKinds::default(), None),
        ] {
            let mut record = in_session(record(steps, true), 2, 40);
            let sessions = record.progress.sessions.take().unwrap();
            record.progress.sessions = Some(sessions.putting_off(Some(put_off.clone())));
            let sessions = report(&record, 1, None, &[]).unwrap().sessions.unwrap();
            assert_eq!((sessions.takes(), sessions.put_off()), (&does, waits));
        }
    }

    #[test]
    fn the_turns_and_the_returns_of_a_run_are_told_with_its_sessions_and_a_new_one_is_news() {
        let turns = |accounts: &[(u32, &str)]| {
            after_turns(in_session(record(vec![], true), 1, 40), accounts)
        };
        let told = news(None, &turns(&[(1, "Did one.")]), None, &[]).unwrap();
        let two = turns(&[(1, "Did one."), (1, "Did two.")]);
        assert!(news(Some(&told), &two, None, &[]).is_some());
        let to = GoBackTo::After(TurnNumber::new(1).unwrap());
        let went = went_back(
            to_go_back(two, GoBack { to, files: true }),
            FilesWentBack::Brought,
        );
        let sessions = report(&went, 1, None, &[]).unwrap().sessions;
        let told = json!(sessions);
        let left: Vec<_> = told["turns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|turn| {
                (
                    &turn["number"],
                    turn["left_talk"].as_bool().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(left, [(&json!(1), false), (&json!(2), true)]);
        assert_eq!(told["returns"][0]["to"]["turn"], 1);
    }

    #[test]
    fn a_reason_holds_what_a_program_said_only_where_the_journal_keeps_its_output_out() {
        let broken = || Step::Failed(Failure::Broken("the disk is\nfull".to_owned()));
        let held = || Step::HeldUp("the disk is\nfull".to_owned());
        for (step, safe, state, held_up, reason) in [
            (broken(), true, RunState::Failed, false, "the disk is full"),
            (
                broken(),
                false,
                RunState::Failed,
                false,
                "see its private records",
            ),
            (held(), true, RunState::Checking, true, "the disk is full"),
            (
                held(),
                false,
                RunState::Checking,
                true,
                "see its private records",
            ),
        ] {
            let report =
                report(&record(vec![Step::Implemented, step], safe), 1, None, &[]).unwrap();
            assert_eq!(report.standing.state, state);
            assert_eq!(report.standing.held_up, held_up);
            assert_eq!(report.reason, RunReason::of(reason));
        }
    }

    #[test]
    fn a_reason_keeps_what_a_program_said_and_names_no_folder_of_the_run() {
        let folder = "/Users/alice/Library/Application Support/yw/records";
        for (why, reason) in [
            (
                format!("What it printed is in {folder}/check-3 and {folder}/check-errors-3"),
                "What it printed is in check-3 and check-errors-3",
            ),
            (
                "May /admin/orders be open to guests?".to_owned(),
                "May /admin/orders be open to guests?",
            ),
        ] {
            let record = record(vec![Step::Implemented, Step::HeldUp(why)], true);
            let told = news(None, &record, None, &[PathBuf::from(folder)]).unwrap();
            assert_eq!(told.report.reason, RunReason::of(reason));
        }
    }
}
