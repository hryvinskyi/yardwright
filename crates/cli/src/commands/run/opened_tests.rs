use tempfile::TempDir;

use yw_client::private_file::Principal;

use super::*;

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
