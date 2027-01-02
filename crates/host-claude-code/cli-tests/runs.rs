//! `yw run` against a real server, with a script in place of Claude Code.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use yw_test_server::{START, two_repositories};

#[path = "../../cli/tests/runs/lab.rs"]
mod lab;

use lab::{Lab, Program, git, text, write};

#[path = "checks.rs"]
mod checks;
#[path = "ci.rs"]
mod ci;
#[path = "clean_up.rs"]
mod clean_up;
#[path = "closed_project.rs"]
mod closed_project;
#[path = "compare.rs"]
mod compare;
#[path = "copied_files.rs"]
mod copied_files;
#[path = "diagnostics.rs"]
mod diagnostics;
#[path = "environments.rs"]
mod environments;
#[path = "extension_checks.rs"]
mod extension_checks;
#[path = "lent_places.rs"]
mod lent_places;
#[path = "listen.rs"]
mod listen;
#[path = "managed_guest.rs"]
mod managed_guest;
#[path = "managed_hooks.rs"]
mod managed_hooks;
#[path = "pipelines.rs"]
mod pipelines;
#[path = "profiles.rs"]
mod profiles;
#[path = "publication.rs"]
mod publication;
#[path = "reconciliation.rs"]
mod reconciliation;
#[path = "review_claim_recovery.rs"]
mod review_claim_recovery;
#[path = "run_files.rs"]
mod run_files;
#[path = "run_reports.rs"]
mod run_reports;
#[path = "run_views.rs"]
mod run_views;
#[path = "tool_servers.rs"]
mod tool_servers;
#[path = "work_recovery.rs"]
mod work_recovery;

/// Claude Code as far as a run uses it: its session start runs yw's hook unless a file `no-hooks`
/// is beside it, the implementer writes the fix, the reviewer approves. Each call keeps its prompt
/// and its arguments beside it, as `<implement|review>-prompt-<n>` and `-args-<n>`. A file
/// `crash-implement` or `crash-review` beside it ends the run's process instead, once; a file
/// `ask-implement` has the implementer ask a question instead, once, or what the file holds; a file
/// `hang-implement` has the implementer write the fix and then work on until it is ended, and a file
/// `hang-review` the reviewer. The implementer writes the text of a file `writes-<n>` on its n-th call where there is
/// one, or runs a file `does-<n>` in its tree in place of that, and answers its reviewer with that of a file `replies-<n>`. On its n-th call the reviewer decides
/// what a file `finds-<n>` holds, where there is one. What a file `prints-implement`
/// or `prints-review` holds is printed first, as the events of the agent's work. The files its
/// prompt names it reads, each into `<implement|review>-read-<name>`. So it does with the pictures of
/// its person's words, into `-saw-<n>-<name>`; `-copies-<n>` lists the folder they are in, and a file
/// `<implement|review>-changed` says that it could write into one.
const CLAUDE: &str = r#"#!/bin/sh
if [ "$1" = --help ]; then echo '  --forward-subagent-text  Print what helpers say too'; exit 0; fi
here=$(cd "$(dirname "$0")" && pwd)
case " $* " in *" --tools "*) what=review ;; *) what=implement ;; esac
hang() { if [ -f "$here/hang-$what" ]; then echo $$ > "$here/agent"; sleep 300; exit 0; fi; }
n=$(( $(cat "$here/$what-count" 2>/dev/null || echo 0) + 1 ))
echo $n > "$here/$what-count"
# Whoever waits for the prompt reads it as soon as it is there.
cat > "$here/$what-prompt-$n.part" && mv "$here/$what-prompt-$n.part" "$here/$what-prompt-$n"
echo "$*" > "$here/$what-args-$n"
files=$(sed -n 's/^<work-item-files folder="\(.*\)">$/\1/p' "$here/$what-prompt-$n")
if [ -n "$files" ]; then for file in "$files"/*; do cat "$file" > "$here/$what-read-$(basename "$file")"; done; fi
for picture in $(sed -n 's/^- \(.*\/word-pictures\/[^:]*\): .*$/\1/p' "$here/$what-prompt-$n"); do
  cat "$picture" > "$here/$what-saw-$n-$(basename "$picture")"
  ls "$(dirname "$picture")" > "$here/$what-copies-$n"
  if (echo x >> "$picture") 2>/dev/null; then touch "$here/$what-changed"; fi
done
echo $what >> "$here/$(basename "$0")-calls"
if [ -f "$here/prints-$what" ]; then cat "$here/prints-$what"; fi
if [ -f "$here/crash-$what" ]; then rm "$here/crash-$what"; kill -9 $PPID; exit 1; fi
[ -f "$here/no-hooks" ] || printf '{"session_id":"s-%s","transcript_path":"/home/alice/s.jsonl","cwd":"%s","permission_mode":"default","hook_event_name":"SessionStart","source":"startup"}' $what "$PWD" | "@YW@" hook claude-code session-start > /dev/null 2>&1
if [ $what = implement ]; then
  if [ -f "$here/ask-implement" ]; then
    asks=$(cat "$here/ask-implement"); rm "$here/ask-implement"
    [ -n "$asks" ] || asks='["Is a refund of zero charged a fee?"]'
    echo '{"type":"result","subtype":"success","is_error":false,"session_id":"s-1","total_cost_usd":0.01,"result":"","structured_output":{"summary":"","assumptions":[],"questions":'"$asks"'},"terminal_reason":"completed"}'
    exit 0
  fi
  if [ -f "$here/does-$n" ]; then . "$here/does-$n"; elif [ -f "$here/writes-$n" ]; then cat "$here/writes-$n" > refund.rs; else echo 'fn refund() { skip_zero() }' > refund.rs; fi
  reply=$(cat "$here/replies-$n" 2>/dev/null || echo 'The browser tests were not run here.')
  hang
  echo '{"type":"result","subtype":"success","is_error":false,"session_id":"s-1","total_cost_usd":0.01,"result":"","structured_output":{"summary":"Skipped refunds of zero.","assumptions":["A refund of exactly zero only."],"questions":[],"reply":"'"$reply"'"},"terminal_reason":"completed"}'
else
  verdict=$(cat "$here/finds-$n" 2>/dev/null || echo '{"verdict":"approve","findings":[]}')
  hang
  echo '{"type":"result","subtype":"success","is_error":false,"session_id":"s-2","total_cost_usd":0.005,"result":"","structured_output":'"$verdict"',"terminal_reason":"completed"}'
fi
"#;

const PROGRAM: Program<'static> = Program {
    name: "claude-code",
    command: "claude",
    script: CLAUDE,
};

/// Codex, installed: a run must never start it yet, so it only says it was started.
const CODEX: Program<'static> = Program {
    name: "codex",
    command: "codex",
    script: "#!/bin/sh\necho started >> \"$(dirname \"$0\")/codex-calls\"\nexit 1\n",
};

impl Lab {
    /// The file that keeps the run `key` between two steps.
    fn journal(&self, key: &str) -> PathBuf {
        fs::read_dir(self.root.path().join("alice/state/runs"))
            .unwrap()
            .flatten()
            .map(|project| project.path().join(key).join("run.json"))
            .find(|path| path.is_file())
            .unwrap()
    }
}

fn lab(checked: bool) -> Lab {
    Lab::new(&[PROGRAM], checked)
}

fn report_merge(lab: &Lab) {
    lab.server
        .report_merge(&lab.alice, "acme/api#7", "main", START)
        .unwrap();
}

/// Has `lines` run before the stand-in for git looks at its command, which is `$3` there.
fn before_git(lab: &Lab, lines: &str) {
    let path = lab.bin.join("git");
    let script = fs::read_to_string(&path).unwrap();
    let commands = "if [ \"$1\" = -C ]";
    assert!(script.contains(commands));
    let with_lines = script.replacen(commands, &format!("{lines}{commands}"), 1);
    fs::write(path, with_lines).unwrap();
}

/// Has the checkout get the branches of `origin`, as of any remote, when they are fetched, and not before.
fn fetches_from_origin(lab: &Lab) {
    let fetches = format!(
        "if [ \"$3 $6\" = 'fetch origin' ]; then exec /usr/bin/git -C \"$2\" fetch --quiet --no-tags '{}' \"$7\"; fi\n",
        lab.remote().display()
    );
    before_git(lab, &fetches);
}

/// Has runs take their bases from the branches of `origin`, which the checkout has as they were last fetched.
fn takes_bases_from_origin(lab: &Lab) {
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    let at_origin = settings.replacen("base = \"main\"", "base = \"origin/main\"", 1);
    assert_ne!(at_origin, settings);
    fs::write(path, at_origin).unwrap();
    fetches_from_origin(lab);
}

/// Has yw killed at the first command for git that comes `when` a shell says so, once the file is there that
/// this returns. It is called `name`, and goes with that.
fn cut_off(lab: &Lab, name: &str, when: &str) -> PathBuf {
    let crash = lab.bin.join(name);
    let cuts_off = format!(
        "if [ -f '{0}' ] && {when}; then rm '{0}'; kill -9 $PPID; exit 1; fi\n",
        crash.display()
    );
    before_git(lab, &cuts_off);
    crash
}

/// What a shell says once a run is written down.
fn is_written_down(lab: &Lab) -> String {
    let runs = lab.root.path().join("alice/state/runs");
    format!(
        "find '{}' -name run.json 2>/dev/null | grep -q .",
        runs.display()
    )
}

/// The tree of run `key`.
fn tree(lab: &Lab, key: &str) -> std::path::PathBuf {
    lab.root.path().join("api-runs").join(key)
}

/// Whether the process whose id the agent wrote down still runs.
fn agent_runs(lab: &Lab) -> bool {
    let id = fs::read_to_string(lab.bin.join("agent")).unwrap();
    Command::new("kill")
        .args(["-0", id.trim()])
        .status()
        .unwrap()
        .success()
}

#[test]
fn a_run_takes_an_item_to_a_pull_request_and_its_merge_completes_the_item() {
    let lab = lab(true);
    git(&lab.api, &["push", "origin", "main"]);
    let other = lab.root.path().join("other.git");
    git(
        &lab.api,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            other.to_str().unwrap(),
        ],
    );
    git(
        &lab.api,
        &["remote", "add", "delivery", lab.remote().to_str().unwrap()],
    );
    let settings = lab.api.join(".git/yw/run.toml");
    let original = fs::read_to_string(&settings).unwrap();
    fs::write(&settings, original.replace("\"main\"", "\"delivery/main\"")).unwrap();
    let item = lab.item(7, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let out = text(&ran.stdout);
    let key = Lab::key(&ran);
    assert!(out.contains("waits for you on acme/api#7"), "{out}");

    let pushed = git(
        &lab.remote(),
        &[
            "for-each-ref",
            "--format=%(refname:short) %(subject)",
            "refs/heads/alice",
        ],
    );
    let id = lab.item_json(&item)["item"]["id"].to_string();
    assert_eq!(
        pushed.trim(),
        format!("{} Work item {id}", lab.branch(&item))
    );
    let claim = &lab.item_json(&item)["claim"];
    assert_eq!(claim["review"]["prs"][0], "acme/api#7", "{claim}");
    assert!(!tree(&lab, &key).exists());

    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    let pending = lab.yw(&["run", "status"]);
    assert!(pending.status.success(), "{}", text(&pending.stderr));
    assert!(
        text(&pending.stdout)
            .contains("waiting for the project tracker or an authorized merge report"),
        "{}",
        text(&pending.stdout)
    );
    assert_eq!(
        lab.item_json(&item)["claim"]["review"]["prs"][0],
        "acme/api#7"
    );

    report_merge(&lab);
    let settled = lab.yw(&["run", "status"]);
    assert!(settled.status.success(), "{}", text(&settled.stderr));
    assert!(text(&settled.stdout).contains("merged as acme/api#7"));
    fs::write(lab.bin.join("state"), "OPEN").unwrap();
    assert!(
        text(&lab.yw(&["run", "status"]).stdout).contains("merged as acme/api#7"),
        "a merged run is read again"
    );
    let done = lab.item_json(&item);
    assert_eq!(done["item"]["status"], "done", "{done}");
    assert!(
        text(&lab.yw(&["run", "log", &key]).stdout).contains("merged; #"),
        "the log says nothing of the merge"
    );
    let calls = lab.calls_of("forge");
    assert!(calls.contains("GET repos/acme/api/pulls?"), "{calls}");
    assert!(calls.contains("POST repos/acme/api/pulls\n"), "{calls}");
    assert!(calls.contains("GET repos/acme/api/pulls/7\n"), "{calls}");
}

#[test]
fn a_run_ended_in_any_state_goes_on_where_it_stopped_and_opens_one_pull_request() {
    let lab = lab(true);
    for (number, crash) in [
        (8, "implement"),
        (9, "check"),
        (10, "review"),
        (11, "create"),
    ] {
        let item = lab.item(number, &format!("Skip refunds of zero, {crash}"));
        fs::write(lab.bin.join(format!("crash-{crash}")), "").unwrap();
        let ended = lab.yw(&["run", &item]);
        assert!(!ended.status.success(), "{crash}: {}", text(&ended.stdout));
        let key = Lab::key(&ended);

        let resumed = lab.yw(&["run", "resume", &key]);
        assert!(
            resumed.status.success(),
            "{crash}: {}",
            text(&resumed.stderr)
        );
        assert!(
            text(&resumed.stdout).contains("waits for you on acme/api#"),
            "{crash}: {}",
            text(&resumed.stdout)
        );
        let again = lab.yw(&["run", "resume", &key]);
        assert!(
            text(&again.stdout).contains("nothing to go on with"),
            "{crash}"
        );
    }
    assert_eq!(lab.creates(), 4);
    // Each agent worked once for each run, and once more for the run its own end cut short.
    assert_eq!(lab.calls("implement"), 5);
    assert_eq!(lab.calls("review"), 5);
}

#[test]
fn a_run_whose_branch_the_member_may_not_push_claims_nothing() {
    let lab = lab(true);
    let mut settings = two_repositories();
    settings["repos"][0]["protected_refs"] =
        serde_json::json!([{"ref": "refs/heads/alice/*", "pushers": ["bob"]}]);
    lab.server.settings(&lab.alice, settings).unwrap();
    // The push is judged by the address the project knows the repository by.
    git(&lab.api, &["config", "--unset", &lab.push_rewrite()]);
    let item = lab.item(13, "Skip refunds of zero");
    let refused = lab.yw(&["run", &item]);
    let out = text(&refused.stdout);
    assert!(out.contains("failed: its branch cannot be pushed"), "{out}");
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 0);
}

#[test]
fn signals_sent_twice_still_end_the_runs_agent_before_yw_ends() {
    let lab = lab(true);
    let item = lab.item(19, "Skip refunds of zero");
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    let mut running = lab
        .process(&["run", &item])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(running.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let waited = Instant::now();
    while !lab.bin.join("agent").exists() && waited.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
    }

    for _ in 0..2 {
        let sent = std::process::Command::new("kill")
            .args(["-TERM", &running.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
    }
    let mut last = String::new();
    out.read_to_string(&mut last).unwrap();
    running.wait().unwrap();

    assert!(last.contains("stopped"), "{last}");
    assert!(!agent_runs(&lab));
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
}

#[test]
fn an_agent_that_asks_waits_on_the_item_for_the_answer_and_goes_on_with_it() {
    let lab = lab(true);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(21, "Skip refunds of zero");
    let asked = lab.yw(&["run", &item]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let out = text(&asked.stdout);
    assert!(
        out.contains("waits for your answer to its question "),
        "{out}"
    );
    assert!(
        out.contains(
            "
1. Is a refund of zero charged a fee?
"
        ),
        "{out}"
    );
    let key = Lab::key(&asked);
    assert!(out.contains(&format!("yw run answer {key}")), "{out}");
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    let unsent = "has something to ask you that is not known to be on its item\n";
    assert_eq!(log.matches(unsent).count(), 1, "{log}");
    assert!(!log.contains("resume"), "{log}");
    let waiting = lab.item_json(&item);
    assert_ne!(waiting["claim"], Value::Null, "the run keeps its claim");
    let holds = &waiting["context"]["holds"];
    assert_eq!(holds.as_array().map(Vec::len), Some(1), "{waiting}");
    assert_eq!(holds[0]["kind"], "needs_person", "{waiting}");
    assert!(
        waiting.to_string().contains(&format!(
            "Run {key} asks:\\n1. Is a refund of zero charged a fee?"
        )),
        "{waiting}"
    );
    assert_eq!(lab.calls("review"), 0);
    assert!(tree(&lab, &key).exists());

    let answered = lab.yw(&["run", "answer", &key, "No fee: skip it."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert!(
        text(&answered.stdout).contains("waits for you on acme/api#"),
        "{}",
        text(&answered.stdout)
    );
    let told = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
    assert!(
        told.contains("1. Is a refund of zero charged a fee?"),
        "{told}"
    );
    assert!(told.contains("No fee: skip it."), "{told}");
    let review = fs::read_to_string(lab.bin.join("review-prompt-1")).unwrap();
    assert!(review.contains("Is a refund of zero charged a fee?"));
    assert!(review.contains("No fee: skip it."));
    let args = fs::read_to_string(lab.bin.join("implement-args-2")).unwrap();
    assert!(args.contains("--resume s-1"), "{args}");
    let done = lab.item_json(&item);
    assert_eq!(
        done["context"]["holds"].as_array().map(Vec::len),
        Some(0),
        "{done}"
    );
    assert!(done.to_string().contains("Answer to run"), "{done}");
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(
        body.contains("Checked commit") && !body.contains("A refund of exactly zero only."),
        "{body}"
    );
}

#[test]
fn a_run_waiting_for_an_answer_is_stopped_with_its_hold_lifted() {
    let lab = lab(true);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(22, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(
        text(&stopped.stdout).contains("stopped"),
        "{}",
        text(&stopped.stdout)
    );
    let after = lab.item_json(&item);
    assert_eq!(after["claim"], Value::Null);
    assert_eq!(
        after["context"]["holds"].as_array().map(Vec::len),
        Some(0),
        "{after}"
    );
    assert!(!tree(&lab, &key).exists());
    let refused = lab.yw(&["run", "answer", &key, "Too late."]);
    assert!(
        text(&refused.stderr).contains("asks nothing"),
        "{}",
        text(&refused.stderr)
    );
}

#[test]
fn a_repository_without_checks_runs_nothing() {
    let lab = lab(false);
    let item = lab.item(12, "Skip refunds of zero");
    let refused = lab.yw(&["run", &item]);
    assert!(!refused.status.success());
    assert!(
        text(&refused.stderr).contains("run.toml does not exist"),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
}

#[test]
fn a_stopped_run_ends_its_agent_keeps_its_work_and_releases_its_claim() {
    let lab = lab(true);
    let item = lab.item(14, "Skip refunds of zero");
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    let mut running = lab
        .process(&["run", &item])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(running.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let key = Lab::key_in(&first);
    let waited = Instant::now();
    while !lab.bin.join("agent").exists() && waited.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
    }

    let again = lab.yw(&["run", "resume", &key]);
    assert!(
        text(&again.stderr).contains(&format!("Run {key} is at work in process {}", running.id())),
        "{}",
        text(&again.stderr)
    );
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(
        text(&stopped.stdout).contains("stopped"),
        "{}",
        text(&stopped.stdout)
    );
    running.wait().unwrap();

    assert!(!agent_runs(&lab));
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    let branch = lab.branch(&item);
    assert_eq!(
        git(&lab.api, &["log", "-1", "--format=%s", &branch]).trim(),
        "Work left when the run ended"
    );
    assert!(git(&lab.api, &["show", &format!("{branch}:refund.rs")]).contains("skip_zero"));
    assert!(!tree(&lab, &key).exists());
}

#[test]
fn a_run_no_process_is_at_is_stopped_where_it_stands() {
    let lab = lab(true);
    let item = lab.item(15, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-implement"), "").unwrap();
    let ended = lab.yw(&["run", &item]);
    let key = Lab::key(&ended);
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(
        text(&stopped.stdout).contains("stopped"),
        "{}",
        text(&stopped.stdout)
    );
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert!(!tree(&lab, &key).exists());
    assert!(text(&lab.yw(&["run", "resume", &key]).stdout).contains("nothing to go on with"));
}

#[test]
fn a_program_yw_does_not_run_yet_never_reviews_though_it_is_installed() {
    let lab = Lab::new(&[PROGRAM, CODEX], true);
    let item = lab.item(16, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(
        text(&ran.stdout).contains("waits for you on acme/api#"),
        "{}",
        text(&ran.stdout)
    );
    assert_eq!(lab.calls_of("claude"), "implement\nreview\n");
    assert_eq!(lab.calls_of("codex"), "");
}

#[test]
fn work_done_without_yws_hooks_ends_the_run_saying_how_to_give_them() {
    let lab = lab(true);
    fs::write(lab.bin.join("no-hooks"), "").unwrap();
    let item = lab.item(17, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let key = Lab::key(&ran);
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert!(log.contains("Install yw's plugin for Claude Code"), "{log}");
    assert_eq!(lab.calls("review"), 0);
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
}

#[test]
fn a_run_named_for_a_program_yw_does_not_run_yet_is_refused_before_it_claims_anything() {
    let lab = Lab::new(&[CODEX, PROGRAM], true);
    let item = lab.item(18, "Skip refunds of zero");
    let refused = lab.yw(&["run", &item]);
    assert!(!refused.status.success());
    let said = text(&refused.stderr);
    assert!(
        said.contains("name the program codex, which yw does not run unattended yet"),
        "{said}"
    );
    assert!(
        text(&refused.stdout).is_empty(),
        "{}",
        text(&refused.stdout)
    );
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls_of("codex"), "");
}

#[test]
fn a_question_turn_cannot_supply_the_hooks_of_the_answer_turn() {
    let lab = lab(true);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let item = lab.item(21, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    fs::write(lab.bin.join("no-hooks"), "").unwrap();
    let answer = lab.yw(&["run", "answer", &key, "No fee."]);
    assert!(answer.status.success(), "{}", text(&answer.stderr));
    assert_eq!(lab.calls("implement"), 2);
    assert_eq!(lab.calls("review"), 0);
    assert_eq!(lab.creates(), 0);
}
