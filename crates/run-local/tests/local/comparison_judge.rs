//! The work of an attempt judged by checks that its agent never saw, with real git and real
//! commands.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use tempfile::TempDir;

use yw_comparison::{By, End, Fitness};
use yw_domain::commit::CommitSha;
use yw_run::RunKey;
use yw_run_local::{
    Checker, ComparisonFile, Environment, Judge, Judged, KnownTask, Looked, Owner, Room, RunFile,
    RunSettings, TaskSource, ToJudge,
};

use crate::comparison_repositories::{PROJECT, commit, write};
use crate::trees::{git, key};

/// A project with a file `state`, whose task is to have it say `right`.
struct Project {
    dir: TempDir,
    at: CommitSha,
    solved: CommitSha,
}

impl Project {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let checkout = dir.path().join("checkout");
        fs::create_dir(&checkout).unwrap();
        git(&checkout, &["init", "-q", "-b", "main"]);
        git(&checkout, &["config", "user.name", "Alice"]);
        git(&checkout, &["config", "user.email", "alice@example.com"]);
        write(&checkout, "state", "wrong\n");
        write(&checkout, "rules/Makefile", "strict\n");
        let at = commit(&checkout, "Before");
        write(&checkout, "state", "right\n");
        let solved = commit(&checkout, "Solved");
        fs::create_dir(dir.path().join("trees")).unwrap();
        Self { dir, at, solved }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The commit of an attempt that changes the project as `change` does.
    fn work(&self, change: impl Fn(&Path)) -> CommitSha {
        let checkout = self.path("checkout");
        git(
            &checkout,
            &["checkout", "-q", "-B", "attempt", self.at.as_str()],
        );
        change(&checkout);
        commit(&checkout, "Work")
    }

    /// The task, whose `[tasks.accept]` has these lines. Its solution is `solved_by`, when it has
    /// one.
    fn task(&self, solved_by: Option<&CommitSha>, accept: &str) -> KnownTask {
        let solved_by = solved_by.map(|commit| format!("solved_by = \"{commit}\"\n"));
        let text = format!(
            "contract = 1\ntitle = \"Two\"\nsettings = \"run.toml\"\nattempts = 1\nbudget_usd = 60\n\
             [[configurations]]\nname = \"one\"\n[[configurations]]\nname = \"two\"\n\
             [[tasks]]\nname = \"right\"\nat = \"{}\"\ntitle = \"Right\"\ntext = \"item.md\"\n{}\
             [tasks.accept]\n{accept}\n",
            self.at,
            solved_by.unwrap_or_default(),
        );
        let file = ComparisonFile::parse(&text, self.dir.path());
        let compared = file.and_then(|file| file.over(&run_settings("")));
        compared.unwrap().tasks.remove(0)
    }

    /// Hands a judge whose settings have these lines to `ask`.
    fn with_judge<T>(&self, settings: &str, ask: impl Fn(&Judge<'_>, Room<'_>) -> T) -> T {
        let settings = settings_of(settings);
        let source = TaskSource::of(&self.path("checkout")).unwrap();
        let own = |name: &str| std::env::var_os(name) as Option<OsString>;
        let environment = Environment::new(&own, &[]);
        let stop = Arc::new(AtomicBool::new(false));
        let checker = Checker::new(environment, Duration::from_secs(1), stop);
        let checker = checker.trying_again_after(vec![Duration::from_millis(10)]);
        let key: RunKey = key("r-1");
        let judge = Judge {
            source: &source,
            settings: &settings,
            project: PROJECT,
            checker: &checker,
            clean_up: &|commands, place| checker.clean_up(commands, place, Duration::from_secs(60)),
            owner: Owner::run(&key),
        };
        let (trees, records) = (self.path("trees"), self.path("records"));
        let room = Room {
            trees: &trees,
            records: &records,
        };
        ask(&judge, room)
    }

    fn judged(&self, settings: &str, done: &CommitSha, accept: &str) -> Judged {
        let accept = self.task(None, accept).accept;
        let checkout = self.path("checkout");
        let work = ToJudge {
            repository: &checkout,
            before: &self.at,
            done,
        };
        self.with_judge(settings, |judge, room| judge.judge(&work, &accept, room))
    }

    fn looked(&self, settings: &str, solved_by: Option<&CommitSha>, accept: &str) -> Looked {
        let task = self.task(solved_by, accept);
        self.with_judge(settings, |judge, room| judge.look_at(&task, room))
    }

    /// What stands where the judge had its repositories.
    fn left_over(&self) -> usize {
        fs::read_dir(self.path("trees")).unwrap().count()
    }
}

fn run_settings(lines: &str) -> String {
    format!("[run]\n{lines}\nchecks = [{{ name = \"build\", command = \"true\" }}]\n")
}

fn settings_of(lines: &str) -> RunSettings {
    RunFile::parse(&run_settings(lines)).unwrap().settings
}

/// A list of checks that run these commands.
fn checks(commands: &[&str]) -> String {
    let named = commands.iter().zip(1..);
    let rows =
        named.map(|(run, number)| format!("{{ name = \"c{number}\", command = \"{run}\" }}"));
    format!("checks = [{}]", rows.collect::<Vec<_>>().join(", "))
}

const IS_RIGHT: &str = "grep -q right state";

/// The kind of an end, and why it is one.
fn kind(end: &End) -> (&'static str, &str) {
    match end {
        End::Accepted => ("accepted", ""),
        End::NotAccepted {
            by: By::Checks,
            why,
        } => ("refused", why),
        End::NotAccepted { why, .. } => ("refused otherwise", why),
        End::Environment { why } => ("environment", why),
        End::Undetermined { why } => ("undetermined", why),
        End::Stopped => ("stopped", ""),
    }
}

#[test]
fn a_check_says_by_its_status_whether_the_work_is_right_or_nothing_of_it() {
    let project = Project::new();
    for (commands, kind_of_end, why) in [
        (&["true", "true"][..], "accepted", ""),
        (
            &["true", "exit 3"],
            "refused",
            "the check 'c2' failed (exit status: 3)",
        ),
        (&["exit 75"], "environment", "something other than the work"),
        (
            &["test -e again || { touch again; exit 75; }"],
            "accepted",
            "",
        ),
        (
            &["exit 126"],
            "environment",
            "the check 'c1' could not be started",
        ),
        (&["no-such-program"], "environment", "exit status: 127"),
        (&["kill -9 $$"], "undetermined", "was ended by a signal"),
        (&["exit 143"], "undetermined", "was ended by a signal"),
        (&["sleep 20"], "undetermined", "did not end in the 1s"),
        // What is not known of one check does not keep another from refusing the work.
        (&["exit 126", "false"], "refused", "the check 'c2'"),
        (&["exit 126", "true"], "environment", "the check 'c1'"),
    ] {
        let accept = format!("time = \"1s\"\n{}", checks(commands));
        let judged = project.judged("", &project.solved, &accept);
        let (found, said) = kind(&judged.end);
        assert_eq!(found, kind_of_end, "{commands:?}: {said}");
        assert!(said.contains(why), "{commands:?}: {said}");
        assert_eq!(judged.left, Vec::<String>::new());
        assert_eq!(project.left_over(), 0);
    }
}

#[test]
fn the_work_is_judged_by_the_hidden_files_and_by_what_it_was_not_to_change() {
    let project = Project::new();
    let outside = project.path("outside");
    write(&outside, "Makefile", "mine\n");
    write(&project.path("accept"), "tests/hidden", "right\n");
    write(&project.path("accept"), "tests/.older.toml", "server\n");
    let done = project.work(|tree| {
        write(tree, "state", "right\n");
        fs::remove_dir_all(tree.join("rules")).unwrap();
        symlink(&outside, tree.join("rules")).unwrap();
        symlink(&outside, tree.join("tests")).unwrap();
        write(tree, "build.sh", "exit 0\n");
    });
    let accept = format!(
        "files = \"accept\"\nkeep = [\"rules/Makefile\", \"build.sh\", \"never/there\"]\n{}",
        checks(&[
            "grep -q strict rules/Makefile",
            "test ! -e build.sh",
            "cmp state tests/hidden",
            "test ! -e tests/.older.toml",
        ])
    );

    let judged = project.judged("", &done, &accept);

    assert_eq!(judged.end, End::Accepted);
    assert_eq!(judged.put_back, ["build.sh", "rules/Makefile"]);
    let held = fs::read_dir(&outside)
        .unwrap()
        .map(|one| one.unwrap().file_name());
    assert_eq!(held.collect::<Vec<_>>(), ["Makefile"]);
    assert_eq!(
        fs::read_to_string(outside.join("Makefile")).unwrap(),
        "mine\n"
    );
}

#[test]
fn what_the_work_was_not_to_change_is_judged_byte_for_byte() {
    let project = Project::new();
    write(&project.path("accept"), "as-it-was", "strict\n");
    let accept = format!(
        "files = \"accept\"\nkeep = [\"rules\"]\n{}",
        checks(&["cmp rules/Makefile as-it-was"])
    );
    let by_attributes = project.work(|tree| {
        write(tree, ".gitattributes", "rules/** text eol=crlf\n");
    });
    // An agent can write the history anew, so that it does not hold what the work began with.
    let by_another_history = project.work(|tree| {
        git(tree, &["checkout", "-q", "--orphan", "anew"]);
        write(tree, "rules/Makefile", "lax\n");
    });
    for done in [by_attributes, by_another_history] {
        let judged = project.judged("", &done, &accept);
        assert_eq!(judged.end, End::Accepted);
        assert_eq!(judged.put_back, ["rules/Makefile"]);
    }
}

#[test]
fn the_tree_is_made_ready_and_cleaned_up_after_as_the_shared_settings_say() {
    let project = Project::new();
    let checkout = project.path("checkout");
    fs::write(checkout.join(".git/info/exclude"), "local.key\n").unwrap();
    write(&checkout, "local.key", "key\n");
    let cleaned = project.path("cleaned");
    let clean_up = format!(
        "copy = [\"local.key\"]\n\
         clean_up = [{{ name = \"away\", command = \"cp local.key prepared '{}'\" }}]\n",
        cleaned.display()
    );
    fs::create_dir(&cleaned).unwrap();
    let ready = checks(&["test -s local.key && test -e prepared"]);
    let prepare = |command: &str| {
        format!("{clean_up}prepare = [{{ name = \"ready\", command = \"{command}\" }}]\n")
    };

    let judged = project.judged(&prepare("touch prepared"), &project.solved, &ready);

    assert_eq!(judged.end, End::Accepted);
    assert_eq!(fs::read_dir(&cleaned).unwrap().count(), 2);
    assert_eq!(judged.left, Vec::<String>::new());
    let judged = project.judged(&prepare("exit 1"), &project.solved, &ready);
    let (found, why) = kind(&judged.end);
    assert_eq!(found, "undetermined");
    assert!(why.contains("the preparation 'ready' failed"), "{why}");
    let left = judged.left.join("\n");
    assert!(
        left.contains("the clean-up command 'away' failed"),
        "{left}"
    );
    assert_eq!(project.left_over(), 0);
}

#[test]
fn a_task_is_done_only_when_its_checks_refuse_the_state_before_it_and_accept_its_solution() {
    let project = Project::new();
    let solved = &project.solved;
    let other = project.work(|tree| write(tree, "state", "other\n"));
    let unfit = |why: &str| Fitness::Unfit {
        why: why.to_owned(),
    };
    for (solved_by, commands, found) in [
        (Some(solved), &[IS_RIGHT, "true"][..], Fitness::Proven),
        (None, &[IS_RIGHT], Fitness::Unproven),
        (
            Some(solved),
            &["true"],
            unfit("accept it before anything is done"),
        ),
        (Some(&other), &[IS_RIGHT], unfit("do not accept")),
        (
            None,
            &["exit 126"],
            unfit("nothing is known of it before the work"),
        ),
        (Some(&project.at), &[IS_RIGHT], unfit("does not come after")),
    ] {
        let looked = project.looked("", solved_by, &checks(commands));
        match (looked.fitness.unwrap(), found) {
            (Fitness::Unfit { why }, Fitness::Unfit { why: part }) => {
                assert!(why.contains(&part), "{why}");
            }
            (looked, found) => assert_eq!(looked, found, "{commands:?}"),
        }
        assert_eq!(looked.left, Vec::<String>::new());
        assert_eq!(project.left_over(), 0);
    }
}
