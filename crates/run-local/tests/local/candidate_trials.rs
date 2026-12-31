//! The trials of a candidate, with real git and real commands.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_candidate::{
    Ahead, Attempt, Candidate, CandidateId, Change, ChangeName, Outcome, Revision, Scenario, Step,
    StepEnd, StepRan, Tree, Trial, Trials,
};
use yw_domain::commit::CommitSha;
use yw_run_local::{Bounds, Environment, Follows, GaveUp, TreeTrials};

use crate::assembled_commits::{bench, change, commit};
use crate::opened_trees::SUBMODULE;
use crate::trees::{Bench, git};

/// What is said of a command that did not leave the changes as they were.
const CHANGED: &str = "it changed what git tracks, so what it says is not about these changes";

/// Counts the commands that ended.
#[derive(Default)]
struct Heard(usize);

impl Follows for Heard {
    fn begins(&mut self, _attempt: &Attempt<'_>) {}

    fn ran(&mut self, _step: &StepRan) {
        self.0 += 1;
    }

    fn narrows(&mut self, _ahead: &Ahead) {}

    fn keep(&mut self, _trial: &Trial) -> io::Result<()> {
        Ok(())
    }
}

fn step(name: &str, command: &str) -> Step {
    Step {
        name: name.to_owned(),
        command: command.to_owned(),
        timeout_ms: None,
    }
}

/// Changes on the base of a [`bench`], and what checks them.
struct Lab {
    bench: Bench,
    candidate: Candidate,
    id: CandidateId,
    time: Duration,
    stop: Arc<AtomicBool>,
}

impl Lab {
    fn new(
        changes: &[(&str, &CommitSha)],
        bench: Bench,
        prepare: Vec<Step>,
        checks: Vec<Step>,
    ) -> Self {
        let revision = |commit: &CommitSha| Revision::parse(commit.as_str()).unwrap();
        let order = changes.iter().map(|(name, at)| Change {
            name: ChangeName::parse(*name).unwrap(),
            revision: revision(at),
            needs: Vec::new(),
            is_in_base: false,
        });
        let order: Vec<Change> = order.collect();
        let variables = BTreeSet::from(["SEEN".to_owned()]);
        let scenario = Scenario::new(prepare, checks, false, variables).unwrap();
        let base = revision(&commit(&bench.checkout, "main"));
        let candidate = Candidate::new(base, &order, scenario, "staging".to_owned());
        Self {
            id: candidate.id().unwrap(),
            candidate,
            bench,
            time: Duration::from_secs(60),
            stop: Arc::default(),
        }
    }

    /// Tries all changes once for each of `trees`: what the trials showed, and how many commands ended.
    fn tried(&self, trees: &[Tree]) -> (Vec<Result<Outcome, GaveUp>>, usize) {
        self.tried_after(|_| {}, trees)
    }

    /// The same, with `before` told the number of each trial before that begins.
    fn tried_after(
        &self,
        before: impl Fn(u32),
        trees: &[Tree],
    ) -> (Vec<Result<Outcome, GaveUp>>, usize) {
        let own = |name: &str| match name {
            "SEEN" | "UNSEEN" => Some(OsString::from("yes")),
            _ => std::env::var_os(name),
        };
        let also: Vec<String> = self
            .candidate
            .scenario()
            .variables()
            .iter()
            .cloned()
            .collect();
        let mut heard = Heard::default();
        let tree = self.bench.dir.path().join("runs/candidate");
        let bounds = Bounds {
            tree: tree.clone(),
            records: self.bench.dir.path().join("records"),
            deadline: Instant::now() + self.time,
            stop: Arc::clone(&self.stop),
        };
        let trials = TreeTrials::new(
            &self.bench.trees,
            Environment::new(&own, &also),
            (&self.candidate, &self.id),
            bounds,
            &mut heard,
        );
        let mut trials = trials.unwrap().trying_again_after(vec![Duration::ZERO]);
        let shown = (1..).zip(trees).map(|(number, tree)| {
            before(number);
            trials.run(&Attempt {
                number,
                changes: self.candidate.changes(),
                tree: *tree,
            })
        });
        let shown = shown.collect();
        self.bench.trees.clear_opened(&tree).unwrap();
        let left = git(&self.bench.checkout, &["worktree", "list", "--porcelain"]);
        assert_eq!(left.matches("worktree ").count(), 1, "{left}");
        (shown, heard.0)
    }

    /// The commands of a trial in a new tree, by how they ended.
    fn ends(&self) -> Vec<StepEnd> {
        ends_of(self.tried(&[Tree::Clean]).0.remove(0))
    }
}

fn ends_of(shown: Result<Outcome, GaveUp>) -> Vec<StepEnd> {
    match shown.unwrap() {
        Outcome::Ran { steps, .. } => steps.into_iter().map(|step| step.end).collect(),
        other => panic!("the commands did not run: {other:?}"),
    }
}

fn failed(how: &str) -> StepEnd {
    StepEnd::Failed {
        how: how.to_owned(),
    }
}

#[test]
fn every_check_judges_what_the_changes_make_together_however_the_one_before_it_ended() {
    let bench = bench();
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let two = change(&bench, "two", "main", "two.txt", "two\n");
    let mut slow = step("slow", "sleep 60");
    slow.timeout_ms = Some(1000);
    let ready = vec![step("makes", "mkdir new && echo > new/made.conf")];
    let joined = "test \"$(cat one.txt two.txt)\" = \"$(printf 'one\\ntwo')\" \
                  && test -e new/made.conf && test ! -e lines.txt.bak";
    let still = &format!("{joined} && test -e report.xml && test ! -e new/one.bak -a ! -e tools");
    let table = [
        (step("holds", joined), StepEnd::Passed),
        (step("fails", "echo no; exit 3"), failed("exit status 3")),
        (step("is not there", "no-such-program"), StepEnd::NotStarted),
        (step("is no program", "./lines.txt"), StepEnd::NotStarted),
        (
            step("crashes", "kill -KILL $$"),
            failed("it was ended by signal 9"),
        ),
        (slow, failed("it did not end within 1s")),
        (
            step("adds a report", "echo fine > report.xml"),
            StepEnd::Passed,
        ),
        (
            step(
                "writes",
                "echo > one.txt; echo > lines.txt.bak; echo > new/one.bak; git init -q tools",
            ),
            failed(CHANGED),
        ),
        (step("holds after that", still), StepEnd::Passed),
        (
            step("stages", "echo > new/one.bak; git add --all"),
            failed(CHANGED),
        ),
        (step("holds after that as well", still), StepEnd::Passed),
        (
            step("goes elsewhere", "git checkout -q mine"),
            failed(CHANGED),
        ),
        (step("holds after that too", still), StepEnd::Passed),
    ];
    git(&bench.checkout, &["branch", "mine", "main~1"]);
    let mine = commit(&bench.checkout, "mine");
    let (checks, ends): (Vec<Step>, Vec<StepEnd>) = table.into_iter().unzip();
    let lab = Lab::new(&[("#1", &one), ("#2", &two)], bench, ready, checks);
    let ended = lab.ends();
    assert_eq!(ended.split_first(), Some((&StepEnd::Passed, &ends[..])));
    assert_eq!(commit(&lab.bench.checkout, "mine"), mine);
}

#[test]
fn nothing_is_checked_where_the_changes_do_not_join_or_could_not_be_made_ready() {
    let bench = bench();
    let one = change(&bench, "one", "main", "lines.txt", "1\n");
    let two = change(&bench, "two", "main", "lines.txt", "2\n");
    let ready = vec![step("install", "exit 4"), step("build", "true")];
    let lab = Lab::new(
        &[("#1", &one)],
        bench,
        ready.clone(),
        vec![step("tests", "true")],
    );
    assert_eq!(lab.ends(), [failed("exit status 4")]);

    let writes = vec![step("install", "echo > lines.txt"), step("build", "true")];
    let lab = Lab::new(
        &[("#1", &one)],
        lab.bench,
        writes,
        vec![step("tests", "true")],
    );
    assert_eq!(lab.ends(), [failed(CHANGED)]);

    let both = [("#1", &one), ("#2", &two)];
    let lab = Lab::new(&both, lab.bench, ready, vec![step("tests", "true")]);
    let (mut shown, commands) = lab.tried(&[Tree::Clean]);
    let conflict = Outcome::Conflict {
        change: ChangeName::parse("#2").unwrap(),
        files: vec!["lines.txt".to_owned()],
    };
    assert_eq!((shown.remove(0).unwrap(), commands), (conflict, 0));
}

#[test]
fn a_command_that_blames_something_else_is_run_again_before_nothing_is_known() {
    let bench = bench();
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let seen = bench.dir.path().join("seen");
    let again = format!(
        "test -e '{0}' || {{ touch '{0}'; exit 75; }}",
        seen.display()
    );
    let lab = Lab::new(
        &[("#1", &one)],
        bench,
        Vec::new(),
        vec![step("tests", &again)],
    );
    assert_eq!(lab.ends(), [StepEnd::Passed]);

    let never = vec![step("tests", "exit 75")];
    let lab = Lab::new(&[("#1", &one)], lab.bench, Vec::new(), never);
    let shown = lab.tried(&[Tree::Clean]).0.remove(0).unwrap();
    assert!(
        matches!(&shown, Outcome::NoAnswer { why } if why.contains("'tests'")),
        "{shown:?}"
    );
}

#[test]
fn a_trial_finds_what_git_ignores_of_the_one_before_only_where_it_may() {
    let bench = bench();
    let one = change(&bench, "one", "main", ".gitignore", "built\n");
    let checks = vec![
        step(
            "builds",
            "test ! -e new.txt -a ! -e tools && touch new.txt && git init -q tools",
        ),
        step("finds", "test -e built || { touch built; exit 3; }"),
    ];
    let lab = Lab::new(&[("#1", &one)], bench, Vec::new(), checks);
    let shown = lab.tried(&[Tree::Clean, Tree::Used, Tree::Clean]).0;
    let ends: Vec<Vec<StepEnd>> = shown.into_iter().map(ends_of).collect();
    let anew = vec![StepEnd::Passed, failed("exit status 3")];
    let found = vec![StepEnd::Passed, StepEnd::Passed];
    assert_eq!(ends, [anew.clone(), found, anew]);
}

#[test]
fn what_a_command_changes_in_a_submodule_is_not_there_for_the_next_one() {
    let bench = bench();
    let dir = &bench.remote;
    git(dir, &["checkout", "-q", "-b", "with-refunds"]);
    let add = ["add", dir.to_str().unwrap(), "vendor/refunds"];
    git(dir, &[&SUBMODULE[..], &add].concat());
    git(dir, &["commit", "-q", "-m", "Refunds"]);
    git(dir, &["checkout", "-q", "main"]);
    git(&bench.checkout, &["fetch", "-q", "--no-recurse-submodules"]);
    let one = commit(dir, "with-refunds");
    let update = format!("git {} update --init", SUBMODULE.join(" "));
    let checks = vec![
        step("writes", "echo > vendor/refunds/lines.txt"),
        step("goes back", "git -C vendor/refunds checkout -q HEAD~1"),
        step("holds", "test -s vendor/refunds/lines.txt"),
    ];
    let lab = Lab::new(&[("#1", &one)], bench, vec![step("gets", &update)], checks);
    let shown = lab.tried(&[Tree::Clean, Tree::Used]).0;
    let ends = [
        StepEnd::Passed,
        failed(CHANGED),
        failed(CHANGED),
        StepEnd::Passed,
    ];
    for shown in shown {
        assert_eq!(ends_of(shown), ends);
    }
}

#[test]
fn a_tree_that_could_not_be_made_is_made_by_the_next_trial() {
    let bench = bench();
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let runs = bench.dir.path().join("runs");
    fs::create_dir_all(&runs).unwrap();
    let let_in = |mode| fs::set_permissions(&runs, fs::Permissions::from_mode(mode)).unwrap();
    let checks = vec![step("tests", "true")];
    let lab = Lab::new(&[("#1", &one)], bench, Vec::new(), checks);
    let opens_later = |number| let_in(if number == 1 { 0o500 } else { 0o700 });
    let mut shown = lab.tried_after(opens_later, &[Tree::Clean, Tree::Clean]).0;
    assert_eq!(ends_of(shown.remove(1)), [StepEnd::Passed]);
    let first = shown.remove(0).unwrap();
    assert!(matches!(first, Outcome::NoAnswer { .. }), "{first:?}");

    // Whatever fails once a person stopped it says nothing.
    lab.stop.store(true, Ordering::Relaxed);
    let stopped = lab
        .tried_after(|_| let_in(0o500), &[Tree::Clean])
        .0
        .remove(0);
    let_in(0o700);
    assert!(matches!(stopped, Err(GaveUp::Stopped)), "{stopped:?}");
}

#[test]
fn a_tree_that_git_forgot_is_cleared_away_and_what_cannot_be_is_named() {
    let bench = bench();
    let at = commit(&bench.checkout, "main");
    let tree = bench.dir.path().join("runs/candidate");
    let forgotten = || {
        bench.trees.open(&tree, &at).unwrap();
        let known = bench.checkout.join(".git/worktrees/candidate");
        fs::remove_dir_all(known).unwrap();
    };
    forgotten();
    bench.trees.clear_opened(&tree).unwrap();
    assert!(!tree.exists());

    forgotten();
    let shut = tree.join("shut");
    fs::create_dir(&shut).unwrap();
    fs::write(shut.join("made.conf"), "").unwrap();
    let allow = |mode| fs::set_permissions(&shut, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let refused = bench.trees.clear_opened(&tree).unwrap_err().to_string();
    allow(0o700);
    assert!(refused.contains(&*tree.to_string_lossy()), "{refused}");
    bench.trees.clear_opened(&tree).unwrap();
    assert!(!tree.exists());
}

#[test]
fn the_commands_know_their_candidate_and_only_the_variables_they_were_given() {
    let bench = bench();
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let print = "echo \"$YW_CANDIDATE ${YW_RUN-none} $SEEN ${UNSEEN-none}\"";
    let lab = Lab::new(
        &[("#1", &one)],
        bench,
        Vec::new(),
        vec![step("prints", print)],
    );
    let shown = lab.tried(&[Tree::Clean]).0.remove(0).unwrap();
    let Outcome::Ran { steps, .. } = shown else {
        panic!("{shown:?}");
    };
    let printed = steps[0].output.as_ref().unwrap();
    let printed = fs::read_to_string(lab.bench.dir.path().join("records").join(printed));
    assert_eq!(printed.unwrap(), format!("{} none yes none\n", lab.id));
}

#[test]
fn a_stop_ends_the_trials_and_the_time_that_is_up_leaves_nothing_known() {
    let bench = bench();
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let mut lab = Lab::new(
        &[("#1", &one)],
        bench,
        Vec::new(),
        vec![step("tests", "sleep 60")],
    );
    lab.time = Duration::from_secs(1);
    let shown = lab.tried(&[Tree::Clean]).0.remove(0).unwrap();
    assert!(
        matches!(&shown, Outcome::NoAnswer { why } if why.contains("the time for all trials")),
        "{shown:?}"
    );
    lab.time = Duration::from_secs(60);
    lab.stop.store(true, Ordering::Relaxed);
    let shown = lab.tried(&[Tree::Clean]).0.remove(0);
    assert!(matches!(shown, Err(GaveUp::Stopped)), "{shown:?}");
}
