//! What a person has the agents of a run given of environment variables: where it goes, when it is read,
//! and what becomes of a run without it.

use std::path::Path;

use super::ci::{key_of_the_run, waiting, watched};
use super::profiles::configured;
use super::*;

const VALUE: &str = "debug-5417";
const GIVEN: &str = "[run.implementer_profile]\nenvironment = { LOG_LEVEL = \"debug-5417\" }";
/// The agent as [`GIVEN`] has it, with another variable in the place of that one.
const GIVEN_ANOTHER: &str = "[run.implementer_profile]\nenvironment = { REGION = \"eu\" }";

/// `lab` with [`GIVEN`] in its settings, whose agent keeps beside it what its variable `LOG_LEVEL` held
/// on each call, as `<implement|review>-level-<n>`, and once puts what a file `settings` beside it holds
/// in the place of the run settings.
fn given(lab: Lab) -> Lab {
    configured(&lab, GIVEN);
    let path = lab.bin.join("claude");
    let script = fs::read_to_string(&path).unwrap();
    let args = "echo \"$*\" > \"$here/$what-args-$n\"\n";
    assert!(script.contains(args));
    let more = "echo \"${LOG_LEVEL-none}\" > \"$here/$what-level-$n\"\n\
                if [ -f \"$here/settings\" ]; then mv \"$here/settings\" \"$here/../api/.git/yw/run.toml\"; fi\n";
    fs::write(path, script.replace(args, &format!("{args}{more}"))).unwrap();
    lab
}

/// What the variable held on the call `n` for `what`.
fn level(lab: &Lab, what: &str, n: u32) -> String {
    let file = lab.bin.join(format!("{what}-level-{n}"));
    fs::read_to_string(file).unwrap().trim().to_owned()
}

/// The run settings with `other` in the place of [`GIVEN`].
fn with(lab: &Lab, other: &str) -> String {
    let settings = fs::read_to_string(lab.api.join(".git/yw/run.toml")).unwrap();
    assert!(settings.contains(GIVEN), "{settings}");
    settings.replace(GIVEN, other)
}

fn says(lab: &Lab, settings: &str) {
    write(&lab.api, ".git/yw/run.toml", settings);
}

fn succeeds(lab: &Lab, args: &[&str]) -> String {
    let done = lab.yw(args);
    assert!(done.status.success(), "{args:?}: {}", text(&done.stderr));
    text(&done.stdout)
}

/// Checks that the run `key` does not go on by `args` for want of its variable, which the person at the
/// terminal is told and the server is not.
fn lacks_its_variable(lab: &Lab, key: &str, args: &[&str]) {
    let calls = lab.calls("implement");
    let refused = lab.yw(args);
    assert!(!refused.status.success(), "{}", text(&refused.stdout));
    let why = text(&refused.stderr);
    let stop = format!("yw run stop {key}");
    for part in ["LOG_LEVEL", "run.implementer_profile", &stop] {
        assert!(why.contains(part), "{why}");
    }
    assert_eq!(lab.calls("implement"), calls);
    let told = lab.server.request_log();
    assert!(!told.iter().any(|request| request.contains("LOG_LEVEL")));
}

/// The files under `dir` that hold `text`, by their paths from `root`.
fn holding(root: &Path, dir: &Path, text: &str, found: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap().map(Result::unwrap) {
        let (kind, path) = (entry.file_type().unwrap(), entry.path());
        if kind.is_dir() {
            holding(root, &path, text, found);
        } else if kind.is_file() {
            let bytes = fs::read(&path).unwrap();
            if String::from_utf8_lossy(&bytes).contains(text) {
                let path = path.strip_prefix(root).unwrap();
                found.push(path.display().to_string());
            }
        }
    }
}

#[test]
fn what_a_variable_holds_is_found_with_its_agent_and_in_the_settings_and_nowhere_else() {
    let lab = given(lab(true));
    let reviewer = "[run.reviewer_profile]\nenvironment = { LOG_LEVEL = \"info-7731\" }";
    configured(&lab, reviewer);
    let item = lab.item(301, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let printed = [text(&ran.stdout), text(&ran.stderr)].concat();
    assert!(printed.contains("waits for you on acme/api#"), "{printed}");
    assert_eq!(level(&lab, "implement", 1), VALUE);
    assert_eq!(level(&lab, "review", 1), "info-7731");

    assert!(!printed.contains(VALUE), "{printed}");
    let mut found = Vec::new();
    holding(lab.root.path(), lab.root.path(), VALUE, &mut found);
    found.sort();
    assert_eq!(found, ["api/.git/yw/run.toml", "bin/implement-level-1"]);
    let requests = lab.server.request_log();
    assert!(requests.iter().any(|request| request.contains(&item)));
    let telling = requests.iter().find(|request| request.contains(VALUE));
    assert_eq!(telling, None);
}

#[test]
fn a_run_begins_with_what_its_variable_holds_when_it_is_written_down() {
    let lab = given(lab(true));
    // It asks git where its pull request goes once it has read the settings, and before it is written down.
    let later = lab.bin.join("later");
    fs::write(&later, with(&lab, GIVEN).replace(VALUE, "warn")).unwrap();
    let changes = format!(
        "if [ \"$3 $4\" = 'remote get-url' ] && [ -f '{0}' ]; then mv '{0}' '{1}'; fi\n",
        later.display(),
        lab.api.join(".git/yw/run.toml").display()
    );
    before_git(&lab, &changes);
    let item = lab.item(308, "Skip refunds of zero");
    succeeds(&lab, &["run", &item]);
    assert!(!later.exists());
    assert_eq!(level(&lab, "implement", 1), "warn");
}

#[test]
fn a_run_cut_off_waits_for_a_variable_that_was_taken_away_and_goes_on_with_what_it_holds_then() {
    let lab = given(lab(true));
    fs::write(lab.bin.join("crash-implement"), "").unwrap();
    let item = lab.item(302, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let (without, other) = (with(&lab, GIVEN_ANOTHER), with(&lab, GIVEN));
    says(&lab, &without);
    lacks_its_variable(&lab, &key, &["run", "resume", &key]);
    assert!(tree(&lab, &key).exists());
    assert_ne!(lab.item_json(&item)["claim"], Value::Null);

    says(&lab, &other.replace(VALUE, "warn"));
    let out = succeeds(&lab, &["run", "resume", &key]);
    assert!(out.contains("waits for you on acme/api#"), "{out}");
    assert_eq!(level(&lab, "implement", 2), "warn");
}

#[test]
fn without_its_variable_a_run_takes_neither_an_answer_nor_what_it_was_told_of_its_pull_request() {
    let lab = given(lab(true));
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(303, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let (without, whole) = (with(&lab, GIVEN_ANOTHER), with(&lab, GIVEN));
    says(&lab, &without);
    let answer = ["run", "answer", &key, "No fee: skip it."];
    lacks_its_variable(&lab, &key, &answer);
    let waits = lab.item_json(&item);
    assert_eq!(waits["context"]["holds"].as_array().map(Vec::len), Some(1));
    assert!(!waits.to_string().contains("Answer to run"), "{waits}");
    // It asks again what it asked: no agent is needed for that.
    let asks = succeeds(&lab, &["run", "resume", &key]);
    assert!(asks.contains("waits for your answer"), "{asks}");

    says(&lab, &whole);
    let out = succeeds(&lab, &answer);
    assert!(out.contains("waits for you on acme/api#"), "{out}");
    succeeds(&lab, &["run", "tell", &key, "Log it too."]);
    says(&lab, &without);
    lacks_its_variable(&lab, &key, &["run", "resume", &key]);
    let again = lab.yw(&["run", "tell", &key, "And the label."]);
    assert!(text(&again.stderr).contains("not heard"), "it waits on");
}

#[test]
fn a_run_works_on_and_publishes_with_what_it_began_with_though_the_file_changes_meanwhile() {
    let lab = given(watched("", ""));
    let since = with(
        &lab,
        &format!(
            "{GIVEN_ANOTHER}\ntool_servers = [\"tracker\"]\n\
             [[run.tool_servers]]\nname = \"tracker\"\ncommand = \"./bin/tracker-tools\""
        ),
    );
    write(&lab.bin, "settings", &since);
    // The checks of the forge refuse what it publishes first.
    write(&lab.bin, "ci-wants", "receipt");
    let fixed = "fn refund() { skip_zero(); receipt() }\n";
    write(&lab.bin, "writes-2", fixed);
    let item = lab.item(304, "Skip refunds of zero");
    let out = succeeds(&lab, &["run", &item]);
    assert!(out.contains("waits for you on acme/api#"), "{out}");
    let path = lab.api.join(".git/yw/run.toml");
    assert_eq!(fs::read_to_string(path).unwrap(), since);
    assert_eq!(level(&lab, "implement", 2), VALUE);
    let branch = lab.branch(&item);
    let shown = git(&lab.remote(), &["show", &format!("{branch}:refund.rs")]);
    assert_eq!(shown, fixed);
}

#[test]
fn a_process_that_took_a_run_up_only_to_wait_reads_the_variables_once_its_agent_is_to_work() {
    let lab = given(watched("", ""));
    let item = lab.item(305, "Skip refunds of zero");
    let mut run = waiting(&lab, &item);
    run.kill().unwrap();
    run.wait().unwrap();
    says(&lab, &with(&lab, GIVEN).replace(VALUE, "warn"));
    write(&lab.bin, "ci-wants", "receipt");
    write(
        &lab.bin,
        "writes-2",
        "fn refund() { skip_zero(); receipt() }\n",
    );
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    succeeds(&lab, &["run", "resume", &key_of_the_run(&lab)]);
    assert_eq!(level(&lab, "implement", 2), "warn");
}

#[test]
fn a_run_whose_tool_server_would_be_sent_an_empty_header_takes_no_item_and_preflight_says_so() {
    let lab = lab(true);
    configured(
        &lab,
        "variables = [\"DOCS_KEY\"]\n\
         [[run.tool_servers]]\nname = \"docs\"\nurl = \"https://tools.example.com/mcp\"\n\
         headers = { Authorization = \"DOCS_KEY\" }\n\
         [run.implementer_profile]\ntool_servers = [\"docs\"]",
    );
    let found = |value: Option<&str>| {
        let mut preflight = lab.process(&["run", "preflight", "--json"]);
        preflight.envs(value.map(|value| ("DOCS_KEY", value)));
        let told: Value = serde_json::from_slice(&preflight.output().unwrap().stdout).unwrap();
        told["profiles"]["implementer"]["code"].clone()
    };
    let missing = "header_variable_missing";
    assert_eq!(found(None), missing);
    assert_ne!(found(Some("k")), missing);

    let item = lab.item(306, "Skip refunds of zero");
    let refused = lab.yw(&["run", &item]);
    assert!(!refused.status.success(), "{}", text(&refused.stdout));
    let why = text(&refused.stderr);
    assert!(why.contains("DOCS_KEY") && why.contains("docs"), "{why}");
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
}
