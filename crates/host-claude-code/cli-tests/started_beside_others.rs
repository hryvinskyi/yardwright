//! `yw run --pull` where somebody else opened the pull request, in the repository or from a fork of it.

use std::process::Output;

use super::super::ci::gone_back::{fails_to_go_back_to, status, stays};
use super::super::ci::told_again::{cut_short, cut_short_at};
use super::super::ci::watched;
use super::super::ci::went_apart::{branch_gets, by_hand, drift, merged_on_the_forge};
use super::super::diagnostics::settings;
use super::super::run_reports;
use super::started_from_pull::carried_out;
use super::*;

const BOBS: &str = "refs/heads/bob/fees";

/// A clone of the remote in which `author` works. The checkout of the lab holds nothing of it.
fn own(lab: &Lab, author: &str) -> PathBuf {
    lab.root.path().join(format!("clone-of-{author}"))
}

/// Has `author` commit this text of `fees.rs`, which the remote keeps as `reference`: the commit.
fn commits(lab: &Lab, author: &str, text: &str, reference: &str) -> String {
    let own = own(lab, author);
    write(&own, "fees.rs", text);
    git(&own, &["add", "fees.rs"]);
    let who = [
        format!("user.name={author}"),
        format!("user.email={author}@example.com"),
    ];
    let [name, email] = &who;
    let no_key = "commit.gpgsign=false";
    let commit = ["commit", "-q", "-m", "fees"];
    git(
        &own,
        &[&["-c", name, "-c", email, "-c", no_key][..], &commit].concat(),
    );
    git(
        &own,
        &["push", "-q", "origin", &format!("HEAD:{reference}")],
    );
    git(&own, &["rev-parse", "HEAD"]).trim().to_owned()
}

/// Has the pull request `number` of somebody else propose their `branch` to `release/2`. The branch is in
/// the remote, or in the `fork` where one is named: the commit it shows.
fn proposes(lab: &Lab, number: u32, branch: &str, fork: Option<&str>) -> String {
    let (author, _) = branch.split_once('/').unwrap();
    let remote = lab.remote();
    let to = remote.to_str().unwrap();
    git(&lab.api, &["branch", "release/2", "main"]);
    git(&lab.api, &["push", "-q", to, "release/2"]);
    let own = own(lab, author);
    git(lab.root.path(), &["clone", "-q", to, own.to_str().unwrap()]);
    let shown = format!("refs/pull/{number}/head");
    let commit = commits(lab, author, "fn fees() { round() }\n", &shown);
    match fork {
        Some(fork) => write(&lab.bin, &format!("fork-{number}"), fork),
        None => {
            let branch = format!("HEAD:refs/heads/{branch}");
            git(&own, &["push", "-q", "origin", &branch]);
        }
    }
    for (file, holds) in [
        (format!("author-{number}"), author.to_owned()),
        (
            format!("prs/{}", branch.replace('/', "_")),
            format!("{number} {commit}\n"),
        ),
        ("title".to_owned(), "Round the fees".to_owned()),
        ("opened".to_owned(), "release/2 before".to_owned()),
    ] {
        write(&lab.bin, &file, &holds);
    }
    commit
}

/// Has somebody else's fork propose a pull request, and `release/3` begin at `main`.
fn release_begins_beside_a_fork(lab: &Lab) {
    proposes(lab, 14, "carol/fees", Some("carol/api"));
    git(&lab.api, &["branch", "release/3", "main"]);
    git(
        &lab.api,
        &["push", "-q", lab.remote().to_str().unwrap(), "release/3"],
    );
}

/// Has `release/3` deleted, and then a run of `item` with the code of that fork have its name: that run, once it
/// opened the pull request 9.
fn a_fork_gets_the_name(lab: &Lab, item: &str) -> String {
    let remote = lab.remote();
    git(
        &lab.api,
        &["push", "-q", remote.to_str().unwrap(), ":release/3"],
    );
    git(&lab.api, &["branch", "-D", "release/3"]);
    // One file holds the base of every pull request there.
    let opened = |holds: &str| write(&lab.bin, "opened", holds);
    opened("release/2 before");
    let options = ["--pull", "14", "--run-fork-code", "--branch", "release/3"];
    let ran = lab.yw(&[&["run", item][..], &options].concat());
    assert!(
        said(&ran).contains("waits for you on acme/api#9"),
        "{}",
        said(&ran)
    );
    opened("release/3 ready");
    Lab::key(&ran)
}

/// Says `words` to run `key`, or what their options ask for together with them.
fn tells(lab: &Lab, key: &str, words: &[&str]) {
    let told = lab.yw(&[&["run", "tell", key][..], words].concat());
    assert!(told.status.success(), "{}", text(&told.stderr));
}

/// A run of a new item `number` that goes to `release/3`, which waits for its person after a second turn: the
/// item and the run.
fn waits_on_release(lab: &Lab, number: u32) -> (String, String) {
    release_begins_beside_a_fork(lab);
    let (item, _) = new_item(lab, number);
    let key = Lab::key(&lab.yw(&["run", &item, "--base", "release/3"]));
    // In a file of its own it conflicts with no other run's work.
    write(&lab.bin, "does-2", "echo button > button.rs\n");
    tells(lab, &key, &["Keep the old button."]);
    (item, key)
}

/// Has each run copy a file of the checkout that git ignores into its tree, and write down whether that is
/// there while its tree is prepared, with these `lines` after it: what they wrote.
fn copies_a_private_file(lab: &Lab, lines: &str) -> PathBuf {
    write(&lab.api, ".git/info/exclude", "config/\n");
    write(&lab.api, "config/local.toml", "key = 1\n");
    settings(lab, "copy = ['config/local.toml']");
    let told = lab.bin.join("prepared");
    let prepares = format!(
        "[[run.prepare]]\nname = 'looks'\ncommand = '''\nif [ -e config ]; then echo private; else echo none; fi >> '{}'\n{lines}'''\n",
        told.display()
    );
    append(lab, &prepares);
    told
}

/// All that a run printed.
fn said(ran: &Output) -> String {
    format!("{}{}", text(&ran.stdout), text(&ran.stderr))
}

#[test]
fn a_run_from_somebody_elses_pull_request_leaves_it_alone_and_proposes_its_own_to_the_same_base() {
    let lab = lab(true);
    let theirs = proposes(&lab, 13, "bob/fees", None);
    let (reference, _) = new_item(&lab, 281);
    fs::write(lab.bin.join("does-1"), "true\n").unwrap();
    let start = || lab.yw(&["run", &reference, "--pull", "13"]);

    let empty = said(&start());
    assert!(empty.contains("it added no commit to the work"), "{empty}");
    assert_eq!(lab.creates(), 0);
    assert_eq!(lab.item_json(&reference)["claim"], Value::Null);

    let ran = start();
    let says = said(&ran);
    assert!(says.contains("bob opened acme/api#13"), "{says}");
    assert!(says.contains("waits for you on acme/api#8"), "{says}");
    let opened = fs::read_to_string(lab.bin.join("opened")).unwrap();
    assert_eq!(opened, "release/2 ready");
    assert_eq!(git(&lab.remote(), &["rev-parse", BOBS]).trim(), theirs);
    let claim = lab.item_json(&reference)["claim"].clone();
    let branch = claim["branches"]["api"].as_str().unwrap();
    let only = format!("{theirs}..{branch}");
    let new = git(
        &lab.remote(),
        &["log", "--name-only", "--format=tformat:commit", &only],
    );
    let new: Vec<_> = new.split_whitespace().collect();
    assert_eq!(new, ["commit", "refund.rs"]);

    let prompt = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
    for part in ["Round the fees", "+fn fees() { round() }"] {
        assert!(prompt.contains(part), "{part}: {prompt}");
    }
    let report = run_reports::kept(&lab, &reference, &Lab::key(&ran));
    let began = serde_json::to_value(report.began).unwrap();
    let from = json!({"pull": {"pr": "acme/api#13", "way": "beside"}});
    assert_eq!(began, json!({"from": from}));
}

#[test]
fn a_run_that_may_push_to_somebody_elses_branch_adds_to_their_commits_and_takes_none_away() {
    for pushes_meanwhile in [false, true] {
        let lab = lab(true);
        let theirs = proposes(&lab, 13, "bob/fees", None);
        let (reference, _) = new_item(&lab, 282);
        let remote = lab.remote();
        let next = commits(&lab, "bob", "fn fees() { round_up() }\n", "refs/kept/next");
        if pushes_meanwhile {
            let does = format!(
                "/usr/bin/git --git-dir='{}' update-ref {BOBS} {next}\necho 'fn refund() {{ skip_zero() }}' > refund.rs\n",
                remote.display()
            );
            fs::write(lab.bin.join("does-1"), does).unwrap();
        }

        let agreed = "--push-to-their-branch";
        let says = said(&lab.yw(&["run", &reference, "--pull", "13", agreed]));
        assert_eq!(lab.creates(), 0, "{says}");
        let shown = git(&remote, &["rev-parse", BOBS]).trim().to_owned();
        if pushes_meanwhile {
            let why = "somebody else changed the pull request's branch";
            assert!(says.contains(why), "{says}");
            assert_eq!(shown, next);
        } else {
            assert!(says.contains("waits for you on acme/api#13"), "{says}");
            assert_eq!(
                git(&remote, &["rev-parse", &format!("{BOBS}^")]).trim(),
                theirs
            );
            let fix = git(&remote, &["show", &format!("{BOBS}:refund.rs")]);
            assert!(fix.contains("skip_zero"), "{fix}");
        }
    }
}

/// The run is cut off while its tree is prepared, and prepares it again when it goes on.
#[test]
fn nothing_of_a_fork_is_had_before_its_code_may_run_and_no_tree_with_it_gets_a_private_file() {
    let lab = lab(true);
    let log = lab.bin.join("asked-of-git");
    before_git(&lab, &format!("echo \"$*\" >> '{}'\n", log.display()));
    let asked = || fs::read_to_string(&log).unwrap();
    let theirs = proposes(&lab, 14, "carol/fees", Some("carol/api"));
    let crash = lab.bin.join("crash-prepare");
    let cuts_off = format!(
        "if [ -f '{0}' ]; then rm '{0}'; kill -9 $PPID; fi",
        crash.display()
    );
    let told = copies_a_private_file(&lab, &cuts_off);
    write(&lab.api, "config/more.toml", "key = 2\n");
    let copied = "copy = ['config/local.toml'";
    let (reference, item) = new_item(&lab, 283);
    let trees = git(&lab.api, &["worktree", "list"]);

    let refused = text(&lab.yw(&["run", &reference, "--pull", "14"]).stderr);
    assert!(refused.contains("--run-fork-code"), "{refused}");
    // The command that carries out an order agrees to nothing that the order does not.
    let from = json!({"pull": {"pr": "acme/api#14", "head": theirs, "way": "beside"}});
    let options = ["--pull=14", "--beside", "--run-fork-code"];
    let (_, word) = carried_out(&lab, item, &from, &options, 1);
    assert_eq!(word["word"], "refused", "{word}");
    for why in [&refused, word["why"].as_str().unwrap()] {
        let missing = "you did not agree that its code runs on this machine";
        assert!(why.contains(missing), "{why}");
    }
    assert!(!asked().contains("refs/pull/14"), "{}", asked());
    let kept = git(
        &lab.api,
        &["cat-file", "--batch-all-objects", "--batch-check"],
    );
    assert!(!kept.contains(&theirs));
    assert!(runs(&lab).is_empty());
    assert_eq!(lab.item_json(&reference)["claim"], Value::Null);
    assert_eq!(git(&lab.api, &["worktree", "list"]), trees);

    fs::write(&crash, "").unwrap();
    let ended = lab.yw(&["run", &reference, "--pull", "14", "--run-fork-code"]);
    assert!(!crash.exists(), "{}", said(&ended));
    let key = Lab::key(&ended);
    let file = lab.api.join(".git/yw/run.toml");
    let more = fs::read_to_string(&file).unwrap();
    let more = more.replace(copied, &format!("{copied}, 'config/more.toml'"));
    fs::write(&file, more).unwrap();
    let says = said(&lab.yw(&["run", "resume", &key]));
    assert!(says.contains("waits for you on acme/api#8"), "{says}");
    let opened = lab.yw(&["run", "tree", &key]);
    assert!(opened.status.success(), "{}", text(&opened.stderr));
    assert_eq!(fs::read_to_string(&told).unwrap(), "none\nnone\nnone\n");

    assert!(asked().contains("refs/pull/14/head"), "{}", asked());
    assert!(!asked().contains("carol"), "{}", asked());
    let branches = git(
        &lab.remote(),
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    );
    let branch = lab.branch(&reference);
    let branches: Vec<_> = branches.lines().collect();
    assert_eq!(branches, [branch.as_str(), "main", "release/2"]);
    let fork = format!("{branch}:fees.rs");
    assert_eq!(
        git(&lab.remote(), &["show", &fork]),
        "fn fees() { round() }\n"
    );

    // The pull request of that run is one of the repository, and its code is that of the fork all the same.
    fetches_from_origin(&lab);
    let (next, _) = new_item(&lab, 284);
    let kept = runs(&lab);
    // The branch is one of the repository too, and what is based on it has that code all the same.
    let of_the_base = format!("--base '{branch}' --run-fork-code");
    let ways = [
        (
            &["--from", &key][..],
            &*format!("--from {key} --run-fork-code"),
        ),
        (
            &["--pull", "8", "--beside"],
            "--pull 8 --beside --run-fork-code",
        ),
        (&["--base", &branch], &of_the_base),
    ];
    for (from, consent) in ways {
        let command = [&["run", next.as_str()][..], from].concat();
        let refused = text(&lab.yw(&command).stderr);
        assert!(refused.contains(consent), "{from:?}: {refused}");
        assert!(refused.contains(&key), "{from:?}: {refused}");
        assert_eq!(runs(&lab), kept, "{from:?}");
    }
    let itself = text(&lab.yw(&["run", "retarget", &key, "--base", &branch]).stderr);
    assert!(itself.contains("is the branch of run"), "{itself}");
    // Nor does a run get that branch for its base which has the private files already.
    let (other, _) = new_item(&lab, 285);
    let ran = lab.yw(&["run", &other]);
    assert!(said(&ran).contains("waits for you on acme/api#9"));
    assert!(fs::read_to_string(&told).unwrap().ends_with("\nprivate\n"));
    let onto = ["run", "retarget", &Lab::key(&ran), "--base", &branch];
    let refused = text(&lab.yw(&onto).stderr);
    assert!(
        refused.contains(&of_the_base) && refused.contains(&key),
        "{refused}"
    );

    fs::remove_file(&told).unwrap();
    let (last, _) = new_item(&lab, 286);
    let from_there = [
        (3, &next, ["--from", &key]),
        (4, &last, ["--base", &branch]),
    ];
    let ran = from_there.map(|(work, item, from)| {
        let adds = format!("echo 'fn more() {{}}' > more-{work}.rs\n");
        fs::write(lab.bin.join(format!("does-{work}")), adds).unwrap();
        let ran = lab.yw(&[&["run", item][..], &from, &["--run-fork-code"]].concat());
        let shown = format!("waits for you on acme/api#{}", work + 7);
        assert!(said(&ran).contains(&shown), "{from:?}: {}", said(&ran));
        Lab::key(&ran)
    });
    assert_eq!(fs::read_to_string(&told).unwrap(), "none\nnone\n");
    // It got that code by its base alone, and whoever begins from it gets the same.
    let [_, from_the_base] = &ran;
    let refused = text(&lab.yw(&["run", &other, "--from", from_the_base]).stderr);
    assert!(refused.contains("--run-fork-code"), "{refused}");
}

/// The journal that tells of such code can be on another machine, or gone.
#[test]
fn a_run_with_the_consent_to_the_code_of_a_fork_gets_no_private_file_where_nobody_knows_of_such_code()
 {
    let lab = lab(true);
    let told = copies_a_private_file(&lab, "");
    let (item, _) = new_item(&lab, 287);
    let ran = lab.yw(&["run", &item, "--base", "main", "--run-fork-code"]);
    let says = said(&ran);
    assert!(says.contains("waits for you on acme/api#7"), "{says}");
    assert_eq!(fs::read_to_string(&told).unwrap(), "none\n");
    assert!(says.contains("yw knows of no code of a fork"), "{says}");
    let (next, _) = new_item(&lab, 288);
    let refused = said(&lab.yw(&["run", &next, "--from", &Lab::key(&ran)]));
    assert!(refused.contains("--run-fork-code"), "{refused}");
}

/// Each of them began from a branch without such code, whose name a run with such code has since.
#[test]
fn a_run_gets_no_code_of_a_fork_that_came_into_its_base_after_it_began() {
    let lab = lab(true);
    takes_bases_from_origin(&lab);
    release_begins_beside_a_fork(&lab);
    let [waiting, at_work, cut, with_it] =
        [289, 290, 291, 292].map(|number| new_item(&lab, number));
    let crash = cut_off(&lab, "cut-off", &is_written_down(&lab));
    fs::write(&crash, "").unwrap();
    let begins = |(item, _): &(String, u64)| lab.yw(&["run", item, "--base", "release/3"]);
    let cut_off = Lab::key(&begins(&cut));
    assert!(!crash.exists());
    let ran = begins(&waiting);
    assert!(said(&ran).contains("waits for you on acme/api#8"));
    let waits = Lab::key(&ran);
    fs::write(lab.bin.join("crash-implement"), "").unwrap();
    let interrupted = Lab::key(&begins(&at_work));

    let left_there = a_fork_gets_the_name(&lab, &with_it.0);
    let asked = lab.yw(&["run", "tell", &waits, "--review"]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let shown = || git(&lab.remote(), &["for-each-ref", "refs/heads"]);
    let (before, reviews) = (shown(), lab.calls("review"));
    let another = format!("yw run retarget {waits} --base <BRANCH>");
    let anew = format!("yw run {} --base 'release/3' --run-fork-code", cut.1);
    let from_its_work = format!("yw run {} --from {interrupted} --run-fork-code", at_work.1);
    for (command, way_on) in [
        (["run", "resume", waits.as_str()], another.clone()),
        (["run", "bring-in-base", &waits], another.clone()),
        (["run", "resume", &cut_off], anew),
        (["run", "resume", &interrupted], from_its_work),
    ] {
        assert_eq!(lab.calls("review"), reviews, "before {command:?}");
        let says = said(&lab.yw(&command));
        for part in [&left_there, "the code of a fork", &way_on] {
            assert!(says.contains(part), "{part}: {command:?}: {says}");
        }
        assert_eq!(shown(), before, "{command:?}");
    }

    // The word for a commit of others is kept, so the pull request can get another base after it. The forge
    // gives it one itself where the old one is merged and deleted, and can have merged that one in as well.
    let commit = by_hand(&lab, &waiting.0, "one.rs");
    let agreed = said(&lab.yw(&["run", "go-on-from", &waits, &commit]));
    assert!(agreed.contains(&another), "{agreed}");
    git(&lab.api, &["push", "-q", "origin", ":release/3"]);
    write(&lab.bin, "opened", "main ready");
    branch_gets(&lab, "main", "other.rs");
    merged_on_the_forge(&lab, &waiting.0, "main");
    let retargeted = said(&lab.yw(&["run", "retarget", &waits, "--base", "main"]));
    assert!(
        retargeted.contains("waits for you on acme/api#8"),
        "{retargeted}"
    );
}

#[test]
fn a_run_goes_back_as_it_was_told_to_and_gets_another_base_than_one_with_the_code_of_a_fork() {
    let lab = lab(true);
    let (item, key) = waits_on_release(&lab, 293);
    let (with_it, _) = new_item(&lab, 294);
    let worked = said(&lab.yw(&["run", "resume", &key]));
    assert!(worked.contains("waits for you on acme/api#8"), "{worked}");

    let left_there = a_fork_gets_the_name(&lab, &with_it);
    tells(
        &lab,
        &key,
        &["Only the label.", "--back-to", "1", "--files"],
    );
    fs::write(
        lab.bin.join("does-4"),
        "echo 'fn label() {}' >> refund.rs\n",
    )
    .unwrap();
    let went_back = said(&lab.yw(&["run", "resume", &key]));
    assert_eq!(lab.calls("implement"), 4, "{went_back}");
    let another = format!("yw run retarget {key} --base <BRANCH>");
    for part in [&left_there, &another] {
        assert!(went_back.contains(part), "{part}: {went_back}");
    }
    // Its work ended before it was done with it, so an agent is at it once more.
    fs::write(lab.bin.join("does-5"), "echo more > more.rs\n").unwrap();
    let retargeted = said(&lab.yw(&["run", "retarget", &key, "--base", "main"]));
    assert!(
        retargeted.contains("waits for you on acme/api#8"),
        "{retargeted}"
    );
    let shown = lab.branch(&item);
    let refund = git(&lab.remote(), &["show", &format!("{shown}:refund.rs")]);
    assert!(refund.contains("label"), "{refund}");
    let files = git(&lab.remote(), &["ls-tree", "--name-only", &shown]);
    assert!(!files.contains("button.rs"), "{files}");
}

/// Whether the third agent of the lab stays the last one, as what is at its pull request can be the code of a
/// fork, which the run `left_there` has.
#[track_caller]
fn is_kept_from(lab: &Lab, args: &[&str], left_there: &str) {
    let ran = lab.yw(args);
    assert!(!ran.status.success(), "{args:?}: {}", said(&ran));
    let beside = "--pull 8 --beside --run-fork-code";
    for part in [left_there, "Go on there by hand", beside] {
        assert!(said(&ran).contains(part), "{args:?}: {}", said(&ran));
    }
    assert_eq!(lab.calls("implement"), 3, "{args:?}: {}", said(&ran));
}

/// Such code would run on this machine with whatever is done on top of it, a return without files included. The
/// word for a commit of others on top of it is no consent to it. It stays in there whatever becomes of the base.
#[test]
fn nothing_is_done_at_a_pull_request_that_the_code_of_a_fork_was_merged_into() {
    let lab = lab(true);
    takes_bases_from_origin(&lab);
    let (item, key) = waits_on_release(&lab, 297);
    let (with_it, _) = new_item(&lab, 298);
    lab.yw(&["run", "resume", &key]);
    let left_there = a_fork_gets_the_name(&lab, &with_it);
    merged_on_the_forge(&lab, &item, "release/3");
    tells(&lab, &key, &["Only the label.", "--back-to", "1"]);
    let refused = |args: &[&str]| is_kept_from(&lab, args, &left_there);
    let retarget = ["run", "retarget", &key, "--base", "main"];
    // Another base takes nothing of it out again.
    let moves = |into: &str| write(&lab.bin, "opened", into);
    refused(&["run", "resume", &key]);
    moves("main ready");
    refused(&retarget);

    moves("release/3 ready");
    let commit = by_hand(&lab, &item, "one.rs");
    let base = |push: &str| git(&lab.api, &["push", "-q", "-f", "origin", push]);
    base("main:release/3");
    refused(&["run", "go-on-from", &key, &commit]);
    refused(&["run", "resume", &key]);
    moves("main ready");
    refused(&retarget);
    base(":release/3");
    refused(&retarget);
}

/// Carol's fork is of the work of the run itself, so all of its code is on top of that, as the commits of a
/// colleague are.
#[test]
fn the_code_of_a_fork_of_its_work_is_not_taken_for_what_a_colleague_put_on_top() {
    let lab = lab(true);
    let (item, key) = waits_on_release(&lab, 301);
    let (with_it, _) = new_item(&lab, 302);
    lab.yw(&["run", "resume", &key]);
    let remote = lab.remote();
    let work = git(&remote, &["rev-parse", &lab.branch(&item)]);
    let (carols, proposed) = (own(&lab, "carol"), "refs/pull/14/head");
    git(&remote, &["update-ref", "-d", proposed]);
    git(&carols, &["fetch", "-q", "origin"]);
    git(&carols, &["switch", "-q", "--detach", work.trim()]);
    let theirs = commits(&lab, "carol", "fn fees() { 1 }\n", proposed);
    write(&lab.bin, "prs/carol_fees", &format!("14 {theirs}\n"));
    write(&lab.bin, "does-3", "echo more > more.rs\n");
    let left_there = a_fork_gets_the_name(&lab, &with_it);
    // Git makes no merge commit of that by itself.
    let head = git(&remote, &["rev-parse", "release/3"]);
    let shown = format!("refs/heads/{}", lab.branch(&item));
    git(&remote, &["update-ref", &shown, head.trim()]);

    is_kept_from(&lab, &["run", "go-on-from", &key, head.trim()], &left_there);
    tells(&lab, &key, &["Only the label.", "--back-to", "1"]);
    is_kept_from(&lab, &["run", "resume", &key], &left_there);
    write(&lab.bin, "opened", "main ready");
    let retarget = ["run", "retarget", &key, "--base", "main"];
    is_kept_from(&lab, &retarget, &left_there);
}

/// Its person agreed to the merge of a colleague before, so the pull request shows just what the run goes on from.
#[test]
fn a_run_whose_base_got_the_code_of_a_fork_before_it_went_back_is_left_to_its_person() {
    let lab = lab(true);
    let (item, key) = waits_on_release(&lab, 303);
    let (with_it, _) = new_item(&lab, 304);
    lab.yw(&["run", "resume", &key]);
    branch_gets(&lab, "main", "other.rs");
    let merge = merged_on_the_forge(&lab, &item, "main");
    cut_short_at(&lab, &["run", "go-on-from", &key, &merge], "review");
    for (call, file) in [(3, "label"), (4, "more")] {
        let does = format!("echo {file} > {file}.rs\n");
        write(&lab.bin, &format!("does-{call}"), &does);
        tells(&lab, &key, &["And more."]);
        cut_short(&lab, &key, "review");
    }
    fails_to_go_back_to(&lab, &key, "3");
    let left_there = a_fork_gets_the_name(&lab, &with_it);

    let calls = lab.calls("implement");
    for says in [status(&lab), stays(&lab, &key), status(&lab)] {
        assert!(says.contains("o on there by hand"), "{says}");
        assert!(!says.contains("yw run resume"), "{says}");
    }
    assert!(stays(&lab, &key).contains(&left_there));
    let shown = || drift(&lab, &item, &key).head.map(|head| head.to_string());
    assert_eq!(shown().as_ref(), Some(&merge));
    // A command that ends before it looks for that takes nothing back.
    append(&lab, "[[run.checks]]\nname = 'more'\ncommand = 'true'\n");
    let refused = stays(&lab, &key);
    assert!(refused.contains("settings"), "{refused}");
    assert_eq!(shown(), Some(merge));
    assert_eq!(lab.calls("implement"), calls);
}

/// The run left work, so there is something to do whatever becomes of the words.
#[test]
fn words_said_instead_of_a_return_wait_where_the_base_has_the_code_of_a_fork() {
    let lab = lab(true);
    let (_, key) = waits_on_release(&lab, 299);
    let (with_it, _) = new_item(&lab, 300);
    cut_short(&lab, &key, "review");
    let left_there = a_fork_gets_the_name(&lab, &with_it);
    let back = ["--json", "run", "tell", &key, "Only the label."];
    let told = lab.yw(&[&back[..], &["--back-to", "1"]].concat());
    let told: Value = serde_json::from_slice(&told.stdout).unwrap();
    let page = lab.server.browser(&lab.alice).unwrap();
    let words = format!("/ui/api/runs/{key}/words");
    let instead = json!({
        "key": "w-2",
        "text": "And the label.",
        "wish": null,
        "instead_of": told["key"],
    });
    lab.server
        .meanwhile("GET", &format!("/v1/runs/{key}/words"), move || {
            page.put(&words, &instead).unwrap();
        });
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(!resumed.status.success(), "{}", said(&resumed));
    assert!(said(&resumed).contains(&left_there), "{}", said(&resumed));
    assert_eq!(lab.calls("implement"), 3, "{}", said(&resumed));
    tells(&lab, &key, &["--take-back"]);
}

/// The check accepts what has the file that the fork adds.
#[test]
fn a_base_that_would_end_a_refusal_is_not_brought_in_where_it_has_the_code_of_a_fork() {
    let lab = watched("", "person = [\"advisories\"]\nbring_in_base = true");
    fs::write(lab.bin.join("ci-advisories"), "fees.rs").unwrap();
    // Whoever asks for the base all the same is not left to wait for it.
    fs::write(lab.bin.join("refuse-base"), "").unwrap();
    release_begins_beside_a_fork(&lab);
    let [(item, _), (with_it, _)] = [295, 296].map(|number| new_item(&lab, number));
    let ran = lab.yw(&["run", &item, "--base", "release/3"]);
    let refused = "its checks refuse the commit";
    assert!(said(&ran).contains(refused), "{}", said(&ran));
    let key = Lab::key(&ran);
    let left_there = a_fork_gets_the_name(&lab, &with_it);

    let resumed = said(&lab.yw(&["run", "resume", &key]));
    assert!(resumed.contains(refused), "{resumed}");
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    assert!(!calls.contains("/update-branch"), "{calls}");
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert!(log.contains(&left_there), "{log}");
}
