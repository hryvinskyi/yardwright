//! What this machine lacks to open the pull request of a run. A run does its work before it opens
//! one, so whoever starts it is told first.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::process::Command;

use yw_domain::run::listener::MachineLack;

/// How long `gh` may take to say whether it is signed in: the system may ask the person first.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long what was found counts while the machine lacks nothing.
const COUNTS: Duration = Duration::from_secs(60);

/// How long it counts while something is missing, which a person puts right with the form open.
const COUNTS_AMISS: Duration = Duration::from_secs(5);

/// What the machine has to open pull requests with, as it was last looked at.
pub(super) struct Equipment {
    checkout: PathBuf,
    lacks: BTreeSet<MachineLack>,
    /// Whether it was ever told what it lacks.
    is_known: bool,
    looked: Option<Instant>,
}

impl Equipment {
    pub(super) const fn of(checkout: PathBuf) -> Self {
        Self {
            checkout,
            lacks: BTreeSet::new(),
            is_known: false,
            looked: None,
        }
    }

    /// What it lacks now, and whether that is news since the last time it was asked.
    pub(super) async fn look(&mut self) -> (BTreeSet<MachineLack>, bool) {
        let counts = if self.lacks.is_empty() {
            COUNTS
        } else {
            COUNTS_AMISS
        };
        if self.looked.is_some_and(|looked| looked.elapsed() < counts) {
            return (self.lacks.clone(), false);
        }
        let found = self.found().await;
        self.looked = Some(Instant::now());
        // Without an answer nothing is known to have changed.
        let news = found.is_some_and(|found| {
            let news = found != self.lacks;
            self.lacks = found;
            self.is_known = true;
            news
        });
        (self.lacks.clone(), news)
    }

    /// Whether `gh` is signed in, as it was last looked at; `None` when that is not known, or `gh` is not
    /// there.
    pub(super) fn signed_in(&self) -> Option<bool> {
        let is_there = self.is_known && !self.lacks.contains(&MachineLack::ForgeTool);
        is_there.then(|| !self.lacks.contains(&MachineLack::ForgeSignIn))
    }

    /// Asks `gh` whether it has a token for the forge, which it answers without asking the forge.
    async fn found(&self) -> Option<BTreeSet<MachineLack>> {
        let asked = Command::new("gh")
            .args(["auth", "token", "--hostname", "github.com"])
            .current_dir(&self.checkout)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status();
        match tokio::time::timeout(PATIENCE, asked).await {
            Ok(Ok(status)) if status.success() => Some(BTreeSet::new()),
            Ok(Ok(_)) => Some(BTreeSet::from([MachineLack::ForgeSignIn])),
            Ok(Err(error)) if error.kind() == ErrorKind::NotFound => {
                Some(BTreeSet::from([MachineLack::ForgeTool]))
            }
            Ok(Err(_)) | Err(_) => None,
        }
    }
}

/// What is said here of a machine that lacks something, and once it lacks nothing again.
pub(super) fn told(lacks: &BTreeSet<MachineLack>) -> &'static str {
    match lacks.first() {
        None => "gh is ready: runs can open their pull requests.",
        Some(MachineLack::ForgeTool) => {
            "gh is not installed here, so no run can be started from the board: it could not open its pull request. Install the GitHub CLI, then run gh auth login."
        }
        Some(MachineLack::ForgeSignIn) => {
            "gh is not signed in here, so no run can be started from the board: it could not open its pull request. Run gh auth login."
        }
    }
}
