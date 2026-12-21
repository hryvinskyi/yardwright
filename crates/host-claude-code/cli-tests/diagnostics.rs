use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Output;

use time::{Duration as Span, OffsetDateTime};
use yw_client::checkout::Checkout;
use yw_client::credentials::CredentialKey;
use yw_client::git_dirs::GitDirs;
use yw_client::state::{StateDir, WorktreeState};
use yw_client::worktree_pool::{PoolWorktree, pool_id, write_marker};
use yw_domain::worktree::WorktreeName;

use super::*;
use lab::write;

fn json(output: &Output) -> Value {
    assert!(output.status.success(), "{}", text(&output.stderr));
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("not JSON: {}", text(&output.stdout)))
}

fn settings(lab: &Lab, fields: &str) {
    let path = lab.api.join(".git/yw/run.toml");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        original.replacen("[[run.checks]]", &format!("{fields}\n[[run.checks]]"), 1),
    )
    .unwrap();
}

#[test]
fn preflight_and_doctor_read_the_same_run_policy_without_launching_or_connecting() {
    let lab = lab(true);
    let state = lab.root.path().join("fresh-state");
    settings(
        &lab,
        "reviewer = 'codex'\n[run.implementer_profile]\nmodel = 'example-model'",
    );
    write(&lab.bin, "codex", "#!/bin/sh\ntouch launched-codex\n");
    fs::set_permissions(lab.bin.join("codex"), fs::Permissions::from_mode(0o700)).unwrap();
    let requests = lab.server.request_log();
    let report = |args: &[&str], opted_in: bool| {
        let mut command = lab.process(args);
        command.env("YW_STATE_DIR", &state);
        if opted_in {
            command.env("YW_CODEX_ROOT", lab.root.path().join("missing-root"));
        }
        json(&command.output().unwrap())
    };
    let preflight = report(&["run", "preflight", "--json"], true);
    let doctor = report(&["doctor", "--json"], true);
    assert_eq!(doctor["run"], preflight);
    assert!(doctor["hosts"].is_array());
    assert_eq!(doctor["checkout"]["signed_in"], true);
    assert_eq!(preflight["settings"]["status"], "verified");
    assert_eq!(preflight["checks"]["required"], 1);
    assert_eq!(preflight["checks"]["status"], "live_only");
    assert_eq!(preflight["dependencies"]["git"]["status"], "verified");
    assert_eq!(
        preflight["profiles"]["implementer"]["model"],
        "example-model"
    );
    assert_eq!(
        preflight["profiles"]["reviewer"]["hooks"]["status"],
        "live_only"
    );
    assert_eq!(preflight["pool"]["local"], "absent");
    assert_eq!(
        report(&["run", "preflight", "--json"], false)["profiles"]["reviewer"]["hooks"]["status"],
        "blocked"
    );
    assert_eq!(lab.server.request_log(), requests);
    assert!(!state.exists());
    assert!(!lab.api.join("launched-codex").exists());
    assert_eq!(lab.calls("implement"), 0);
    assert!(lab.calls_of("forge").is_empty());
}

fn files(lab: &Lab, root: &Path) -> WorktreeState {
    let key = CredentialKey {
        server: Checkout::discover(&lab.api)
            .unwrap()
            .unwrap()
            .config()
            .server
            .clone(),
        project: "acme".parse().unwrap(),
    };
    StateDir::new(&lab.root.path().join("alice/state"), &key).worktrees(&pool_id(root).unwrap())
}

#[test]
fn a_ready_pool_marker_and_local_heartbeat_are_observed_without_refreshing_them() {
    let lab = lab(true);
    let pool = lab.root.path().join("api-worktrees");
    let tree = pool.join("worktree1");
    let requests = lab.server.request_log();
    let status = || json(&lab.yw(&["run", "preflight", "--json"]))["pool"].clone();
    let declaration = lab.api.join(".git/yw/worktrees.toml");
    fs::write(&declaration, "[worktrees]\ncount = 0").unwrap();
    assert_eq!(status()["local"], "invalid");
    fs::write(
        &declaration,
        "[worktrees]\ncount = 1\nprepare = 'false'\nreset = 'false'\n",
    )
    .unwrap();
    assert_eq!(status()["local"], "unprepared");
    git(
        &lab.api,
        &[
            "worktree",
            "add",
            "--detach",
            tree.to_str().unwrap(),
            "HEAD",
        ],
    );
    let name = WorktreeName::parse("worktree1").unwrap();
    let dirs = GitDirs::at(&tree).unwrap();
    write_marker(
        &dirs,
        &PoolWorktree {
            checkout: lab.api.clone(),
            name: name.clone(),
        },
    )
    .unwrap();
    let files = files(&lab, &pool);
    let ready = status();
    assert_eq!(ready["local"], "ready");
    assert_eq!(ready["availability"]["status"], "live_only");
    assert!(!files.dir().exists());
    let now = OffsetDateTime::now_utc();
    files.touch_beat(&name, now, None).unwrap();
    let last_beat = files.beat_at(&name);
    assert_eq!(status()["local"], "exhausted");
    assert_eq!(files.beat_at(&name), last_beat);
    files.touch_beat(&name, now - Span::hours(2), None).unwrap();
    let last_beat = files.beat_at(&name);
    assert_eq!(status()["local"], "stale");
    assert_eq!(files.beat_at(&name), last_beat);
    assert_eq!(fs::read_dir(files.dir()).unwrap().count(), 1);
    assert_eq!(lab.server.request_log(), requests);
}

#[test]
fn a_required_pool_blocks_start_without_contacting_the_project_or_creating_a_tree() {
    let lab = lab(true);
    let item = lab.item(51, "Keep the pool separate");
    settings(&lab, "worktree = 'pool'");
    let before = lab.server.request_log();
    let refused = lab.yw(&["run", &item, "--json"]);
    assert!(!refused.status.success());
    assert!(
        serde_json::from_slice::<Value>(&refused.stdout).unwrap()["error"]["code"]
            == "run_pool_unsupported",
        "{}",
        text(&refused.stdout)
    );
    assert_eq!(lab.server.request_log(), before);
    assert!(!lab.root.path().join("api-runs").exists());
    assert_eq!(lab.calls("implement"), 0);
}

#[test]
fn switching_to_a_required_pool_blocks_resume_and_answer_before_their_effects() {
    let lab = lab(true);
    write(&lab.bin, "ask-implement", "");
    let item = lab.item(52, "Keep the question");
    let initial = lab.yw(&["run", &item]);
    assert!(initial.status.success(), "{}", text(&initial.stderr));
    let key = Lab::key(&initial);
    let before = lab.item_json(&item);
    let requests = lab.server.request_log();
    let log = lab.yw(&["run", "log", &key]).stdout;
    settings(&lab, "worktree = 'pool'");
    for args in [
        &["run", "resume", &key, "--json"][..],
        &["run", "answer", &key, "Keep the question.", "--json"],
    ] {
        let refused = lab.yw(args);
        assert!(!refused.status.success());
        assert!(
            serde_json::from_slice::<Value>(&refused.stdout).unwrap()["error"]["code"]
                == "run_pool_unsupported",
            "{}",
            text(&refused.stdout)
        );
    }
    assert_eq!(lab.server.request_log(), requests);
    assert_eq!(lab.yw(&["run", "log", &key]).stdout, log);
    let after = lab.item_json(&item);
    assert_eq!(after["claim"], before["claim"]);
    assert_eq!(after["context"]["holds"], before["context"]["holds"]);
    assert_eq!(lab.calls("implement"), 1);
    assert!(tree(&lab, &key).exists());
}

#[test]
fn a_failed_rescue_keeps_work_and_repeatable_cleanup_without_printing_child_errors() {
    let script = r#"#!/bin/sh
echo 'save my work' > notes.txt
touch "$(git rev-parse --git-path index.lock)"
echo 'PRIVATE_AGENT_ERROR' >&2
exit 1
"#;
    let lab = Lab::new(&[Program { script, ..PROGRAM }], true);
    let item = lab.item(53, "Keep failed work");
    let failed = lab.yw(&["run", &item]);
    assert!(!failed.status.success());
    let key = Lab::key(&failed);
    let working = tree(&lab, &key);
    assert_eq!(
        fs::read_to_string(working.join("notes.txt")).unwrap(),
        "save my work\n"
    );

    let status = json(&lab.yw(&["run", "status", "--json"]));
    assert_eq!(status[0]["reason"], "agent_failed");
    assert_eq!(status[0]["cleanup"], "pending");
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert!(
        log.contains("agent_failed") && log.contains("rescue_pending"),
        "{log}"
    );
    for output in [
        status.to_string(),
        log,
        text(&failed.stderr),
        text(&failed.stdout),
    ] {
        assert!(!output.contains("PRIVATE_"), "{output}");
    }
    let journal = lab.root.path().join("alice/state/runs");
    let run_dir = fs::read_dir(journal)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join(&key);
    for path in [
        run_dir.join("run.json"),
        run_dir
            .join("records")
            .join("0-implementing")
            .join("stderr"),
    ] {
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
    }

    fs::remove_file(git(&working, &["rev-parse", "--git-path", "index.lock"]).trim()).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let branch = lab.branch(&item);
    let commit = git(&lab.api, &["rev-parse", &branch]);
    assert_eq!(
        git(&lab.api, &["show", &format!("{branch}:notes.txt")]),
        "save my work\n"
    );
    let again = lab.yw(&["run", "stop", &key]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert_eq!(git(&lab.api, &["rev-parse", &branch]), commit);
    assert!(!working.exists());
    let recovered = json(&lab.yw(&["run", "status", "--json"]));
    let stages = recovered[0]["stages"].as_array().unwrap();
    assert!(stages.iter().any(|entry| entry["stage"] == "rescuing"
        && entry["result"] == "pending"
        && entry["duration_ms"].is_u64()));
    assert!(stages.iter().any(|entry| entry["stage"] == "cleanup"
        && entry["result"] == "passed"
        && entry["duration_ms"].is_u64()));
}

#[test]
fn stage_metrics_keep_reported_model_and_measured_work_across_wait_and_resume() {
    let script = CLAUDE.replace(
        "\"terminal_reason\":\"completed\"",
        "\"modelUsage\":{\"reported-model\":{}},\"usage\":{\"input_tokens\":3,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":0,\"output_tokens\":4},\"terminal_reason\":\"completed\"",
    );
    let lab = Lab::new(
        &[Program {
            script: &script,
            ..PROGRAM
        }],
        true,
    );
    settings(
        &lab,
        "[run.implementer_profile]\nmodel = 'configured-model'",
    );
    write(&lab.bin, "ask-implement", "");
    let item = lab.item(54, "Measure the wait");
    let started = lab.yw(&["run", &item]);
    assert!(started.status.success(), "{}", text(&started.stderr));
    let key = Lab::key(&started);
    let before = json(&lab.yw(&["run", "status", "--json"]));
    assert_eq!(before[0]["reason"], "waiting_for_answer");
    let first = &before[0]["stages"].as_array().unwrap().last().unwrap();
    assert_eq!(first["configured_model"], "configured-model");
    assert_eq!(first["reported_model"], "reported-model");
    assert_eq!(first["tokens"], 7);
    assert_eq!(first["round"], 0);
    assert_eq!(first["result"], "asked");
    assert!(first["duration_ms"].is_u64());
    std::thread::sleep(Duration::from_millis(150));
    let paused = json(&lab.yw(&["run", "status", "--json"]));
    assert_eq!(paused, before);

    let resumed = lab.yw(&["run", "answer", &key, "Continue."]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let after = json(&lab.yw(&["run", "status", "--json"]));
    let stages = after[0]["stages"].as_array().unwrap();
    assert!(stages.len() > before[0]["stages"].as_array().unwrap().len());
    assert!(
        stages
            .iter()
            .any(|entry| entry["stage"] == "reviewing" && entry["configured_model"].is_null())
    );
    assert_eq!(after[0]["known_tokens"], 21);
    for stage in ["before_push", "publishing", "cleanup"] {
        assert!(
            stages.iter().any(|entry| entry["stage"] == stage
                && entry["result"] == "passed"
                && entry["duration_ms"].is_u64()),
            "{stage} missing from {stages:?}"
        );
    }
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert!(
        log.contains("reported-model")
            && log.contains("duration_ms")
            && log.contains("waiting_for_person"),
        "{log}"
    );
}
