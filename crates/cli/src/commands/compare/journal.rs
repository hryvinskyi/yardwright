//! Where this machine keeps what came of the comparisons that were made on it. Only its user may
//! read it.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rand::RngExt as _;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use yw_client::private_file::{self, Principal};
use yw_comparison::{Attempt, Comparison};
use yw_run::RunKey;

use super::record::{Begun, LookedAt, Made, VERSION};
use crate::commands::kept::{self, Alone, Unread, key_of};
use crate::context::Context;
use crate::failure::Failure;

const BEGUN: &str = "comparison.json";
const TASKS: &str = "tasks.json";
const ATTEMPTS: &str = "attempts";

/// The folder with what the looks at comparisons left that none was made of.
const LOOKS: &str = "looks";

/// What a comparison is known by.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(super) struct Key(String);

impl Key {
    const PREFIX: &str = "c-";
    const DIGITS: usize = 8;

    /// One that none has.
    fn new() -> Self {
        Self(format!(
            "{}{:08x}",
            Self::PREFIX,
            rand::rng().random::<u32>()
        ))
    }

    /// The whole key, with what every key begins with.
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }

    /// The key of a part of its work, by the `name` of the part, for what the agents and commands
    /// find their work by.
    ///
    /// # Errors
    /// A [`Failure`] when the name is none for a run.
    pub(super) fn of_part(&self, name: &str) -> Result<RunKey, Failure> {
        let part = format!("{}-{name}", self.0);
        RunKey::parse(&part)
            .map_err(|error| Failure::config("comparison_impossible", format!("{error}.")))
    }
}

impl TryFrom<String> for Key {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let digits = text.strip_prefix(Self::PREFIX).unwrap_or_default();
        let is_digit = |digit: u8| matches!(digit, b'0'..=b'9' | b'a'..=b'f');
        if digits.len() == Self::DIGITS && digits.bytes().all(is_digit) {
            Ok(Self(text))
        } else {
            Err("no comparison has such a key")
        }
    }
}

impl From<Key> for String {
    fn from(key: Key) -> Self {
        key.0
    }
}

impl fmt::Display for Key {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(&self.0)
    }
}

/// What is kept of all comparisons.
pub(super) struct Journals {
    dir: PathBuf,
    principal: Principal,
}

/// What is kept of one comparison.
pub(super) struct Journal {
    key: Key,
    dir: PathBuf,
    principal: Principal,
}

impl Journals {
    /// Those of this machine.
    ///
    /// # Errors
    /// A [`Failure`] when it names no place for them.
    pub(super) fn of(ctx: &Context) -> Result<Self, Failure> {
        Ok(Self {
            dir: ctx.locations()?.state_dir().join("comparisons"),
            principal: Principal::from_env(&|name| ctx.var(name)),
        })
    }

    /// The folder for a look at the comparison that is written in `file`.
    pub(super) fn look_at(&self, file: &Path) -> PathBuf {
        self.dir.join(LOOKS).join(key_of(file))
    }

    /// The place of a comparison that is about to begin.
    pub(super) fn new_one(&self) -> Journal {
        self.journal(Key::new())
    }

    fn journal(&self, key: Key) -> Journal {
        Journal {
            dir: self.dir.join(key.as_str()),
            key,
            principal: self.principal.clone(),
        }
    }

    /// Every comparison that is kept, by the keys.
    pub(super) fn all(&self) -> Vec<Journal> {
        let entries = fs::read_dir(&self.dir).into_iter().flatten();
        let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        let mut keys: Vec<Key> = names.filter_map(|name| Key::try_from(name).ok()).collect();
        keys.sort();
        let kept = keys.into_iter().map(|key| self.journal(key));
        kept.filter(|journal| journal.dir.join(BEGUN).is_file())
            .collect()
    }

    /// The one whose key begins with `start`, with or without what every key begins with.
    ///
    /// # Errors
    /// A [`Failure`] when there is none, or more than one, or when `start` tells none from another.
    pub(super) fn beginning_with(&self, start: &str) -> Result<Journal, Failure> {
        let digits = start.strip_prefix(Key::PREFIX).unwrap_or(start);
        if digits.is_empty() {
            let message =
                "Say which comparison by the first digits of its key. yw compare list names them.";
            return Err(Failure::config("comparison_ambiguous", message));
        }
        let mut fitting = self.all();
        fitting.retain(|journal| {
            let own = journal.key.as_str().strip_prefix(Key::PREFIX);
            own.is_some_and(|own| own.starts_with(digits))
        });
        if fitting.len() > 1 {
            let keys: Vec<&str> = fitting.iter().map(|one| one.key.as_str()).collect();
            let message = format!(
                "{start} begins the key of more than one comparison: {}.",
                keys.join(", ")
            );
            return Err(Failure::config("comparison_ambiguous", message));
        }
        fitting.pop().ok_or_else(|| none_kept(start))
    }
}

impl Journal {
    /// What the comparison is known by.
    pub(super) const fn key(&self) -> &Key {
        &self.key
    }

    /// Where all that is kept of it is.
    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    /// The folder of the attempt with this `number`: its state, what its commands printed, and its
    /// patch.
    pub(super) fn of_attempt(&self, number: u32) -> PathBuf {
        self.dir.join(ATTEMPTS).join(number.to_string())
    }

    /// The patch with the work of the attempt with this `number`.
    pub(super) fn patch(&self, number: u32) -> PathBuf {
        self.of_attempt(number).join("work.patch")
    }

    /// What the look at the tasks is known by to the commands of the project.
    ///
    /// # Errors
    /// As [`Key::of_part`].
    pub(super) fn key_of_the_look(&self) -> Result<RunKey, Failure> {
        self.key.of_part("look")
    }

    /// The folder of the look at the tasks.
    pub(super) fn of_the_look(&self) -> PathBuf {
        self.dir.join("look")
    }

    /// Has this process be the only one that works with the comparison.
    ///
    /// # Errors
    /// A [`Failure`] when another one does, or nothing can be written.
    pub(super) fn alone(&self) -> Result<Alone, Failure> {
        let alone = Alone::in_dir(&self.dir).map_err(|error| not_kept(&error))?;
        alone.ok_or_else(|| {
            let message = format!(
                "Another process works with comparison {}. Wait for it, or stop it.",
                self.key
            );
            Failure::refused("comparison_runs", message)
        })
    }

    /// Whether a process works with it now.
    pub(super) fn is_under_way(&self) -> bool {
        Alone::is_held(&self.dir)
    }

    /// What it was begun with.
    pub(super) fn read(&self) -> Result<Begun, Unread> {
        self.held(BEGUN).unwrap_or_else(|| {
            Err(Unread::Broken {
                path: self.dir.join(BEGUN),
                why: "it was just deleted".to_owned(),
            })
        })
    }

    /// The same, for a command that needs it.
    ///
    /// # Errors
    /// A [`Failure`] when it cannot be read.
    pub(super) fn begun(&self) -> Result<Begun, Failure> {
        self.read().map_err(|unread| self.unread(&unread))
    }

    /// The same; none when what is kept is not what yw wrote.
    ///
    /// # Errors
    /// A [`Failure`] when a newer yw wrote it.
    pub(super) fn begun_unless_broken(&self) -> Result<Option<Begun>, Failure> {
        match self.read() {
            Ok(begun) => Ok(Some(begun)),
            Err(Unread::Broken { .. }) => Ok(None),
            Err(newer @ Unread::Newer) => Err(self.unread(&newer)),
        }
    }

    /// What was found of its tasks; none when nobody looked to the end.
    ///
    /// # Errors
    /// A [`Failure`] when it cannot be read.
    pub(super) fn looked_at(&self) -> Result<Option<LookedAt>, Failure> {
        let held = self.held(TASKS).transpose();
        held.map_err(|unread| self.unread(&unread))
    }

    /// Its attempts, by their numbers.
    ///
    /// # Errors
    /// A [`Failure`] when one of them cannot be read: the money would be counted without it.
    pub(super) fn attempts(&self) -> Result<Vec<Made>, Failure> {
        let entries = match fs::read_dir(self.dir.join(ATTEMPTS)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.map_err(|error| not_kept(&error))?,
        };
        let mut attempts = Vec::new();
        for entry in entries {
            let name = entry.map_err(|error| not_kept(&error))?.file_name();
            let Some(name) = name.to_str().filter(|name| name.ends_with(".json")) else {
                continue;
            };
            let made: Option<Result<Made, _>> = self.held(&format!("{ATTEMPTS}/{name}"));
            if let Some(made) = made {
                attempts.push(made.map_err(|unread| self.unread(&unread))?);
            }
        }
        attempts.sort_by_key(|made| made.attempt.number);
        Ok(attempts)
    }

    /// The comparison as far as it has come: `begun`, what was found of its tasks, and `made`.
    ///
    /// # Errors
    /// A [`Failure`] when no yw would have written it down so.
    pub(super) fn comparison(
        &self,
        begun: &Begun,
        looked_at: LookedAt,
        made: &[Made],
    ) -> Result<Comparison, Failure> {
        let strange = |error: &dyn fmt::Display| self.broken(&error.to_string());
        let plan = begun.plan().map_err(|error| strange(&error))?;
        let attempts: Vec<Attempt> = made.iter().map(|made| made.attempt.clone()).collect();
        Comparison::of(plan, looked_at.tasks, attempts).map_err(|error| strange(&error))
    }

    fn held<T: DeserializeOwned>(&self, name: &str) -> Option<Result<T, Unread>> {
        kept::read(&self.dir.join(name), VERSION, &self.principal)
    }

    fn write<T: Serialize>(&self, name: &str, record: &T) -> Result<(), Failure> {
        let text = serde_json::to_string_pretty(record).map_err(io::Error::from);
        let written = text.and_then(|text| {
            private_file::write(&self.dir.join(name), &text, &self.principal)
                .map_err(io::Error::other)
        });
        written.map_err(|error| not_kept(&error))
    }

    /// Writes down what it is begun with.
    ///
    /// # Errors
    /// A [`Failure`] when it cannot be written.
    pub(super) fn write_begun(&self, begun: &Begun) -> Result<(), Failure> {
        self.write(BEGUN, begun)
    }

    /// Writes down what was found of its tasks.
    ///
    /// # Errors
    /// As [`Self::write_begun`].
    pub(super) fn write_looked_at(&self, looked_at: &LookedAt) -> Result<(), Failure> {
        self.write(TASKS, looked_at)
    }

    /// Writes down an attempt.
    ///
    /// # Errors
    /// As [`Self::write_begun`].
    pub(super) fn write_made(&self, made: &Made) -> Result<(), Failure> {
        self.write(&format!("{ATTEMPTS}/{}.json", made.attempt.number), made)
    }

    /// Deletes all that is kept of it.
    ///
    /// # Errors
    /// Something cannot be deleted; the comparison can still be named then.
    pub(super) fn remove(&self) -> io::Result<()> {
        kept::remove_with_last(&self.dir, BEGUN)
    }

    fn unread(&self, unread: &Unread) -> Failure {
        match unread {
            Unread::Newer => {
                let message = format!(
                    "Comparison {} was written down by a newer yw. Update yw to go on with it or to read it.",
                    self.key
                );
                Failure::config("newer_comparison_record", message)
            }
            Unread::Broken { .. } => self.broken(&unread.to_string()),
        }
    }

    fn broken(&self, why: &str) -> Failure {
        let key = &self.key;
        let message = format!(
            "What is kept of comparison {key} is lost: {why}. yw compare delete {key} deletes it."
        );
        Failure::config("comparison_record_unreadable", message)
    }
}

fn none_kept(start: &str) -> Failure {
    let message = format!(
        "No comparison that was made here has a key that begins with {start}. yw compare list names them."
    );
    Failure::config("no_comparison_record", message)
}

/// That what came of attempts would be lost.
pub(super) fn not_kept(error: &io::Error) -> Failure {
    let message = format!("What comes of the comparison cannot be written down: {error}.");
    Failure::config("comparison_not_kept", message)
}
