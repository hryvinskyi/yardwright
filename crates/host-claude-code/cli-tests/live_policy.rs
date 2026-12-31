use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// The claim of `item`, how often its agent was called, and what the machine lists of runs.
fn left(lab: &Lab, item: &str) -> (Value, u32, String) {
    let claim = lab.item_json(item)["claim"].clone();
    let listed = text(&lab.yw(&["run", "status"]).stdout);
    (claim, lab.calls("implement"), listed.trim().to_owned())
}

/// What is left where no run was ever begun.
fn nothing() -> (Value, u32, String) {
    (Value::Null, 0, "No runs on this machine.".to_owned())
}

#[test]
fn a_run_whose_checks_change_while_it_starts_does_not_begin_and_the_next_one_works_by_them() {
    let lab = lab(true);
    let item = lab.item(81, "Skip refunds of zero");
    // It asks git where its pull request goes once it has read the settings, and before it is written
    // down.
    let changed = lab.bin.join("changed");
    let changes = format!(
        "if [ \"$3 $4\" = 'remote get-url' ] && [ ! -f '{0}' ]; then touch '{0}'; \
         printf \"\\n[[run.checks]]\\nname = 'late'\\ncommand = 'touch {0}-check'\\n\" >> '{1}'; fi\n",
        changed.display(),
        lab.api.join(".git/yw/run.toml").display()
    );
    before_git(&lab, &changes);
    let ran = lab.yw(&["run", &item]);
    let why = text(&ran.stderr);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    assert!(changed.exists(), "{why}");
    let told =
        "The run settings changed while the run was starting, so it did not begin. Start it again.";
    assert!(why.contains(told), "{why}");
    assert_eq!(left(&lab, &item), nothing());

    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.creates(), 1, "{}", text(&ran.stdout));
    assert!(lab.bin.join("changed-check").exists());
}

#[test]
fn a_run_does_not_begin_while_another_process_has_the_turn_at_the_settings() {
    let lab = lab(true);
    let item = lab.item(82, "Skip refunds of zero");
    let turn = fs::File::create(lab.api.join(".git/yw/run.toml.lock")).unwrap();
    turn.lock().unwrap();
    let ran = lab.yw(&["run", &item]);
    let why = text(&ran.stderr);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    assert!(
        why.contains("The run did not begin: another process"),
        "{why}"
    );
    assert_eq!(left(&lab, &item), nothing());
}

#[test]
fn a_run_begins_by_settings_in_a_folder_that_its_person_may_not_write_to() {
    let lab = lab(true);
    let item = lab.item(83, "Skip refunds of zero");
    let folder = lab.api.join(".git/yw");
    let may = |mode| fs::set_permissions(&folder, Permissions::from_mode(mode)).unwrap();
    may(0o500);
    let ran = lab.yw(&["run", &item]);
    may(0o700);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.creates(), 1, "{}", text(&ran.stdout));
    assert!(!folder.join("run.toml.lock").exists());
}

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
    let began_with = fs::read_to_string(lab.api.join(".git/yw/run.toml")).unwrap();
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
    let work = git(&lab.api, &["show", &format!("{branch}:refund.rs")]);
    assert!(work.contains("skip_zero"), "{work}");

    // It is over, whatever the settings say from then on.
    fs::write(lab.api.join(".git/yw/run.toml"), began_with).unwrap();
    let resumed = lab.yw(&["run", "resume", &Lab::key(&ran)]);
    let told = text(&resumed.stdout);
    assert!(told.contains("nothing to go on with"), "{told}");
    assert_eq!(lab.creates(), 0);
}
