//! A candidate as a person and a program are told of it.

use std::fmt::{Display, Write as _};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use yw_candidate::{CandidateId, ChangeName, Needed, Revision, Step};

use super::composing::{Composed, ComposedChange, LeftOut};
use super::items::BlockersRead;

/// How much of a commit's name a person is shown.
const SHORT: usize = 12;

/// What a candidate is made of.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct ShownCandidate {
    pub(super) name: String,
    pub(super) id: CandidateId,
    pub(super) recipient: String,
    pub(super) base: ShownBase,
    /// In the order in which they are joined.
    pub(super) changes: Vec<ShownChange>,
    pub(super) in_base: Vec<ShownChange>,
    pub(super) left_out: Vec<LeftOut>,
    pub(super) blockers_read: BlockersRead,
    pub(super) prepare: Vec<String>,
    pub(super) checks: Vec<String>,
    pub(super) most_trials: u32,
    pub(super) most_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct ShownBase {
    pub(super) name: String,
    pub(super) revision: Revision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct ShownChange {
    pub(super) name: ChangeName,
    pub(super) revision: Revision,
    pub(super) adds: usize,
    pub(super) title: String,
    pub(super) item: Option<String>,
    pub(super) needs: Vec<ShownNeed>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct ShownNeed {
    pub(super) change: ChangeName,
    pub(super) known_from: String,
}

impl ShownCandidate {
    pub(super) fn of(composed: &Composed) -> Self {
        let scenario = &composed.scenario;
        let names = |steps: &[Step]| steps.iter().map(|step| step.name.clone()).collect();
        Self {
            name: scenario.name.clone(),
            id: composed.id.clone(),
            recipient: composed.candidate.recipient().to_owned(),
            base: ShownBase {
                name: composed.base.name.clone(),
                revision: composed.base.revision.clone(),
            },
            changes: composed.order.iter().map(ShownChange::of).collect(),
            in_base: composed.in_base.iter().map(ShownChange::of).collect(),
            left_out: composed.left_out.clone(),
            blockers_read: composed.blockers,
            prepare: names(composed.candidate.scenario().prepare()),
            checks: names(composed.candidate.scenario().checks()),
            most_trials: scenario.trials,
            most_seconds: scenario.time.as_secs(),
        }
    }

    /// The change called `name` and those that cannot be joined without it.
    pub(super) fn with_dependents(&self, name: &ChangeName) -> Vec<&ChangeName> {
        let mut with: Vec<&ChangeName> = Vec::new();
        for change in &self.changes {
            let is_hit = |need: &ShownNeed| with.contains(&&need.change);
            if change.name == *name || change.needs.iter().any(is_hit) {
                with.push(&change.name);
            }
        }
        with
    }

    /// The candidate as lines for a person.
    pub(super) fn text(&self) -> String {
        let mut text = format!(
            "{} {} for {}, on {} at {}:",
            self.name,
            self.id.short(),
            self.recipient,
            self.base.name,
            short(&self.base.revision)
        );
        for (place, change) in self.changes.iter().enumerate() {
            let adds = format!(" (adds {})", counted(change.adds, "commit"));
            let _ = write!(text, "\n{}. {}", place + 1, change.line_with(&adds));
            for need in &change.needs {
                let _ = write!(text, "\n   needs {} ({})", need.change, need.known_from);
            }
        }
        if !self.in_base.is_empty() {
            text.push_str("\nIn the base already:");
            for change in &self.in_base {
                let _ = write!(text, "\n   {}", change.line());
            }
        }
        if !self.left_out.is_empty() {
            let names = self.left_out.iter().map(|one| one.name.as_str());
            let _ = write!(text, "\nLeft out: {}", names.collect::<Vec<_>>().join(", "));
            for one in self.left_out.iter().filter(|one| one.still_in > 0) {
                let by: Vec<&str> = one.brought_by.iter().map(ChangeName::as_str).collect();
                let _ = write!(
                    text,
                    "\n   {} of the {} of {} {} out with {}",
                    one.still_in,
                    counted(one.commits, "commit"),
                    one.name,
                    if one.still_in == 1 { "goes" } else { "go" },
                    by.join(", ")
                );
            }
        }
        if !self.prepare.is_empty() {
            let _ = write!(text, "\nMade ready by: {}", self.prepare.join(", "));
        }
        let _ = write!(
            text,
            "\nChecked by: {}\nAt most: {} trials in {}",
            self.checks.join(", "),
            self.most_trials,
            spoken(Duration::from_secs(self.most_seconds))
        );
        text.push_str(match self.blockers_read {
            BlockersRead::NoItems => {
                "\nNo change names its work item, so what blocks them there is not known."
            }
            BlockersRead::All => "",
            BlockersRead::Some => {
                "\nThe server did not tell all that the work items wait for, so a blocker may be missing here."
            }
        });
        text
    }
}

impl ShownChange {
    fn of(composed: &ComposedChange) -> Self {
        let change = &composed.change;
        let needs = change.needs.iter().filter_map(|need| match &need.of {
            Needed::Change(name) => Some(ShownNeed {
                change: name.clone(),
                known_from: need.known_from.clone(),
            }),
            // Changes that need something else are never arranged.
            Needed::Outside(_) => None,
        });
        Self {
            name: change.name.clone(),
            revision: change.revision.clone(),
            title: composed.title.clone(),
            item: composed.item.as_ref().map(ToString::to_string),
            adds: composed.adds,
            needs: needs.collect(),
        }
    }

    /// The change in one line.
    pub(super) fn line(&self) -> String {
        self.line_with("")
    }

    /// As [`ShownChange::line`], with `more` behind the commit.
    fn line_with(&self, more: &str) -> String {
        let mut line = format!("{} at {}{more}", self.name, short(&self.revision));
        if !self.title.is_empty() {
            let _ = write!(line, ": {}", self.title);
        }
        if let Some(item) = &self.item {
            let _ = write!(line, " (item {item})");
        }
        line
    }
}

/// As much of a commit's name as a person needs.
pub(super) fn short(revision: &Revision) -> &str {
    let whole = revision.as_str();
    whole.get(..SHORT).unwrap_or(whole)
}

/// `time` in the largest unit that says it whole.
pub(super) fn spoken(time: Duration) -> String {
    let seconds = time.as_secs();
    let (count, unit) = match seconds {
        _ if seconds.is_multiple_of(3600) => (seconds / 3600, "hour"),
        _ if seconds.is_multiple_of(60) => (seconds / 60, "minute"),
        _ => (seconds, "second"),
    };
    counted(count, unit)
}

/// `count` of what is called `unit`.
pub(super) fn counted<N: Display + PartialEq + From<u8>>(count: N, unit: &str) -> String {
    let ending = if count == N::from(1) { "" } else { "s" };
    format!("{count} {unit}{ending}")
}
