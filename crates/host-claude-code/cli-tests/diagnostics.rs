use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Output;

use time::{Duration as Span, OffsetDateTime};
use yw_client::checkout::Checkout;
use yw_client::credentials::CredentialKey;
use yw_client::git_dirs::GitDirs;
use yw_client::state::{BrokenWorktree, StateDir, WorktreeState};
use yw_client::worktree_pool::{PoolWorktree, pool_id, write_marker};
use yw_domain::worktree::WorktreeName;

use super::*;

pub(super) fn json(output: &Output) -> Value {
    assert!(output.status.success(), "{}", text(&output.stderr));
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("not JSON: {}", text(&output.stdout)))
}

// A version refresh started by setup can finish after the snapshot.
fn project_requests(lab: &Lab) -> Vec<String> {
    lab.server
        .request_paths()
        .into_iter()
        .filter(|path| path != "/v1/version")
        .collect()
}

/// Adds `fields` to the table of runs.
pub(super) fn settings(lab: &Lab, fields: &str) {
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
        "reviewer = 'codex'\n[run.implementer_profile]\nmodel = 'example-model'\n[run.profiles.quick.implementer_profile]\nmodel = 'example-quick'\n[[run.tool_servers]]\nname = 'docs'\nurl = 'https://tools.example.com/mcp'\nheaders = { Authorization = 'DOCS_KEY' }\n[run.profiles.apart]\nimplementer = 'codex'\nimplementer_profile = { tool_servers = ['docs'] }\n[[run.views]]\nname = 'cart'\ncommand = 'false'\n[[run.clean_up]]\nname = 'stack'\ncommand = 'false'",
    );
    write(&lab.bin, "codex", "#!/bin/sh\ntouch launched-codex\n");
    fs::set_permissions(lab.bin.join("codex"), fs::Permissions::from_mode(0o700)).unwrap();
    let requests = project_requests(&lab);
    let output = |args: &[&str], opted_in: bool| {
        let mut command = lab.process(args);
        command.env("YW_STATE_DIR", &state);
        if opted_in {
            command.env("YW_CODEX_ROOT", lab.root.path().join("missing-root"));
        }
        command.output().unwrap()
    };
    let report = |args: &[&str], opted_in: bool| json(&output(args, opted_in));
    let preflight = report(&["run", "preflight", "--json"], true);
    let doctor = report(&["doctor", "--json"], true);
    assert_eq!(doctor["run"], preflight);
    assert!(doctor["hosts"].is_array());
    assert_eq!(doctor["checkout"]["signed_in"], true);
    assert_eq!(preflight["settings"]["status"], "verified");
    assert_eq!(preflight["base"]["code"], "base_is_here");
    assert_eq!(preflight["checks"]["required"], 1);
    assert_eq!(preflight["checks"]["views"], 1);
    assert_eq!(
        preflight["checks"]["stages"]["views"],
        serde_json::json!(["cart"])
    );
    assert_eq!(preflight["checks"]["clean_up"], 1);
    assert_eq!(
        preflight["checks"]["stages"]["clean_up"],
        serde_json::json!(["stack"])
    );
    let printed = text(&lab.yw(&["run", "preflight"]).stdout);
    assert!(printed.contains("1 views, 1 clean-up)"), "{printed}");
    assert!(printed.contains("clean_up stack\n"), "{printed}");
    assert_eq!(preflight["checks"]["status"], "live_only");
    assert_eq!(preflight["dependencies"]["git"]["status"], "verified");
    assert_eq!(
        preflight["profiles"]["implementer"]["model"],
        "example-model"
    );
    let quick = &preflight["named_profiles"]["quick"];
    assert_eq!(quick["implementer"]["model"], "example-quick");
    assert_eq!(quick["reviewer"], preflight["profiles"]["reviewer"]);
    assert_eq!(quick["implementer"].get("why"), None);
    // Its server lacks the value of its header too, which matters once the program takes servers.
    let apart = &preflight["named_profiles"]["apart"]["implementer"];
    assert_eq!(apart["code"], "invalid_profile_options");
    let why = apart["why"].as_str().unwrap_or_default();
    assert!(
        why.contains("the profile apart for Codex: tool_servers is unsupported"),
        "{apart}"
    );
    for args in [&["run", "preflight"][..], &["doctor"]] {
        let printed = text(&output(args, true).stdout);
        let agent = printed
            .split_once("    implementer Codex (blocked, invalid_profile_options), hooks ")
            .and_then(|(_, rest)| rest.lines().nth(1));
        assert_eq!(agent, Some(&*format!("        {why}")), "{printed}");
    }
    let refused = output(&["run", "1", "--profile", "apart"], true);
    assert!(!refused.status.success());
    let refused = text(&refused.stderr);
    assert!(refused.contains(why), "{refused}");
    assert_eq!(
        preflight["profiles"]["reviewer"]["hooks"]["status"],
        "live_only"
    );
    assert_eq!(preflight["pool"]["local"], "absent");
    assert_eq!(
        report(&["run", "preflight", "--json"], false)["profiles"]["reviewer"]["hooks"]["status"],
        "blocked"
    );
    assert_eq!(project_requests(&lab), requests);
    assert!(!state.exists());
    assert!(!lab.api.join("launched-codex").exists());
    assert_eq!(lab.calls("implement"), 0);
    assert!(lab.calls_of("forge").is_empty());
}

/// What this machine keeps of the pool whose worktrees are in `root`.
pub(super) fn pool_files(lab: &Lab, root: &Path) -> WorktreeState {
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
    settings(&lab, "worktree = 'pool'");
    let pool = lab.root.path().join("api-worktrees");
    let tree = pool.join("worktree1");
    let requests = project_requests(&lab);
    let status = || json(&lab.yw(&["run", "preflight", "--json"]))["pool"].clone();
    let for_a_run = |pool: &Value| {
        let found = &pool["use_for_run"];
        let why = found["why"].as_str().unwrap_or_default().to_owned();
        (found["status"].as_str().unwrap().to_owned(), why)
    };
    let declaration = lab.api.join(".git/yw/worktrees.toml");
    fs::write(&declaration, "[worktrees]\ncount = 0").unwrap();
    assert_eq!(status()["local"], "invalid");
    fs::write(
        &declaration,
        "[worktrees]\ncount = 1\nprepare = 'false'\nreset = 'false'\n",
    )
    .unwrap();
    let unprepared = status();
    assert_eq!(unprepared["local"], "unprepared");
    let (standing, why) = for_a_run(&unprepared);
    assert_eq!(standing, "blocked");
    assert!(why.contains("yw worktree prepare"), "{why}");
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
    let files = pool_files(&lab, &pool);
    let ready = status();
    assert_eq!(ready["local"], "ready");
    assert_eq!(ready["availability"]["status"], "live_only");
    assert_eq!(for_a_run(&ready), ("live_only".to_owned(), String::new()));
    assert!(!files.dir().exists());
    let now = OffsetDateTime::now_utc();
    files.touch_beat(&name, now, None).unwrap();
    let last_beat = files.beat_at(&name);
    let exhausted = status();
    assert_eq!(exhausted["local"], "exhausted");
    let (standing, why) = for_a_run(&exhausted);
    assert_eq!(standing, "blocked");
    assert!(why.contains("in use"), "{why}");
    assert_eq!(files.beat_at(&name), last_beat);
    files.touch_beat(&name, now - Span::hours(2), None).unwrap();
    let last_beat = files.beat_at(&name);
    let stale = status();
    assert_eq!(stale["local"], "stale");
    let (standing, why) = for_a_run(&stale);
    assert_eq!(standing, "live_only", "the server may still hand it out");
    assert!(why.contains("yw worktree release"), "{why}");
    assert_eq!(files.beat_at(&name), last_beat);
    assert_eq!(fs::read_dir(files.dir()).unwrap().count(), 1);
    let broken = BrokenWorktree {
        at: now,
        reason: "It could not be reset.".to_owned(),
    };
    files.mark_broken(&name, &broken).unwrap();
    let (standing, why) = for_a_run(&status());
    assert_eq!(standing, "blocked", "no run gets one that is set aside");
    assert!(why.contains("set aside as broken"), "{why}");
    files.clear_broken(&name).unwrap();
    assert_eq!(status()["local"], "stale");
    fs::remove_dir_all(&tree).unwrap();
    let (standing, _) = for_a_run(&status());
    assert_eq!(standing, "blocked", "no run prepares one");
    assert_eq!(project_requests(&lab), requests);
}

#[test]
fn a_required_pool_blocks_start_without_contacting_the_project_or_creating_a_tree() {
    let lab = lab(true);
    let item = lab.item(51, "Keep the pool separate");
    settings(&lab, "worktree = 'pool'");
    let before = project_requests(&lab);
    let refused = lab.yw(&["run", &item, "--json"]);
    assert!(!refused.status.success());
    let refused: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(refused["error"]["code"], "run_pool_unavailable");
    let preflight = json(&lab.yw(&["run", "preflight", "--json"]));
    let pool = &preflight["pool"]["use_for_run"];
    assert_eq!(pool["why"], refused["error"]["message"], "{pool}");
    assert_eq!(project_requests(&lab), before);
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
    let requests = project_requests(&lab);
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
                == "run_pool_unavailable",
            "{}",
            text(&refused.stdout)
        );
    }
    assert_eq!(project_requests(&lab), requests);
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
    let printed: Vec<_> = fs::read_dir(run_dir.join("records").join("0-implementing"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    assert!(!printed.is_empty());
    let list = run_dir.join("records").join("outputs");
    for path in printed.into_iter().chain([run_dir.join("run.json"), list]) {
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}", path.display());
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

pub(super) fn prepared_slot(lab: &Lab) -> std::path::PathBuf {
    let [slot] = prepared_slots(lab, ["worktree1"]);
    slot
}

/// The slots of a pool that holds these, all free.
pub(super) fn prepared_slots<const N: usize>(
    lab: &Lab,
    names: [&str; N],
) -> [std::path::PathBuf; N] {
    write(
        &lab.api,
        ".git/yw/worktrees.toml",
        &format!("[worktrees]\ncount = {N}\nprepare = 'false'\nreset = 'true'\nbase = 'main'\n"),
    );
    names.map(|name| slot(lab, name))
}

fn slot(lab: &Lab, name: &str) -> std::path::PathBuf {
    let tree = lab.root.path().join("api-worktrees").join(name);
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
    let name = WorktreeName::parse(name).unwrap();
    write_marker(
        &GitDirs::at(&tree).unwrap(),
        &PoolWorktree {
            checkout: lab.api.clone(),
            name,
        },
    )
    .unwrap();
    tree
}

#[test]
fn pooled_work_uses_the_prepared_slot_and_releases_it_without_removing_it() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    settings(&lab, "worktree = 'pool'");
    let item = lab.item(51, "Skip refunds of zero");
    let out = lab.yw(&["run", &item]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(lab.creates(), 1, "{}", text(&out.stdout));
    assert!(slot.join(".git").is_file());
    assert!(
        fs::read_to_string(slot.join("refund.rs"))
            .unwrap()
            .contains("skip_zero")
    );
    assert!(!lab.root.path().join("api-runs").exists());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
    let key = Lab::key(&out);
    assert_eq!(lab.item_json(&item)["claim"]["run"], key);
    assert!(lab.yw(&["run", "resume", &key]).status.success());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
}

#[test]
fn a_waiting_run_keeps_its_slot_and_a_second_run_cannot_fall_back() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    write(&lab.bin, "ask-implement", "");
    let first = lab.item(51, "Ask before changing the refund");
    let other = lab.item(52, "Another task");
    let asked = lab.yw(&["run", &first]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let key = Lab::key(&asked);
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 0);
    let refused = lab.yw(&["run", &other]);
    assert!(!refused.status.success(), "{}", text(&refused.stdout));
    assert_eq!(lab.item_json(&other)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 1);
    assert!(!lab.root.path().join("api-runs").exists());
    let stop = lab.yw(&["run", "stop", &key]);
    assert!(stop.status.success(), "{}", text(&stop.stderr));
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
    assert!(slot.join(".git").is_file());
    assert_eq!(lab.item_json(&first)["claim"], Value::Null);
}

#[test]
fn an_interrupted_run_reuses_its_tree_without_resetting_it() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    settings(&lab, "worktree = 'standalone'");
    write(&lab.bin, "crash-implement", "");
    let item = lab.item(53, "Skip refunds of zero");
    let ended = lab.yw(&["run", &item]);
    let key = Lab::key(&ended);
    assert!(!ended.status.success());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 0);
    let status = json(&lab.yw(&["run", "status", "--json"]));
    let abandoned = status[0]["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["stage"] == "implementing")
        .unwrap();
    assert_eq!(abandoned["result"], "interrupted");
    assert_eq!(abandoned["duration_ms"], Value::Null);
    assert_eq!(abandoned["tokens"], Value::Null);
    assert_eq!(abandoned["cost_micros"], Value::Null);
    write(&slot, "kept", "interrupted work");
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(lab.creates(), 1, "{}", text(&resumed.stdout));
    assert_eq!(
        fs::read_to_string(slot.join("kept")).unwrap(),
        "interrupted work"
    );
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
}

#[test]
fn answering_a_pooled_question_continues_in_the_same_tree_after_a_fresh_start_too() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    write(&lab.bin, "ask-implement", "");
    let item = lab.item(54, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let cleared = lab.yw(&["doctor", "--reset-state", "--yes"]);
    assert!(cleared.status.success(), "{}", text(&cleared.stderr));
    let answered = lab.yw(&["run", "answer", &key, "No fee: skip it."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert_eq!(lab.creates(), 1, "{}", text(&answered.stdout));
    assert!(slot.join("refund.rs").is_file());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
}

#[test]
fn a_server_without_run_capabilities_cannot_take_a_prepared_slot() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    write(&slot, "keep-until-a-real-take", "keep me");
    let item = lab.item(57, "Require the run capability");
    let id = lab.item_json(&item)["item"]["id"].as_u64().unwrap();
    lab.server.omit_route_once("GET", "/v1/runs/capabilities");
    let out = lab.yw(&["run", "--json", &item]);
    assert!(!out.status.success());
    assert!(
        text(&out.stdout).contains("run_pool_unsupported"),
        "{}",
        text(&out.stdout)
    );
    assert_eq!(lab.server.requests_to("/v1/runs/capabilities"), 1);
    assert_eq!(lab.server.requests_to("/v1/worktrees/take"), 0);
    assert_eq!(
        lab.server
            .requests_to(&format!("/v1/items/{id}/claim-for-run")),
        0
    );
    assert_eq!(
        fs::read_to_string(slot.join("keep-until-a-real-take")).unwrap(),
        "keep me"
    );
}

#[test]
fn stopping_a_parked_run_lifts_its_question_after_the_holder_session_ends() {
    use yw_client::server_url::ServerUrl;
    use yw_client::token::Token;
    use yw_client::{Client, ClientOptions};
    use yw_domain::ids::SessionId;

    let lab = lab(true);
    let slot = prepared_slot(&lab);
    write(&lab.bin, "ask-implement", "");
    let item = lab.item(58, "Let the operator stop a parked run");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let waiting = lab.item_json(&item);
    assert_eq!(waiting["context"]["holds"].as_array().unwrap().len(), 1);
    lab.server.refuse_once("GET", "/v1/worktrees");
    let unreachable = lab.yw(&["run", "stop", &key]);
    assert!(!unreachable.status.success());
    let pending = lab.item_json(&item);
    assert_eq!(pending["context"]["holds"], waiting["context"]["holds"]);
    assert_eq!(pending["claim"], waiting["claim"]);
    let session = SessionId(waiting["claim"]["session_id"].as_u64().unwrap());
    let client = Client::new(
        ServerUrl::parse(&lab.server.url()).unwrap(),
        Token::parse(&lab.alice.token).unwrap(),
        ClientOptions::default(),
    )
    .unwrap();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(client.end_session(session))
        .unwrap();
    write(&slot, "unowned-file", "do not rescue or reset this");

    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    let after = lab.item_json(&item);
    assert_eq!(after["context"]["holds"], serde_json::json!([]));
    assert_eq!(after["claim"], Value::Null);
    assert_eq!(
        fs::read_to_string(slot.join("unowned-file")).unwrap(),
        "do not rescue or reset this"
    );
}

#[test]
fn resuming_an_acquisition_from_another_checkout_leaves_its_pool_untouched() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    let item = lab.item(59, "Resume pool acquisition");
    lab.server.refuse_once("GET", "/v1/worktrees");
    let original = lab.yw(&["run", &item]);
    let key = Lab::key(&original);
    assert!(!original.status.success());
    assert_eq!(lab.server.requests_to("/v1/worktrees/take"), 0);

    let other = lab.root.path().join("web");
    git(
        lab.root.path(),
        &[
            "clone",
            lab.remote().to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    git(
        &other,
        &["remote", "set-url", "origin", "git@github.com:acme/web.git"],
    );
    write(
        &other,
        ".yw.toml",
        &format!(
            "server = {:?}\nproject = 'acme'\nrepo = 'web'\n",
            lab.server.url()
        ),
    );
    write(
        &other,
        ".git/yw/worktrees.toml",
        "[worktrees]\ncount = 1\nprepare = 'true'\nreset = 'true'\nbase = 'main'\n",
    );
    let other_slot = lab.root.path().join("web-worktrees/worktree1");
    git(
        &other,
        &[
            "worktree",
            "add",
            "--detach",
            other_slot.to_str().unwrap(),
            "HEAD",
        ],
    );
    write_marker(
        &GitDirs::at(&other_slot).unwrap(),
        &PoolWorktree {
            checkout: other.clone(),
            name: WorktreeName::parse("worktree1").unwrap(),
        },
    )
    .unwrap();
    let resumed = lab
        .process(&["run", "resume", &key])
        .current_dir(&other)
        .output()
        .unwrap();
    assert!(!resumed.status.success(), "{}", text(&resumed.stdout));
    assert_eq!(lab.server.requests_to("/v1/worktrees/take"), 0);
    assert!(slot.join(".git").exists());
    assert_eq!(git(&other_slot, &["branch", "--show-current"]).trim(), "");

    let original = lab.yw(&["run", "resume", &key]);
    assert!(original.status.success(), "{}", text(&original.stderr));
    assert_eq!(lab.server.requests_to("/v1/worktrees/take"), 1);
    assert_eq!(lab.creates(), 1);
}

#[test]
fn two_runs_by_one_member_can_work_and_stop_independently() {
    let lab = lab(true);
    let pool = lab.root.path().join("api-worktrees");
    super::managed_guest::prepare(&lab, &pool);
    let first = lab.item(55, "Skip refunds of zero");
    let second = lab.item(56, "Ask about the fee");
    write(&lab.bin, "hang-implement", "");
    let mut running = lab
        .process(&["run", &first])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    let mut reader = BufReader::new(running.stdout.take().unwrap());
    reader.read_line(&mut line).unwrap();
    let key = Lab::key_in(&line);
    let waited = Instant::now();
    while !lab.bin.join("agent").exists() && waited.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
    }
    fs::remove_file(lab.bin.join("hang-implement")).unwrap();
    write(&lab.bin, "ask-implement", "");
    let asked = lab.yw(&["run", &second]);
    let other = Lab::key(&asked);
    let branches = ["worktree1", "worktree2"].map(|slot| {
        git(&pool.join(slot), &["branch", "--show-current"])
            .trim()
            .to_owned()
    });
    let owner = lab.item_json(&first)["claim"].clone();
    let sibling = lab.item_json(&second)["claim"].clone();
    let stopped = lab.yw(&["run", "stop", &key]);
    running.wait().unwrap();
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let log = json(&lab.yw(&["run", "log", &key, "--json"]));
    assert!(
        log["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| { event.as_str().unwrap().ends_with("stop_signal SIGTERM") }),
        "{log}"
    );
    assert_eq!(owner["run"], key);
    assert_eq!(sibling["run"], other);
    assert_ne!(owner["session_id"], sibling["session_id"]);
    assert_ne!(branches[0], branches[1]);
    assert!(branches.contains(&lab.branch(&first)));
    assert!(branches.contains(&lab.branch(&second)));
    assert_eq!(lab.item_json(&first)["claim"], Value::Null);
    assert_eq!(lab.item_json(&second)["claim"]["run"], other);
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
    assert!(lab.yw(&["run", "stop", &other]).status.success());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 2);
}
