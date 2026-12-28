use tempfile::TempDir;

use yw_client::ClientOptions;
use yw_client::private_file::Principal;
use yw_run::Step;

use super::*;
use crate::commands::run::sample::record;
use crate::output::Printer;

fn journal(dir: &Path) -> Journal {
    let key = RunKey::parse("r-0123456789ab").unwrap();
    let journal = Journal::of(dir, &key, Principal::from_env(&|_| None));
    std::fs::create_dir_all(journal.records()).unwrap();
    journal
}

/// A tree somebody has in hand is told as it is written; what they left when they ended is told as what
/// it is.
#[test]
fn what_a_process_did_not_end_is_told_once_nobody_is_at_it() {
    let dir = TempDir::new().unwrap();
    let journal = journal(dir.path());
    let tree = dir.path().join("tree");
    std::fs::create_dir(&tree).unwrap();
    let opened = |stage| Opened {
        path: tree.clone(),
        at: CommitSha::parse(&"a".repeat(40)).unwrap(),
        stage,
        why: None,
        removal: None,
    };
    for (stage, left) in [
        (OpenedStage::Making, OpenedStage::Failed),
        (OpenedStage::Preparing, OpenedStage::Unready),
    ] {
        journal.write_opened(Some(&opened(stage))).unwrap();
        let hold = journal.hold_opened(Duration::ZERO).unwrap();
        assert!(hold.is_some());
        assert_eq!(seen(&journal), Some(opened(stage)));
        drop(hold);
        let now = seen(&journal).unwrap();
        assert_eq!(now.stage, left, "{stage:?}");
        assert!(now.why.is_some_and(|why| why.contains("ended before")));
    }

    let ready = opened(OpenedStage::Ready);
    let closing = Opened {
        removal: Some(Removal::Begun),
        ..ready.clone()
    };
    journal.write_opened(Some(&closing)).unwrap();
    let hold = journal.hold_opened(Duration::ZERO).unwrap();
    assert_eq!(seen(&journal), Some(closing));
    drop(hold);
    // Git forgets a tree that is not in its place when somebody has it prune its worktrees.
    std::fs::write(tree.join(".git"), "gitdir: forgotten\n").unwrap();
    assert_eq!(seen(&journal), Some(ready), "it is there as it was");
    std::fs::remove_file(tree.join(".git")).unwrap();
    assert_eq!(seen(&journal), None, "something else is in its place");
    std::fs::remove_dir(&tree).unwrap();
    assert_eq!(seen(&journal), None, "it was gone before the process was");
}

#[test]
fn why_not_all_was_cleaned_up_is_told_once_the_run_is_over_too() {
    let dir = TempDir::new().unwrap();
    let journal = journal(dir.path());
    let mut record = record(vec![Step::Stopped], true);
    record.checkout = dir.path().join("widgets");
    let why = "When the tree was to go, the clean-up command 'stack' failed (exit status: 3).";
    let removed = Opened {
        path: opened_path(&record),
        at: CommitSha::parse(&"a".repeat(40)).unwrap(),
        stage: OpenedStage::Failed,
        why: Some(why.to_owned()),
        removal: None,
    };
    journal.write_opened(Some(&removed)).unwrap();
    let OpenedTree::None { why: Some(told) } = opened_of(&journal, &record) else {
        panic!("a tree is told of a run that is over, or nothing is told of it");
    };
    let refusal = format!("{why} Run {} is over", journal.key());
    assert!(told.as_str().starts_with(&refusal), "{}", told.as_str());
}

#[tokio::test]
async fn only_the_persons_own_close_forgets_why_not_all_was_cleaned_up() {
    let dir = TempDir::new().unwrap();
    let state = dir.path().join("state");
    let env = [("YW_STATE_DIR", &state), ("HOME", &dir.path().to_owned())]
        .map(|(name, place)| (name.to_owned(), place.to_str().unwrap().to_owned()));
    let ctx = Context::new(
        env.into(),
        dir.path().to_owned(),
        Printer::new(false, false),
        ClientOptions::default(),
    );
    let journal = journal(&state.join("runs/acme"));
    let mut record = record(vec![Step::Stopped], true);
    record.checkout = dir.path().join("widgets");
    journal.write(&record).unwrap();
    let removed = Opened {
        path: opened_path(&record),
        at: CommitSha::parse(&"a".repeat(40)).unwrap(),
        stage: OpenedStage::Failed,
        why: Some("The clean-up command 'stack' failed.".to_owned()),
        removal: None,
    };
    journal.write_opened(Some(&removed)).unwrap();
    let name = format!("{}-open-closed-1", journal.key());
    let left = removed.path.with_file_name(name);
    std::fs::create_dir_all(&left).unwrap();
    assert_eq!(left_of(&record), [left]);

    close_once_over(journal.key(), false, &ctx).await.unwrap();
    assert_eq!(left_of(&record), [] as [PathBuf; 0]);
    assert_eq!(journal.opened(), Some(removed));

    close(journal.key(), false, &ctx).unwrap();
    assert_eq!(journal.opened(), None);
}
