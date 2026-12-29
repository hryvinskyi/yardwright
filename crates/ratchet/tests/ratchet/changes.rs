use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;
use yw_ratchet::{RULES, RatchetError, Report, measure};

const SILENCED: &str = "\
[[count]]
name = 'silenced'
files = ['src/**/*.rs']
match = 'quiet\\('
instead = 'fix it'
";

/// A repository on a branch of its own, begun from `main`.
struct Repository(TempDir);

impl Repository {
    /// One whose `main` holds `files`.
    fn with(files: &[(&str, &str)]) -> Self {
        let repository = Self(TempDir::new().unwrap());
        repository.git(&["init", "--quiet", "--initial-branch=main"]);
        for (file, content) in files {
            repository.write(file, content);
        }
        repository.commit();
        repository.git(&["switch", "--quiet", "--create", "change"]);
        repository
    }

    fn root(&self) -> &Path {
        self.0.path()
    }

    fn git(&self, args: &[&str]) {
        let done = Command::new("git")
            .arg("-C")
            .arg(self.root())
            .args([
                "-c",
                "user.name=alice",
                "-c",
                "user.email=alice@example.com",
            ])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
    }

    fn write(&self, file: &str, content: &str) {
        let path = self.root().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn commit(&self) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", "work"]);
    }

    fn measured(&self) -> Report {
        measure(self.root(), "main").unwrap()
    }
}

/// The change of every count, and the files it is in.
fn told(report: &Report) -> Vec<(&str, i64, Vec<&str>)> {
    let counts = report.counts.iter();
    counts
        .map(|count| {
            let files = count.files.iter().map(|file| file.file.as_str());
            (count.name.as_str(), count.change, files.collect())
        })
        .collect()
}

#[test]
fn a_count_grows_by_what_the_change_adds_committed_or_not_and_names_the_files() {
    let repository = Repository::with(&[
        (RULES, SILENCED),
        (".gitignore", "src/made.rs\n"),
        ("src/a.rs", "quiet(a)\n"),
        ("src/same.rs", "quiet(a)\n"),
    ]);
    repository.write("src/a.rs", "quiet(a)\nquiet(b)\n");
    repository.commit();
    repository.write("src/deep/new.rs", "quiet(c)\n");
    repository.write("src/made.rs", "quiet(d)\n");
    repository.write("notes.md", "quiet(e)\n");

    let report = repository.measured();

    assert_eq!(
        told(&report),
        [("silenced", 2, vec!["src/a.rs", "src/deep/new.rs"])]
    );
    assert_eq!(report.grown().count(), 1);
}

#[test]
fn what_moves_to_another_file_does_not_grow_and_what_goes_makes_room_for_nothing_later() {
    let repository = Repository::with(&[
        (RULES, SILENCED),
        ("src/a.rs", "quiet(a)\n"),
        ("src/b.rs", "quiet(b)\n"),
    ]);
    repository.git(&["mv", "src/a.rs", "src/moved.rs"]);
    let moved = repository.measured();
    assert_eq!(moved.counts[0].change, 0);
    assert_eq!(moved.grown().count(), 0);

    repository.git(&["rm", "--quiet", "src/b.rs"]);
    repository.commit();
    assert_eq!(repository.measured().counts[0].change, -1);

    repository.git(&["branch", "--force", "main", "change"]);
    repository.write("src/b.rs", "quiet(b)\n");
    assert_eq!(repository.measured().counts[0].change, 1);
}

#[test]
fn a_change_is_measured_from_where_it_left_the_base_and_not_from_what_came_there_since() {
    let repository = Repository::with(&[(RULES, SILENCED), ("src/a.rs", "quiet(a)\n")]);
    repository.write("src/b.rs", "\n");
    repository.commit();
    repository.git(&["switch", "--quiet", "main"]);
    repository.write("src/a.rs", "\n");
    repository.commit();
    repository.git(&["switch", "--quiet", "change"]);

    assert_eq!(told(&repository.measured()), [("silenced", 0, vec![])]);
}

#[test]
fn a_change_cannot_make_room_for_itself_in_the_rules() {
    let repository = Repository::with(&[(RULES, SILENCED), ("src/a.rs", "\n")]);
    repository.write("src/a.rs", "quiet(a)\n");

    repository.write(RULES, &SILENCED.replace("src/", "other/"));
    let loosened = repository.measured();
    assert_eq!(loosened.counts[0].change, 1);
    assert!(loosened.changes_the_rules);

    fs::remove_file(repository.root().join(RULES)).unwrap();
    let removed = repository.measured();
    assert_eq!(removed.counts[0].change, 1);
    assert!(removed.changes_the_rules);
}

#[test]
fn a_count_that_the_change_adds_to_the_rules_holds_at_once() {
    let repository = Repository::with(&[(RULES, SILENCED), ("src/a.rs", "\n")]);
    let later = SILENCED
        .replace("silenced", "later")
        .replace("quiet\\(", "LATER");
    repository.write(RULES, &format!("{SILENCED}{later}"));
    repository.write("src/a.rs", "// LATER\n");

    assert_eq!(
        told(&repository.measured()),
        [("silenced", 0, vec![]), ("later", 1, vec!["src/a.rs"])]
    );
}

#[test]
fn the_numbers_of_a_baseline_are_added_up() {
    let rules = "[[count]]\nname = 'baseline'\nfiles = ['*.neon']\nsum = 'count: (\\d+)'\n";
    let repository = Repository::with(&[
        (RULES, rules),
        ("baseline.neon", "- count: 12\n- count: 3\n"),
    ]);
    repository.write("baseline.neon", "- count: 16\n");
    let grown = repository.measured();
    let file = &grown.counts[0].files[0];
    assert_eq!((file.before, file.now), (15, 16));
    assert_eq!(grown.counts[0].change, 1);
}

#[test]
fn a_change_with_nothing_to_measure_it_by_is_not_called_good() {
    let repository = Repository::with(&[("src/a.rs", "\n")]);
    let root = repository.root();
    assert!(matches!(measure(root, "main"), Err(RatchetError::NoRules)));

    repository.write(RULES, SILENCED);
    assert!(matches!(
        measure(root, "origin/main"),
        Err(RatchetError::NoCommit(_))
    ));
    repository.git(&["switch", "--quiet", "--orphan", "alone"]);
    repository.write(RULES, SILENCED);
    repository.commit();
    assert!(matches!(
        measure(root, "main"),
        Err(RatchetError::NothingInCommon(_))
    ));
}
