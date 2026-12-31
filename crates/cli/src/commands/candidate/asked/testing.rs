//! A checkout with records of candidates, for the tests of what is told of them.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use serde_json::{Value, json};
use tempfile::TempDir;

use yw_client::ClientOptions;
use yw_client::git_dirs::GitDirs;

use super::super::journal::{Journal, Journals};
use super::super::testing::put;
use super::{Heard, Outcome, answered};
use crate::context::Context;
use crate::output::Printer;

/// A checkout whose records lie in the home directory of its person.
pub(super) struct Bench {
    home: TempDir,
}

impl Bench {
    /// One without a file of scenarios and without a record.
    pub(super) fn new() -> Self {
        let bench = Self {
            home: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(bench.checkout().join(".git/yw")).unwrap();
        bench
    }

    /// The home directory.
    pub(super) fn home(&self) -> &Path {
        self.home.path()
    }

    /// The top of the checkout.
    pub(super) fn checkout(&self) -> PathBuf {
        self.home().join("widgets")
    }

    /// The file of scenarios.
    pub(super) fn release_file(&self) -> PathBuf {
        self.checkout().join(".git/yw/release.toml")
    }

    /// Has the checkout be one of Git, with a remote of each of these names.
    pub(super) fn with_remotes(&self, names: &[&str]) {
        let git = |args: &[&str]| {
            let mut git = Command::new("git");
            let done = git.arg("-C").arg(self.checkout()).args(args).output();
            assert!(done.unwrap().status.success(), "{args:?}");
        };
        git(&["init", "-q"]);
        for name in names {
            git(&[
                "remote",
                "add",
                name,
                "https://example.com/acme/widgets.git",
            ]);
        }
    }

    /// What a listener has that works at the top of `checkout`, where `more` variables are set.
    pub(super) fn listener(&self, checkout: PathBuf, more: &[(&str, &str)]) -> Context {
        let (home, state) = (self.home(), self.home().join("state"));
        let own = [
            ("HOME", home.to_str().unwrap()),
            ("YW_CONFIG_DIR", home.to_str().unwrap()),
            ("YW_STATE_DIR", state.to_str().unwrap()),
        ];
        let env = own.iter().chain(more);
        let env = env.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        Context::new(
            HashMap::from_iter(env),
            checkout,
            Printer::new(false, false),
            ClientOptions::default(),
        )
    }

    /// What is answered to `want`.
    pub(super) fn answer(&self, want: Value) -> Value {
        answer(want, &self.listener(self.checkout(), &[]))
    }

    /// What is told of all that is there.
    pub(super) fn look(&self) -> Value {
        here(self.answer(json!({"do": "look"})))
    }

    /// The report of the candidate called by `digit`.
    pub(super) fn report(&self, digit: char) -> Value {
        let candidate = digit.to_string().repeat(64);
        let mut told = self.answer(json!({"do": "report", "candidate": candidate}));
        assert!(told["report"].is_object(), "{told}");
        told["report"].take()
    }

    /// What is kept of all candidates.
    pub(super) fn journals(&self) -> Journals {
        let dirs = GitDirs::at(&self.checkout()).unwrap();
        Journals::of(&dirs, &self.listener(self.checkout(), &[])).unwrap()
    }

    /// Keeps `record`, a [record] of one.
    pub(super) fn keep(&self, record: Value) -> Journal {
        let id = record["candidate"]["id"].as_str().unwrap().to_owned();
        let journal = self.journals().journal(&id.try_into().unwrap());
        journal
            .write(&serde_json::from_value(record).unwrap())
            .unwrap();
        journal
    }
}

/// What a machine that answers with `told` has there.
pub(super) fn here(mut told: Value) -> Value {
    assert!(told["here"].is_object(), "{told}");
    told["here"].take()
}

/// What a machine answers to `want`, as it goes to the server. A process that is begun for it does nothing.
pub(super) fn answer(want: Value, ctx: &Context) -> Value {
    answer_by("true", want, SystemTime::now(), ctx)
}

/// The same, where the server was asked for `want` at `asked_at` and `program` stands in place of yw. It has
/// ended by then. There is `null` for no answer.
pub(super) fn answer_by(program: &str, want: Value, asked_at: SystemTime, ctx: &Context) -> Value {
    serde_json::to_value(outcome_by(program, want, asked_at, ctx).answer).unwrap()
}

/// What the terminal of the listener says of it.
pub(super) fn news_by(
    program: &str,
    want: Value,
    asked_at: SystemTime,
    ctx: &Context,
) -> Option<String> {
    outcome_by(program, want, asked_at, ctx).news
}

fn outcome_by(program: &str, want: Value, asked_at: SystemTime, ctx: &Context) -> Outcome {
    let heard = Heard {
        want: serde_json::from_value(want).unwrap(),
        asked_at,
        program: program.into(),
    };
    let mut outcome = answered(&heard, ctx);
    if let Some(mut begun) = outcome.begun.take() {
        begun.wait().unwrap();
    }
    outcome
}

/// The record of the candidate called by `digit`, with what `more` says of it.
pub(super) fn record(digit: char, more: &Value) -> Value {
    let step =
        |name: &str| json!({"name": name, "command": format!("make {name}"), "timeout_ms": null});
    let mut record = json!({
        "version": 1,
        "candidate": {
            "name": "release",
            "id": digit.to_string().repeat(64),
            "recipient": "production",
            "base": {"name": "origin/main", "revision": "0".repeat(40)},
            "changes": [change("totals", 1, &[]), change("taxes", 2, &[])],
            "in_base": [],
            "left_out": [],
            "blockers_read": "no_items",
            "prepare": ["install"],
            "checks": ["lint", "tests"],
            "most_trials": 25,
            "most_seconds": 5400,
        },
        "named": [],
        "prepare": [step("install")],
        "checks": [step("lint"), step("tests")],
        "machine": {"name": "bob-mac", "system": "macos aarch64", "git": "git version 2.53.0"},
        "outputs": "trials-1",
        "tree": null,
        "began_at": "2026-03-02T09:00:00Z",
        "tried_at": null,
        "trials": [],
        "verdict": null,
    });
    put(&mut record, more);
    record
}

/// A change of a candidate that cannot be joined without those that it `needs`.
pub(super) fn change(name: &str, commit: u32, needs: &[&str]) -> Value {
    let need = |name: &&str| json!({"change": name, "known_from": "the list of changes says so"});
    json!({
        "name": name,
        "revision": commit_called(commit),
        "adds": 1,
        "title": "",
        "item": null,
        "needs": needs.iter().map(need).collect::<Vec<_>>(),
    })
}

/// The full name of a commit.
pub(super) fn commit_called(number: u32) -> String {
    format!("{number:040}")
}
