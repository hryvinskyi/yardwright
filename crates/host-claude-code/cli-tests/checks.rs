use super::*;

#[path = "live_policy.rs"]
mod live_policy;

/// Adds `options` to the run file.
pub(super) fn append(lab: &Lab, options: &str) {
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{settings}\n{options}")).unwrap();
}

#[test]
fn interrupted_preparation_is_retried_in_the_claimed_tree_before_launch() {
    let lab = lab(true);
    let script = lab.bin.join("prepare");
    let marker = lab.bin.join("prepared");
    fs::write(
        &script,
        format!(
            "set -eu\ntest -f refund.rs\ntest ! -f '{0}/implement-count'\n\
             if [ ! -f '{1}' ]; then touch '{1}'; kill -9 \"$PPID\"; exit 1; fi\n\
             printf '%s' \"$YW_RUN\" > '{1}'\n",
            lab.bin.display(),
            marker.display()
        ),
    )
    .unwrap();
    append(
        &lab,
        &format!(
            "[[run.prepare]]\nname = 'dependencies'\ncommand = '. \"{}\"'\n",
            script.display()
        ),
    );
    let item = lab.item(55, "Skip refunds of zero");
    let crashed = lab.yw(&["run", &item]);
    let key = Lab::key(&crashed);
    assert!(marker.exists(), "{}", text(&crashed.stderr));
    assert!(!crashed.status.success());
    assert_eq!(lab.calls("implement"), 0);
    assert!(tree(&lab, &key).exists());
    assert_ne!(lab.item_json(&item)["claim"], Value::Null);

    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(fs::read_to_string(marker).unwrap(), key);
    assert_eq!(lab.calls("implement"), 1);
    assert_eq!(lab.creates(), 1);
}

#[test]
fn missing_external_evidence_blocks_push_for_the_checked_commit() {
    let lab = lab(true);
    let observed = lab.bin.join("observed");
    append(
        &lab,
        &format!(
            "[[run.before_push]]\nname = 'process evidence'\n\
             command = '''test ! -e refund.rs && printf '%s %s' \"$YW_RUN\" \"$YW_CHECKED_SHA\" > '{}' && test -f \"$YW_RUN-$YW_CHECKED_SHA.approved\"'''\n",
            observed.display()
        ),
    );
    let item = lab.item(56, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let branch = lab.branch(&item);
    let head = git(&lab.api, &["rev-parse", &branch]);
    assert_eq!(
        fs::read_to_string(observed).unwrap(),
        format!("{key} {}", head.trim())
    );
    assert!(text(&ran.stdout).contains("process evidence"));
    assert_eq!(lab.calls("review"), 1);
    assert_eq!(lab.creates(), 0);
    assert!(!git(&lab.remote(), &["branch", "--list", &branch]).contains(&branch));
}

#[test]
fn a_different_policy_is_refused_before_resumed_work() {
    for changed in [
        "[[run.checks]]\nname = 'changed'\ncommand = 'true'\n",
        "[[run.views]]\nname = 'changed'\ncommand = 'true'\n",
    ] {
        let lab = lab(true);
        fs::write(lab.bin.join("crash-check"), "").unwrap();
        let item = lab.item(57, "Skip refunds of zero");
        let crashed = lab.yw(&["run", &item]);
        let key = Lab::key(&crashed);
        assert!(!crashed.status.success());
        assert_eq!(lab.calls("implement"), 1);
        append(&lab, changed);
        let resumed = lab.yw(&["run", "resume", &key]);
        let why = text(&resumed.stderr);
        assert!(!resumed.status.success(), "{}", text(&resumed.stdout));
        assert!(why.contains("policy changed"), "{changed}: {why}");
        assert_eq!(lab.calls("review"), 0);
        assert_eq!(lab.creates(), 0);
    }
}

#[test]
fn a_run_the_machine_held_up_tells_why_and_resumes_at_the_same_checks() {
    let lab = lab(true);
    fs::write(lab.bin.join("crash-check"), "").unwrap();
    let item = lab.item(82, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    // The run as its checks leave it once they were held up for the last time, minutes later.
    let journal = lab.journal(&key);
    let mut record: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    record["progress"]["run"]["held_up"] = "The check 'tests' found no database.".into();
    fs::write(&journal, serde_json::to_vec(&record).unwrap()).unwrap();

    let status = lab.yw(&["run", "status", "--json"]);
    let told = &serde_json::from_slice::<Value>(&status.stdout).unwrap()[0];
    assert_eq!(
        (&told["state"], &told["reason"]),
        (&"checking".into(), &"held_up".into())
    );
    let line = text(&lab.yw(&["run", "status"]).stdout);
    assert!(
        line.contains("checking, held up: The check 'tests' found no database."),
        "{line}"
    );

    // Long enough for a claim that nothing renews to go stale.
    lab.server.advance(time::Duration::hours(25));
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(
        text(&resumed.stdout).contains("acme/api#7"),
        "{}",
        text(&resumed.stdout)
    );
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_run_cut_off_goes_on_though_other_checks_are_waited_for_and_agents_get_more_time_since() {
    let lab = lab(true);
    fs::write(lab.bin.join("crash-check"), "").unwrap();
    let item = lab.item(81, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    append(
        &lab,
        "[run.ci]\nevery = \"1s\"\ncomment = \"/ship {commit}\"\n\
         [run.implementer_profile]\ntimeout = \"75m\"\n",
    );
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let said = fs::read_to_string(lab.bin.join("comments")).unwrap_or_default();
    assert!(said.starts_with("/ship "), "{}", text(&resumed.stdout));
}

#[test]
fn answering_under_a_changed_policy_leaves_the_question_and_hold_in_place() {
    let lab = lab(true);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(58, "Skip refunds of zero");
    let questioned = lab.yw(&["run", &item]);
    assert!(text(&questioned.stdout).contains("waits for your answer"));
    let key = Lab::key(&questioned);
    let before = lab.item_json(&item);
    append(&lab, "[[run.checks]]\nname = 'changed'\ncommand = 'true'\n");
    let answered = lab.yw(&["run", "answer", &key, "Skip it."]);
    assert!(!answered.status.success(), "{}", text(&answered.stdout));
    assert!(text(&answered.stderr).contains("policy changed"));
    assert_eq!(lab.item_json(&item), before);
    assert_eq!(lab.calls("implement"), 1);
}
