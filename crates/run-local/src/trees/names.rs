//! The names of the files of a tree, as git and the disk have them now. No file is read for that, and
//! nothing is changed.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::Instant;

use unicode_normalization::UnicodeNormalization as _;

use yw_domain::commit::CommitSha;
use yw_domain::paths::RelPath;
use yw_domain::run::tree_files::{SoughtName, TreeFiles};

use super::git::git_command;
use super::known_to_git::SUBMODULE;
use crate::supervise::{NEVER, capture_into};

/// The files of `tree` whose paths hold what is `sought`: those that git tracks and new ones that it
/// does not ignore, but for deleted ones. First come those that changed since the commit `since`, or
/// since the last commit when none is given, then those of the last commits, and then the rest.
///
/// There is no list when git did not name the files by the `deadline`. When only what changed, or what
/// the last commits hold, is not known by then, the list is there in the order of the rest.
pub fn named_files(
    tree: &Path,
    since: Option<&CommitSha>,
    sought: Option<&SoughtName>,
    deadline: Instant,
) -> Option<TreeFiles> {
    let looking = Looking {
        tree,
        sought: sought.map(|sought| as_compared(sought.as_str())),
        deadline,
    };
    let mut left = looking.tracked()?;
    let mut changed = looking.new_ones()?;
    left.extend(changed.iter().cloned());
    changed.extend(looking.changed(since).unwrap_or_default());

    let last = looking.of_the_last_commits().unwrap_or_default();
    let first = changed.into_iter().chain(last);
    let mut names: Vec<RelPath> = first.filter(|name| left.remove(name)).collect();
    names.extend(left);
    cut(names, true)
}

/// The settings that name the programs through which git reads a file of a tree.
const FILTERS: &str = r"^filter\..*\.(clean|process|required)$";

/// Git, asked about the files of a tree.
struct Looking<'a> {
    tree: &'a Path,
    /// What the names are to hold, as it is compared.
    sought: Option<String>,
    deadline: Instant,
}

impl Looking<'_> {
    /// Those that git tracks and that are not deleted.
    fn tracked(&self) -> Option<BTreeSet<RelPath>> {
        let mut tracked = BTreeSet::new();
        self.each(self.git(&["ls-files", "--stage", "-z"]), |line| {
            let path = line.splitn(2, |byte| *byte == b'\t').nth(1);
            let path = path.filter(|_| !line.starts_with(SUBMODULE));
            tracked.extend(path.and_then(|path| self.fitting(path)));
        })?;
        self.each(self.git(&["ls-files", "--deleted", "-z"]), |path| {
            if let Some(path) = self.fitting(path) {
                tracked.remove(&path);
            }
        })?;
        Some(tracked)
    }

    /// Those that git neither tracks nor ignores. A repository in the tree is listed as a folder, by a
    /// name that fits no path.
    fn new_ones(&self) -> Option<BTreeSet<RelPath>> {
        let new = self.git(&["ls-files", "--others", "--exclude-standard", "-z"]);
        self.names(new).map(BTreeSet::from_iter)
    }

    /// Those that are not as the commit has them; none when git does not say it in time.
    fn changed(&self, since: Option<&CommitSha>) -> Option<Vec<RelPath>> {
        let filters = self.filters()?;
        let mut changed = self.git(&["diff-index", "--name-only", "--no-renames"]);
        changed
            .args(["--ignore-submodules=all", "-z"])
            // Without the dashes git refuses where a file has the name of the commit.
            .args([since.map_or("HEAD", CommitSha::as_str), "--"])
            .env("GIT_CONFIG_COUNT", filters.len().to_string());
        for (number, filter) in filters.iter().enumerate() {
            changed
                .env(format!("GIT_CONFIG_KEY_{number}"), filter)
                .env(format!("GIT_CONFIG_VALUE_{number}"), "");
        }
        self.names(changed)
    }

    /// The names of the settings by which git would start a program on a file that is as young as its
    /// index.
    fn filters(&self) -> Option<Vec<String>> {
        let mut filters = Vec::new();
        let named = ["config", "--null", "--name-only", "--get-regexp", FILTERS];
        let ended = self.read(self.git(&named), |name| {
            filters.push(String::from_utf8(name.to_vec()));
        })?;
        // It ends so when there is no such setting.
        if !ended.success() && ended.code() != Some(1) {
            return None;
        }
        filters.into_iter().collect::<Result<_, _>>().ok()
    }

    /// Those of the last 100 commits, from the newest one on; none when git does not say it in time.
    fn of_the_last_commits(&self) -> Option<Vec<RelPath>> {
        let mut last = self.git(&["log", "-100", "--format=", "--name-only", "--no-renames"]);
        last.args(["--no-show-signature", "--no-relative", "-z"]);
        self.names(last)
    }

    /// Git with these `arguments`. An agent can have changed the settings of the repository, so git starts
    /// no program of theirs, and it goes to no remote for what a partial clone lacks.
    fn git(&self, arguments: &[&str]) -> Command {
        let mut git = git_command(self.tree);
        git.args(["-c", "core.fsmonitor=false"])
            .args(arguments)
            .env("GIT_NO_LAZY_FETCH", "1");
        git
    }

    /// The paths that `command` prints, but for those that do not fit.
    fn names(&self, command: Command) -> Option<Vec<RelPath>> {
        let mut names = Vec::new();
        self.each(command, |path| names.extend(self.fitting(path)))?;
        Some(names)
    }

    /// Has `take` what `command` prints, entry by entry; none when it did not end well in time.
    fn each(&self, command: Command, take: impl FnMut(&[u8]) + Send) -> Option<()> {
        self.read(command, take)?.success().then_some(())
    }

    /// The same, however the command ended. A large repository prints more than is held at once.
    fn read(&self, command: Command, mut take: impl FnMut(&[u8]) + Send) -> Option<ExitStatus> {
        let mut entry = Vec::new();
        let pieces = |bytes: &[u8]| {
            for piece in bytes.split_inclusive(|byte| *byte == 0) {
                match piece.split_last() {
                    Some((0, end)) => {
                        entry.extend_from_slice(end);
                        take(&entry);
                        entry.clear();
                    }
                    Some(_) | None => entry.extend_from_slice(piece),
                }
            }
            Ok(())
        };
        let ended = capture_into(command, None, self.deadline, &NEVER, pieces);
        ended.ok().map(|(status, _)| status)
    }

    /// The path that git printed, when a person is offered it and it holds what is sought.
    fn fitting(&self, path: &[u8]) -> Option<RelPath> {
        let holds = |path: &RelPath| {
            let sought = self.sought.as_ref();
            sought.is_none_or(|sought| as_compared(path.as_str()).contains(sought))
        };
        offered(path).filter(holds)
    }
}

/// The path that git printed. None for one that is no text or that no person is offered
/// ([`TreeFiles::may_name`]), and for one that is no path of a repository.
pub(super) fn offered(path: &[u8]) -> Option<RelPath> {
    let path = str::from_utf8(path).ok()?;
    let may_name = TreeFiles::may_name(path);
    may_name.then(|| RelPath::parse(path).ok()).flatten()
}

/// The text in one case, with each letter composed: a disk may keep a letter as two characters where a
/// person types one.
pub(super) fn as_compared(text: &str) -> String {
    text.to_lowercase().nfc().collect()
}

/// The first of `names`, as many as a list has at most. It is whole when none was cut and they `are_all`.
pub(super) fn cut(mut names: Vec<RelPath>, are_all: bool) -> Option<TreeFiles> {
    let mut bytes = 0;
    let fit = names.iter().take(TreeFiles::MAX_NAMES).take_while(|name| {
        bytes += name.as_str().len();
        bytes <= TreeFiles::MAX_BYTES
    });
    let fit = fit.count();
    let whole = are_all && fit == names.len();
    names.truncate(fit);
    TreeFiles::new(names, whole).ok()
}
