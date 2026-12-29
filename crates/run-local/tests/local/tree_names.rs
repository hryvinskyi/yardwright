//! The names of the files of a tree, listed with real git.

use std::fs::{self, File, Permissions};
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use tempfile::TempDir;

use yw_domain::commit::CommitSha;
use yw_domain::run::tree_files::{SoughtName, TreeFiles};
use yw_run_local::{Unfit, named_files};

use crate::copied_files::copy;
use crate::trees::{Bench, branch, git, key};

/// The names a list tells, and whether it says that these are all.
fn told(files: Option<TreeFiles>) -> (Vec<String>, bool) {
    let told = serde_json::to_value(files.unwrap()).unwrap();
    let names = told["names"].as_array().unwrap().iter();
    let names = names.map(|name| name.as_str().unwrap().to_owned());
    (names.collect(), told["whole"].as_bool().unwrap())
}

fn all(tree: &Path) -> (Vec<String>, bool) {
    told(named_files(tree, None, None, in_time()))
}

fn sought(tree: &Path, word: &str) -> (Vec<String>, bool) {
    let word = SoughtName::parse(word).unwrap();
    told(named_files(tree, None, Some(&word), in_time()))
}

fn in_time() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

fn write(dir: &Path, name: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "Text\n").unwrap();
}

/// Has git read `input` in `dir`.
fn fed(dir: &Path, arguments: &[&str], input: &[u8]) {
    let mut git = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(arguments)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    git.stdin.take().unwrap().write_all(input).unwrap();
    assert!(git.wait().unwrap().success(), "git {arguments:?}");
}

/// Has git track files of these names that the tree does not hold and that do not count as deleted, as in
/// a checkout of a part of a repository.
fn tracked_without_a_file<N: AsRef<[u8]>>(dir: &Path, names: &[N]) {
    let blob = git(dir, &["hash-object", "-w", "refund.rs"]);
    let (mut entries, mut listed) = (Vec::new(), Vec::new());
    for name in names {
        entries.extend_from_slice(format!("100644 {blob} 0\t").as_bytes());
        for bytes in [&mut entries, &mut listed] {
            bytes.extend_from_slice(name.as_ref());
            bytes.push(0);
        }
    }
    fed(dir, &["update-index", "-z", "--index-info"], &entries);
    let skipped = ["update-index", "--skip-worktree", "-z", "--stdin"];
    fed(dir, &skipped, &listed);
}

#[test]
fn files_that_git_tracks_and_new_ones_are_named_once_and_none_that_is_gone_ignored_or_of_another_repository()
 {
    let bench = Bench::new();
    for name in ["gone.rs", "both.rs"] {
        write(&bench.remote, name);
    }
    git(&bench.remote, &["add", "."]);
    git(&bench.remote, &["commit", "-q", "-m", "Second"]);
    let made = bench.trees.make(&key("r-1"), &branch(), "origin/main");
    let tree = made.unwrap().tree;
    fs::write(bench.checkout.join(".git/info/exclude"), "config\n").unwrap();
    write(&bench.checkout, "config/local.toml");
    copy(&bench, &tree, &["config/local.toml"], Unfit::StopsAll).unwrap();
    assert!(tree.join("config/local.toml").exists());

    write(&tree, "notes/round.md");
    fs::remove_file(tree.join("gone.rs")).unwrap();
    let remote = bench.remote.to_str().unwrap();
    git(&tree, &["clone", "-q", remote, "cloned"]);
    let submodule = format!("160000,{},vendored", "a".repeat(40));
    git(&tree, &["update-index", "--add", "--cacheinfo", &submodule]);
    fs::create_dir(tree.join("vendored")).unwrap();
    // As a merge leaves a file that both sides changed.
    let blob = git(&tree, &["rev-parse", "HEAD:both.rs"]);
    let sides = [1, 2, 3].map(|side| format!("100644 {blob} {side}\tboth.rs\n"));
    let conflict = format!("0 {}\tboth.rs\n{}", "0".repeat(40), sides.concat());
    fed(
        &tree,
        &["update-index", "--index-info"],
        conflict.as_bytes(),
    );

    let (mut names, whole) = all(&tree);
    names.sort();
    assert_eq!(names, ["both.rs", "notes/round.md", "refund.rs"]);
    assert!(whole);
}

#[test]
fn a_name_is_told_as_it_is_unless_it_hides_something_or_is_no_path_of_a_repository() {
    let dir = &Bench::new().remote;
    let kept = ["<b>.md", "`x`.md", "fees.rs", "а ї.md", "два слова.md"];
    let left_out = ["fees\u{e0061}.rs", "two\nlines.md", "back\\slash.md"];
    for name in kept.iter().chain(&left_out) {
        write(dir, name);
    }
    tracked_without_a_file(dir, &[b"no\xfftext.md"]);
    let all_named = [&kept[..], &["refund.rs"]].concat();
    assert_eq!(
        all(dir),
        (all_named.into_iter().map(str::to_owned).collect(), true)
    );
}

/// Adds to `main` a commit for each of `commits`, with a new file of each name in it.
fn commits(dir: &Path, commits: &[&[&str]]) {
    let mut stream = String::new();
    for (number, names) in commits.iter().enumerate() {
        stream.push_str("commit refs/heads/main\n");
        stream.push_str("committer Alice <alice@example.com> 1700000000 +0000\ndata 0\n");
        if number == 0 {
            stream.push_str("from refs/heads/main^0\n");
        }
        for name in *names {
            stream.push_str(&format!("M 100644 inline {name}\ndata 0\n\n"));
        }
    }
    fed(dir, &["fast-import", "--quiet"], stream.as_bytes());
    git(dir, &["reset", "-q", "--hard"]);
}

#[test]
fn what_changed_comes_first_then_the_files_of_the_last_100_commits_and_then_the_rest() {
    let dir = &Bench::new().remote;
    let mut history: Vec<&[&str]> = vec![&["c.rs", "a.rs", "b.rs"], &["z-hundredth.rs"]];
    history.extend([&[][..]; 97]);
    history.extend([&["n-before.rs"][..], &["m-last.rs"]]);
    commits(dir, &history);
    write(dir, "b.rs");
    write(dir, "x-new.rs");

    let base = CommitSha::parse(&git(dir, &["rev-parse", "HEAD^"])).unwrap();
    let rest = ["n-before.rs", "z-hundredth.rs", "a.rs", "c.rs", "refund.rs"];
    let since_the_base = named_files(dir, Some(&base), None, in_time());
    let changed = [&["b.rs", "m-last.rs", "x-new.rs"][..], &rest].concat();
    assert_eq!(told(since_the_base).0, changed);
    let changed = [&["b.rs", "x-new.rs", "m-last.rs"][..], &rest].concat();
    assert_eq!(all(dir).0, changed);
}

/// A disk may keep a letter as two characters where a person types one.
#[test]
fn a_word_is_looked_for_in_the_whole_path_whatever_its_case_and_the_form_of_its_letters() {
    let dir = &Bench::new().remote;
    let in_two = "docs/ПОДІ\u{418}\u{306}/a.md";
    let in_one = "docs/поді\u{439}.md";
    tracked_without_a_file(dir, &[in_two, in_one]);
    for word in ["Поді\u{439}", "Поді\u{438}\u{306}"] {
        let (mut names, whole) = sought(dir, word);
        names.sort();
        assert_eq!(
            (names, whole),
            (vec![in_two.to_owned(), in_one.to_owned()], true),
            "{word}"
        );
    }
    assert_eq!(sought(dir, "invoice"), (Vec::new(), true));
}

#[test]
fn a_list_ends_with_5000_names_or_256_kib_of_them_and_says_then_that_it_is_not_whole() {
    let dir = &Bench::new().remote;
    let names: Vec<String> = (0..5000).map(|n| format!("bill-{n}.rs")).collect();
    tracked_without_a_file(dir, &names);
    let (cut, whole) = all(dir);
    assert_eq!((cut.len(), whole), (5000, false));
    assert_eq!(sought(dir, "refund"), (vec!["refund.rs".to_owned()], true));
    fs::remove_file(dir.join("refund.rs")).unwrap();
    let (names, whole) = all(dir);
    assert_eq!((names.len(), whole), (5000, true));

    let dir = &Bench::new().remote;
    // 64 of them are 256 KiB.
    let long = |n: usize| {
        format!(
            "{n:02}{}",
            format!("/{}", "x".repeat(126)).repeat(32) + &"y".repeat(30)
        )
    };
    let names: Vec<String> = (0..64).map(long).collect();
    assert_eq!(names[0].len() * names.len(), 256 * 1024);
    tracked_without_a_file(dir, &names);
    assert_eq!(all(dir), (names.clone(), false));
    fs::remove_file(dir.join("refund.rs")).unwrap();
    assert_eq!(all(dir), (names, true));
}

#[test]
fn a_repository_without_a_commit_has_files_to_name() {
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["init", "-q"]);
    for name in ["b.rs", "a.rs"] {
        write(dir.path(), name);
    }
    git(dir.path(), &["add", "."]);
    write(dir.path(), "new.rs");
    let names = ["new.rs", "a.rs", "b.rs"].map(str::to_owned);
    assert_eq!(all(dir.path()), (names.to_vec(), true));
}

#[test]
fn there_is_no_list_once_the_time_is_over_or_where_no_repository_is() {
    let bench = Bench::new();
    assert_eq!(named_files(&bench.remote, None, None, Instant::now()), None);
    let nowhere = bench.dir.path().join("nowhere");
    assert_eq!(named_files(&nowhere, None, None, in_time()), None);
}

/// A program that writes down in `<name>-ran` that it was started, and then does what `then` says.
fn program(dir: &Path, name: &str, then: &str) -> PathBuf {
    let path = dir.join(name);
    let ran = dir.join(format!("{name}-ran"));
    fs::write(
        &path,
        format!("#!/bin/sh\necho >> {}\n{then}\n", ran.display()),
    )
    .unwrap();
    fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    path
}

/// An agent can write what git reads its settings from.
#[test]
fn no_program_that_the_settings_of_the_repository_name_is_started() {
    let bench = Bench::new();
    let (dir, beside) = (&bench.remote, bench.dir.path());
    let signs = "cat > /dev/null\necho '[GNUPG:] SIG_CREATED ' >&2\n\
                 echo '-----BEGIN PGP SIGNATURE-----'\necho '-----END PGP SIGNATURE-----'";
    let programs = [
        (
            "core.fsmonitor",
            program(beside, "watches", "printf 'token\\0/\\0'"),
        ),
        ("gpg.program", program(beside, "verifies", signs)),
        (
            "filter.of-an-agent.clean",
            program(beside, "filters", "cat"),
        ),
    ];
    let ran = || {
        let ran = ["watches-ran", "verifies-ran", "filters-ran"].map(|ran| beside.join(ran));
        let was = ran.each_ref().map(|ran| ran.exists());
        for ran in ran.iter().filter(|ran| ran.exists()) {
            fs::remove_file(ran).unwrap();
        }
        was
    };
    // Git reads a file again that is as young as its index.
    let file = File::options()
        .write(true)
        .open(dir.join("refund.rs"))
        .unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(3600))
        .unwrap();
    git(dir, &["update-index", "refund.rs"]);
    write(dir, ".gitattributes");
    fs::write(dir.join(".gitattributes"), "*.rs filter=of-an-agent\n").unwrap();
    git(dir, &["config", "gpg.format", "openpgp"]);
    git(dir, &["config", "log.showSignature", "true"]);
    for (setting, program) in &programs {
        git(dir, &["config", setting, program.to_str().unwrap()]);
    }
    git(
        dir,
        &["commit", "-q", "-S", "--allow-empty", "-m", "Signed"],
    );
    ran();

    let names = [".gitattributes", "refund.rs"].map(str::to_owned);
    assert_eq!(all(dir), (names.to_vec(), true));
    assert_eq!(ran(), [false; 3]);
    git(dir, &["log", "--name-only"]);
    git(dir, &["diff-index", "--name-only", "HEAD"]);
    assert_eq!(
        ran(),
        [true; 3],
        "git starts them when nothing keeps it from that"
    );
}

#[test]
fn what_a_partial_clone_lacks_is_not_brought_from_its_remote() {
    let bench = Bench::new();
    write(&bench.remote, "round.rs");
    git(&bench.remote, &["add", "."]);
    git(&bench.remote, &["commit", "-q", "-m", "Second"]);
    git(&bench.remote, &["config", "uploadpack.allowFilter", "true"]);
    git(
        &bench.remote,
        &["config", "uploadpack.allowAnySHA1InWant", "true"],
    );
    let beside = bench.dir.path();
    let address = format!("file://{}", bench.remote.display());
    git(
        beside,
        &["clone", "-q", "--filter=tree:0", &address, "partial"],
    );
    let dir = beside.join("partial");
    let serves = program(beside, "serves", "exec git-upload-pack \"$@\"");
    let setting = [
        "config",
        "remote.origin.uploadpack",
        serves.to_str().unwrap(),
    ];
    git(&dir, &setting);

    let names = ["refund.rs", "round.rs"].map(str::to_owned);
    assert_eq!(all(&dir), (names.to_vec(), true));
    let ran = beside.join("serves-ran");
    assert!(!ran.exists());
    git(&dir, &["log", "--name-only"]);
    assert!(
        ran.exists(),
        "git brings it when nothing keeps it from that"
    );
}
