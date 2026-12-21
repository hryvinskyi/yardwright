use super::*;

fn on_add(lab: &Lab, action: &str) {
    let path = lab.bin.join("git");
    let script = fs::read_to_string(&path).unwrap();
    let hook = format!(
        r#"#!/bin/sh
if [ "$3 $4" = 'worktree add' ]; then
  /usr/bin/git "$@" || exit "$?"
  {action}
  exit 0
fi
"#
    );
    fs::write(path, script.replacen("#!/bin/sh\n", &hook, 1)).unwrap();
}

#[test]
fn a_registered_tree_is_recovered_after_interruption_before_claim() {
    let lab = lab(true);
    on_add(&lab, "kill -9 $PPID");
    let item = lab.item(91, "Skip refunds of zero");
    let crashed = lab.yw(&["run", &item]);
    assert!(!crashed.status.success());
    let key = Lab::key(&crashed);
    assert!(tree(&lab, &key).join(".git").is_file());
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    let resumed = succeeded(lab.yw(&["run", "resume", &key]));
    assert_eq!(lab.creates(), 1, "{}", text(&resumed.stdout));
    assert!(!tree(&lab, &key).exists());
}

#[test]
fn workspace_time_is_charged_before_launching_the_agent() {
    let lab = lab(true);
    on_add(&lab, "sleep 2");
    let settings = lab.api.join(".git/yw/run.toml");
    let original = fs::read_to_string(&settings).unwrap();
    fs::write(
        settings,
        original.replacen("[run]", "[run]\ntime = '1s'", 1),
    )
    .unwrap();
    let item = lab.item(92, "Skip refunds of zero");
    let out = succeeded(lab.yw(&["run", &item]));
    assert_eq!(lab.calls("implement"), 0, "{}", text(&out.stdout));
    let state: Value =
        serde_json::from_slice(&fs::read(journal(&lab, &Lab::key(&out))).unwrap()).unwrap();
    let spent: time::Duration =
        serde_json::from_value(state["progress"]["run"]["spent"]["time"].clone()).unwrap();
    assert!(spent >= time::Duration::SECOND);
}

#[test]
fn a_first_push_does_not_get_an_extra_allowance_on_resume() {
    let lab = lab(true);
    let item = lab.item(93, "Skip refunds of zero");
    write(&lab.bin, "crash-before-push", "");
    let crashed = lab.yw(&["run", &item]);
    assert!(!crashed.status.success());
    let key = Lab::key(&crashed);
    let file = journal(&lab, &key);
    let mut state: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let run = &mut state["progress"]["run"];
    assert!(!run["limits"]["time"].is_null());
    run["spent"]["time"] = run["limits"]["time"].clone();
    fs::write(file, serde_json::to_vec(&state).unwrap()).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(
        git(&lab.remote(), &["branch", "--list", &lab.branch(&item)]).is_empty(),
        "{}",
        text(&resumed.stdout)
    );
    assert_eq!(lab.creates(), 0);
}

#[test]
fn a_name_present_only_at_the_destination_is_skipped_before_work() {
    let lab = lab(true);
    let item = lab.item(94, "Skip refunds of zero");
    let name = lab.branch(&item);
    git(
        &lab.api,
        &["push", "origin", &format!("HEAD:refs/heads/{name}")],
    );
    let old = git(&lab.remote(), &["rev-parse", &name]);
    let out = succeeded(lab.yw(&["run", &item]));
    assert_eq!(lab.creates(), 1, "{}", text(&out.stdout));
    assert_eq!(git(&lab.remote(), &["rev-parse", &name]), old);
    assert_ne!(
        git(&lab.remote(), &["rev-parse", &format!("{name}-2")]),
        old
    );
}

#[test]
fn a_branch_that_appears_while_working_does_not_leave_an_uncertain_post() {
    let lab = lab(true);
    let item = lab.item(95, "Skip refunds of zero");
    write(&lab.bin, "crash-implement", "");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let name = lab.branch(&item);
    git(
        &lab.api,
        &["push", "origin", &format!("HEAD:refs/heads/{name}")],
    );
    let old = git(&lab.remote(), &["rev-parse", &name]);
    succeeded(lab.yw(&["run", "resume", &key]));
    assert_eq!(lab.creates(), 0);
    succeeded(lab.yw(&["run", "stop", &key]));
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(git(&lab.remote(), &["rev-parse", &name]), old);
}
