//! The forge's checks on a run's open pull request.

use std::fs;
use std::path::Path;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use yw_domain::run::RunState;
use yw_domain::run::step::{RunStepBody, StepText};
use yw_domain::run::words::WordPictures;

use super::diagnostics::prepared_slot;
use super::publication::{STORY, says_instead, tells_a_story};
use super::run_reports::kept;
use super::{Lab, git, lab, report_merge, text, tree};

#[path = "gone_back.rs"]
pub(super) mod gone_back;
#[path = "looked_over.rs"]
mod looked_over;
#[path = "told_again.rs"]
pub(super) mod told_again;
#[path = "went_apart.rs"]
pub(super) mod went_apart;
#[path = "word_pictures.rs"]
mod word_pictures;

/// The lab with `[run.ci]` as `options` say, asking the forge every second.
pub(super) fn watched(run: &str, options: &str) -> Lab {
    let lab = lab(true);
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    let ci = format!(
        "{run}\n[run.ci]\nevery = \"1s\"\ncomment = \"/deploy {{commit}}\"\n{options}\n[[run.checks]]"
    );
    fs::write(&path, settings.replacen("[[run.checks]]", &ci, 1)).unwrap();
    lab
}

fn said(lab: &Lab) -> Vec<String> {
    fs::read_to_string(lab.bin.join("comments"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// How often the forge was asked to run the refused job again.
fn asked_to_run_again(lab: &Lab) -> usize {
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    calls.matches("/rerun-failed-jobs").count()
}

fn published(lab: &Lab, item: &str) -> String {
    git(&lab.remote(), &["rev-parse", &lab.branch(item)])
        .trim()
        .to_owned()
}

/// A run of `item` in a process of its own, once it waits for the check on its pull request.
pub(super) fn waiting(lab: &Lab, item: &str) -> Child {
    fs::write(lab.bin.join("ci-slow"), "").unwrap();
    let run = lab
        .process(&["run", item])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_until_asked(lab);
    run
}

/// The key of the one run there is.
pub(super) fn key_of_the_run(lab: &Lab) -> String {
    let status = text(&lab.yw(&["run", "status"]).stdout);
    status.split_whitespace().next().unwrap().to_owned()
}

/// Waits until the run looks at a check that still runs.
#[track_caller]
fn wait_until_asked(lab: &Lab) {
    wait_until_there(&lab.bin.join("ci-asked"));
    fs::remove_file(lab.bin.join("ci-asked")).unwrap();
}

#[track_caller]
fn wait_until_there(file: &Path) {
    let started = Instant::now();
    while !file.exists() {
        assert!(started.elapsed() < Duration::from_secs(60), "never asked");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn work_the_forges_checks_refuse_is_fixed_on_the_same_pull_request_and_then_approved_once() {
    let lab = watched("", "required = [\"tests\"]");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); receipt() }\n",
    )
    .unwrap();
    let item = lab.item(51, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(out.contains("waits for you on acme/api#7"), "{out}");
    assert!(out.contains("the comment was posted"), "{out}");
    let told = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
    assert!(told.contains("the refund leaves no receipt"), "{told}");
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 2, 2),
        "the fix is checked and reviewed as the first work was"
    );
    let head = published(&lab, &item);
    assert_eq!(said(&lab), [format!("/deploy {head}")]);
    assert!(git(&lab.remote(), &["show", &format!("{head}:refund.rs")]).contains("receipt"));
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.contains(&format!("Checked commit `{head}`")), "{body}");
    let key = Lab::key(&ran);
    assert!(!tree(&lab, &key).exists());

    let again = lab.yw(&["run", "resume", &key]);
    assert!(text(&again.stdout).contains("nothing to go on with"));
    assert_eq!(said(&lab).len(), 1);
}

#[test]
fn a_refusal_that_a_second_run_of_the_job_takes_back_never_reaches_the_agent() {
    for is_answered in [true, false] {
        let lab = watched("", "reruns = 1");
        fs::write(lab.bin.join("ci-flaky"), "failure").unwrap();
        if !is_answered {
            fs::write(lab.bin.join("rerun-unanswered"), "").unwrap();
        }
        let item = lab.item(52, "Skip refunds of zero");
        let ran = lab.yw(&["run", &item]);
        assert!(ran.status.success(), "{}", text(&ran.stderr));
        assert_eq!(lab.calls("implement"), 1, "answered: {is_answered}");
        assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
    }
}

/// The forge may have started the job again all the same, so its old answer counts only once nothing shows that.
#[test]
fn a_refusal_stands_once_it_is_plain_that_the_job_does_not_run_again() {
    let lab = watched("", "reruns = 1\nperson = [\"tests\"]");
    fs::write(lab.bin.join("ci-flaky"), "failure").unwrap();
    fs::write(lab.bin.join("rerun-lost"), "").unwrap();
    let item = lab.item(54, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(out.contains("its checks refuse the commit"), "{out}");
    assert_eq!(asked_to_run_again(&lab), 1);
}

#[test]
fn a_run_cut_off_as_it_had_a_job_run_again_finds_out_whether_it_does_and_does_not_ask_twice() {
    for (is_lost, ends) in [
        (false, "the comment was posted"),
        (true, "its checks refuse the commit"),
    ] {
        let lab = watched("", "reruns = 1\ntimeout = \"30s\"\nperson = [\"tests\"]");
        fs::write(lab.bin.join("crash-rerun"), "").unwrap();
        fs::write(lab.bin.join("ci-flaky"), "failure").unwrap();
        if is_lost {
            fs::write(lab.bin.join("rerun-lost"), "").unwrap();
        }
        let item = lab.item(55, "Skip refunds of zero");
        let cut_off = lab.yw(&["run", &item]);
        assert!(!cut_off.status.success(), "{}", text(&cut_off.stdout));
        let resumed = lab.yw(&["run", "resume", &key_of_the_run(&lab)]);
        let out = text(&resumed.stdout);
        assert!(out.contains(ends), "lost: {is_lost}: {out}");
        assert_eq!(asked_to_run_again(&lab), 1);
    }
}

#[test]
fn a_check_the_machine_cut_off_runs_again_while_the_project_allows_it() {
    for (options, again) in [("reruns = 1", true), ("reruns = 0", false)] {
        let lab = watched("", options);
        fs::write(lab.bin.join("ci-flaky"), "cancelled").unwrap();
        let item = lab.item(53, "Skip refunds of zero");
        let ran = lab.yw(&["run", &item]);
        let out = text(&ran.stdout);
        assert_eq!(lab.calls("implement"), 1, "{options}: {out}");
        if again {
            assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
        } else {
            assert!(out.contains("a check on it was cancelled"), "{out}");
            assert_eq!(said(&lab), [""; 0]);
        }
    }
}

#[test]
fn a_pull_request_refused_with_no_round_left_stays_open_for_the_person_without_a_comment() {
    let lab = watched("rounds = 0", "");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    let item = lab.item(53, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(
        out.contains("waits for you on acme/api#7: its checks refuse the commit"),
        "{out}"
    );
    assert!(out.contains("fix rounds were spent"), "{out}");
    assert_eq!(said(&lab), [""; 0]);
    assert_eq!(
        lab.item_json(&item)["claim"]["review"]["prs"][0],
        "acme/api#7"
    );
    let key = Lab::key(&ran);
    assert!(!tree(&lab, &key).exists());

    // The person mends the environment the check runs in, and lets the run look again.
    fs::remove_file(lab.bin.join("ci-wants")).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_refusal_the_agent_cannot_answer_is_not_sent_round_again() {
    let lab = watched("", "");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    fs::write(lab.bin.join("replies-2"), "Receipts are made elsewhere.").unwrap();
    let item = lab.item(59, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(
        out.contains("waits for you on acme/api#7") && out.contains("found nothing to change"),
        "{out}"
    );
    assert_eq!((lab.calls("implement"), lab.calls("review")), (2, 1));
    assert_eq!(said(&lab), [""; 0]);
    let why = "Its agent answered: Receipts are made elsewhere.";
    assert!(out.contains(why), "{out}");
    let steps = lab.server.run_steps(&lab.alice, &Lab::key(&ran)).unwrap();
    let reply = RunStepBody::Said {
        text: StepText::of("Receipts are made elsewhere."),
        review: None,
    };
    assert_eq!(steps.iter().filter(|step| step.body == reply).count(), 1);
}

#[test]
fn a_check_that_is_a_persons_to_settle_never_reaches_the_agent() {
    let lab = watched("", "person = [\"tests\"]");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    let item = lab.item(60, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(out.contains("its checks refuse the commit"), "{out}");
    assert_eq!(lab.calls("implement"), 1);

    fs::remove_file(lab.bin.join("ci-wants")).unwrap();
    lab.yw(&["run", "resume", &Lab::key(&ran)]);
    assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
}

#[test]
fn a_run_left_to_the_person_waits_on_by_the_settings_as_they_are_now() {
    let lab = watched("", "person = [\"tests\"]");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    let item = lab.item(75, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    fs::remove_file(lab.bin.join("ci-wants")).unwrap();
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    fs::write(&path, settings.replace("/deploy {commit}", "/ship it")).unwrap();
    let refused = lab.yw(&["run", "resume", &Lab::key(&ran)]);
    assert!(!refused.status.success(), "{}", text(&refused.stdout));
    assert_eq!(said(&lab), [""; 0]);

    fs::write(
        &path,
        settings.replace("/deploy {commit}", "/ship {commit}"),
    )
    .unwrap();
    let resumed = lab.yw(&["run", "resume", &Lab::key(&ran)]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(said(&lab), [format!("/ship {}", published(&lab, &item))]);
}

#[test]
fn a_run_cut_off_in_its_wait_is_left_to_the_person_once_the_project_waits_no_more() {
    let lab = watched("", "");
    let item = lab.item(78, "Skip refunds of zero");
    let mut run = waiting(&lab, &item);
    run.kill().unwrap();
    run.wait().unwrap();
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    let ci = settings.find("[run.ci]").unwrap()..settings.find("[[run.checks]]").unwrap();
    fs::write(&path, settings.replacen(&settings[ci], "", 1)).unwrap();
    let state = |lab: &Lab| {
        let status = lab.yw(&["--json", "run", "status"]);
        let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
        (status[0]["state"].clone(), status[0]["run"].clone())
    };
    let (before, key) = state(&lab);
    assert_eq!(before, "waiting_for_ci");
    let resumed = lab.yw(&["run", "resume", key.as_str().unwrap()]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(state(&lab).0, "waiting_for_person");
    assert_eq!(said(&lab), [""; 0]);
}

#[test]
fn a_fix_that_fails_leaves_the_pull_request_as_it_was_published() {
    let lab = watched("rounds = 1", "");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    fs::write(lab.bin.join("writes-2"), "fn refund() { receipt() }\n").unwrap();
    let item = lab.item(54, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(out.contains("waits for you on acme/api#7"), "{out}");
    let head = published(&lab, &item);
    assert!(!git(&lab.remote(), &["show", &format!("{head}:refund.rs")]).contains("receipt"));
    let kept = git(
        &lab.api,
        &["show", &format!("{}:refund.rs", lab.branch(&item))],
    );
    assert!(
        kept.contains("receipt"),
        "the unpublished fix is kept: {kept}"
    );
    assert_eq!(said(&lab), [""; 0]);
}

#[test]
fn a_refused_comment_is_retried_alone() {
    let lab = watched("", "");
    fs::write(lab.bin.join("refuse-comment"), "").unwrap();
    let item = lab.item(55, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(
        out.contains("the comment is not posted, resume to post the comment"),
        "{out}"
    );
    fs::remove_file(lab.bin.join("refuse-comment")).unwrap();
    let resumed = lab.yw(&["run", "resume", &Lab::key(&ran)]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
    assert_eq!((lab.calls("implement"), lab.calls("review")), (1, 1));
    let log = lab.yw(&["run", "log", &Lab::key(&ran), "--json"]).stdout;
    let log: serde_json::Value = serde_json::from_slice(&log).unwrap();
    let events = log["events"].to_string();
    assert!(events.contains("the comment is not posted\""), "{events}");
    assert!(!events.contains("resume to"), "{events}");
}

#[test]
fn somebody_elses_commit_is_never_commented_and_its_merge_still_completes_the_item() {
    let lab = watched("", "");
    let item = lab.item(56, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let checked = published(&lab, &item);
    let branch = lab.branch(&item);
    let desk = lab.root.path().join("desk");
    git(
        lab.root.path(),
        &[
            "clone",
            "-q",
            "-b",
            &branch,
            lab.remote().to_str().unwrap(),
            "desk",
        ],
    );
    for args in [
        &["config", "user.name", "Bob"][..],
        &["config", "user.email", "bob@example.com"],
        &["config", "commit.gpgsign", "false"],
        &["commit", "-q", "--allow-empty", "-m", "By hand"],
        &["push", "-q", "origin", "HEAD"],
    ] {
        git(&desk, args);
    }
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let out = run.wait_with_output().unwrap();
    assert!(
        text(&out.stdout).contains("somebody pushed another commit"),
        "{}",
        text(&out.stdout)
    );
    assert_eq!(said(&lab), [""; 0]);
    assert_eq!(lab.calls("implement"), 1);

    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    report_merge(&lab);
    let settled = lab.yw(&["run", "status"]);
    assert!(
        text(&settled.stdout).contains("merged as acme/api#7"),
        "{}",
        text(&settled.stdout)
    );
    let done = lab.item_json(&item).to_string();
    let added = published(&lab, &item);
    assert_ne!(checked, added);
    assert!(
        done.contains(&format!("Commits added after it, up to {added}")),
        "{done}"
    );
}

#[test]
fn what_its_person_tells_a_run_while_the_check_runs_is_worked_on_in_the_same_pull_request() {
    let lab = watched("", "");
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); keep_button() }\n",
    )
    .unwrap();
    let item = lab.item(75, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let key = key_of_the_run(&lab);
    let told = lab.yw(&["run", "tell", &key, "Keep the old button."]);
    assert!(told.status.success(), "{}", text(&told.stderr));
    let started = Instant::now();
    while !lab.bin.join("implement-prompt-2").exists() {
        assert!(started.elapsed() < Duration::from_secs(60), "never heard");
        std::thread::sleep(Duration::from_millis(50));
    }
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let ran = run.wait_with_output().unwrap();
    assert!(ran.status.success(), "{}", text(&ran.stderr));

    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 2, 2)
    );
    let head = published(&lab, &item);
    assert!(git(&lab.remote(), &["show", &format!("{head}:refund.rs")]).contains("keep_button"));
    assert_eq!(said(&lab), [format!("/deploy {head}")]);
    for prompt in ["implement-prompt-2", "review-prompt-2"] {
        let prompt = fs::read_to_string(lab.bin.join(prompt)).unwrap();
        assert!(prompt.contains("Keep the old button."), "{prompt}");
    }
    let steps = lab.server.run_steps(&lab.alice, &key).unwrap();
    let words = RunStepBody::Told {
        text: StepText::of("Keep the old button."),
        pictures: WordPictures::default(),
        wish: None,
    };
    assert_eq!(steps.iter().filter(|step| step.body == words).count(), 1);
    let more = lab.yw(&["run", "tell", &key, "And the label."]);
    assert!(
        more.status.success(),
        "what was heard waits no longer: {}",
        text(&more.stderr)
    );
}

#[test]
fn a_run_stopped_while_the_check_runs_leaves_its_pull_request_to_the_person() {
    let lab = watched("", "");
    let item = lab.item(57, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let status = text(&lab.yw(&["run", "status"]).stdout);
    assert!(
        status.contains("waits for the checks on acme/api#7"),
        "{status}"
    );
    let key = status.split_whitespace().next().unwrap().to_owned();
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    let out = text(&run.wait_with_output().unwrap().stdout);
    assert!(out.contains("waits for you on acme/api#7"), "{out}");
    assert!(out.contains("its work was stopped"), "{out}");
    assert!(!tree(&lab, &key).exists());
    assert_eq!(said(&lab), [""; 0]);
}

#[test]
fn a_pool_worktree_is_held_until_the_check_has_accepted_the_fix() {
    let lab = watched("describe = true\nworktree = \"pool\"", "");
    let slot = prepared_slot(&lab);
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); receipt() }\n",
    )
    .unwrap();
    says_instead(
        &lab,
        "\"summary\":\"Skipped",
        "\"title\":\"Skip refunds of zero\",\"summary\":\"Skipped",
    );
    let item = lab.item(58, "Refunds of zero are charged");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let head = published(&lab, &item);
    assert_eq!(said(&lab), [format!("/deploy {head}")]);
    assert!(
        fs::read_to_string(slot.join("refund.rs"))
            .unwrap()
            .contains("receipt"),
        "the fix was made in the worktree the run had"
    );
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
    assert_eq!(
        fs::read_to_string(lab.bin.join("title")).unwrap(),
        "Skip refunds of zero"
    );
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.starts_with("Skipped refunds of zero."), "{body}");
    let aside = "The browser tests were not run here.";
    let reviewer = fs::read_to_string(lab.bin.join("review-prompt-2")).unwrap();
    assert_eq!(
        (body.contains(aside), reviewer.contains(aside)),
        (false, true),
        "what the agent says of its turn is the reviewer's to read, not the repository's"
    );
    let first = git(
        &lab.remote(),
        &["log", "--reverse", "--format=%s", &format!("main..{head}")],
    );
    assert!(first.starts_with("Skip refunds of zero\n"), "{first}");
}

#[test]
fn a_text_written_by_an_earlier_version_is_the_runs_to_change() {
    let lab = watched("describe = true", "");
    let item = lab.item(214, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let body = || fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body().starts_with("Skipped refunds of zero."), "{}", body());

    let key = Lab::key(&ran);
    let journal = lab.journal(&key);
    let written = fs::read(&journal).unwrap();
    let mut record: serde_json::Value = serde_json::from_slice(&written).unwrap();
    let progress = record["progress"].as_object_mut().unwrap();
    for unknown_then in ["why", "changes", "by_template"] {
        assert!(progress.remove(unknown_then).is_some(), "{unknown_then}");
    }
    let target = record["publication"]["target"].as_object().unwrap();
    assert!(!target.contains_key("story"), "{target:?}");
    assert!(target["account"].get("layout").is_none(), "{target:?}");
    fs::write(&journal, record.to_string()).unwrap();

    tells_a_story(&lab);
    tell_of_the_button(&lab, &key);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let body = body();
    assert!(body.starts_with(STORY), "{body}");
    let head = published(&lab, &item);
    assert!(body.contains(&format!("Checked commit `{head}`")), "{body}");
}

#[test]
fn the_server_keeps_the_story_of_the_work_that_the_pull_request_holds() {
    let lab = watched("describe = true", "");
    let agent = lab.bin.join("claude");
    let tells_none = fs::read(&agent).unwrap();
    tells_a_story(&lab);
    let item = lab.item(215, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let told = || {
        let story = kept(&lab, &item, &key).story?;
        Some((story.story.why()?.to_owned(), story.shared))
    };
    let first = Some(("They cost a fee.".to_owned(), true));
    assert_eq!(told(), first);

    says_instead(&lab, "They cost a fee.", "Nobody expects a fee.");
    let body = lab.bin.join("body");
    fs::write(&body, "Bob's own words.\n").unwrap();
    tell_of_the_button(&lab, &key);
    let hangs = lab.bin.join("hang-review");
    fs::write(&hangs, "").unwrap();
    let again = lab
        .process(&["run", "resume", &key])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !lab.bin.join("agent").exists()
        || kept(&lab, &item, &key).standing.state != RunState::Reviewing
    {
        assert!(started.elapsed() < Duration::from_secs(60), "no review");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(told(), first, "the new work is not published yet");
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    let out = text(&again.wait_with_output().unwrap().stdout);
    assert!(out.contains("its work was stopped"), "{out}");
    assert_eq!(told(), first, "the new work was not published");

    fs::remove_file(hangs).unwrap();
    fs::rename(lab.bin.join("writes-2"), lab.bin.join("writes-3")).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(told(), Some(("Nobody expects a fee.".to_owned(), true)));
    let body = fs::read_to_string(body).unwrap();
    assert_eq!(body, "Bob's own words.\n", "a person's text stays");

    fs::write(agent, tells_none).unwrap();
    let more = "fn refund() { skip_zero(); keep_button(); label() }\n";
    fs::write(lab.bin.join("writes-4"), more).unwrap();
    let before = published(&lab, &item);
    let said = lab.yw(&["run", "tell", &key, "And the label."]);
    assert!(said.status.success(), "{}", text(&said.stderr));
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_ne!(published(&lab, &item), before);
    assert_eq!(told(), None, "the old story is of other work");
}

/// The lab with `[run.ci]` whose check refuses the first work and accepts the second, and `command`
/// run before each push. `$round` in it is how often the implementer was called, and `$here` the
/// directory of the stand-in programs.
fn meddled(options: &str, command: &str) -> Lab {
    let lab = watched("", options);
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    let script = lab.bin.join("before-push");
    let here = lab.bin.display();
    fs::write(
        &script,
        format!("here='{here}'\nround=$(cat \"$here/implement-count\")\n{command}\n"),
    )
    .unwrap();
    let stage = format!(
        "{settings}[[run.before_push]]\nname = \"meddler\"\ncommand = \". '{}'\"\n",
        script.display()
    );
    fs::write(&path, stage).unwrap();
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); receipt() }\n",
    )
    .unwrap();
    lab
}

#[test]
fn a_refusal_read_after_the_worktree_was_given_back_is_left_to_the_person() {
    for run in ["", "worktree = \"pool\""] {
        let lab = watched(run, "timeout = \"1s\"");
        if !run.is_empty() {
            prepared_slot(&lab);
        }
        fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
        fs::write(lab.bin.join("ci-slow"), "").unwrap();
        let item = lab.item(61, "Skip refunds of zero");
        let ran = lab.yw(&["run", &item]);
        let out = text(&ran.stdout);
        assert!(out.contains("gave no answer in time"), "{run}: {out}");

        fs::remove_file(lab.bin.join("ci-slow")).unwrap();
        let resumed = lab.yw(&["run", "resume", &Lab::key(&ran)]);
        let out = text(&resumed.stdout);
        assert!(resumed.status.success(), "{run}: {}", text(&resumed.stderr));
        assert!(
            out.contains("waits for you on acme/api#7: its checks refuse the commit"),
            "{run}: {out}"
        );
        assert_eq!(lab.calls("implement"), 1, "{run}");

        fs::write(lab.bin.join("state"), "MERGED").unwrap();
        report_merge(&lab);
        let settled = text(&lab.yw(&["run", "status"]).stdout);
        assert!(settled.contains("merged as acme/api#7"), "{run}: {settled}");
    }
}

/// Runs are listed in the order of their keys, and the listing takes as long as the forge does.
#[test]
fn a_run_is_listed_as_it_stands_once_the_forge_has_answered_about_every_run() {
    let lab = watched("", "timeout = \"1s\"");
    fs::write(lab.bin.join("ci-slow"), "").unwrap();
    let mut keys =
        [(62, "Skip refunds of zero"), (63, "Name the receipt")].map(|(issue, title)| {
            let item = lab.item(issue, title);
            Lab::key(&lab.yw(&["run", &item]))
        });
    keys.sort();
    let taken = |key: &str| {
        let driver = lab.journal(key).with_file_name("driver");
        fs::write(&driver, std::process::id().to_string()).unwrap();
        let hold = fs::File::open(driver).unwrap();
        hold.try_lock().unwrap();
        hold
    };
    let let_go_meanwhile = taken(&keys[0]);
    let pause = lab.bin.join("pause-pr-read");
    fs::write(&pause, "").unwrap();
    let listing = lab
        .process(&["run", "status"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    wait_until_there(&lab.bin.join("reading-pr"));
    let mut ended: serde_json::Value =
        serde_json::from_slice(&fs::read(lab.journal(&keys[0])).unwrap()).unwrap();
    ended["ci"]["outcome"] = "refused".into();
    fs::write(lab.journal(&keys[0]), ended.to_string()).unwrap();
    drop(let_go_meanwhile);
    let taken_meanwhile = taken(&keys[1]);
    fs::remove_file(pause).unwrap();
    let listed = text(&listing.wait_with_output().unwrap().stdout);
    drop(taken_meanwhile);
    let line = |key: &str| listed.lines().find(|line| line.starts_with(key)).unwrap();
    let (ended, driven) = (line(&keys[0]), line(&keys[1]));
    assert!(ended.contains("its checks refuse the commit"), "{ended}");
    assert!(
        driven.contains("gave no answer in time  "),
        "advice: {driven}"
    );
}

#[test]
fn a_fix_never_replaces_what_somebody_else_did_to_the_pull_request_meanwhile() {
    for (command, why) in [
        (
            "[ $round = 1 ] || git --git-dir=\"$here/../remote.git\" update-ref \
             \"refs/heads/$(cat \"$here/branch\")\" refs/heads/main",
            "somebody else changed the pull request's branch",
        ),
        (
            "[ $round = 1 ] || echo CLOSED > \"$here/state\"",
            "the pull request was merged or closed before the fix reached it",
        ),
        (
            "[ $round = 1 ] || echo release > \"$here/retargeted\"",
            "the pull request no longer joins the branches it was opened with",
        ),
    ] {
        let lab = meddled("", command);
        let item = lab.item(62, "Skip refunds of zero");
        fs::write(lab.bin.join("branch"), lab.branch(&item)).unwrap();
        let ran = lab.yw(&["run", &item]);
        let out = text(&ran.stdout);
        assert!(ran.status.success(), "{}", text(&ran.stderr));
        assert!(
            out.contains("waits for you on acme/api#7") && out.contains(why),
            "{out}"
        );
        let head = published(&lab, &item);
        let pushed = git(&lab.remote(), &["show", &format!("{head}:refund.rs")]);
        assert!(!pushed.contains("receipt"), "{pushed}");
        let kept = git(
            &lab.api,
            &["show", &format!("{}:refund.rs", lab.branch(&item))],
        );
        assert!(kept.contains("receipt"), "the fix is kept: {kept}");
        assert_eq!(said(&lab), [""; 0]);
    }
}

#[test]
fn a_run_resumed_over_somebody_elses_commit_leaves_the_pull_request_to_the_person() {
    let lab = meddled("", "[ $round = 1 ] || kill -9 $PPID");
    let item = lab.item(68, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    let branch = format!("refs/heads/{}", lab.branch(&item));
    git(&lab.remote(), &["update-ref", &branch, "refs/heads/main"]);
    let resumed = lab.yw(&["run", "resume", &Lab::key(&ran)]);
    let out = text(&resumed.stdout);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(
        out.contains("waits for you on acme/api#7")
            && out.contains("somebody else changed the pull request's branch"),
        "{out}"
    );
    assert_eq!(
        git(&lab.remote(), &["rev-parse", &branch]),
        git(&lab.remote(), &["rev-parse", "main"])
    );
    assert_eq!(said(&lab), [""; 0]);
}

#[test]
fn work_left_as_it_was_on_the_persons_answer_is_not_published_again() {
    let lab = meddled("", "touch \"$here/ask-implement\"");
    fs::remove_file(lab.bin.join("writes-2")).unwrap();
    let item = lab.item(69, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(out.contains("waits for your answer"), "{out}");
    let head = published(&lab, &item);
    let answered = lab.yw(&["run", "answer", &Lab::key(&ran), "Leave it."]);
    let out = text(&answered.stdout);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert!(
        out.contains("waits for you on acme/api#7") && out.contains("still the commit"),
        "{out}"
    );
    assert_eq!((lab.calls("implement"), published(&lab, &item)), (3, head));
}

#[test]
fn an_agent_is_told_only_of_the_refusals_that_are_not_a_persons() {
    let lab = meddled("person = [\"advisories\"]", "");
    fs::write(lab.bin.join("ci-advisories"), "").unwrap();
    let item = lab.item(70, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let told = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
    assert!(
        told.contains("the refund leaves no receipt") && !told.contains("advisories"),
        "{told}"
    );
    let out = text(&ran.stdout);
    assert!(out.contains("its checks refuse the commit"), "{out}");
    assert_eq!(lab.calls("implement"), 2);
    assert_eq!(said(&lab), [""; 0]);
}

/// A run whose pull request only a person's check, `advisories`, refused, left to the person, and a
/// base that has got the file which ends the refusal since.
fn mended_on_the_base(number: u32) -> (Lab, String, String) {
    let lab = watched("", "person = [\"advisories\"]\nbring_in_base = true");
    fs::write(lab.bin.join("ci-advisories"), "advisory.txt").unwrap();
    let item = lab.item(number, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(out.contains("its checks refuse the commit"), "{out}");
    assert!(!asked_for_the_base(&lab), "the base refuses it as well");
    mend_the_base(&lab);
    (lab, item, Lab::key(&ran))
}

fn mend_the_base(lab: &Lab) {
    fs::write(lab.api.join("advisory.txt"), "settled\n").unwrap();
    for args in [
        &["add", "advisory.txt"][..],
        &["commit", "-q", "-m", "Settle the advisory"],
        &["push", "-q", "origin", "main"],
    ] {
        git(&lab.api, args);
    }
}

fn asked_for_the_base(lab: &Lab) -> bool {
    fs::read_to_string(lab.bin.join("forge-calls"))
        .unwrap()
        .contains("/update-branch")
}

/// What the agent writes next, and what it is told to have it do so.
fn tell_of_the_button(lab: &Lab, key: &str) {
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); keep_button() }\n",
    )
    .unwrap();
    let told = lab.yw(&["run", "tell", key, "Keep the old button."]);
    assert!(told.status.success(), "{}", text(&told.stderr));
}

#[test]
fn a_pull_request_that_waits_for_its_person_gets_what_they_told_the_run_once_it_goes_on() {
    let pool = "worktree = 'pool'";
    for (number, run) in [(76, ""), (77, pool)] {
        let lab = watched(run, "");
        let slot = (run == pool).then(|| prepared_slot(&lab));
        let item = lab.item(number, "Skip refunds of zero");
        let ran = lab.yw(&["run", &item]);
        assert!(ran.status.success(), "{}", text(&ran.stderr));
        let (key, before) = (Lab::key(&ran), published(&lab, &item));
        let nothing = lab.yw(&["run", "resume", &key]);
        assert!(text(&nothing.stdout).contains("nothing to go on with"));

        let ran_hook = lab.root.path().join("ran-hook");
        let hook = lab.api.join(".git/hooks/post-checkout");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, format!("#!/bin/sh\n: > '{}'\n", ran_hook.display())).unwrap();
        make_runnable(&hook);
        tell_of_the_button(&lab, &key);
        let resumed = lab.yw(&["run", "resume", &key]);
        assert!(resumed.status.success(), "{}", text(&resumed.stderr));
        assert!(!ran_hook.exists(), "a hook ran among what the agent wrote");
        let head = published(&lab, &item);
        let of = git(&lab.remote(), &["log", "-1", "--format=%P", &head]);
        assert_eq!(
            of.trim(),
            before,
            "the work goes on from the published commit"
        );
        assert!(
            git(&lab.remote(), &["show", &format!("{head}:refund.rs")]).contains("keep_button")
        );
        assert_eq!(
            (lab.creates(), lab.calls("implement"), lab.calls("review")),
            (1, 2, 2)
        );
        assert_eq!(
            said(&lab),
            [format!("/deploy {before}"), format!("/deploy {head}")]
        );
        let more = lab.yw(&["run", "resume", &key]);
        assert!(
            text(&more.stdout).contains("nothing to go on with"),
            "it was heard"
        );
        match slot {
            Some(slot) => assert_eq!(git(&slot, &["status", "--porcelain"]).trim(), ""),
            None => assert!(!lab.root.path().join("api-runs").join(&key).exists()),
        }
    }
}

#[test]
fn words_said_while_the_base_is_checked_with_the_work_wait_and_are_worked_on_above_it() {
    let lab = watched("", "person = [\"advisories\"]\nbring_in_base = true");
    fs::write(lab.bin.join("ci-advisories"), "advisory.txt").unwrap();
    let item = lab.item(78, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let key = key_of_the_run(&lab);
    mend_the_base(&lab);
    fs::write(lab.bin.join("ci-slow"), "merge").unwrap();
    while !asked_for_the_base(&lab) {
        wait_until_asked(&lab);
    }
    wait_until_asked(&lab);
    tell_of_the_button(&lab, &key);
    for _ in 0..2 {
        wait_until_asked(&lab);
    }
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let ran = run.wait_with_output().unwrap();
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let merge = published(&lab, &item);
    assert_eq!(said(&lab), [format!("/deploy {merge}")]);
    assert_eq!(lab.calls("implement"), 1);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let head = published(&lab, &item);
    let of = git(&lab.remote(), &["log", "-1", "--format=%P", &head]);
    assert_eq!(of.trim(), merge);
    assert_eq!((lab.creates(), lab.calls("implement")), (1, 2));
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.contains(&format!("Checked commit `{head}`")), "{body}");
}

#[test]
fn a_run_whose_branch_somebody_else_pushed_to_leaves_it_and_what_was_said_as_they_are() {
    let lab = watched("", "");
    let item = lab.item(79, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let key = Lab::key(&ran);
    let person = lab.root.path().join("person");
    let (branch, remote) = (lab.branch(&item), lab.remote());
    let clone = [
        "clone",
        "-q",
        "--branch",
        &branch,
        remote.to_str().unwrap(),
        "person",
    ];
    git(lab.root.path(), &clone);
    for args in [
        &["config", "user.name", "Bob"][..],
        &["config", "user.email", "bob@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "Bob's"],
        &["push", "-q", "origin", "HEAD"],
    ] {
        git(&person, args);
    }
    let bobs = published(&lab, &item);
    tell_of_the_button(&lab, &key);
    let resumed = lab.yw(&["run", "resume", &key]);
    let said = text(&resumed.stderr);
    assert!(
        !resumed.status.success() && said.contains("Somebody else pushed"),
        "{said}"
    );
    assert_eq!(published(&lab, &item), bobs);
    assert_eq!(lab.calls("implement"), 1);
    let again = lab.yw(&["run", "tell", &key, "And the label."]);
    assert!(
        text(&again.stderr).contains("not heard"),
        "the words wait on: {}",
        text(&again.stderr)
    );

    let reviews = lab.calls("review");
    for said in [&["--take-back"][..], &["--review"]] {
        let told = lab.yw(&[&["run", "tell", &key], said].concat());
        assert!(told.status.success(), "{}", text(&told.stderr));
    }
    let resumed = lab.yw(&["run", "resume", &key]);
    let said = text(&resumed.stderr);
    assert!(
        !resumed.status.success() && said.contains("so no reviewer looks at it"),
        "{said}"
    );
    assert_eq!(lab.calls("review"), reviews);
}

#[test]
fn work_that_the_pull_request_does_not_show_is_not_built_on() {
    let lab = watched("", "");
    let item = lab.item(80, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let (key, before) = (Lab::key(&ran), published(&lab, &item));
    let branch = format!("refs/heads/{}", lab.branch(&item));
    let own = [
        "commit-tree",
        "-p",
        &before,
        "-m",
        "Mine",
        &format!("{before}^{{tree}}"),
    ];
    let own = git(&lab.api, &own);
    git(&lab.api, &["update-ref", &branch, own.trim()]);
    tell_of_the_button(&lab, &key);
    let resumed = lab.yw(&["run", "resume", &key]);
    let said = text(&resumed.stderr);
    assert!(
        !resumed.status.success() && said.contains("does not show"),
        "{said}"
    );
    assert_eq!(git(&lab.api, &["rev-parse", &branch]), own);
    assert_eq!(
        (published(&lab, &item), lab.calls("implement")),
        (before, 1)
    );
}

#[test]
fn a_refusal_mended_on_the_base_ends_once_the_run_has_the_base_brought_in() {
    let (lab, item, key) = mended_on_the_base(72);
    let checked = published(&lab, &item);
    let resumed = lab.yw(&["run", "resume", &key]);
    let out = text(&resumed.stdout);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(out.contains("the comment was posted"), "{out}");
    let merge = published(&lab, &item);
    let status = lab.yw(&["--json", "run", "status"]);
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(
        status[0]["ci"],
        serde_json::json!({ "commit": merge, "outcome": "accepted", "commented": true })
    );
    let parents = git(&lab.remote(), &["log", "-1", "--format=%P", &merge]);
    let main = git(&lab.remote(), &["rev-parse", "main"]);
    assert_eq!(parents.trim(), format!("{checked} {}", main.trim()));
    assert_eq!(said(&lab), [format!("/deploy {merge}")]);
    assert_eq!((lab.calls("implement"), lab.calls("review")), (1, 1));
}

#[test]
fn work_that_does_not_hold_with_the_base_is_left_to_the_person() {
    let lab = watched("", "person = [\"advisories\"]\nbring_in_base = true");
    fs::write(lab.bin.join("ci-advisories"), "advisory.txt").unwrap();
    fs::write(lab.bin.join("ci-breaks-with"), "advisory.txt").unwrap();
    let item = lab.item(73, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    mend_the_base(&lab);
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let out = text(&run.wait_with_output().unwrap().stdout);
    assert!(
        out.contains("its checks refuse the commit with the base brought in"),
        "{out}"
    );
    assert_eq!((lab.calls("implement"), said(&lab)), (1, vec![]));
}

#[test]
fn a_base_the_forge_cannot_bring_in_is_left_to_the_person_and_so_is_their_merge() {
    let (lab, _, key) = mended_on_the_base(74);
    fs::write(lab.bin.join("refuse-base"), "").unwrap();
    let out = text(&lab.yw(&["run", "resume", &key]).stdout);
    assert!(out.contains("its checks refuse the commit"), "{out}");

    fs::remove_file(lab.bin.join("refuse-base")).unwrap();
    fs::write(lab.bin.join("overtake-base"), "").unwrap();
    let out = text(&lab.yw(&["run", "resume", &key]).stdout);
    assert!(out.contains("somebody pushed another commit"), "{out}");
    assert_eq!(said(&lab), [""; 0]);
}

#[test]
fn a_merge_that_somebody_finished_by_hand_is_not_the_runs_though_the_forge_signed_it() {
    let (lab, _, key) = mended_on_the_base(76);
    fs::write(lab.bin.join("typed-base"), "").unwrap();
    let out = text(&lab.yw(&["run", "resume", &key]).stdout);
    assert!(out.contains("somebody pushed another commit"), "{out}");
    assert_eq!(said(&lab), [""; 0]);
}

#[test]
fn a_merge_of_what_only_shares_the_bases_name_is_not_the_runs() {
    let (lab, _, key) = mended_on_the_base(82);
    fs::write(lab.api.join("theirs.txt"), "somebody's own\n").unwrap();
    for args in [
        &["checkout", "-q", "-b", "theirs"][..],
        &["add", "theirs.txt"],
        &["commit", "-q", "-m", "Do something else"],
        &["push", "-q", "origin", "theirs:refs/tags/main"],
        &["checkout", "-q", "main"],
    ] {
        git(&lab.api, args);
    }
    let out = text(&lab.yw(&["run", "resume", &key]).stdout);
    assert!(out.contains("somebody pushed another commit"), "{out}");
    assert_eq!(said(&lab), [""; 0]);
}

#[test]
fn how_this_machine_merges_does_not_make_the_forges_merge_somebody_elses() {
    let lab = watched("", "person = [\"advisories\"]\nbring_in_base = true");
    fs::write(lab.bin.join("ci-advisories"), "advisory.txt").unwrap();
    let refund =
        |first: &str, last: &str| format!("fn {first}() {{}}\n\n\n\n\n\n\nfn {last}() {{}}\n");
    fs::write(lab.bin.join("writes-1"), refund("skip_zero", "total")).unwrap();
    fs::write(lab.api.join("refund.rs"), refund("charge", "total")).unwrap();
    fs::write(lab.api.join(".gitattributes"), "refund.rs merge=mine\n").unwrap();
    for args in [
        &["config", "merge.mine.driver", "true"][..],
        &["add", "refund.rs", ".gitattributes"],
        &["commit", "-q", "-m", "Keep our side of the refunds"],
        &["push", "-q", "origin", "main"],
    ] {
        git(&lab.api, args);
    }
    let own = lab.api.join(".git/info");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("attributes"), "refund.rs merge=mine\n").unwrap();
    let item = lab.item(83, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    fs::write(lab.api.join("refund.rs"), refund("charge", "sum")).unwrap();
    git(&lab.api, &["add", "refund.rs"]);
    mend_the_base(&lab);
    let resumed = lab.yw(&["run", "resume", &Lab::key(&ran)]);
    let merge = published(&lab, &item);
    assert_eq!(
        said(&lab),
        [format!("/deploy {merge}")],
        "{}",
        text(&resumed.stdout)
    );
    let merged = git(&lab.remote(), &["show", &format!("{merge}:refund.rs")]);
    assert_eq!(merged.trim_end(), refund("skip_zero", "sum").trim_end());
}

#[test]
fn a_run_that_could_not_compare_the_forges_merge_does_not_start() {
    let lab = watched("", "person = [\"advisories\"]\nbring_in_base = true");
    fs::write(lab.bin.join("git-version"), "git version 2.40.4\n").unwrap();
    let item = lab.item(84, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    assert!(
        text(&ran.stderr).contains("Git 2.41"),
        "{}",
        text(&ran.stderr)
    );
    let told = text(&lab.yw(&["run", "preflight"]).stdout);
    assert!(told.contains("git_too_old"), "{told}");
    assert_eq!(lab.calls("implement"), 0);
}

#[test]
fn a_run_cut_off_as_it_published_waits_by_the_settings_as_they_are_now() {
    let lab = watched("", "");
    fs::write(lab.bin.join("crash-create"), "").unwrap();
    let item = lab.item(85, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        settings.replace("/deploy {commit}", "/ship {commit}"),
    )
    .unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(said(&lab), [format!("/ship {}", published(&lab, &item))]);
}

#[test]
fn work_refused_with_the_base_in_is_not_tried_with_the_next_one() {
    let (lab, _, key) = mended_on_the_base(77);
    for file in ["ci-advisories-of-work", "base-moves"] {
        fs::write(lab.bin.join(file), "").unwrap();
    }
    let out = text(&lab.yw(&["run", "resume", &key]).stdout);
    assert!(
        out.contains("its checks refuse the commit with the base brought in"),
        "{out}"
    );
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    assert_eq!(calls.matches("/update-branch").count(), 1);
}

#[test]
fn a_run_cut_off_right_after_it_asked_for_the_base_knows_the_merge_for_its_own() {
    let (lab, item, key) = mended_on_the_base(79);
    fs::write(lab.bin.join("crash-base"), "").unwrap();
    assert!(!lab.yw(&["run", "resume", &key]).status.success());
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
}

#[test]
fn words_said_once_the_base_was_asked_for_wait_for_its_merge_also_after_a_crash() {
    let lab = watched("", "person = [\"advisories\"]\nbring_in_base = true");
    fs::write(lab.bin.join("ci-advisories"), "advisory.txt").unwrap();
    let item = lab.item(84, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let key = key_of_the_run(&lab);
    mend_the_base(&lab);
    for file in ["crash-base", "base-waits"] {
        fs::write(lab.bin.join(file), "").unwrap();
    }
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    assert!(!run.wait_with_output().unwrap().status.success());
    assert!(asked_for_the_base(&lab));
    tell_of_the_button(&lab, &key);
    fs::write(lab.bin.join("ci-slow"), "").unwrap();
    let resumed = lab
        .process(&["run", "resume", &key])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    for _ in 0..3 {
        wait_until_asked(&lab);
    }
    for file in ["base-waits", "ci-slow"] {
        fs::remove_file(lab.bin.join(file)).unwrap();
    }
    let resumed = resumed.wait_with_output().unwrap();
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
    assert_eq!(lab.calls("implement"), 1, "what was said waits");
}

#[test]
fn a_text_whose_answer_was_lost_is_still_the_runs_to_change() {
    let lab = meddled("", "[ $round != 3 ] || rm -f \"$here/lose-text\"");
    fs::write(lab.bin.join("lose-text"), "").unwrap();
    fs::rename(lab.bin.join("writes-2"), lab.bin.join("writes-3")).unwrap();
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); log() }\n",
    )
    .unwrap();
    let item = lab.item(71, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.calls("implement"), 3);
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    let head = published(&lab, &item);
    assert!(body.contains(&format!("Checked commit `{head}`")), "{body}");
}

/// Has somebody else's commit reach the base right after the run pushed its work of `round`.
fn base_moves_after_push(lab: &Lab, round: u32) {
    let hook = lab.remote().join("hooks/post-receive");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(
        &hook,
        format!(
            "#!/bin/sh\n[ \"$(cat '{}')\" = {round} ] || exit 0\nexport GIT_AUTHOR_NAME=Bob GIT_AUTHOR_EMAIL=bob@example.com\n\
             export GIT_COMMITTER_NAME=Bob GIT_COMMITTER_EMAIL=bob@example.com\n\
             git update-ref refs/heads/main \"$(git commit-tree -p main -m Later 'main^{{tree}}')\"\n",
            lab.bin.join("implement-count").display()
        ),
    )
    .unwrap();
    make_runnable(&hook);
}

fn make_runnable(program: &Path) {
    let made = std::process::Command::new("chmod")
        .arg("+x")
        .arg(program)
        .status()
        .unwrap();
    assert!(made.success());
}

#[test]
fn a_run_that_brings_the_base_in_opens_its_pull_request_when_the_base_moved_after_the_push() {
    let lab = watched("", "person = [\"advisories\"]\nbring_in_base = true");
    base_moves_after_push(&lab, 1);
    let base = git(&lab.remote(), &["rev-parse", "main"]);
    let item = lab.item(79, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert_ne!(base, git(&lab.remote(), &["rev-parse", "main"]));
    assert!(out.contains("the comment was posted"), "{out}");
    assert_eq!((lab.creates(), lab.calls("implement")), (1, 1));
}

#[test]
fn a_fix_stays_published_when_the_base_moves_right_after_its_push() {
    let lab = meddled("", "");
    base_moves_after_push(&lab, 2);
    let base = git(&lab.remote(), &["rev-parse", "main"]);
    let item = lab.item(63, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_ne!(base, git(&lab.remote(), &["rev-parse", "main"]));
    let head = published(&lab, &item);
    assert_eq!(said(&lab), [format!("/deploy {head}")]);
    assert!(git(&lab.remote(), &["show", &format!("{head}:refund.rs")]).contains("receipt"));
}

#[test]
fn an_owed_comment_is_not_said_once_the_checks_refuse_the_commit() {
    let lab = watched("", "");
    fs::write(lab.bin.join("refuse-comment"), "").unwrap();
    let item = lab.item(64, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    fs::remove_file(lab.bin.join("refuse-comment")).unwrap();
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    let resumed = lab.yw(&["run", "resume", &Lab::key(&ran)]);
    let out = text(&resumed.stdout);
    assert!(out.contains("its checks refuse the commit"), "{out}");
    assert_eq!(said(&lab), [""; 0]);
}

#[test]
fn a_stop_while_the_refusal_is_read_starts_no_agent() {
    let lab = watched("", "");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    fs::write(lab.bin.join("stop-in-log"), "").unwrap();
    let item = lab.item(65, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(out.contains("its work was stopped"), "{out}");
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_label_and_a_text_the_forge_refused_are_made_up_for_later() {
    let lab = meddled(
        "[run.labels]\npr = \"factory\"",
        "[ $round = 1 ] || rm -f \"$here/refuse-label\"",
    );
    for refused in ["refuse-label", "refuse-text"] {
        fs::write(lab.bin.join(refused), "").unwrap();
    }
    let item = lab.item(66, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let head = published(&lab, &item);
    assert_eq!(said(&lab), [format!("/deploy {head}")]);
    assert_eq!(
        fs::read_to_string(lab.bin.join("labels-added")).unwrap(),
        "factory\n",
        "the pull request of the first round still gets its label"
    );
    let out = text(&ran.stdout);
    assert!(
        out.contains("its text still tells of an earlier commit"),
        "{out}"
    );

    fs::remove_file(lab.bin.join("refuse-text")).unwrap();
    let key = Lab::key(&ran);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.contains(&head), "{body}");
    let again = lab.yw(&["run", "resume", &key]);
    assert!(text(&again.stdout).contains("nothing to go on with"));
}

#[test]
fn a_tree_that_changed_under_a_fix_is_kept_when_the_checks_accept_the_commit_later() {
    let lab = watched("", "");
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    let count = lab.bin.join("implement-count");
    let stray = format!(
        "[ \\\"$(cat '{}')\\\" = 1 ] || touch stray; grep -q skip_zero",
        count.display()
    );
    fs::write(&path, settings.replacen("grep -q skip_zero", &stray, 1)).unwrap();
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); receipt() }\n",
    )
    .unwrap();
    let item = lab.item(67, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(out.contains("the worktree was kept"), "{out}");

    fs::remove_file(lab.bin.join("ci-wants")).unwrap();
    let key = Lab::key(&ran);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
    assert!(tree(&lab, &key).join("stray").exists());
}
