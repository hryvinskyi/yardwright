//! Files that git does not keep, copied from the checkout into a run's tree with real git.

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use yw_domain::run::copied::CopiedPaths;
use yw_run::Workplace;
use yw_run_local::{CopyError, Unfit};

use crate::trees::{Bench, branch, git, key};

pub(crate) fn paths(rows: &[&str]) -> CopiedPaths {
    CopiedPaths::parse(rows.iter().map(|row| (*row).to_owned()).collect()).unwrap()
}

/// Puts `text` in `file` of `dir` with these rights.
fn file(dir: &Path, file: &str, text: &str, mode: u32) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    set_rights(&path, mode);
}

fn set_rights(path: &Path, mode: u32) {
    fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
}

fn rights(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

/// The text and the rights of `file` in `dir`.
fn held(dir: &Path, file: &str) -> (String, u32) {
    let path = dir.join(file);
    (fs::read_to_string(&path).unwrap(), rights(&path))
}

/// A checkout that holds `config/local.toml`, and the tree of a run of it. Git ignores the folders
/// `config`, `fixtures` and `linked` in both.
fn bench() -> (Bench, Workplace) {
    let bench = Bench::new();
    let place = bench.trees.make(&key("r-1"), &branch(), "origin/main");
    let ignored = "config\nfixtures\nlinked\n";
    fs::write(bench.checkout.join(".git/info/exclude"), ignored).unwrap();
    file(&bench.checkout, "config/local.toml", "key = 1\n", 0o600);
    (bench, place.unwrap())
}

pub(crate) fn copy(
    bench: &Bench,
    tree: &Path,
    rows: &[&str],
    unfit: Unfit,
) -> Result<(), CopyError> {
    let (time, stop) = (Duration::from_secs(60), AtomicBool::new(false));
    bench
        .trees
        .copy_into(tree, &paths(rows), unfit, time, &stop)
}

#[test]
fn files_come_with_their_rights_into_the_folders_they_are_in_and_replace_what_is_there() {
    let (bench, place) = bench();
    let (checkout, tree) = (&bench.checkout, &place.tree);
    file(checkout, "fixtures/private/10:30 [a].sh", "exit 0\n", 0o750);
    file(
        checkout,
        "fixtures/private/keys/read-only.pem",
        "key\n",
        0o400,
    );
    for folder in ["", "fixtures", "fixtures/private"] {
        set_rights(&checkout.join(folder), 0o755);
    }
    set_rights(&checkout.join("fixtures/private/keys"), 0o700);
    file(tree, "config/local.toml", "key = 1234567890\n", 0o644);

    let rows = ["config/local.toml", "fixtures/private"];
    for _ in 0..2 {
        copy(&bench, tree, &rows, Unfit::StopsAll).unwrap();
        for (file, text, mode) in [
            ("config/local.toml", "key = 1\n", 0o600),
            ("fixtures/private/10:30 [a].sh", "exit 0\n", 0o750),
            ("fixtures/private/keys/read-only.pem", "key\n", 0o400),
        ] {
            assert_eq!(held(tree, file), (text.to_owned(), mode), "{file}");
        }
    }
    assert_eq!(rights(&tree.join("fixtures/private/keys")), 0o700);
    assert_eq!(fs::read_dir(tree.join("config")).unwrap().count(), 1);
    assert_eq!(git(tree, &["status", "--porcelain"]), "");
}

/// The file itself may be open to all when a folder is what keeps them out.
#[test]
fn a_copy_is_closed_to_those_whom_the_checkout_or_a_folder_in_it_keeps_from_the_file() {
    let (bench, place) = bench();
    let (checkout, tree) = (&bench.checkout, &place.tree);
    let copied = |path: &str| copy(&bench, tree, &[path], Unfit::StopsAll).unwrap();

    file(checkout, "linked", "key\n", 0o644);
    for (folder, mode) in [(0o700, 0o600), (0o705, 0o604)] {
        set_rights(checkout, folder);
        copied("linked");
        assert_eq!(rights(&tree.join("linked")), mode, "in {folder:o}");
    }

    set_rights(checkout, 0o755);
    file(tree, "fixtures/README.md", "", 0o644);
    git(tree, &["add", "--force", "fixtures/README.md"]);
    set_rights(&tree.join("fixtures"), 0o755);
    file(checkout, "fixtures/key.pem", "key\n", 0o644);
    file(checkout, "fixtures/deep/key.pem", "key\n", 0o644);
    set_rights(&checkout.join("fixtures"), 0o750);
    set_rights(&checkout.join("fixtures/deep"), 0o755);
    copied("fixtures");
    assert_eq!(rights(&tree.join("fixtures")), 0o755);
    for file in ["fixtures/key.pem", "fixtures/deep/key.pem"] {
        assert_eq!(rights(&tree.join(file)), 0o640, "{file}");
    }
    assert_eq!(rights(&tree.join("fixtures/deep")) & 0o007, 0);
}

#[test]
fn what_cannot_be_copied_is_named_and_keeps_every_file_out_unless_the_rest_is_asked_for() {
    let (bench, place) = bench();
    let (checkout, tree) = (&bench.checkout, &place.tree);
    let outside = bench.dir.path().join("outside");
    file(&outside, "key.pem", "key\n", 0o600);
    symlink(&outside, checkout.join("linked")).unwrap();
    file(checkout, "fixtures/links/key.pem", "key\n", 0o600);
    symlink(
        outside.join("key.pem"),
        checkout.join("fixtures/links/link.pem"),
    )
    .unwrap();
    fs::create_dir(checkout.join("fixtures/pipes")).unwrap();
    let pipe = checkout.join("fixtures/pipes/in");
    assert!(Command::new("mkfifo").arg(pipe).status().unwrap().success());
    file(checkout, "fixtures/nested/.git/config", "", 0o600);
    file(checkout, "notes.toml", "", 0o600);
    file(tree, "config/kept.toml", "kept\n", 0o644);
    git(tree, &["add", "--force", "config/kept.toml"]);
    file(checkout, "config/kept.toml", "", 0o600);

    for (row, why) in [
        ("config/absent.toml", "it is not in the checkout"),
        ("config/local.toml/key", "it is not in the checkout"),
        ("linked/key.pem", "linked is a link"),
        ("linked", "it is a link"),
        ("fixtures/links", "fixtures/links/link.pem: it is a link"),
        (
            "fixtures/pipes",
            "fixtures/pipes/in: it is neither a file nor a folder",
        ),
        ("fixtures/nested", "fixtures/nested/.git: it is git's own"),
        ("notes.toml", "git does not ignore it"),
        ("config/kept.toml", "git tracks it"),
    ] {
        let why = if why.starts_with(row) {
            why.to_owned()
        } else {
            format!("{row}: {why}")
        };
        let rows = ["config/local.toml", row];
        let copied = tree.join("config/local.toml");
        for (unfit, is_there) in [(Unfit::StopsAll, false), (Unfit::IsLeftOut, true)] {
            let refused = copy(&bench, tree, &rows, unfit).unwrap_err();
            assert!(matches!(refused, CopyError::Refused(_)), "{refused:?}");
            assert!(refused.to_string().ends_with(&why), "{refused}, not {why}");
            assert_eq!(copied.exists(), is_there, "{row}");
        }
        fs::remove_file(copied).unwrap();
    }
    assert_eq!(held(tree, "config/kept.toml").0, "kept\n");
    assert!(!tree.join("linked").exists() && !tree.join("notes.toml").exists());
    assert!(tree.join("fixtures/links/key.pem").exists());
}

/// A copy that is made later could not be told from a file that was there before.
#[test]
fn no_file_is_copied_into_a_tree_while_what_it_holds_cannot_be_noted() {
    let (bench, place) = bench();
    let tree = &place.tree;
    let gits_own = PathBuf::from(git(tree, &["rev-parse", "--absolute-git-dir"]));
    for unfit in [Unfit::StopsAll, Unfit::IsLeftOut] {
        set_rights(&gits_own, 0o500);
        let refused = copy(&bench, tree, &["config/local.toml"], unfit);
        set_rights(&gits_own, 0o700);
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains("could not be noted"), "{refused}");
        assert!(!tree.join("config").exists(), "{unfit:?}");
    }
}

#[test]
fn nothing_is_written_through_a_link_of_the_branch_or_over_something_else_than_a_file() {
    let (bench, place) = bench();
    let tree = &place.tree;
    let outside = bench.dir.path().join("outside");
    file(&outside, "local.toml", "theirs\n", 0o600);
    let (folder, there) = (tree.join("config"), tree.join("config/local.toml"));
    type Stands<'a> = &'a dyn Fn();
    let cases: [(Stands, &str); 4] = [
        (
            &|| symlink(&outside, &folder).unwrap(),
            "config is a link in the tree",
        ),
        (
            &|| {
                fs::create_dir(&folder).unwrap();
                symlink(outside.join("local.toml"), &there).unwrap();
            },
            "it is a link in the tree",
        ),
        (
            &|| fs::write(&folder, "").unwrap(),
            "config is no folder in the tree",
        ),
        (
            &|| fs::create_dir_all(&there).unwrap(),
            "it is no file in the tree",
        ),
    ];
    for (stands, why) in cases {
        stands();
        let refused = copy(&bench, tree, &["config/local.toml"], Unfit::StopsAll);
        let refused = refused.unwrap_err().to_string();
        assert!(
            refused.ends_with(&format!("config/local.toml: {why}")),
            "{refused}"
        );
        assert_eq!(held(&outside, "local.toml").0, "theirs\n");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        if folder.is_symlink() || folder.is_file() {
            fs::remove_file(&folder).unwrap();
        } else {
            fs::remove_dir_all(&folder).unwrap();
        }
    }
}

#[test]
fn a_name_that_git_could_read_as_a_pattern_over_a_tracked_file_is_only_a_name() {
    let (bench, place) = bench();
    let tree = &place.tree;
    file(tree, "fixtures/a.pem", "kept\n", 0o644);
    git(tree, &["add", "--force", "fixtures/a.pem"]);
    file(&bench.checkout, "fixtures/[ab]*.pem", "key\n", 0o600);
    copy(&bench, tree, &["fixtures/[ab]*.pem"], Unfit::StopsAll).unwrap();
    assert_eq!(held(tree, "fixtures/[ab]*.pem").0, "key\n");
    assert_eq!(held(tree, "fixtures/a.pem").0, "kept\n");
}

/// Its files are another repository's.
#[test]
fn a_file_in_a_submodule_is_not_copied_and_keeps_no_other_out() {
    let (bench, place) = bench();
    let tree = &place.tree;
    let submodule = format!("160000,{},fixtures", place.base);
    git(tree, &["update-index", "--add", "--cacheinfo", &submodule]);
    file(&bench.checkout, "fixtures/key.pem", "key\n", 0o600);
    let rows = ["config/local.toml", "fixtures"];
    let refused = copy(&bench, tree, &rows, Unfit::IsLeftOut).unwrap_err();
    assert!(
        refused
            .to_string()
            .ends_with(": fixtures/key.pem: fixtures is a submodule"),
        "{refused}"
    );
    assert!(!tree.join("fixtures").exists());
    assert_eq!(held(tree, "config/local.toml").0, "key = 1\n");
}

/// One name in two forms, which some disks take for one file.
const COMPOSED: &str = "fixtures/cl\u{e9}.pem";
const DECOMPOSED: &str = "fixtures/cle\u{301}.pem";

/// Has git ignore what `rule` names and nothing else, and puts `name` into the checkout, whose disk keeps
/// it in the form it has here.
fn only_ignored_by(bench: &Bench, rule: &str, name: &str) {
    fs::write(bench.checkout.join(".git/info/exclude"), rule).unwrap();
    file_as_it_is(&bench.checkout, name);
}

fn file_as_it_is(checkout: &Path, name: &str) {
    file(checkout, name, "key\n", 0o600);
    let mut kept = fs::read_dir(checkout.join("fixtures")).unwrap();
    let kept = kept.next().unwrap().unwrap().file_name();
    assert_eq!(Path::new("fixtures").join(kept), Path::new(name));
}

/// Copies the folder that `name` is in, which must bring it into the tree when `is_ignored`, and must be
/// refused because git does not ignore it otherwise.
fn copied_only_when(is_ignored: bool, bench: &Bench, tree: &Path, name: &str) {
    let copied = copy(bench, tree, &["fixtures"], Unfit::StopsAll);
    if is_ignored {
        copied.unwrap();
        assert_eq!(held(tree, name).0, "key\n");
    } else {
        let refused = copied.unwrap_err().to_string();
        let why = format!(": {name}: git does not ignore it");
        assert!(refused.ends_with(&why), "{refused}");
    }
}

#[test]
fn a_rule_that_names_a_file_in_the_form_git_composes_ignores_it() {
    let (bench, place) = bench();
    only_ignored_by(&bench, COMPOSED, DECOMPOSED);
    let ask = ["config", "--type=bool", "--default=false", "--get"];
    let setting = [&ask[..], &["core.precomposeUnicode"]].concat();
    let git_composes = cfg!(target_os = "macos") && git(&bench.checkout, &setting) == "true";
    copied_only_when(git_composes, &bench, &place.tree, DECOMPOSED);
}

/// The full composing would put another letter in its place.
#[test]
fn a_rule_that_names_a_letter_which_git_leaves_as_it_is_ignores_the_file() {
    let (bench, place) = bench();
    let name = "fixtures/10k\u{2126}.toml";
    only_ignored_by(&bench, name, name);
    copied_only_when(true, &bench, &place.tree, name);
}

/// A repository keeps the setting when it is taken to a system whose git composes nothing.
#[test]
fn a_file_is_asked_about_by_the_name_git_has_for_it_whatever_the_setting_says() {
    for setting in ["true", "false"] {
        let (bench, place) = bench();
        git(
            &bench.checkout,
            &["config", "core.precomposeUnicode", setting],
        );
        only_ignored_by(&bench, DECOMPOSED, DECOMPOSED);
        let git_composes = cfg!(target_os = "macos") && setting == "true";
        copied_only_when(!git_composes, &bench, &place.tree, DECOMPOSED);
    }
}

#[test]
fn a_file_that_git_tracks_and_the_tree_lacks_is_not_copied_there_under_any_form_of_its_name() {
    for tracked in [COMPOSED, DECOMPOSED] {
        let (bench, place) = bench();
        let tree = &place.tree;
        file(tree, tracked, "kept\n", 0o644);
        // Git keeps the name as it is given, and the disk is the same whatever git composes.
        git(tree, &["config", "core.precomposeUnicode", "false"]);
        git(tree, &["add", "--force", tracked]);
        git(tree, &["commit", "-q", "--no-verify", "-m", "Tracked"]);
        let listed = git(tree, &["ls-files", "-z", "fixtures"]);
        assert_eq!(listed.trim_end_matches('\0'), tracked);
        fs::remove_file(tree.join(tracked)).unwrap();
        file_as_it_is(&bench.checkout, DECOMPOSED);
        let refused = copy(&bench, tree, &["fixtures"], Unfit::StopsAll);
        let refused = refused.expect_err(tracked).to_string();
        let why = format!(": {DECOMPOSED}: git tracks it");
        assert!(refused.ends_with(&why), "{refused}");
        assert!(!tree.join(DECOMPOSED).exists());
    }
}

/// A disk that tells the two names apart has the file outside the submodule.
#[test]
fn a_submodule_is_known_by_the_name_that_the_disk_gives_its_folder() {
    let (bench, place) = bench();
    let tree = &place.tree;
    let submodule = format!("160000,{},Fixtures", place.base);
    git(tree, &["update-index", "--add", "--cacheinfo", &submodule]);
    fs::create_dir(tree.join("Fixtures")).unwrap();
    let is_one_folder = tree.join("fixtures").exists();
    file(&bench.checkout, "fixtures/key.pem", "key\n", 0o600);
    let copied = copy(&bench, tree, &["fixtures/key.pem"], Unfit::StopsAll);
    if is_one_folder {
        let refused = copied.unwrap_err().to_string();
        assert!(
            refused.ends_with(": fixtures/key.pem: Fixtures is a submodule"),
            "{refused}"
        );
    } else {
        copied.unwrap();
    }
    assert_eq!(tree.join("fixtures/key.pem").exists(), !is_one_folder);
}

/// On a disk that takes both spellings for one file, git tracks it by the one it has there.
#[cfg(target_os = "macos")]
#[test]
fn a_tracked_file_is_not_replaced_under_another_spelling_of_its_name() {
    let (bench, place) = bench();
    let tree = &place.tree;
    file(tree, "Config/Local.toml", "kept\n", 0o644);
    git(tree, &["add", "--force", "Config/Local.toml"]);
    let refused = copy(&bench, tree, &["config/local.toml"], Unfit::StopsAll);
    let refused = refused.unwrap_err().to_string();
    assert!(refused.ends_with("git tracks it"), "{refused}");
    assert_eq!(held(tree, "Config/Local.toml").0, "kept\n");
}
