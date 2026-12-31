use yw_client::private_file::Principal;
use yw_domain::commit::CommitSha;

use super::super::super::journal::Opened;
use super::*;
use crate::commands::run::sample::record;

fn path() -> TreePath {
    TreePath::parse("/home/alice/widgets-runs/r-1-open").unwrap()
}

fn open(is_ready: bool) -> OpenedTree {
    OpenedTree::Open {
        path: path(),
        at: CommitSha::parse(&"a".repeat(40)).unwrap(),
        is_ready,
        holds_changes: false,
        why: None,
    }
}

#[test]
fn a_tree_is_on_its_way_from_the_moment_its_process_was_begun() {
    let none = || OpenedTree::None { why: None };
    let closed = || OpenedTree::Closed { why: None };
    let opening = || OpenedTree::Opening { path: path() };
    let closing = || OpenedTree::Closing { path: path() };
    for (aim, written, told) in [
        (TreeAim::Open, closed(), opening()),
        (TreeAim::Open, open(false), opening()),
        (TreeAim::Open, open(true), open(true)),
        (TreeAim::Open, closing(), opening()),
        (TreeAim::Open, none(), none()),
        (TreeAim::Close, open(true), closing()),
        (TreeAim::Close, opening(), closing()),
        (TreeAim::Close, closed(), closed()),
        (TreeAim::Clear, open(true), open(true)),
    ] {
        let case = format!("{aim:?} {written:?}");
        assert_eq!(on_its_way(aim, written, path()), told, "{case}");
    }
}

/// The stand-in for yw removes nothing by itself: what a removal writes down is written here.
#[test]
fn what_was_not_cleaned_up_is_told_once_by_the_look_that_removed_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    let principal = Principal::from_env(&|_| None);
    let runs = Runs::new(dir.path().join("runs"), principal, "true".into());
    let run = RunKey::parse("r-0123456789ab").unwrap();
    let journal = runs.journal(&run);
    let mut record = record(Vec::new(), true);
    record.checkout = dir.path().join("widgets");
    for made in [journal.records(), record.checkout.clone()] {
        std::fs::create_dir_all(made).unwrap();
    }
    journal.write(&record).unwrap();
    let why = "When the tree was to go, the clean-up command 'stack' failed.";
    let written = |stage, why: Option<&str>| {
        let opened = Opened {
            path: opened_path(&record),
            at: CommitSha::parse(&"a".repeat(40)).unwrap(),
            stage,
            why: why.map(str::to_owned),
            removal: None,
        };
        journal.write_opened(Some(&opened)).unwrap();
    };
    let mut openers = Openers::new(dir.path().join("printed"));
    let mut told = |removes: bool| {
        assert_eq!(openers.begin(&run, TreeAim::Clear, &runs), None);
        if removes {
            written(OpenedStage::Failed, Some(why));
        }
        let mut told = Vec::new();
        while !openers.begun.is_empty() {
            told.extend(openers.news(&runs));
            std::thread::sleep(Duration::from_millis(5));
        }
        told.into_iter()
            .map(|(_, news)| news.uncleaned)
            .collect::<Vec<_>>()
    };

    written(OpenedStage::Ready, None);
    assert_eq!(told(true), [Some(why.to_owned())]);
    assert_eq!(told(false), [], "the tree was gone before");
}
