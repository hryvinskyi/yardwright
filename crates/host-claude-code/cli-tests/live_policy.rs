use super::*;

#[test]
fn how_runs_wait_and_how_long_their_agents_may_take_can_change_while_one_works() {
    let lab = lab(true);
    // Too old for what the settings come to ask, which this run did not start with.
    fs::write(lab.bin.join("git-version"), "git version 2.40.4\n").unwrap();
    append(
        &lab,
        &format!(
            "[[run.before_push]]\nname = 'process evidence'\n\
             command = '''printf '\\n[run.ci]\\ncomment = \"/ship {{commit}}\"\\nperson = [\"advisories\"]\\nbring_in_base = true\\n[run.implementer_profile]\\ntimeout = \"75m\"\\n[run.reviewer_profile]\\ntimeout = \"20m\"\\n' >> '{}' '''\n",
            lab.api.join(".git/yw/run.toml").display()
        ),
    );
    let item = lab.item(80, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.creates(), 1, "{}", text(&ran.stdout));
}

#[test]
fn a_policy_changed_during_the_run_cannot_publish() {
    let lab = lab(true);
    append(
        &lab,
        &format!(
            "[[run.before_push]]\nname = 'process evidence'\n\
             command = '''printf '\\n[[run.checks]]\\nname = \"changed\"\\ncommand = \"true\"\\n' >> '{}' '''\n",
            lab.api.join(".git/yw/run.toml").display()
        ),
    );
    let item = lab.item(59, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let branch = lab.branch(&item);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(
        text(&ran.stdout).contains("policy changed"),
        "{}",
        text(&ran.stdout)
    );
    assert_eq!(lab.calls("review"), 1);
    assert_eq!(lab.creates(), 0);
    assert!(!git(&lab.remote(), &["branch", "--list", &branch]).contains(&branch));
}
