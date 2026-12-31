//! A program outside as a process of the system: started in a process group of its own, and ended with
//! everything that it started.

use std::collections::BTreeSet;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use yw_code_graph::ports::AdapterFault;
use yw_supervise::Descendants;

/// How often a signal is looked for.
const WATCH: Duration = Duration::from_millis(50);

/// The programs that run now, by the ids of their process groups. A process has one of these: the first of
/// two that hears a signal would end the process before the other ends its programs.
#[derive(Default)]
pub struct Groups {
    running: Mutex<BTreeSet<i32>>,
    is_watched: OnceLock<()>,
}

/// A program with what it started. All of it ends when this is dropped.
pub(super) struct Group {
    child: Child,
    id: i32,
    descendants: Descendants,
    groups: Arc<Groups>,
}

impl Groups {
    fn lock(&self) -> MutexGuard<'_, BTreeSet<i32>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// From the first program on, the signals that end this process end the programs too. They stand in
    /// groups of their own, so that no terminal sends them any.
    fn watch(self: &Arc<Self>) -> std::io::Result<()> {
        if self.is_watched.set(()).is_err() {
            return Ok(());
        }
        let caught = Arc::new(AtomicUsize::new(0));
        for signal in [SIGINT, SIGTERM, SIGHUP] {
            let number = usize::try_from(signal).unwrap_or_default();
            signal_hook::flag::register_usize(signal, Arc::clone(&caught), number)?;
        }
        let groups = Arc::clone(self);
        thread::spawn(move || {
            loop {
                thread::sleep(WATCH);
                let signal = caught.swap(0, Ordering::SeqCst);
                if signal == 0 {
                    continue;
                }
                // Held to the end, so that no program is started any more.
                let running = groups.lock();
                for id in running.iter() {
                    end(*id, &mut Descendants::default());
                }
                let signal = i32::try_from(signal).unwrap_or(SIGTERM);
                if let Err(error) = signal_hook::low_level::emulate_default_handler(signal) {
                    tracing::debug!(error = %error, "a signal did not end this process");
                }
            }
        });
        Ok(())
    }
}

/// Ends a process group, and what its processes put into groups of their own.
fn end(id: i32, descendants: &mut Descendants) {
    descendants.look(id);
    if let Err(error) = killpg(Pid::from_raw(id), Signal::SIGKILL) {
        tracing::debug!(error = %error, id, "a program took no signal");
    }
    descendants.kill();
}

impl Group {
    /// Starts a program.
    pub(super) fn start(command: &mut Command, groups: &Arc<Groups>) -> Result<Self, AdapterFault> {
        let missing =
            |error: std::io::Error| AdapterFault::missing(format!("it cannot be started: {error}"));
        groups.watch().map_err(missing)?;
        // The signals wait for the lock, so that none of them misses a program that has just begun.
        let mut running = groups.lock();
        let mut child = command.process_group(0).spawn().map_err(missing)?;
        let Ok(id) = i32::try_from(child.id()) else {
            // Without its number it could not be ended later.
            let ended = child.kill().and_then(|()| child.wait());
            ended.map_err(missing)?;
            return Err(AdapterFault::missing("its number cannot be used"));
        };
        running.insert(id);
        drop(running);
        Ok(Self {
            child,
            id,
            descendants: Descendants::default(),
            groups: Arc::clone(groups),
        })
    }

    /// The program itself.
    pub(super) const fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Remembers what the program started so far.
    pub(super) fn look(&mut self) {
        self.descendants.look(self.id);
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        end(self.id, &mut self.descendants);
        // From here on its number may become another's.
        self.groups.lock().remove(&self.id);
        if let Err(error) = self.child.wait() {
            tracing::debug!(error = %error, "a program could not be waited for");
        }
    }
}
