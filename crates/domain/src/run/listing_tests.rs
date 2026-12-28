//! Which runs a member is shown, and in what order.

use super::listing::{NamedItem, RunLine, RunList, RunQuery, RunShow, RunSort, RunWords};
use super::marks::{RunMarks, RunName};
use super::turn::{RunStands, RunTurn};
use super::*;
use crate::ids::MemberId;
use crate::item::ExternalRef;
use crate::testing::{ALICE, BOB, at};

fn item(id: u64, title: &str, reference: Option<&str>) -> NamedItem {
    NamedItem {
        id: ItemId(id),
        title: title.to_owned(),
        reference: reference.map(|reference| ExternalRef::parse(reference).unwrap()),
    }
}

/// A run of bob that waits since its fourth report, which he did not see.
fn line(run: &str, started: i64, reported: i64) -> RunLine {
    RunLine {
        run: RunKey::parse(run).unwrap(),
        member: BOB,
        turn: RunTurn {
            stands: RunStands::Waits,
            seq: 4,
        },
        started_at: at(started),
        reported_at: at(reported),
        marks: RunMarks::default(),
        items: vec![item(
            9,
            &format!("Work on {run}"),
            Some("gh:acme/widgets#42"),
        )],
    }
}

fn standing(line: RunLine, stands: RunStands) -> RunLine {
    let turn = RunTurn {
        stands,
        ..line.turn
    };
    RunLine { turn, ..line }
}

fn all() -> RunQuery {
    RunQuery {
        everyone: false,
        show: RunShow::All,
        sort: RunSort::Changed,
        words: None,
        limit: 50,
    }
}

fn shown(viewer: MemberId, lines: &[RunLine], query: &RunQuery) -> Vec<String> {
    let list = RunList::of(viewer, lines.to_vec(), query);
    list.runs.into_iter().map(|line| line.run.into()).collect()
}

#[test]
fn a_member_picks_whose_runs_they_see_and_how_these_stand() {
    let away = RunMarks {
        archived_seq: Some(4),
        ..RunMarks::default()
    };
    let lines = [
        line("waits", 0, 9),
        standing(line("works", 0, 8), RunStands::Works),
        standing(line("over", 0, 7), RunStands::Over),
        RunLine {
            marks: away.clone(),
            ..standing(line("away", 0, 6), RunStands::Over)
        },
        RunLine {
            member: ALICE,
            marks: away,
            ..standing(line("hers", 0, 5), RunStands::Over)
        },
    ];
    use RunShow::{All, Archived, Standing};
    for (everyone, show, runs) in [
        (false, All, &["waits", "works", "over"][..]),
        (false, Standing(RunStands::Waits), &["waits"]),
        (false, Standing(RunStands::Works), &["works"]),
        (false, Standing(RunStands::Over), &["over"]),
        (false, Archived, &["away"]),
        (true, All, &["waits", "works", "over", "hers"]),
        (true, Standing(RunStands::Over), &["over", "hers"]),
        (true, Archived, &["away"]),
    ] {
        let query = RunQuery {
            everyone,
            show,
            ..all()
        };
        assert_eq!(shown(BOB, &lines, &query), runs, "{everyone} {show:?}");
    }
}

#[test]
fn a_run_is_found_by_its_name_its_key_and_its_items_in_any_alphabet() {
    let named = RunLine {
        marks: RunMarks {
            name: RunName::parse("Повернення коштів").ok(),
            ..RunMarks::default()
        },
        items: vec![item(7, "Skip 100% refunds", None)],
        ..line("r-1", 0, 2)
    };
    let lines = [named, line("r-2", 0, 1)];
    for (words, runs) in [
        ("повернення", &["r-1"][..]),
        ("SKIP", &["r-1"]),
        ("0% r", &["r-1"]),
        ("#7", &["r-1"]),
        ("widgets#42", &["r-2"]),
        ("r-2", &["r-2"]),
        ("_", &[]),
    ] {
        let query = RunQuery {
            words: RunWords::parse(words).ok(),
            ..all()
        };
        assert_eq!(shown(BOB, &lines, &query), runs, "{words}");
    }
}

#[test]
fn the_runs_a_member_pinned_come_first_in_each_order() {
    let marked = |line: RunLine, name: &str, pinned: bool| RunLine {
        marks: RunMarks {
            name: RunName::parse(name).ok(),
            pinned,
            ..RunMarks::default()
        },
        ..line
    };
    let lines = [
        marked(line("r-1", 3, 1), "b", false),
        marked(line("r-2", 1, 3), "C", false),
        marked(line("r-3", 2, 2), "a", false),
        marked(line("r-4", 0, 0), "z", true),
        RunLine {
            member: ALICE,
            ..marked(line("r-5", 0, 0), "y", true)
        },
    ];
    for (sort, runs) in [
        (RunSort::Changed, ["r-4", "r-2", "r-3", "r-1", "r-5"]),
        (RunSort::Started, ["r-4", "r-1", "r-3", "r-2", "r-5"]),
        (RunSort::Name, ["r-4", "r-3", "r-1", "r-2", "r-5"]),
    ] {
        let query = RunQuery {
            everyone: true,
            sort,
            ..all()
        };
        assert_eq!(shown(BOB, &lines, &query), runs, "{sort:?}");
    }
}

#[test]
fn a_page_says_whether_there_are_more_and_counts_every_new_run_of_the_viewer() {
    let seen = RunMarks {
        seen_seq: 4,
        ..RunMarks::default()
    };
    let lines = [
        line("r-1", 0, 3),
        line("r-2", 0, 2),
        RunLine {
            marks: seen,
            ..line("r-3", 0, 1)
        },
        RunLine {
            member: ALICE,
            ..line("r-4", 0, 0)
        },
    ];
    for (limit, shown, more) in [(1, 1, true), (3, 3, false)] {
        let query = RunQuery { limit, ..all() };
        let list = RunList::of(BOB, lines.to_vec(), &query);
        assert_eq!((list.runs.len(), list.more, list.new), (shown, more, 2));
    }
}
