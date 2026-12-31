use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::symlink;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use time::OffsetDateTime;
use yw_secret::model::{ProcessId, ProcessIdentity};
use yw_secret::ports::Processes;
use yw_secret_host::KernelProcesses;

use super::support::{example, is_busy, start_written};

/// A program that runs until it is stopped, and the number it says its process has. It ends with the
/// test too, when its standard input does.
struct Waiting {
    child: Child,
    id: ProcessId,
}

impl Waiting {
    fn start(command: &mut Command) -> Self {
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = start_written(|| command.spawn(), is_busy).unwrap();
        let mut line = String::new();
        let mut said = BufReader::new(child.stdout.take().unwrap());
        said.read_line(&mut line).unwrap();
        let id = ProcessId::new(line.trim().parse().unwrap()).unwrap();
        Self { child, id }
    }

    /// Lets it end, and collects it.
    fn stop(mut self) {
        drop(self.child.stdin.take());
        self.child.wait().unwrap();
    }
}

fn me() -> ProcessId {
    ProcessId::new(std::process::id()).unwrap()
}

#[test]
fn an_ancestor_is_a_process_that_started_this_one_itself_or_through_others() {
    let processes = KernelProcesses::new();
    let helper = example("wait_for_input");
    let child = Waiting::start(&mut Command::new(&helper));
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", "\"$0\"; exit 0"]).arg(&helper);
    let grandchild = Waiting::start(&mut shell);

    let parent = ProcessId::new(std::os::unix::process::parent_id()).unwrap();
    assert!(processes.is_ancestor(parent, me()));
    assert!(processes.is_ancestor(me(), grandchild.id));
    assert!(!processes.is_ancestor(grandchild.id, me()), "the other way");
    assert!(!processes.is_ancestor(child.id, grandchild.id), "a sibling");
    assert!(!processes.is_ancestor(me(), me()), "itself");
    child.stop();
    grandchild.stop();
}

#[test]
fn a_process_is_known_by_its_start_and_the_real_path_of_its_program() {
    let directory = tempfile::tempdir().unwrap();
    let link = directory.path().join("link");
    let helper = example("wait_for_input").canonicalize().unwrap();
    symlink(&helper, &link).unwrap();
    let before = OffsetDateTime::now_utc();
    let waiting = Waiting::start(&mut Command::new(&link));
    let after = OffsetDateTime::now_utc();

    let found = KernelProcesses::new().identify(waiting.id).unwrap();
    assert_eq!(found.id, waiting.id);
    assert_eq!(found.program.unwrap().as_path(), helper);
    // Linux tells the time its clock started at in whole seconds, and when a process started after
    // that in ticks, a hundredth of a second each: both cut off what is left over.
    let cut_off = Duration::from_millis(1_010);
    let started = found.started;
    assert!(
        (before - cut_off..=after + cut_off).contains(&started),
        "it started at {started}, between {before} and {after}"
    );
    waiting.stop();
}

#[test]
fn a_process_is_alive_until_it_ends_and_never_one_that_started_at_another_time() {
    let processes = KernelProcesses::new();
    let directory = tempfile::tempdir().unwrap();
    let program = directory.path().join("program");
    fs::copy(example("wait_for_input"), &program).unwrap();
    let mut waiting = Waiting::start(&mut Command::new(&program));
    let identity = processes.identify(waiting.id).unwrap();
    assert!(processes.is_alive(&identity));

    fs::remove_file(&program).unwrap();
    // As an update does. It is the same process, and what it runs is not known any more.
    assert!(processes.is_alive(&identity));
    assert_eq!(
        processes.identify(waiting.id),
        Some(ProcessIdentity {
            program: None,
            ..identity.clone()
        })
    );
    let earlier = ProcessIdentity {
        started: identity.started - Duration::from_micros(1),
        ..identity.clone()
    };
    assert!(!processes.is_alive(&earlier), "another one had its number");

    // It ends, and this process, which started it, does not ask for its status yet.
    waiting.child.kill().unwrap();
    let limit = Instant::now() + Duration::from_secs(20);
    while processes.is_alive(&identity) {
        assert!(Instant::now() < limit, "it ended and still counts as alive");
        thread::sleep(Duration::from_millis(5));
    }
    waiting.child.wait().unwrap();
    assert_eq!(processes.identify(waiting.id), None);
}

#[test]
fn two_processes_started_right_after_each_other_have_different_starts() {
    let processes = KernelProcesses::new();
    let start = || {
        let waiting = Waiting::start(&mut Command::new(example("wait_for_input")));
        let started = processes.identify(waiting.id).unwrap().started;
        waiting.stop();
        started
    };
    // Four, so that at least two start within one second. Linux counts in hundredths of one.
    let mut starts: Vec<_> = (0..4)
        .map(|_| {
            thread::sleep(Duration::from_millis(30));
            start()
        })
        .collect();
    starts.dedup();
    assert_eq!(starts.len(), 4);
}
