use std::fs;
use std::process::Stdio;
use std::time::{Duration, Instant};

use super::{Lab, git, lab, report_merge, text, tree, write};

#[path = "publication_recovery.rs"]
mod recovery;

fn settings(lab: &Lab, options: &str) {
    let path = lab.api.join(".git/yw/run.toml");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, original.replacen("[[run.checks]]", options, 1)).unwrap();
}

/// Has the implementer say from now on why it makes the change and what it brings.
pub(super) fn tells_a_story(lab: &Lab) {
    let path = lab.bin.join("claude");
    let script = fs::read_to_string(&path).unwrap();
    let summary = "\"summary\":\"Skipped refunds of zero.\"";
    assert!(script.contains(summary));
    let story = "\"why\":\"They cost a fee.\",\"changes\":[\"Refunds of zero are free.\",\"The fee is shown.\"]";
    fs::write(
        path,
        script.replacen(summary, &format!("{story},{summary}"), 1),
    )
    .unwrap();
}

/// Has the implementer say `new` from now on where it says `old`.
pub(super) fn says_instead(lab: &Lab, old: &str, new: &str) {
    let path = lab.bin.join("claude");
    let script = fs::read_to_string(&path).unwrap();
    assert!(script.contains(old));
    fs::write(path, script.replacen(old, new, 1)).unwrap();
}

/// How a pull request begins that tells the story of [`tells_a_story`], up to its folded end.
pub(super) const STORY: &str = "## Why\n\nThey cost a fee.\n\n\
    ## What changed\n\n- Refunds of zero are free.\n- The fee is shown.\n\n\
    ## Checked\n\n- tests\n\n<details>\n<summary>";

#[test]
fn related_claims_receive_the_same_pull_with_refs_and_checked_evidence() {
    let lab = lab(true);
    settings(&lab, "refs = true\n[[run.checks]]");
    tells_a_story(&lab);
    let primary = lab.item(31, "Fixes #98 secret-fixture-title");
    let related = lab.item(32, "Follow-up");
    let claimed = lab.yw(&["claim", &related]);
    assert!(claimed.status.success(), "{}", text(&claimed.stderr));
    let reviewed = lab.yw(&["claim", "review", &related, "--pr", "acme/api#9", "--more"]);
    assert!(reviewed.status.success(), "{}", text(&reviewed.stderr));
    let ran = lab.yw(&[
        "run",
        &primary,
        "--related",
        &related,
        "--related",
        &related,
    ]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(text(&ran.stdout).contains("waits for you on"));
    let branch = git(
        &lab.remote(),
        &["for-each-ref", "--format=%(refname)", "refs/heads/alice"],
    );
    assert!(!branch.contains("secret-fixture"));
    let message = git(&lab.remote(), &["log", "-1", "--format=%B", branch.trim()]);
    assert_eq!(
        message.lines().filter(|line| *line == "Refs #31").count(),
        1
    );
    assert_eq!(
        message.lines().filter(|line| *line == "Refs #32").count(),
        1
    );
    assert!(!message.contains("secret-fixture"));
    let head = git(&lab.remote(), &["rev-parse", branch.trim()]);
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.contains(head.trim()), "{body}");
    assert!(body.contains("- #31") && body.contains("- #32"), "{body}");
    assert!(!body.contains("A refund of exactly zero only."), "{body}");
    assert!(!body.contains("They cost a fee."), "{body}");
    for item in [&primary, &related] {
        assert_eq!(
            lab.item_json(item)["claim"]["review"]["prs"][0],
            "acme/api#7"
        );
    }
    let related_state = lab.item_json(&related);
    assert_eq!(related_state["claim"]["review"]["more"], true);
    let key = Lab::key(&ran);
    let path = lab.journal(&key);
    let mut record: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let story = &record["publication"]["target"]["story"];
    assert_eq!(
        story["why"], "They cost a fee.",
        "its owner reads it all the same"
    );
    let acknowledged = record["acknowledged"].as_array_mut().unwrap();
    acknowledged.retain(|item| *item != related_state["item"]["id"]);
    fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
    let recovered = lab.yw(&["run", "resume", &key]);
    assert!(recovered.status.success(), "{}", text(&recovered.stderr));
    assert_eq!(lab.item_json(&related)["claim"], related_state["claim"]);
    let again = lab.yw(&["run", "resume", &key]);
    assert!(text(&again.stdout).contains("nothing to go on with"));
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 1, 1)
    );
}

#[test]
fn a_closed_pull_rediscovered_after_crash_is_handed_off_without_a_label_or_agents() {
    let lab = lab(true);
    settings(&lab, "[run.labels]\npr = \"factory\"\n[[run.checks]]");
    let item = lab.item(33, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-create"), "").unwrap();
    let ended = lab.yw(&["run", &item]);
    assert!(!ended.status.success());
    let key = Lab::key(&ended);
    assert!(tree(&lab, &key).exists());
    assert_eq!(lab.creates(), 1);
    fs::write(lab.bin.join("state"), "CLOSED").unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(
        lab.item_json(&item)["claim"]["review"]["prs"][0],
        "acme/api#7"
    );
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    assert!(calls.contains("state=all"), "{calls}");
    assert!(!calls.contains("/labels"), "{calls}");
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 1, 1)
    );
}

#[test]
fn a_confirmed_create_hands_off_despite_a_label_failure_and_resume_retries_only_the_label() {
    let lab = lab(true);
    settings(&lab, "[run.labels]\npr = \"factory\"\n[[run.checks]]");
    let item = lab.item(34, "Skip refunds of zero");
    fs::write(lab.bin.join("missing-label"), "").unwrap();
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    assert_eq!(
        lab.item_json(&item)["claim"]["review"]["prs"][0],
        "acme/api#7"
    );
    assert!(!lab.bin.join("labels-added").exists());
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    assert!(
        calls.contains("GET repos/acme/api/labels/factory"),
        "{calls}"
    );
    assert!(
        !calls.contains("POST repos/acme/api/issues/7/labels"),
        "{calls}"
    );
    fs::remove_file(lab.bin.join("missing-label")).unwrap();
    fs::write(lab.bin.join("refuse-label"), "").unwrap();
    let refused = lab.yw(&["run", "resume", &key]);
    assert!(refused.status.success(), "{}", text(&refused.stderr));
    assert!(
        text(&refused.stdout).contains("403"),
        "{}",
        text(&refused.stdout)
    );
    fs::remove_file(lab.bin.join("refuse-label")).unwrap();
    for _ in 0..2 {
        let resumed = lab.yw(&["run", "resume", &key]);
        assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    }
    let added = fs::read_to_string(lab.bin.join("labels-added")).unwrap();
    assert_eq!(added, "factory\n");
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|line| *line == "POST repos/acme/api/issues/7/labels")
            .count(),
        2
    );
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 1, 1)
    );
}

#[test]
fn an_uncertain_create_with_no_visible_pull_is_never_retried_automatically() {
    let lab = lab(true);
    let item = lab.item(35, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-before-create-reply"), "").unwrap();
    let ran = lab.yw(&["run", &item]);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    let key = Lab::key(&ran);
    for _ in 0..2 {
        let resumed = lab.yw(&["run", "resume", &key]);
        assert!(
            text(&resumed.stdout).contains("publication pending"),
            "{}",
            text(&resumed.stdout)
        );
    }
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|line| *line == "POST repos/acme/api/pulls")
            .count(),
        1
    );
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (0, 1, 1)
    );
}

#[test]
fn a_failed_create_checkpoint_stops_the_post_and_resume_reuses_the_push() {
    let lab = lab(true);
    let item = lab.item(36, "Skip refunds of zero");
    fs::write(lab.bin.join("block-create-checkpoint"), "").unwrap();
    let ran = lab.yw(&["run", &item]);
    let key = Lab::key(&ran);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    assert!(
        text(&ran.stderr).contains("cannot be written down"),
        "{}",
        text(&ran.stderr)
    );
    assert_eq!(lab.creates(), 0);
    let branch = lab.branch(&item);
    let before = git(&lab.remote(), &["rev-parse", &branch]);
    let journal = fs::read_to_string(lab.bin.join("blocked-journal")).unwrap();
    fs::remove_dir(&journal).unwrap();
    fs::rename(format!("{journal}.saved"), &journal).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(git(&lab.remote(), &["rev-parse", &branch]), before);
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 1, 1)
    );
}

#[test]
fn only_one_process_settles_a_run_and_the_others_do_not_wait_for_it() {
    for settles in ["status", "bring-in-base"] {
        let lab = lab(true);
        let item = lab.item(37, "Skip refunds of zero");
        let ran = lab.yw(&["run", &item]);
        let key = Lab::key(&ran);
        assert!(text(&ran.stdout).contains("waits for you on"));
        fs::write(lab.bin.join("state"), "MERGED").unwrap();
        report_merge(&lab);
        let pause = lab.bin.join("pause-pr-read");
        fs::write(&pause, "").unwrap();
        let start = |args: &[&str]| lab.process(args).stdout(Stdio::piped()).spawn().unwrap();
        let first = match settles {
            "status" => start(&["run", "status"]),
            _ => start(&["run", "bring-in-base", &key]),
        };
        let reading = lab.bin.join("reading-pr");
        let until = Instant::now() + Duration::from_secs(8);
        while !reading.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let reading = reading.exists();
        let report = lab.journal(&key).with_file_name("report.json");
        let written = || -> serde_json::Value {
            serde_json::from_slice(&fs::read(&report).unwrap()).unwrap()
        };
        let mut unsent = written();
        unsent["fate"] = "unheard".into();
        fs::write(&report, unsent.to_string()).unwrap();
        let mut second = start(&["run", "status"]);
        let mut closing = start(&["run", "tree", &key, "--close", "--once-over"]);
        let mut ended =
            || second.try_wait().unwrap().is_some() && closing.try_wait().unwrap().is_some();
        let until = Instant::now() + Duration::from_secs(8);
        while !ended() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let ended_meanwhile = ended();
        let meanwhile = written()["fate"].clone();
        fs::remove_file(pause).unwrap();
        let first = first.wait_with_output().unwrap();
        let second = second.wait_with_output().unwrap();
        assert!(reading && ended_meanwhile, "waited for {settles}");
        assert!(closing.wait().unwrap().success());
        assert_eq!(
            [meanwhile, written()["fate"].clone()],
            ["unheard", "taken"],
            "what the server has yet to hear is left to the process at the run"
        );
        assert!(
            text(&second.stdout).contains("waits for you on"),
            "{}",
            text(&second.stdout)
        );
        assert!(
            text(&first.stdout).contains("merged"),
            "{}",
            text(&first.stdout)
        );
        assert_eq!(lab.item_json(&item)["item"]["status"], "done");
    }
}

/// A process that only tells the server of a run holds it for a moment, and says so to nobody.
#[test]
fn a_merge_that_was_seen_is_settled_once_a_short_hold_of_the_run_is_over() {
    for looks in ["status", "close"] {
        let lab = lab(true);
        let item = lab.item(37, "Skip refunds of zero");
        let key = Lab::key(&lab.yw(&["run", &item]));
        fs::write(lab.bin.join("state"), "MERGED").unwrap();
        report_merge(&lab);
        let pause = lab.bin.join("pause-pr-read");
        fs::write(&pause, "").unwrap();
        let closes = ["run", "tree", key.as_str(), "--close", "--once-over"];
        let mut looking = lab
            .process(if looks == "status" {
                &["run", "status"]
            } else {
                &closes
            })
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let reading = lab.bin.join("reading-pr");
        let until = Instant::now() + Duration::from_secs(8);
        while !reading.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let hold = fs::File::open(lab.journal(&key).with_file_name("driver")).unwrap();
        hold.try_lock().unwrap();
        fs::remove_file(pause).unwrap();
        let until = Instant::now() + Duration::from_secs(1);
        while looking.try_wait().unwrap().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        hold.unlock().unwrap();
        assert!(looking.wait().unwrap().success());
        let settled = fs::read_to_string(lab.journal(&key)).unwrap();
        let settled: serde_json::Value = serde_json::from_str(&settled).unwrap();
        let state = &settled["progress"]["run"]["state"];
        assert!(state.get("merged").is_some(), "{looks}: {state}");
    }
}

#[test]
fn a_merge_settles_claims_while_the_optional_label_waits_then_resume_adds_it() {
    let lab = lab(true);
    settings(&lab, "[run.labels]\npr = \"factory\"\n[[run.checks]]");
    let item = lab.item(38, "Skip refunds of zero");
    fs::write(lab.bin.join("missing-label"), "").unwrap();
    let ran = lab.yw(&["run", &item]);
    let key = Lab::key(&ran);
    assert!(text(&ran.stdout).contains("waits for you on"));
    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    report_merge(&lab);
    let status = lab.yw(&["run", "status"]);
    assert!(
        text(&status.stdout).contains("merged as"),
        "{}",
        text(&status.stdout)
    );
    assert_eq!(lab.item_json(&item)["item"]["status"], "done");
    assert!(!lab.bin.join("labels-added").exists());
    fs::remove_file(lab.bin.join("missing-label")).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(
        fs::read_to_string(lab.bin.join("labels-added")).unwrap(),
        "factory\n"
    );
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 1, 1)
    );
}

#[test]
fn a_pull_request_opens_as_a_draft_whose_text_the_agent_writes_by_the_repositorys_template() {
    let lab = lab(true);
    settings(
        &lab,
        "describe = true\n[run.pull_request]\ndraft = true\ntemplate = true\n[[run.checks]]",
    );
    let template = ".github/pull_request_template.md";
    write(&lab.api, template, "## Why\n\n## How to check\n");
    let remote = lab.remote();
    for args in [
        &["add", template][..],
        &["commit", "-q", "-m", "template"],
        &["push", "-q", remote.to_str().unwrap(), "main"],
    ] {
        git(&lab.api, args);
    }
    tells_a_story(&lab);
    let item = lab.item(212, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let prompt = fs::read_to_string(lab.bin.join("implement-prompt-1")).unwrap();
    assert!(prompt.contains("## How to check"), "{prompt}");
    let opened = fs::read_to_string(lab.bin.join("opened")).unwrap();
    assert_eq!(opened, "main true");
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(
        body.starts_with("Skipped refunds of zero.\n\n## Choices the item left open"),
        "{body}"
    );
    assert!(!body.contains("They cost a fee."), "{body}");
}

#[test]
fn a_run_follows_the_template_and_the_prefix_its_person_kept_when_it_began() {
    let lab = lab(true);
    let own = lab.api.join(".git/yw/pull_request.md");
    settings(
        &lab,
        &format!(
            "describe = true\nbranch_prefix = \"agents\"\n[run.pull_request]\ntemplate = \"own\"\n\
             [[run.prepare]]\nname = \"another template\"\ncommand = \"echo '## Later' > '{}'\"\n\
             [[run.checks]]",
            own.display()
        ),
    );
    let preflight = text(&lab.yw(&["run", "preflight"]).stdout);
    assert!(
        preflight.contains("Run settings blocked (no_pull_request_template)"),
        "{preflight}"
    );
    fs::write(&own, "## Why\n\n## How to check\n").unwrap();
    let item = lab.item(214, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(fs::read_to_string(own).unwrap(), "## Later\n");
    let prompt = fs::read_to_string(lab.bin.join("implement-prompt-1")).unwrap();
    for told in [
        "The person who runs this work has a template",
        "## How to check",
    ] {
        assert!(prompt.contains(told), "{told}: {prompt}");
    }
    assert!(!prompt.contains("## Later"), "{prompt}");
    let branch = lab.branch(&item).replace("alice/", "agents/");
    let pushed = git(&lab.remote(), &["branch", "--list", &branch]);
    assert!(pushed.contains(&branch), "{pushed}");
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.starts_with("Skipped refunds of zero."), "{body}");
}

#[test]
fn a_pull_request_of_a_repository_without_a_template_begins_with_the_story_of_the_change() {
    let lab = lab(true);
    settings(
        &lab,
        "describe = true\n[run.pull_request]\ntemplate = true\n[[run.checks]]",
    );
    tells_a_story(&lab);
    says_instead(
        &lab,
        "\"summary\":\"Skipped refunds of zero.",
        r#""title":"修复'"$HOME"'/refund.rs","summary":"Skipped '"$HOME"'/zero."#,
    );
    let item = lab.item(213, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let title = fs::read_to_string(lab.bin.join("title")).unwrap();
    assert_eq!(title, "Skip refunds of zero");
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.starts_with(STORY), "{body}");
    assert!(
        body.ends_with("\n\nSkipped zero.\n\n</details>\n"),
        "{body}"
    );
    assert_eq!(body.matches("<details>").count(), 1, "{body}");
}
