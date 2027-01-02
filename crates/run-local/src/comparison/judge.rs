//! Whether the work of an attempt is what its task asked for, by checks that whoever did it never
//! saw.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::{Duration, Instant};

use yw_comparison::{By, End, Fitness};
use yw_domain::commit::CommitSha;
use yw_domain::run::copied::CopiedPaths;
use yw_domain::settings::format_duration;
use yw_run::output::{OutputEnd, OutputStage};

use super::file::{Acceptance, KnownTask};
use super::git::{answered, git, git_in};
use super::laid::lay_over;
use super::repository::{Beginning, ProjectFile, RepositoryError, TaskSource, lead_nowhere};
use super::sums::Sum;
use crate::checks::Checker;
use crate::cleaning::NotCleaned;
use crate::commands::{Exit, ShellCommand, Unfinished};
use crate::environment::Owner;
use crate::launch::Place;
use crate::outputs::StageRecords;
use crate::settings::{CheckCommand, RunSettings};

/// How many files are named to git at once: a command line has an end.
const NAMED_AT_ONCE: usize = 500;

/// Runs commands that clean up at a place, and answers which of them did not.
pub type CleansUp<'a> = dyn Fn(&[CheckCommand], Place<'_>) -> Vec<NotCleaned> + 'a;

/// Judges the work of every attempt in the same way, whatever the configuration that did it says.
pub struct Judge<'a> {
    /// The repository of the tasks.
    pub source: &'a TaskSource,
    /// The settings that all configurations share. A tree is made ready to be judged and cleaned up
    /// after by these.
    pub settings: &'a RunSettings,
    /// What takes the place of the files that would lead a check to the project's own server.
    pub project: ProjectFile<'a>,
    /// What runs the checks.
    pub checker: &'a Checker<'a>,
    /// What runs the commands that clean up after a tree. Whatever stopped the checks does not stop
    /// these.
    pub clean_up: &'a CleansUp<'a>,
    /// Whose work they are told that it is.
    pub owner: Owner<'a>,
}

/// The work that is judged.
#[derive(Debug, Clone, Copy)]
pub struct ToJudge<'a> {
    /// The repository that holds it.
    pub repository: &'a Path,
    /// The commit that it went on from.
    pub before: &'a CommitSha,
    /// The commit that it ended at.
    pub done: &'a CommitSha,
}

/// Where a judge works.
#[derive(Debug, Clone, Copy)]
pub struct Room<'a> {
    /// The folder for its repositories. Nothing of them stays in it.
    pub trees: &'a Path,
    /// The folder for what the commands print.
    pub records: &'a Path,
}

impl Room<'_> {
    /// The repository in which work is judged.
    pub fn judged(&self) -> PathBuf {
        self.trees.join("judged")
    }

    /// The repository of a task as nobody has worked in it.
    fn untouched(&self) -> PathBuf {
        self.trees.join("before")
    }
}

/// What a judge says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    /// Whether the work is accepted, or why that is not known.
    pub end: End,
    /// The files that the work changed and that were judged as they were before it.
    pub put_back: Vec<String>,
    /// What did not go away after it.
    pub left: Vec<String>,
}

/// What a look at a task found before anything is spent on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    /// Whether its checks tell a solution from none; nothing when a person stopped the look.
    pub fitness: Option<Fitness>,
    /// What did not go away after it.
    pub left: Vec<String>,
}

impl Judge<'_> {
    /// Whether `accept` accepts the `work`. It is judged in a repository of its own, which the
    /// settings that an agent may have changed do not reach.
    pub fn judge(&self, work: &ToJudge<'_>, accept: &Acceptance, room: Room<'_>) -> Judged {
        let tree = room.judged();
        let mut put_back = Vec::new();
        let judged = self.judged(work, accept, &tree, room.records, &mut put_back);
        let end = match judged {
            // Whatever failed may have failed because of the stop.
            _ if self.checker.commands().is_stopped() => End::Stopped,
            Ok(end) => end,
            Err(error) => End::Environment {
                why: error.to_string(),
            },
        };
        let mut left = self.clean_up(&tree, room.records);
        left.extend(removed(&tree));
        Judged {
            end,
            put_back,
            left,
        }
    }

    /// Whether the checks of `task` refuse the state before the work, and accept the solution that
    /// is known.
    pub fn look_at(&self, task: &KnownTask, room: Room<'_>) -> Looked {
        let mut left = Vec::new();
        let fitness = match self.fitness(task, room, &mut left) {
            _ if self.checker.commands().is_stopped() => None,
            Ok(fitness) => Some(fitness),
            Err(error) => Some(Fitness::Unfit {
                why: error.to_string(),
            }),
        };
        left.extend(removed(&room.untouched()));
        Looked { fitness, left }
    }

    fn fitness(
        &self,
        task: &KnownTask,
        room: Room<'_>,
        left: &mut Vec<String>,
    ) -> Result<Fitness, RepositoryError> {
        let unfit = |why: String| Ok(Fitness::Unfit { why });
        self.source.holds(&task.at)?;
        if let Some(solved) = &task.solved_by {
            self.source.holds(solved)?;
            if !self.source.is_before(&task.at, solved)? {
                return unfit(format!(
                    "{solved}, which is to solve it, does not come after {}",
                    task.at
                ));
            }
        }
        let before = room.untouched();
        let known: Vec<&Path> = task.known.iter().map(PathBuf::as_path).collect();
        let beginning = Beginning {
            at: &task.at,
            folders: &known,
            project: self.project,
        };
        let begun = self.source.begin(&before, &beginning)?;
        let nothing_done = ToJudge {
            repository: &before,
            before: &begun,
            done: &begun,
        };
        let mut judge = |work: &ToJudge<'_>, records: &str| {
            let records = room.records.join(records);
            let room = Room {
                records: &records,
                ..room
            };
            let judged = self.judge(work, &task.accept, room);
            left.extend(judged.left);
            judged.end
        };
        match judge(&nothing_done, "before") {
            End::NotAccepted { .. } => {}
            End::Accepted => {
                return unfit("its checks accept it before anything is done".to_owned());
            }
            End::Environment { why } | End::Undetermined { why } => {
                return unfit(format!("nothing is known of it before the work: {why}"));
            }
            End::Stopped => return unfit("the look at it was stopped".to_owned()),
        }
        let Some(solved) = &task.solved_by else {
            return Ok(Fitness::Unproven);
        };
        let solution = ToJudge {
            repository: self.source.checkout(),
            before: &task.at,
            done: solved,
        };
        match judge(&solution, "solved") {
            End::Accepted => Ok(Fitness::Proven),
            End::NotAccepted { why, .. } | End::Environment { why } | End::Undetermined { why } => {
                unfit(format!("its checks do not accept {solved}: {why}"))
            }
            End::Stopped => unfit("the look at it was stopped".to_owned()),
        }
    }

    fn judged(
        &self,
        work: &ToJudge<'_>,
        accept: &Acceptance,
        tree: &Path,
        records: &Path,
        put_back: &mut Vec<String>,
    ) -> Result<End, RepositoryError> {
        self.source
            .take_over(tree, work.repository, work.before, work.done)?;
        *put_back = keep_as_before(tree, work, &accept.keep)?;
        if let Some(files) = &accept.files {
            lay_over(tree, files)?;
        }
        lead_nowhere(tree, self.project)?;
        let commands = self.checker.commands();
        let time = self.settings.limits.time().unsigned_abs();
        let copied = &self.settings.copy;
        self.source
            .bring_copied(tree, copied, self.project, time, commands.stop())?;
        let mut left = time;
        let stage = Stage {
            what: "preparation",
            stage: OutputStage::Preparing,
        };
        match self.run_all(stage, &self.settings.prepare, tree, records, &mut left)? {
            End::Accepted => {}
            // The checks never came to say whether the work is right.
            End::NotAccepted { why, .. } if work.done == work.before => {
                return Ok(End::Environment { why });
            }
            End::NotAccepted { why, .. } => {
                let why =
                    format!("whether the work or something else broke it is not known: {why}");
                return Ok(End::Undetermined { why });
            }
            end @ (End::Environment { .. } | End::Undetermined { .. } | End::Stopped) => {
                return Ok(end);
            }
        }
        let stage = Stage {
            what: "check",
            stage: OutputStage::Checking,
        };
        let mut left = accept.time;
        self.run_all(stage, &accept.checks, tree, records, &mut left)
    }

    /// Runs `commands` one after the other until one of them fails, which decides it. One of which
    /// nothing is known lets the others go on: they can still refuse the work.
    fn run_all(
        &self,
        of: Stage,
        commands: &[CheckCommand],
        tree: &Path,
        records: &Path,
        left: &mut Duration,
    ) -> Result<End, RepositoryError> {
        let records = StageRecords::make(records, of.what.to_owned(), of.stage, 1)?;
        let place = Place {
            owner: self.owner,
            tree,
            records: &records,
        };
        let mut known = End::Accepted;
        for command in commands {
            match self.run(of, command, place, left) {
                End::Accepted => {}
                end @ (End::NotAccepted { .. } | End::Stopped) => return Ok(end),
                end @ (End::Environment { .. } | End::Undetermined { .. }) => {
                    if known == End::Accepted {
                        known = end;
                    }
                }
            }
        }
        Ok(known)
    }

    /// Runs one command for what is `left` of the time, and again when it says that something other
    /// than the work made it fail.
    fn run(&self, of: Stage, command: &CheckCommand, place: Place<'_>, left: &mut Duration) -> End {
        let named = format!("the {} '{}'", of.what, command.name);
        let commands = self.checker.commands();
        let ordered = ShellCommand {
            program: &command.name,
            kind: of.what,
            command: &command.command,
            on: None,
            variables: &[],
            evidence_head: None,
            time: None,
        };
        let mut waits = self.checker.waits().iter();
        loop {
            let began = Instant::now();
            let given = *left;
            let ran = commands.run(&ordered, place, given, listed, || Ok(()));
            *left = given.saturating_sub(began.elapsed());
            let ran = match ran {
                Ok(ran) => ran,
                Err(Unfinished::Stopped) => return End::Stopped,
                Err(Unfinished::OwnTimeUp(_) | Unfinished::OutOfTime) => {
                    let given = given.try_into().map(format_duration).unwrap_or_default();
                    let why = format!("{named} did not end in the {given} that were left for it");
                    return End::Undetermined { why };
                }
                Err(Unfinished::NotRun(error)) => {
                    let why = format!("{named} could not be run: {error}");
                    return End::Environment { why };
                }
                Err(Unfinished::NoPlace(why) | Unfinished::Unfit(why)) => {
                    let why = format!("{named} was not run: {why}");
                    return End::Environment { why };
                }
                Err(Unfinished::WorkChanged(error)) => {
                    let why = error.to_string();
                    return End::Environment { why };
                }
            };
            let said = |how: &str| {
                let (status, printed) = (ran.status, ran.printed.display());
                format!("{named} {how} ({status}). What it printed is in {printed}")
            };
            return match Exit::of(ran.status) {
                Exit::Succeeded => End::Accepted,
                Exit::Failed => End::NotAccepted {
                    by: By::Checks,
                    why: said("failed"),
                },
                Exit::NotStarted => End::Environment {
                    why: said("could not be started"),
                },
                Exit::Killed => End::Undetermined {
                    why: said("was ended by a signal"),
                },
                Exit::NotTheWork => {
                    if let Some(wait) = waits.next() {
                        commands.pause(*wait);
                        continue;
                    }
                    let how = "says each time that something other than the work made it fail";
                    End::Environment { why: said(how) }
                }
            };
        }
    }

    /// Runs the project's own commands that clean up after the `tree`. Answers what they did not
    /// do.
    fn clean_up(&self, tree: &Path, records: &Path) -> Vec<String> {
        let commands = &self.settings.clean_up;
        if commands.is_empty() || !tree.exists() {
            return Vec::new();
        }
        let of = "clean-up".to_owned();
        let records = match StageRecords::make(records, of, OutputStage::Preparing, 1) {
            Ok(records) => records,
            Err(error) => return vec![format!("nothing was cleaned up: {error}")],
        };
        let place = Place {
            owner: self.owner,
            tree,
            records: &records,
        };
        let not_cleaned = (self.clean_up)(commands, place);
        not_cleaned.iter().map(ToString::to_string).collect()
    }
}

/// What the commands that run after each other are.
#[derive(Debug, Clone, Copy)]
struct Stage {
    /// What one of them is called.
    what: &'static str,
    /// What the list of the outputs calls it.
    stage: OutputStage,
}

/// How a command ended, for the list of the outputs.
fn listed(status: ExitStatus) -> OutputEnd {
    match Exit::of(status) {
        Exit::Succeeded => OutputEnd::Passed,
        Exit::Failed => OutputEnd::Failed,
        Exit::NotTheWork | Exit::NotStarted | Exit::Killed => OutputEnd::Disturbed,
    }
}

/// Has the files that `keep` names stand in the `tree` as they did before the `work`, byte for
/// byte: the attributes that the work gives them say too what git writes. Those that were not there
/// then go. Answers which of them were not so.
fn keep_as_before(
    tree: &Path,
    work: &ToJudge<'_>,
    keep: &CopiedPaths,
) -> Result<Vec<String>, RepositoryError> {
    if keep.is_empty() {
        return Ok(Vec::new());
    }
    let (before, done) = (work.before.as_str(), work.done.as_str());
    let mut changed = kept_of(tree, "diff-tree", &["--no-renames", before, done], keep)?;
    let kept = kept_of(tree, "ls-tree", &[before], keep)?;
    // Git says of these that the work has them as they were, so each is a file of the tree itself.
    let mut same = Vec::new();
    for file in kept.difference(&changed) {
        same.push((file.clone(), sum_of(&tree.join(file))?));
    }
    // Git writes no file anew that it takes for the one it would write.
    let remove = ["rm", "-r", "--quiet", "--force", "--ignore-unmatch", "--"];
    let keep = keep.iter().map(|path| path.as_str());
    git(
        tree,
        ["--literal-pathspecs"]
            .into_iter()
            .chain(remove)
            .chain(keep),
    )?;
    let source = format!("--source={before}");
    let restore = ["restore", "--quiet", &source, "--staged", "--worktree"];
    let kept: Vec<PathBuf> = kept.into_iter().collect();
    for files in kept.chunks(NAMED_AT_ONCE) {
        let mut put_back = git_in(tree);
        put_back
            .env("GIT_ATTR_SOURCE", before)
            .arg("--literal-pathspecs")
            .args(restore)
            .arg("--")
            .args(files);
        answered("restore", put_back.output()?)?;
    }
    for (file, sum) in same {
        if sum_of(&tree.join(&file))? != sum {
            changed.insert(file);
        }
    }
    let names = changed.iter().map(|path| path.to_string_lossy());
    Ok(names.map(|name| name.into_owned()).collect())
}

/// The files that git's `command` names in the `tree` when it is asked with these `arguments` for
/// those that `keep` names.
fn kept_of(
    tree: &Path,
    command: &str,
    arguments: &[&str],
    keep: &CopiedPaths,
) -> Result<BTreeSet<PathBuf>, RepositoryError> {
    let mut look = git_in(tree);
    look.args(["--literal-pathspecs", command, "-r", "--name-only", "-z"])
        .args(arguments)
        .arg("--")
        .args(keep.iter().map(|path| path.as_str()));
    let named = look.output()?;
    if !named.status.success() {
        return answered(command, named).map(|_| BTreeSet::new());
    }
    let named = named.stdout.split(|byte| *byte == 0);
    let named = named.filter(|path| !path.is_empty());
    Ok(named.map(|path| OsStr::from_bytes(path).into()).collect())
}

/// The sum of the file at `place`; none for a link, which git writes as it is.
fn sum_of(place: &Path) -> io::Result<Option<Sum>> {
    if fs::symlink_metadata(place)?.is_file() {
        return Ok(Some(Sum::of([fs::read(place)?])));
    }
    Ok(None)
}

/// Deletes the repository at `place`. Answers what is wrong when it is still there: it can hold the
/// checks that no agent may see.
fn removed(place: &Path) -> Option<String> {
    match fs::remove_dir_all(place) {
        Ok(()) => None,
        Err(_) if !place.exists() => None,
        Err(error) => Some(format!("{} could not be deleted: {error}", place.display())),
    }
}
