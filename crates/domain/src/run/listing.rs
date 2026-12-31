//! The list of runs a member looks through: which runs are in it and in what order, how much of it is
//! shown at a time, and how many of the member's own are new to them.

use std::cmp::Reverse;

use thiserror::Error;
use time::OffsetDateTime;

use super::listener::RunMachine;
use super::marks::{RunMarks, RunName};
use super::pipeline::PipelinePlace;
use super::turn::{RunStands, RunTurn};
use super::{RunKey, RunStanding};
use crate::ids::{ItemId, MemberId};
use crate::item::ExternalRef;
use crate::text::as_it_reads;

/// Which runs of the list are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RunShow {
    /// Every one that its member did not put away.
    #[default]
    All,
    /// Of these, those that ask this of the person who runs them.
    Standing(RunStands),
    /// The viewer's own that they put away.
    Archived,
}

/// What the list is ordered by. The runs a member pinned come first whatever it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RunSort {
    /// The latest report, the last one first.
    #[default]
    Changed,
    /// The beginning, the last one first.
    Started,
    /// What a run is called.
    Name,
}

impl RunSort {
    /// Puts the runs in this order. Those it does not tell apart stay as they stood.
    fn order(self, runs: &mut [RunLine]) {
        match self {
            Self::Changed => runs.sort_by_key(|line| Reverse(line.reported_at)),
            Self::Started => runs.sort_by_key(|line| Reverse(line.started_at)),
            Self::Name => runs.sort_by_cached_key(RunLine::called),
        }
    }
}

/// Words a run is looked for by: 1 to 200 characters after trimming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWords(String);

/// Why a text is not such words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the words to look for are 1 to 200 characters")]
pub struct RunWordsError;

impl RunWords {
    /// The most characters.
    pub const MAX_CHARS: usize = 200;

    /// Parses the words.
    ///
    /// # Errors
    /// [`RunWordsError`] when the text breaks the rule above.
    pub fn parse(value: &str) -> Result<Self, RunWordsError> {
        let words = value.trim();
        if words.is_empty() || words.chars().count() > Self::MAX_CHARS {
            return Err(RunWordsError);
        }
        Ok(Self(as_it_reads(words)))
    }

    /// Whether `text` holds the words, in capitals or not.
    fn are_in(&self, text: &str) -> bool {
        as_it_reads(text).contains(&self.0)
    }
}

/// What a member asks of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunQuery {
    /// Whether the runs of the other members are in it too.
    pub everyone: bool,
    /// The id of the machine whose runs alone are in it, as the member named it. Only their own machines
    /// have one here: any other text finds nothing.
    pub machine: Option<String>,
    /// Which runs are shown.
    pub show: RunShow,
    /// Their order.
    pub sort: RunSort,
    /// The words each of them has.
    pub words: Option<RunWords>,
    /// How many are shown at most.
    pub limit: usize,
}

impl RunQuery {
    /// Whether what the runs are called and work on is needed to answer.
    pub fn needs_names(&self) -> bool {
        self.words.is_some() || self.sort == RunSort::Name
    }
}

/// An item a run works on, as far as the run is called and found by it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedItem {
    /// Its id, by which `#7` finds it.
    pub id: ItemId,
    /// Its title.
    pub title: String,
    /// What it is called in the tracker it came from.
    pub reference: Option<ExternalRef>,
}

impl NamedItem {
    fn has(&self, words: &RunWords) -> bool {
        let reference = self.reference.as_ref().map(ToString::to_string);
        words.are_in(&self.title)
            || words.are_in(&format!("#{}", self.id))
            || reference.is_some_and(|reference| words.are_in(&reference))
    }
}

/// A run, as far as the list has to know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLine {
    /// Its key.
    pub run: RunKey,
    /// Who runs it.
    pub member: MemberId,
    /// What it asks of them, and since when.
    pub turn: RunTurn,
    /// When it was first reported.
    pub started_at: OffsetDateTime,
    /// When its latest report came.
    pub reported_at: OffsetDateTime,
    /// The machine it works on, for its member alone; none when that did not say.
    pub machine: Option<RunMachine>,
    /// What its member keeps of it, without the note.
    pub marks: RunMarks,
    /// What it works on, the item it was started for first; empty when the query does not need it.
    pub items: Vec<NamedItem>,
}

impl RunLine {
    /// What the run is called: by the name its member gave it, else by the first item it works on.
    fn called(&self) -> String {
        let title = self.items.first().map(|item| item.title.as_str());
        as_it_reads(self.name().or(title).unwrap_or_default())
    }

    /// The name its member gave it.
    fn name(&self) -> Option<&str> {
        self.marks.name.as_ref().map(RunName::as_str)
    }

    /// The run as `member` reads it in the list. Its machine, and what the member who runs it keeps of it
    /// beside the name they gave it, are for that member alone.
    fn read_by(self, member: MemberId) -> Self {
        if self.member == member {
            return self;
        }
        Self {
            turn: RunTurn {
                seq: 0,
                ..self.turn
            },
            machine: None,
            marks: self.marks.as_read_by_others(),
            ..self
        }
    }

    /// Whether the member who runs it put it away.
    pub fn is_archived(&self) -> bool {
        self.marks.is_archived(self.turn)
    }

    /// Whether it is new to the member who runs it.
    pub fn is_new(&self) -> bool {
        self.marks.is_new(self.turn)
    }

    /// Whether it works on the machine of this id.
    fn is_on(&self, machine: &str) -> bool {
        (self.machine.as_ref()).is_some_and(|works| works.id.as_str() == machine)
    }

    fn has(&self, words: &RunWords) -> bool {
        self.name().is_some_and(|name| words.are_in(name))
            || words.are_in(self.run.as_str())
            || self.items.iter().any(|item| item.has(words))
    }
}

/// What a run tells of itself in the list, beside its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunBrief {
    /// Where it stands.
    pub standing: RunStanding,
    /// The step of its pipeline it is at.
    pub pipeline: Option<PipelinePlace>,
    /// What it works on, the item it was started for first.
    pub items: Vec<NamedItem>,
}

/// What a member is shown of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunList {
    /// The runs shown, in their order, each as the member reads it.
    pub runs: Vec<RunLine>,
    /// Whether there are more of them.
    pub more: bool,
    /// How many runs of the member are new to them, shown or not.
    pub new: usize,
    /// The machine asked for, by the name it had last; none when no run of the member works there.
    pub machine: Option<RunMachine>,
}

impl RunList {
    /// What `viewer` is shown of `lines` when they ask `query`.
    pub fn of(viewer: MemberId, lines: Vec<RunLine>, query: &RunQuery) -> Self {
        let lines: Vec<RunLine> = (lines.into_iter())
            .map(|line| line.read_by(viewer))
            .collect();
        let new = lines.iter().filter(|line| line.is_new()).count();
        let asked = query.machine.as_deref();
        let machine = asked.and_then(|asked| {
            let there = lines.iter().filter(|line| line.is_on(asked));
            there.max_by_key(|line| line.reported_at)?.machine.clone()
        });
        let mut runs: Vec<RunLine> = (lines.into_iter())
            .filter(|line| query.everyone || line.member == viewer)
            .filter(|line| asked.is_none_or(|asked| line.is_on(asked)))
            .filter(|line| match query.show {
                RunShow::All => !line.is_archived(),
                RunShow::Standing(stands) => !line.is_archived() && line.turn.stands == stands,
                RunShow::Archived => line.is_archived(),
            })
            .filter(|line| query.words.as_ref().is_none_or(|words| line.has(words)))
            .collect();
        runs.sort_by(|a, b| a.run.cmp(&b.run));
        query.sort.order(&mut runs);
        runs.sort_by_key(|line| !line.marks.pinned);
        let more = runs.len() > query.limit;
        runs.truncate(query.limit);
        Self {
            runs,
            more,
            new,
            machine,
        }
    }
}
