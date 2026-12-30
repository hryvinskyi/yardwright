use yw_run::Step;

use super::*;
use crate::commands::run::journal::record::{CiOutcome, NewBase};
use crate::commands::run::sample::{place, published, record, with_settings};

fn commit(digit: &str) -> CommitSha {
    CommitSha::parse(&digit.repeat(40)).unwrap()
}

fn branch(name: &str) -> BranchName {
    BranchName::parse(name).unwrap()
}

fn waiting() -> Record {
    let base = "[run]\nbase = 'origin/main'";
    with_settings(published(CiOutcome::Accepted, false), base)
}

#[test]
fn what_the_pull_request_shows_is_merged_with_the_branch_it_goes_into_now() {
    let of = |change: &dyn Fn(&mut Record)| {
        let mut record = waiting();
        change(&mut record);
        let merge = to_merge(&record).unwrap();
        (merge.own, merge.base, merge.moved_to)
    };
    let plain = || (commit("b"), "origin/main".to_owned(), None);
    assert_eq!(of(&|_| {}), plain());

    let with_base = of(&|record| record.ci.as_mut().unwrap().go_on_with(commit("c")));
    assert_eq!(with_base.0, commit("c"), "the forge merged the base in");
    let of_others = of(&|record| record.apart.head = Some(commit("d")));
    assert_eq!(of_others.0, commit("d"), "others pushed");

    let moved = of(&|record| record.apart.base = Some(branch("release/2")));
    assert_eq!(moved.2, Some(branch("release/2")), "others moved it");
    let gets = of(&|record| {
        record.new_base = Some(NewBase {
            base: "origin/release/3".to_owned(),
            branch: branch("release/3"),
            is_there: false,
            began: place().base,
            counted_from: place().base,
        });
    });
    assert_eq!(gets, (commit("b"), "origin/release/3".to_owned(), None));
}

#[test]
fn a_run_without_an_open_pull_request_has_nothing_to_merge() {
    let settings = "[run]\nbase = 'origin/main'";
    let at_work = with_settings(record(Vec::new(), true), settings);
    let mut over = waiting();
    over.progress.run = record(vec![Step::Stopped], true).progress.run;
    for (record, code) in [(at_work, "run_without_pull"), (over, "run_over")] {
        assert_eq!(to_merge(&record).unwrap_err().code, code);
    }
}
