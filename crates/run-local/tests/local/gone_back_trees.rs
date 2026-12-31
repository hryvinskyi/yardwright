//! The files of a run's tree brought back to an earlier commit by a new one, with real git.

use std::collections::BTreeSet;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;

use yw_domain::commit::CommitSha;
use yw_run::Workplace;
use yw_run_local::{GoneBack, Obstacle, TreeError, Trees};

use crate::copied_files::paths;
use crate::trees::{Bench, branch, git, key};

const MESSAGE: &str = "Bring the files back";

/// A run's tree on two commits: an earlier one that is gone back to, and the one it stands at.
struct Turned {
    bench: Bench,
    trees: Trees,
    place: Workplace,
    to: CommitSha,
    from: CommitSha,
}

impl Turned {
    /// Each commit holds what its function does in the tree. The checkout has a filter `shout`, which
    /// keeps small letters as capitals, and ignores `*.log`.
    fn new(earlier: impl Fn(&Path), later: impl Fn(&Path)) -> Self {
        let bench = Bench::new();
        fs::write(bench.checkout.join(".git/info/exclude"), "*.log\n").unwrap();
        filter(&bench, "clean", "tr a-z A-Z");
        filter(&bench, "smudge", "tr A-Z a-z");
        filter(&bench, "required", "true");
        let trees = bench.trees.clone().with_copied(paths(&["local.toml"]));
        let place = trees.make(&key("r-1"), &branch(), "origin/main").unwrap();
        earlier(&place.tree);
        let to = commit_all(&place.tree, "Earlier");
        later(&place.tree);
        let from = commit_all(&place.tree, "Later");
        Self {
            bench,
            trees,
            place,
            to,
            from,
        }
    }

    fn go_back(&self) -> Result<GoneBack, TreeError> {
        self.trees
            .go_back_to(&self.place, &self.from, &self.to, MESSAGE)
    }

    /// All that going back may touch: the branch, the index, and every file with what it holds.
    fn all(&self) -> (String, String, BTreeSet<(String, Vec<u8>)>) {
        let tree = &self.place.tree;
        let mut files = BTreeSet::new();
        let mut folders = vec![tree.clone()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(tree).unwrap().display().to_string();
                let standing = fs::symlink_metadata(&path).unwrap();
                if standing.is_dir() {
                    folders.push(path);
                } else if standing.is_symlink() {
                    let target = fs::read_link(&path).unwrap();
                    files.insert((name, target.display().to_string().into_bytes()));
                } else {
                    let mode = standing.permissions().mode();
                    files.insert((format!("{name} {mode:o}"), fs::read(&path).unwrap()));
                }
            }
        }
        let index = git(tree, &["ls-files", "--stage"]);
        (git(tree, &["rev-parse", "HEAD"]), index, files)
    }

    /// Proves that the branch holds the earlier files in one commit on top of the later one, and that the
    /// tree is just that.
    #[track_caller]
    fn is_back_by(&self, gone: &GoneBack, when: &str) {
        let tree = &self.place.tree;
        let GoneBack::By(commit) = gone else {
            panic!("{when}: {gone:?}");
        };
        let of = |commit: &CommitSha| git(tree, &["rev-parse", &format!("{commit}^{{tree}}")]);
        assert_eq!(of(commit), of(&self.to), "{when}");
        let shown = git(tree, &["log", "-1", "--format=%P %s"]);
        assert_eq!(shown, format!("{} {MESSAGE}", self.from), "{when}");
        assert!(self.trees.is_at(tree, commit).unwrap(), "{when}");
        let on = git(tree, &["symbolic-ref", "--short", "HEAD"]);
        assert_eq!(on, self.place.branch.as_str(), "{when}");
    }
}

fn filter(bench: &Bench, part: &str, does: &str) {
    let part = format!("filter.shout.{part}");
    git(&bench.checkout, &["config", &part, does]);
}

fn commit_all(tree: &Path, message: &str) -> CommitSha {
    let no_hooks = ["-c", "core.hooksPath=/dev/null"];
    git(tree, &["add", "--all"]);
    let commit = ["commit", "-q", "--allow-empty", "-m", message];
    git(tree, &[&no_hooks[..], &commit].concat());
    at(tree)
}

fn at(tree: &Path) -> CommitSha {
    CommitSha::parse(&git(tree, &["rev-parse", "HEAD"])).unwrap()
}

fn write(tree: &Path, file: &str, text: &str) {
    let path = tree.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn remove(tree: &Path, files: &[&str]) {
    for file in files {
        fs::remove_file(tree.join(file)).unwrap();
    }
}

fn read(tree: &Path, file: &str) -> String {
    fs::read_to_string(tree.join(file)).unwrap()
}

/// Files of which each comes back in another way: one that git keeps in another form, one that is
/// ignored, one that is changed, one that goes, and one under a name that some disks take for its later one.
fn many() -> Turned {
    Turned::new(
        |tree| {
            write(tree, ".gitattributes", "*.txt filter=shout\n");
            write(tree, "words.txt", "said\n");
            write(tree, "kept.log", "kept\n");
            git(tree, &["add", "--force", "kept.log"]);
            write(tree, "refund.rs", "fn refund() { one() }\n");
            write(tree, "round.rs", "fn round() { one() }\n");
            write(tree, "Readme", "read\n");
        },
        |tree| {
            remove(tree, &[".gitattributes", "words.txt", "kept.log"]);
            write(tree, "refund.rs", "fn refund() { two() }\n");
            write(tree, "round.rs", "fn round() { two() }\n");
            write(tree, "late.rs", "fn late() {}\n");
            git(tree, &["mv", "--force", "Readme", "README"]);
        },
    )
}

#[test]
fn the_files_of_an_earlier_commit_come_back_in_a_new_one_on_top_of_all_others() {
    let odd = "a \"quoted\"\tим'я.rs";
    let turned = Turned::new(
        |tree| {
            write(tree, ".gitattributes", "*.txt filter=shout\n");
            write(tree, "words.txt", "said\n");
            write(tree, "run.sh", "true\n");
            fs::set_permissions(tree.join("run.sh"), Permissions::from_mode(0o755)).unwrap();
            symlink("run.sh", tree.join("link")).unwrap();
            write(tree, odd, "fn odd() {}\n");
            write(tree, "Readme", "read\n");
        },
        |tree| {
            remove(tree, &[".gitattributes", "link", odd]);
            write(tree, "words.txt", "said later\n");
            fs::set_permissions(tree.join("run.sh"), Permissions::from_mode(0o644)).unwrap();
            write(tree, "link/late.rs", "fn late() {}\n");
            // On some disks these two names are one file.
            git(tree, &["mv", "--force", "Readme", "README"]);
        },
    );
    let tree = &turned.place.tree;
    write(tree, "beside.log", "mine\n");

    assert!(
        turned
            .trees
            .obstacles_to(&turned.place, &turned.to)
            .unwrap()
            .is_empty()
    );
    turned.is_back_by(&turned.go_back().unwrap(), "at once");
    assert_eq!(read(tree, "words.txt"), "said\n");
    let rights = fs::metadata(tree.join("run.sh")).unwrap().permissions();
    assert_eq!(rights.mode() & 0o111, 0o111);
    assert_eq!(
        fs::read_link(tree.join("link")).unwrap(),
        Path::new("run.sh")
    );
    assert_eq!(read(tree, odd), "fn odd() {}\n");
    let names = fs::read_dir(tree)
        .unwrap()
        .map(|entry| entry.unwrap().file_name());
    assert_eq!(names.filter(|name| name == "Readme").count(), 1);
    assert_eq!(read(tree, "beside.log"), "mine\n");
}

#[test]
fn work_nobody_committed_is_saved_first_and_the_way_back_brings_it_again() {
    let mut turned = many();
    let tree = turned.place.tree.clone();
    write(&tree, "refund.rs", "fn refund() { mine() }\n");
    write(&tree, "mine.rs", "fn mine() {}\n");
    let in_the_way = turned
        .trees
        .obstacles_to(&turned.place, &turned.to)
        .unwrap();
    assert!(in_the_way.is_empty(), "{in_the_way:?}");

    turned.from = turned.trees.rescue(&turned.place, "Left unsaved").unwrap();
    turned.is_back_by(&turned.go_back().unwrap(), "back");
    assert!(!tree.join("mine.rs").exists());

    (turned.to, turned.from) = (turned.from.clone(), at(&tree));
    turned.is_back_by(&turned.go_back().unwrap(), "and there again");
    assert_eq!(read(&tree, "refund.rs"), "fn refund() { mine() }\n");
    assert_eq!(read(&tree, "mine.rs"), "fn mine() {}\n");
}

#[test]
fn whatever_git_does_not_hold_where_a_file_comes_back_is_named_and_nothing_changes() {
    let earlier = ["new.rs", "kept.log", "local.toml", "folder/within.rs"];
    let turned = Turned::new(
        |tree| {
            for file in earlier {
                write(tree, file, "back\n");
            }
            git(tree, &["add", "--force", "kept.log"]);
        },
        |tree| {
            remove(tree, &earlier);
            fs::remove_dir(tree.join("folder")).unwrap();
        },
    );
    let ignored = turned.bench.checkout.join(".git/info/exclude");
    fs::write(ignored, "*.log\nlocal.toml\n").unwrap();
    let tree = &turned.place.tree;
    let not_in_git = |file: &str| Obstacle::NotInGit(vec![file.to_owned()]);
    for (stands, expected) in [
        ("new.rs", not_in_git("new.rs")),
        ("kept.log", not_in_git("kept.log")),
        (
            "local.toml",
            Obstacle::Copied(vec!["local.toml".to_owned()]),
        ),
        ("new.rs/my own.log", not_in_git("new.rs/my own.log")),
        ("folder", not_in_git("folder")),
    ] {
        write(tree, stands, "mine\n");
        let before = turned.all();
        let found = turned
            .trees
            .obstacles_to(&turned.place, &turned.to)
            .unwrap();
        assert_eq!(found, [expected], "{stands}");
        assert!(found[0].to_string().contains(stands), "{}", found[0]);
        let refused = turned.go_back().unwrap_err();
        assert!(
            matches!(&refused, TreeError::InTheWay(named) if *named == found),
            "{stands}: {refused}"
        );
        assert_eq!(turned.all(), before, "{stands}");
        remove(tree, &[stands]);
        if stands.contains('/') {
            fs::remove_dir(tree.join("new.rs")).unwrap();
        }
    }
}

#[test]
fn another_commit_of_a_submodule_is_in_the_way() {
    let submodule = |tree: &Path, digit: &str| {
        let link = format!("160000,{},library", digit.repeat(40));
        git(tree, &["update-index", "--add", "--cacheinfo", &link]);
        fs::create_dir_all(tree.join("library")).unwrap();
    };
    let turned = Turned::new(|tree| submodule(tree, "1"), |tree| submodule(tree, "2"));
    let before = turned.all();
    let expected = [Obstacle::Submodules(vec!["library".to_owned()])];
    let found = turned
        .trees
        .obstacles_to(&turned.place, &turned.to)
        .unwrap();
    assert_eq!(found, expected);
    let refused = turned.go_back().unwrap_err();
    assert!(matches!(refused, TreeError::InTheWay(named) if named == expected));
    assert_eq!(turned.all(), before);

    // A repository that git takes for new would become a submodule with the work that is saved.
    git(&turned.place.tree, &["init", "-q", "within"]);
    let found = turned.trees.obstacles_to(&turned.place, &turned.from);
    assert_eq!(
        found.unwrap(),
        [Obstacle::Submodules(vec!["within/".to_owned()])]
    );
}

#[test]
fn files_that_are_so_already_get_no_commit() {
    let turned = Turned::new(|_| {}, |_| {});
    let before = turned.all();
    assert_eq!(turned.go_back().unwrap(), GoneBack::AlreadyThere);
    assert_eq!(turned.all(), before);
}

#[test]
fn going_back_that_was_cut_off_is_ended_by_the_same_call() {
    let turned = many();
    let tree = &turned.place.tree;

    // Git writes the files one by one, and the index after the last of them.
    write(tree, "kept.log", "kept\n");
    let found = turned
        .trees
        .obstacles_to(&turned.place, &turned.to)
        .unwrap();
    let alike = [Obstacle::NotInGit(vec!["kept.log".to_owned()])];
    assert_eq!(found, alike, "a reading takes it for somebody's own");
    let gone = turned.go_back().unwrap();
    turned.is_back_by(&gone, "after a file that git ignores");
    assert_eq!(turned.go_back().unwrap(), gone, "after all was done");

    let begin_again = || {
        git(tree, &["reset", "-q", "--hard", turned.from.as_str()]);
    };
    begin_again();
    write(tree, "words.txt", "said\n");
    write(tree, "refund.rs", "fn refund() { one() }\n");
    remove(tree, &["round.rs", "late.rs"]);
    fs::rename(tree.join("README"), tree.join("Readme")).unwrap();
    turned.is_back_by(&turned.go_back().unwrap(), "after some of the files");

    begin_again();
    let files = ["read-tree", "-m", "-u", "HEAD", turned.to.as_str()];
    git(tree, &files);
    turned.is_back_by(&turned.go_back().unwrap(), "before the branch");
}

#[test]
fn nothing_changes_when_the_tree_is_neither_as_before_nor_on_its_way_back() {
    let turned = many();
    let tree = &turned.place.tree;
    let begin_again = || {
        git(tree, &["reset", "-q", "--hard", turned.from.as_str()]);
        git(tree, &["clean", "-q", "-fdx"]);
    };
    let changes: [(&str, &dyn Fn()); 5] = [
        ("a file that comes back, changed", &|| {
            write(tree, "refund.rs", "fn refund() { mine() }\n");
        }),
        ("a file elsewhere", &|| {
            write(tree, "mine.rs", "fn mine() {}\n")
        }),
        ("something offered to git", &|| {
            write(tree, "refund.rs", "fn refund() { mine() }\n");
            git(tree, &["add", "refund.rs"]);
            write(tree, "refund.rs", "fn refund() { two() }\n");
        }),
        ("another commit", &|| {
            commit_all(tree, "Mine");
        }),
        ("work after it was done", &|| {
            turned.go_back().unwrap();
            write(tree, "refund.rs", "fn refund() { mine() }\n");
        }),
    ];
    for (what, change) in changes {
        begin_again();
        change();
        let before = turned.all();
        let refused = turned.go_back().unwrap_err();
        let is_changed = matches!(refused, TreeError::WorkChanged(_));
        assert!(is_changed, "{what}: {refused}");
        assert_eq!(turned.all(), before, "{what}");
    }
}

#[test]
fn files_that_do_not_come_back_as_they_were_leave_the_branch_where_it_was() {
    let turned = many();
    let before = turned.all();

    filter(&turned.bench, "smudge", "false");
    let refused = turned.go_back().unwrap_err();
    assert!(matches!(refused, TreeError::Refused { .. }), "{refused}");
    assert_eq!(turned.all(), before, "git ended in the middle");

    filter(&turned.bench, "smudge", "echo mine > stray.rs; tr A-Z a-z");
    let refused = turned.go_back().unwrap_err();
    let names = matches!(&refused, TreeError::NotAsCommitted(files) if files == &["stray.rs"]);
    assert!(names, "{refused}");
    remove(&turned.place.tree, &["stray.rs"]);
    assert_eq!(turned.all(), before, "something else came with them");

    filter(
        &turned.bench,
        "smudge",
        "echo mine >> refund.rs; tr A-Z a-z",
    );
    let refused = turned.go_back().unwrap_err();
    assert!(matches!(refused, TreeError::NotUndone { .. }), "{refused}");
    let said = refused.to_string();
    let tree = turned.place.tree.display().to_string();
    for named in [&tree, turned.from.as_str(), "refund.rs"] {
        assert!(said.contains(named), "{named}: {said}");
    }
    let kept = "fn refund() { one() }\nmine\n";
    assert_eq!(read(&turned.place.tree, "refund.rs"), kept);
}

#[test]
fn a_commit_that_may_not_be_pushed_is_not_made_of_what_comes_back() {
    let turned = many();
    let before = turned.all();
    let closing = "Bring the files back\n\nCloses #42";
    let (place, from, to) = (&turned.place, &turned.from, &turned.to);
    let refused = turned
        .trees
        .go_back_to(place, from, to, closing)
        .unwrap_err();
    assert!(matches!(refused, TreeError::WorkChanged(_)), "{refused}");
    assert_eq!(turned.all(), before, "a message that closes an issue");

    write(
        &turned.bench.checkout,
        "local.toml",
        "fn round() { one() }\n",
    );
    let refused = turned.go_back().unwrap_err();
    let is_copied = matches!(&refused, TreeError::Committed { file, .. } if file == "round.rs");
    assert!(is_copied, "{refused}");
    assert_eq!(turned.all(), before, "what a copied file holds");
}
