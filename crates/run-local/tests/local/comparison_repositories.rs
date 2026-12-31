//! The repositories in which the attempts of a comparison work and are judged, made with real git.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use yw_domain::commit::CommitSha;
use yw_run_local::{Beginning, ProjectFile, RepositoryError, TaskSource};

use crate::copied_files::paths;
use crate::trees::{Bench, git};

pub(crate) const PROJECT: ProjectFile<'_> = ProjectFile {
    names: &[".yw.toml", ".older.toml"],
    text: "server = \"http://127.0.0.1:9\"\n",
};

/// Writes `text` to `file` of `dir`, in the folders that its path names.
pub(crate) fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Commits all that stands in `dir`, and answers the commit.
pub(crate) fn commit(dir: &Path, message: &str) -> CommitSha {
    git(dir, &["add", "--all"]);
    git(dir, &["commit", "-q", "--no-verify", "-m", message]);
    CommitSha::parse(&git(dir, &["rev-parse", "HEAD"])).unwrap()
}

/// A repository of the tasks, and a place for those of the attempts.
struct Tasks {
    bench: Bench,
    source: TaskSource,
}

impl Tasks {
    fn new() -> Self {
        let bench = Bench::new();
        let source = TaskSource::of(&bench.checkout).unwrap();
        Self { bench, source }
    }

    fn checkout(&self) -> &Path {
        &self.bench.checkout
    }

    /// The commit that it begins with.
    fn first(&self) -> CommitSha {
        CommitSha::parse(&git(self.checkout(), &["rev-parse", "HEAD"])).unwrap()
    }

    /// The folder `name` beside the repository.
    fn beside(&self, name: &str) -> PathBuf {
        self.bench.dir.path().join(name)
    }

    /// Makes the repository `name` of an attempt that begins at `at` with these `folders`.
    fn begin(
        &self,
        name: &str,
        at: &CommitSha,
        folders: &[&Path],
    ) -> Result<(PathBuf, CommitSha), RepositoryError> {
        let place = self.beside(name);
        let project = PROJECT;
        let beginning = Beginning {
            at,
            folders,
            project,
        };
        let begun = self.source.begin(&place, &beginning)?;
        Ok((place, begun))
    }
}

/// Git in `dir` for somebody who has no settings of their own.
fn git_of_nobody(dir: &Path, arguments: &[&str]) -> Output {
    let mut git = Command::new("git");
    git.arg("-C").arg(dir).args(arguments);
    git.env("GIT_CONFIG_GLOBAL", "/dev/null");
    git.env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap()
}

#[test]
fn an_attempt_finds_the_history_up_to_its_commit_and_nothing_that_came_after() {
    let tasks = Tasks::new();
    let checkout = tasks.checkout();
    write(checkout, "round.rs", "fn round() {}\n");
    let at = commit(checkout, "Before");
    git(
        checkout,
        &["tag", "-a", "v1", "-m", "Released", at.as_str()],
    );
    write(checkout, "round.rs", "fn round() { solved() }\n");
    let solved = commit(checkout, "Solved");
    git(
        checkout,
        &["notes", "add", "-m", "Solved later", at.as_str()],
    );
    git(checkout, &["branch", "later"]);
    git(checkout, &["config", "push.pushOption", "ci.skip"]);

    let (place, begun) = tasks.begin("attempt", &at, &[]).unwrap();

    let refs = git(&place, &["for-each-ref", "--format=%(refname)"]);
    assert_eq!(refs, "refs/heads/main");
    assert_eq!(git(&place, &["rev-parse", "HEAD~1"]), at.as_str());
    assert_eq!(git(&place, &["rev-parse", "HEAD"]), begun.as_str());
    let held = git(
        &place,
        &["cat-file", "--batch-all-objects", "--batch-check"],
    );
    assert!(held.contains(at.as_str()), "{held}");
    for later in [solved.as_str(), " tag "] {
        assert!(!held.contains(later), "{held}");
    }
    assert_eq!(git(&place, &["remote"]), "");
    let log = git(&place, &["reflog", "show", "main"]);
    let from = checkout.to_str().unwrap();
    assert!(log.contains("commit: ") && !log.contains(from), "{log}");
    assert!(!place.join(".git/objects/info/alternates").exists());
    assert_eq!(
        fs::read_to_string(place.join("round.rs")).unwrap(),
        "fn round() {}\n"
    );
}

#[test]
fn the_same_beginning_is_the_same_commit_and_anybody_can_commit_after_it() {
    let tasks = Tasks::new();
    let at = tasks.first();
    let known = tasks.beside("known");
    write(&known, "docs/known.md", "Totals are rounded late.\n");
    let (place, begun) = tasks.begin("attempt-1", &at, &[&known]).unwrap();
    let (_, again) = tasks.begin("attempt-2", &at, &[&known]).unwrap();
    assert_eq!(begun, again);
    let work = ["commit", "--quiet", "--allow-empty", "-m", "Work"];
    let committed = git_of_nobody(&place, &work);
    assert!(committed.status.success(), "{committed:?}");
}

#[test]
fn what_an_attempt_is_given_stands_in_its_first_commit_and_leads_to_no_real_server() {
    let tasks = Tasks::new();
    let checkout = tasks.checkout();
    write(checkout, ".gitignore", "notes\n.yw.toml\n");
    write(checkout, "docs/guide.md", "Old\n");
    write(
        checkout,
        ".older.toml",
        "server = \"https://yw.example.com\"\n",
    );
    write(
        checkout,
        "web/.older.toml",
        "server = \"https://yw.example.com\"\n",
    );
    let at = commit(checkout, "Before");
    let (known, own) = (tasks.beside("known"), tasks.beside("own"));
    write(&known, "notes/rounding.md", "Known\n");
    write(&known, "docs/guide.md", "Known\n");
    write(&own, "docs/guide.md", "Own\n");
    write(
        &own,
        "web/.yw.toml",
        "server = \"https://yw.example.com\"\n",
    );

    let (place, _) = tasks.begin("attempt", &at, &[&known, &own]).unwrap();

    let files = git(&place, &["ls-tree", "-r", "--name-only", "HEAD"]);
    let files: Vec<_> = files.lines().collect();
    assert_eq!(
        files,
        [
            ".gitignore",
            ".yw.toml",
            "docs/guide.md",
            "notes/rounding.md",
            "refund.rs"
        ]
    );
    let shown = |file: &str| git(&place, &["show", &format!("HEAD:{file}")]);
    assert_eq!(shown("docs/guide.md"), "Own");
    assert_eq!(shown(".yw.toml"), PROJECT.text.trim_end());
    assert_eq!(git(&place, &["status", "--porcelain", "--ignored"]), "");
}

#[test]
fn a_link_in_the_tree_does_not_lead_what_is_laid_there_out_of_it() {
    let tasks = Tasks::new();
    let checkout = tasks.checkout();
    let outside = tasks.beside("outside");
    write(&outside, "guide.md", "Mine\n");
    symlink(&outside, checkout.join("docs")).unwrap();
    symlink(outside.join("guide.md"), checkout.join("guide.md")).unwrap();
    write(checkout, "notes/old.md", "Old\n");
    let at = commit(checkout, "Links");
    let known = tasks.beside("known");
    for file in ["docs/guide.md", "guide.md", "notes"] {
        write(&known, file, "Known\n");
    }

    let (place, _) = tasks.begin("attempt", &at, &[&known]).unwrap();

    let read = |path: PathBuf| fs::read_to_string(path).unwrap();
    assert_eq!(read(outside.join("guide.md")), "Mine\n");
    for file in ["docs/guide.md", "guide.md", "notes"] {
        assert!(place.join(file).symlink_metadata().unwrap().is_file());
        assert_eq!(read(place.join(file)), "Known\n");
    }
}

#[test]
fn a_folder_with_something_that_no_tree_gets_is_refused_by_its_name() {
    let tasks = Tasks::new();
    let at = tasks.first();
    let linked = tasks.beside("linked");
    write(&linked, "a.md", "Known\n");
    symlink("a.md", linked.join("b.md")).unwrap();
    let gits_own = tasks.beside("gits-own");
    write(&gits_own, "sub/.git/config", "[core]\n");
    for (folder, name, why) in [
        (&linked, "b.md", "is a link"),
        (&gits_own, "sub/.git", "is git's own"),
        (&tasks.beside("nowhere"), "nowhere", "could not be read"),
    ] {
        let place = folder.file_name().unwrap().to_str().unwrap();
        let refused = tasks.begin(&format!("of-{place}"), &at, &[folder]);
        let said = refused.unwrap_err().to_string();
        assert!(said.contains(name) && said.contains(why), "{said}");
    }
}

#[test]
fn files_that_git_does_not_keep_come_along_and_stay_ignored() {
    let tasks = Tasks::new();
    let checkout = tasks.checkout();
    let at = tasks.first();
    fs::create_dir_all(checkout.join(".git/info")).unwrap();
    fs::write(checkout.join(".git/info/exclude"), "local.toml\n").unwrap();
    write(checkout, "config/local.toml", "key = 1\n");
    let (place, _) = tasks.begin("attempt", &at, &[]).unwrap();
    let (time, stop) = (Duration::from_secs(60), AtomicBool::new(false));
    let bring = |path: &str| {
        let paths = paths(&[path]);
        let source = &tasks.source;
        source.bring_copied(&place, &paths, PROJECT, time, &stop)
    };
    write(
        checkout,
        "config/.older.toml",
        "server = \"https://yw.example.com\"\n",
    );
    fs::write(
        checkout.join(".git/info/exclude"),
        "local.toml\n.older.toml\n",
    )
    .unwrap();
    bring("config").unwrap();
    assert!(place.join("config/local.toml").is_file());
    assert!(!place.join("config/.older.toml").exists());
    assert_eq!(git(&place, &["status", "--porcelain"]), "");
    let said = bring("config/other.toml").unwrap_err().to_string();
    assert!(
        said.contains("config/other.toml: it is not in the checkout"),
        "{said}"
    );
}

#[test]
fn a_judge_gets_the_work_and_none_of_the_settings_that_the_agent_could_change() {
    let tasks = Tasks::new();
    let at = tasks.first();
    let (attempt, begun) = tasks.begin("attempt", &at, &[]).unwrap();
    write(&attempt, "round.rs", "fn round() {}\n");
    let done = commit(&attempt, "Done");
    git(&attempt, &["config", "filter.word.smudge", "false"]);
    git(&attempt, &["config", "filter.word.required", "true"]);
    fs::create_dir_all(attempt.join(".git/info")).unwrap();
    fs::write(attempt.join(".git/info/attributes"), "* filter=word\n").unwrap();
    let judged = tasks.beside("judged");
    let elsewhere = tasks.beside("elsewhere");
    git(
        tasks.checkout(),
        &["init", "-q", "--bare", elsewhere.to_str().unwrap()],
    );
    for leads in ["insteadOf", "pushInsteadOf"] {
        let url = format!("url.{}.{leads}", elsewhere.display());
        git(&attempt, &["config", &url, judged.to_str().unwrap()]);
    }

    let source = &tasks.source;
    source.take_over(&judged, &attempt, &begun, &done).unwrap();

    assert_eq!(git(&elsewhere, &["for-each-ref"]), "");

    assert_eq!(git(&judged, &["rev-parse", "HEAD"]), done.as_str());
    assert_eq!(git(&judged, &["rev-parse", "HEAD~1"]), begun.as_str());
    assert!(judged.join("round.rs").is_file());
    let of_the_agent = git_of_nobody(&judged, &["config", "--get-regexp", r"^filter\."]);
    assert!(!of_the_agent.status.success(), "{of_the_agent:?}");
}

#[test]
fn a_patch_holds_the_work_whatever_the_agent_made_of_its_repository() {
    let tasks = Tasks::new();
    let at = tasks.first();
    let (attempt, begun) = tasks.begin("attempt", &at, &[]).unwrap();
    write(&attempt, "round.rs", "fn round() {}\n");
    write(&attempt, ".gitattributes", "*.rs -diff\n");
    let done = commit(&attempt, "Done");
    git(&attempt, &["config", "diff.noprefix", "true"]);
    git(&attempt, &["replace", done.as_str(), begun.as_str()]);
    let kept = tasks.beside("kept");
    fs::create_dir(&kept).unwrap();
    let patch = kept.join("work.patch");

    let source = &tasks.source;
    source.write_patch(&attempt, &begun, &done, &patch).unwrap();

    let (again, _) = tasks.begin("again", &at, &[]).unwrap();
    git(&again, &["apply", "--index", patch.to_str().unwrap()]);
    let tree = format!("{done}^{{tree}}");
    let made = git(&attempt, &["--no-replace-objects", "rev-parse", &tree]);
    assert_eq!(git(&again, &["write-tree"]), made);
    let left = fs::read_dir(&kept).unwrap().count();
    assert_eq!(left, 1, "only the patch stays");
}

#[test]
fn a_commit_whose_files_are_not_all_here_is_refused_by_what_is_missing() {
    let tasks = Tasks::new();
    let checkout = tasks.checkout();
    let pointer = format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 12\n",
        "4f".repeat(32)
    );
    write(
        checkout,
        "docs/storage.md",
        &format!("A pointer:\n{pointer}"),
    );
    let whole = commit(checkout, "Only tells of a pointer");
    write(checkout, "images/logo.png", &pointer);
    let kept_outside = commit(checkout, "Kept outside");
    fs::remove_file(checkout.join("images/logo.png")).unwrap();
    let module = format!("160000,{whole},vendor/tools");
    git(checkout, &["add", "--all"]);
    git(checkout, &["update-index", "--add", "--cacheinfo", &module]);
    git(
        checkout,
        &["commit", "-q", "--no-verify", "-m", "Submodule"],
    );
    let submodule = CommitSha::parse(&git(checkout, &["rev-parse", "HEAD"])).unwrap();
    let unknown = CommitSha::parse(&"4f0c".repeat(10)).unwrap();

    tasks.source.holds(&whole).unwrap();
    for (at, names, why) in [
        (kept_outside, "images/logo.png", "Git LFS"),
        (submodule, "vendor/tools", "is a submodule"),
        (unknown, "4f0c4f0c", "is not in this repository"),
    ] {
        let said = tasks.source.holds(&at).unwrap_err().to_string();
        assert!(said.contains(names) && said.contains(why), "{said}");
    }
}

#[test]
fn a_clone_that_lacks_a_part_of_the_history_or_the_files_is_no_source_of_tasks() {
    let tasks = Tasks::new();
    commit_more(&tasks.bench.remote);
    let address = format!("file://{}", tasks.bench.remote.display());
    let dir = tasks.bench.dir.path();
    git(dir, &["clone", "-q", "--depth=1", &address, "shallow"]);
    git(
        &tasks.bench.remote,
        &["config", "uploadpack.allowFilter", "true"],
    );
    git(
        dir,
        &["clone", "-q", "--filter=blob:none", &address, "partial"],
    );
    for (clone, why) in [("shallow", "is shallow"), ("partial", "is partial")] {
        let said = TaskSource::of(&dir.join(clone)).unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
    }
}

/// Adds a commit to the repository at `dir`, so that a clone of one commit lacks some.
fn commit_more(dir: &Path) {
    write(dir, "more.rs", "fn more() {}\n");
    commit(dir, "More");
}
