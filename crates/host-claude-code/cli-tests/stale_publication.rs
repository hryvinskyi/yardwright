use super::{Lab, Value, add_settings, fs, git, journal_path, lab, text};

#[test]
fn evidence_commands_do_not_start_when_the_resumed_worktree_changed_after_review() {
    let lab = lab(true);
    let evidence_started = lab.bin.join("evidence-started");
    add_settings(
        &lab,
        &format!(
            "[[run.before_push]]\nname = 'proof'\ncommand = \"touch '{}'\"\n",
            evidence_started.display(),
        ),
    );
    let item = lab.item(107, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let interrupted = lab.yw(&["run", &item]);
    assert!(
        !interrupted.status.success(),
        "{}",
        text(&interrupted.stdout)
    );
    let key = Lab::key(&interrupted);
    let saved: Value =
        serde_json::from_slice(&fs::read(journal_path(&lab, &key)).unwrap()).unwrap();
    assert!(saved["publication"].is_object());
    assert_eq!(lab.calls("review"), 1);
    assert!(!evidence_started.exists());

    let worktree = lab.root.path().join("api-runs").join(&key);
    let refund = worktree.join("refund.rs");
    assert!(refund.is_file());
    fs::write(&refund, "fn unfinished() {}\n").unwrap();

    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(
        text(&resumed.stdout).contains("worktree has uncommitted changes"),
        "{}",
        text(&resumed.stdout)
    );
    assert!(
        !evidence_started.exists(),
        "stale work ran an evidence command"
    );
    assert_eq!(fs::read_to_string(&refund).unwrap(), "fn unfinished() {}\n");
    assert!(git(&lab.remote(), &["branch", "--list", &lab.branch(&item)]).is_empty());
    assert_eq!(lab.creates(), 0);
}
