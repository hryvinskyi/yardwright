use std::os::unix::fs::PermissionsExt;

use super::*;

/// Adds `settings` to the run file, before its checks.
pub(super) fn configured(lab: &Lab, settings: &str) {
    let path = lab.api.join(".git/yw/run.toml");
    let previous = fs::read_to_string(&path).unwrap();
    let (run, checks) = previous.split_once("[[run.checks]]").unwrap();
    let all = format!("{run}{settings}\n[[run.checks]]{checks}");
    fs::write(path, all).unwrap();
}

#[test]
fn configured_roles_get_separate_profiles_and_review_stays_independent() {
    let lab = lab(true);
    configured(
        &lab,
        r#"
[run.implementer_profile]
model = "example-implement"
reasoning_effort = "high"
timeout = "20s"
[run.reviewer_profile]
model = "example-review"
reasoning_effort = "low"
timeout = "15s"
"#,
    );
    let item = lab.item(51, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(text(&ran.stdout).contains("waits for you on"));
    let implementation = fs::read_to_string(lab.bin.join("implement-args-1")).unwrap();
    let review = fs::read_to_string(lab.bin.join("review-args-1")).unwrap();
    assert!(
        implementation.contains("--model example-implement --effort high"),
        "{implementation}"
    );
    assert!(
        review.contains("--model example-review --effort low"),
        "{review}"
    );
    assert!(!review.contains("--resume"), "{review}");
}

#[test]
fn capped_launch_lost_before_accounting_cannot_repeat_after_restart() {
    let lab = lab(true);
    let item = lab.item(52, "Skip refunds of zero");
    configured(&lab, "tokens = 100");
    fs::write(lab.bin.join("crash-implement"), "").unwrap();
    let crashed = lab.yw(&["run", &item]);
    assert!(!crashed.status.success(), "{}", text(&crashed.stdout));
    let key = Lab::key(&crashed);
    assert_eq!(
        lab.calls("implement"),
        1,
        "the crash occurred inside the agent, not settings"
    );
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(
        text(&resumed.stdout).contains("token usage is unknown"),
        "{}",
        text(&resumed.stdout)
    );
    assert_eq!(lab.calls("implement"), 1);
    assert_eq!(lab.calls("review"), 0);
    let branch = lab.branch(&item);
    assert!(!git(&lab.api, &["rev-parse", &branch]).trim().is_empty());
}

#[test]
fn a_question_turn_and_its_resumed_answer_both_spend_the_saved_budget() {
    let script = CLAUDE.replace(
        "\"terminal_reason\":\"completed\"",
        "\"usage\":{\"input_tokens\":3,\"cache_creation_input_tokens\":1,\"cache_read_input_tokens\":2,\"output_tokens\":4},\"terminal_reason\":\"completed\"",
    );
    let lab = Lab::new(
        &[Program {
            script: &script,
            ..PROGRAM
        }],
        true,
    );
    configured(&lab, "tokens = 20");
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(54, "Skip refunds of zero");
    let questioned = lab.yw(&["run", &item]);
    assert!(questioned.status.success(), "{}", text(&questioned.stderr));
    assert!(text(&questioned.stdout).contains("waits for your answer"));
    let key = Lab::key(&questioned);
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path)
        .unwrap()
        .replace("tokens = 20", "tokens = 200");
    fs::write(path, settings).unwrap();
    let answered = lab.yw(&["run", "answer", &key, "No fee: skip it."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert!(
        text(&answered.stdout).contains("token budget was spent"),
        "{}",
        text(&answered.stdout)
    );
    assert_eq!(lab.calls("implement"), 2);
    assert_eq!(lab.calls("review"), 0);
    let args = fs::read_to_string(lab.bin.join("implement-args-2")).unwrap();
    assert!(args.contains("--resume s-1"), "{args}");
}

#[test]
fn unsupported_effort_is_refused_before_claim_or_agent() {
    let lab = lab(true);
    configured(
        &lab,
        "[run.reviewer_profile]\nreasoning_effort = \"minimal\"",
    );
    let item = lab.item(53, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(!ran.status.success());
    let why = text(&ran.stderr);
    assert!(
        why.contains("reviewer_profile") && why.contains("reasoning_effort"),
        "{why}"
    );
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 0);
}

/// A profile that has the work done by another model.
const QUICK: &str = "[run.profiles.quick.implementer_profile]\nmodel = \"example-quick\"\nreasoning_effort = \"low\"";

#[test]
fn a_run_goes_on_with_what_it_was_started_with_whatever_the_settings_say_since() {
    let lab = lab(true);
    let usual = "[run.implementer_profile]\nmodel = \"example-usual\"";
    configured(&lab, &format!("{usual}\n{QUICK}"));
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(55, "Skip refunds of zero");
    let unknown = lab.yw(&["run", &item, "--profile", "quik"]);
    assert!(!unknown.status.success());
    let why = text(&unknown.stderr);
    assert!(why.contains("no profile quik. They name quick."), "{why}");
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);

    let asked = lab.yw(&["run", &item, "--profile", "quick"]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let args = |call: u32| {
        let file = lab.bin.join(format!("implement-args-{call}"));
        fs::read_to_string(file).unwrap()
    };
    let quick = "--model example-quick --effort low";
    assert!(args(1).contains(quick), "{}", args(1));

    let path = lab.api.join(".git/yw/run.toml");
    let whole = fs::read_to_string(&path).unwrap();
    assert!(whole.contains("base = \"main\""), "{whole}");
    let since = whole
        .replace(QUICK, "[run.pull_request]\ndraft = true")
        .replace("example-usual", "example-other")
        .replace(
            "base = \"main\"",
            "base = \"release\"\nbranch_prefix = \"agents\"",
        );
    fs::write(&path, since).unwrap();
    let key = Lab::key(&asked);
    let answered = lab.yw(&["run", "answer", &key, "No fee: skip it."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert!(args(2).contains(quick), "{}", args(2));
    let ended = text(&answered.stdout);
    assert!(ended.contains("waits for you on"), "{ended}");
    let opened = fs::read_to_string(lab.bin.join("opened")).unwrap();
    assert_eq!(opened, "main ready");

    // Another process takes the run up again once its pull request is open.
    let told = lab.yw(&["run", "tell", &key, "Log it too."]);
    assert!(told.status.success(), "{}", text(&told.stderr));
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(args(3).contains(quick), "{}", args(3));
    assert_eq!(lab.creates(), 1);
}

#[test]
fn a_profile_whose_program_takes_no_variables_starts_no_run_and_leaves_the_others_to_start() {
    let lab = lab(true);
    write(&lab.bin, "codex", "#!/bin/sh\nexit 1\n");
    fs::set_permissions(lab.bin.join("codex"), fs::Permissions::from_mode(0o700)).unwrap();
    let given = "environment = { LOG_LEVEL = \"debug\" }";
    configured(
        &lab,
        &format!(
            "reviewer = \"claude-code\"\n\
             [run.profiles.apart]\nimplementer = \"codex\"\nimplementer_profile = {{ {given} }}\n\
             [run.profiles.quick.implementer_profile]\n{given}"
        ),
    );
    let yw = |args: &[&str]| {
        let mut command = lab.process(args);
        command.env("YW_CODEX_ROOT", lab.root.path().join("missing-root"));
        command.output().unwrap()
    };
    let preflight = yw(&["run", "preflight", "--json"]);
    let preflight: Value = serde_json::from_slice(&preflight.stdout).unwrap();
    assert_eq!(preflight["settings"]["status"], "verified", "{preflight}");
    let of = |profile: &str| preflight["named_profiles"][profile]["implementer"]["code"].clone();
    assert_eq!(of("apart"), "invalid_profile_options", "{preflight}");
    assert_eq!(of("quick"), "profile_options_valid", "{preflight}");

    let item = lab.item(56, "Skip refunds of zero");
    let refused = yw(&["run", &item, "--profile", "apart"]);
    assert!(!refused.status.success(), "{}", text(&refused.stdout));
    let why = text(&refused.stderr);
    assert!(
        why.contains("the profile apart") && why.contains("environment is unsupported"),
        "{why}"
    );
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    let started = yw(&["run", &item, "--profile", "quick"]);
    assert!(started.status.success(), "{}", text(&started.stderr));
    assert_eq!(lab.calls("implement"), 1);
}
