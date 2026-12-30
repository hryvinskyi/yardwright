//! `yw run --pull` where somebody else opened the pull request, in the repository or from a fork of it.

use std::process::Output;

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
    let told = lab.bin.join("prepared");
    let crash = lab.bin.join("crash-prepare");
    write(&lab.api, ".git/info/exclude", "config/\n");
    write(&lab.api, "config/local.toml", "key = 1\n");
    write(&lab.api, "config/more.toml", "key = 2\n");
    let copied = "copy = ['config/local.toml'";
    settings(&lab, &format!("{copied}]"));
    let prepares = format!(
        "[[run.prepare]]\nname = 'looks'\ncommand = '''\nif [ -e config ]; then echo private; else echo none; fi >> '{}'\nif [ -f '{1}' ]; then rm '{1}'; kill -9 $PPID; fi'''\n",
        told.display(),
        crash.display()
    );
    append(&lab, &prepares);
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
    let fetched = format!(
        "if [ \"$3 $5\" = 'fetch origin' ]; then exec /usr/bin/git -C \"$2\" fetch --quiet '{}' \"+refs/heads/$6:refs/remotes/origin/$6\"; fi\n",
        lab.remote().display()
    );
    before_git(&lab, &fetched);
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
