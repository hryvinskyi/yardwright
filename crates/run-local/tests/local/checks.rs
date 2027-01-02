//! The project's checks run on a tree, with real commands.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tempfile::TempDir;

use yw_run::output::{OutputEnd, OutputStage, OutputStream};
use yw_run::{Check, RunKey};
use yw_run_local::{
    CheckCommand, Checked, CheckedOutcome, Checker, Environment, Outputs, Owner, Place,
    StageRecords,
};

fn check(name: &str, command: &str) -> CheckCommand {
    CheckCommand {
        name: name.to_owned(),
        command: command.to_owned(),
        on: None,
    }
}

/// Runs `commands` in a new tree, and answers what they did and the tree.
fn run(commands: &[CheckCommand], time: Duration) -> (Checked, TempDir) {
    run_until(commands, time, &Arc::default(), TempDir::new().unwrap())
}

/// Runs `commands` in `tree` until `stop` is raised.
fn run_until(
    commands: &[CheckCommand],
    time: Duration,
    stop: &Arc<AtomicBool>,
    tree: TempDir,
) -> (Checked, TempDir) {
    run_again_after(
        vec![Duration::from_millis(10); 2],
        commands,
        time,
        stop,
        tree,
    )
}

/// The same, a command that says the work is not at fault run again after each of `waits`.
fn run_again_after(
    waits: Vec<Duration>,
    commands: &[CheckCommand],
    time: Duration,
    stop: &Arc<AtomicBool>,
    tree: TempDir,
) -> (Checked, TempDir) {
    let records = TempDir::new().unwrap();
    let checked = run_keeping(&records, waits, commands, time, stop, &tree);
    (checked, tree)
}

/// The same, with what the commands print kept in `records`.
fn run_keeping(
    records: &TempDir,
    waits: Vec<Duration>,
    commands: &[CheckCommand],
    time: Duration,
    stop: &Arc<AtomicBool>,
    tree: &TempDir,
) -> Checked {
    let own = |name: &str| match name {
        "PATH" => std::env::var_os("PATH"),
        other => Some(OsString::from(format!("the person's {other}"))),
    };
    let run = RunKey::parse("r-1").unwrap();
    let kept = StageRecords::make(
        records.path(),
        "1-checking".to_owned(),
        OutputStage::Checking,
        2,
    )
    .unwrap();
    Checker::new(
        Environment::new(&own, &[]),
        Duration::from_millis(300),
        Arc::clone(stop),
    )
    .trying_again_after(waits)
    .run(
        commands,
        Place {
            owner: Owner::run(&run),
            tree: tree.path(),
            records: &kept,
        },
        time,
    )
}

fn ran((checked, _tree): (Checked, TempDir)) -> Vec<Check> {
    match checked.outcome {
        CheckedOutcome::Ran(checks) => checks.all().to_vec(),
        other => panic!("the checks did not run: {other:?}"),
    }
}

#[test]
fn every_check_runs_and_says_how_it_ended() {
    let checks = ran(run(
        &[
            check("lint", "echo 'line 3 is too long' >&2; exit 1"),
            check("tests", "seq 1 100"),
            check(
                "env",
                "printenv YW_RUN; printenv CARGO_MANIFEST_DIR || echo none",
            ),
        ],
        Duration::from_secs(60),
    ));
    let [lint, tests, env] = checks.as_slice() else {
        panic!("not three checks: {checks:?}");
    };
    assert!(!lint.passed);
    assert_eq!(lint.output, "line 3 is too long");
    assert!(tests.passed);
    let kept: Vec<&str> = tests.output.lines().collect();
    assert_eq!(kept.len(), 60);
    assert_eq!(kept.first(), Some(&"41"));
    // Cargo sets the second for every test it runs, so it is there to leak.
    assert_eq!(env.output, "r-1\nnone");
}

#[test]
fn the_checks_share_one_time_and_none_starts_after_it_is_up() {
    let (checked, _tree) = run(
        &[check("first", "sleep 1"), check("second", "sleep 1")],
        Duration::from_millis(1500),
    );
    // Each check alone ends within the time; together they do not.
    assert!(matches!(checked.outcome, CheckedOutcome::OutOfTime));

    let (checked, tree) = run(
        &[check("first", "sleep 5"), check("second", "touch started")],
        Duration::from_millis(500),
    );
    assert!(matches!(checked.outcome, CheckedOutcome::OutOfTime));
    assert!(!tree.path().join("started").exists());
}

/// Raises `stop` once `file` exists.
fn raise_when(file: &Path, stop: &Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    let (file, stop) = (file.to_owned(), Arc::clone(stop));
    std::thread::spawn(move || {
        let waited = Instant::now();
        while !file.exists() && waited.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(20));
        }
        stop.store(true, Ordering::Relaxed);
    })
}

#[test]
fn a_stop_ends_the_check_at_work_and_starts_no_other() {
    let tree = TempDir::new().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let raising = raise_when(&tree.path().join("started"), &stop);
    let (checked, tree) = run_until(
        &[
            check("first", "touch started; sleep 30"),
            check("second", "touch second"),
        ],
        Duration::from_secs(60),
        &stop,
        tree,
    );
    raising.join().unwrap();
    assert!(matches!(checked.outcome, CheckedOutcome::Stopped));
    assert!(checked.took < Duration::from_secs(20));
    assert!(!tree.path().join("second").exists());
}

/// A command that writes down each of its runs, and says the first `times` of them that the work is
/// not at fault.
fn disturbed(times: u32, then: &str) -> String {
    format!(
        "echo run >> runs; [ $(wc -l < runs) -le {times} ] && {{ echo out of memory; exit 75; }}; {then}"
    )
}

fn runs(tree: &TempDir) -> usize {
    std::fs::read_to_string(tree.path().join("runs"))
        .unwrap()
        .lines()
        .count()
}

#[test]
fn a_command_that_says_the_work_is_not_at_fault_runs_again_and_its_next_answer_counts() {
    for (then, passed) in [("true", true), ("echo a test fails; exit 1", false)] {
        let (checked, tree) = run(
            &[check("tests", &disturbed(2, then)), check("lint", "true")],
            Duration::from_secs(60),
        );
        assert_eq!(runs(&tree), 3);
        let checks = ran((checked, tree));
        assert_eq!(
            checks.iter().map(|check| check.passed).collect::<Vec<_>>(),
            [passed, true],
            "{checks:?}"
        );
    }
}

#[test]
fn a_command_that_never_judges_the_work_ends_the_checks_and_keeps_what_it_printed_private() {
    let (checked, tree) = run(
        &[
            check("tests", &disturbed(9, "true")),
            check("lint", "touch linted"),
        ],
        Duration::from_secs(60),
    );
    let CheckedOutcome::HeldUp(why) = checked.outcome else {
        panic!("the checks judged the work: {:?}", checked.outcome);
    };
    assert!(
        why.contains("'tests'") && why.ends_with("/check-3") && !why.contains("out of memory"),
        "{why}"
    );
    assert_eq!(runs(&tree), 3);
    assert!(!tree.path().join("linted").exists());
}

#[test]
fn every_run_of_a_check_keeps_all_it_printed_and_the_list_says_how_it_ended() {
    let (records, tree) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let checked = run_keeping(
        &records,
        vec![Duration::from_millis(10)],
        &[
            check("tests", &disturbed(1, "seq 1 100; exit 1")),
            check("lint", "echo 'line 3 is too long' >&2"),
        ],
        Duration::from_secs(60),
        &Arc::default(),
        &tree,
    );
    let outputs = Outputs::of(records.path());
    let listed = outputs.told(|_| true, None).unwrap();
    let told: Vec<_> = listed
        .iter()
        .map(|one| (one.number.get(), one.program.as_str(), one.end.unwrap()))
        .collect();
    assert_eq!(
        told,
        [
            (1, "tests", OutputEnd::Disturbed),
            (2, "tests", OutputEnd::Failed),
            (3, "lint", OutputEnd::Passed),
        ]
    );
    let first = &listed[0];
    assert_eq!(
        (first.stage, first.round, first.stream),
        (OutputStage::Checking, 2, OutputStream::All)
    );
    let printed = |number| {
        let file = outputs.open(number).unwrap().unwrap();
        std::io::read_to_string(file).unwrap()
    };
    let numbers: Vec<_> = listed.iter().map(|one| one.number).collect();
    assert_eq!(printed(numbers[0]), "out of memory\n");
    assert_eq!(printed(numbers[1]).lines().count(), 100);
    // What the agent is told of a check names the file that holds the rest.
    let checks = ran((checked, tree));
    let whole: Vec<_> = checks.iter().map(|check| check.whole).collect();
    assert_eq!(whole, [Some(numbers[1]), Some(numbers[2])]);
}

#[test]
fn a_stop_and_the_end_of_the_time_end_the_wait_for_another_run() {
    let long = || vec![Duration::from_secs(30)];
    let commands = [check("tests", &disturbed(9, "true"))];
    let (checked, _tree) = run_again_after(
        long(),
        &commands,
        Duration::from_millis(800),
        &Arc::default(),
        TempDir::new().unwrap(),
    );
    assert!(matches!(checked.outcome, CheckedOutcome::OutOfTime));

    let tree = TempDir::new().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let raising = raise_when(&tree.path().join("runs"), &stop);
    let (checked, tree) = run_again_after(long(), &commands, Duration::from_secs(60), &stop, tree);
    raising.join().unwrap();
    assert!(matches!(checked.outcome, CheckedOutcome::Stopped));
    assert!(checked.took < Duration::from_secs(20));
    assert_eq!(runs(&tree), 1);
}
