//! The processes a command started, by the system's own list. An agent's program puts each shell
//! command in a process group of its own, so a signal to the program's group misses them; they are
//! found as the program's descendants while it runs, and remembered, since a command whose parent
//! ended is nobody's descendant any more.

use std::collections::HashMap;
use std::process::{Command, Stdio};

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

/// Every process one command was seen to start, each with when it started, which tells it from
/// another process given its number later.
#[derive(Default)]
pub struct Descendants(HashMap<i32, String>);

impl Descendants {
    /// Adds the processes that descend from the process `root` now.
    pub fn look(&mut self, root: i32) {
        let listed = list();
        let mut parents = vec![root];
        while let Some(parent) = parents.pop() {
            for process in listed.iter().filter(|process| process.parent == parent) {
                if process.id != root {
                    parents.push(process.id);
                    self.0.insert(process.id, process.started.clone());
                }
            }
        }
    }

    /// Kills each of them that still runs.
    pub fn kill(&self) {
        for process in list() {
            if self.0.get(&process.id) == Some(&process.started) {
                send(process.id, Signal::SIGKILL);
            }
        }
    }
}

/// Sends `signal` to a process; one that ended meanwhile is no error.
pub(crate) fn send(id: i32, signal: Signal) {
    if let Err(error) = kill(Pid::from_raw(id), signal) {
        tracing::debug!(error = %error, id, "a process of an agent took no signal");
    }
}

struct Process {
    id: i32,
    parent: i32,
    started: String,
}

/// Every process of the system; none when its list cannot be had.
fn list() -> Vec<Process> {
    let listed = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,lstart="])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match listed {
        Ok(output) => String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(read)
            .collect(),
        Err(error) => {
            tracing::debug!(error = %error, "the system's processes could not be listed");
            Vec::new()
        }
    }
}

/// One line of the list: the process, its parent, and when it started.
fn read(line: &str) -> Option<Process> {
    let mut words = line.split_whitespace();
    Some(Process {
        id: words.next()?.parse().ok()?,
        parent: words.next()?.parse().ok()?,
        started: words.collect::<Vec<_>>().join(" "),
    })
}
