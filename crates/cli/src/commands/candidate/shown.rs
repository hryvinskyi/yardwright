//! A candidate as a person and a program are told of it.

use std::fmt::Write as _;
use std::time::Duration;

use serde::Serialize;

use yw_candidate::{ChangeName, Needed, Revision, Step};

use super::composing::{Composed, ComposedChange};
use super::items::BlockersRead;

/// How much of a commit's name a person is shown.
const SHORT: usize = 12;

/// What a candidate is made of.
#[derive(Serialize)]
pub(super) struct ShownCandidate<'a> {
    name: &'a str,
    id: &'a str,
    #[serde(skip)]
    short_id: &'a str,
    recipient: &'a str,
    base: ShownBase<'a>,
    changes: Vec<ShownChange<'a>>,
    in_base: Vec<ShownChange<'a>>,
    left_out: Vec<&'a ChangeName>,
    blockers_read: BlockersRead,
    prepare: Vec<&'a str>,
    checks: Vec<&'a str>,
    most_trials: u32,
    most_seconds: u64,
}

#[derive(Serialize)]
struct ShownBase<'a> {
    name: &'a str,
    revision: &'a Revision,
}

#[derive(Serialize)]
struct ShownChange<'a> {
    name: &'a ChangeName,
    revision: &'a Revision,
    title: &'a str,
    item: Option<String>,
    needs: Vec<ShownNeed<'a>>,
}

#[derive(Serialize)]
struct ShownNeed<'a> {
    change: &'a ChangeName,
    known_from: &'a str,
}

impl<'a> ShownCandidate<'a> {
    pub(super) fn of(composed: &'a Composed) -> Self {
        let scenario = &composed.scenario;
        let names = |steps: &'a [Step]| steps.iter().map(|step| step.name.as_str()).collect();
        Self {
            name: &scenario.name,
            id: composed.id.as_str(),
            short_id: composed.id.short(),
            recipient: composed.candidate.recipient(),
            base: ShownBase {
                name: &composed.base.name,
                revision: &composed.base.revision,
            },
            changes: composed.order.iter().map(ShownChange::of).collect(),
            in_base: composed.in_base.iter().map(ShownChange::of).collect(),
            left_out: composed.left_out.iter().collect(),
            blockers_read: composed.blockers,
            prepare: names(composed.candidate.scenario().prepare()),
            checks: names(composed.candidate.scenario().checks()),
            most_trials: scenario.trials,
            most_seconds: scenario.time.as_secs(),
        }
    }

    /// The candidate as lines for a person.
    pub(super) fn text(&self) -> String {
        let mut text = format!(
            "{} {} for {}, on {} at {}:",
            self.name,
            self.short_id,
            self.recipient,
            self.base.name,
            short(self.base.revision)
        );
        for (place, change) in self.changes.iter().enumerate() {
            let _ = write!(text, "\n{}. {}", place + 1, change.line());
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
            let names: Vec<&str> = self.left_out.iter().map(|name| name.as_str()).collect();
            let _ = write!(text, "\nLeft out: {}", names.join(", "));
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
        text.push_str("\nNothing was joined or checked.");
        text
    }
}

impl<'a> ShownChange<'a> {
    fn of(composed: &'a ComposedChange) -> Self {
        let change = &composed.change;
        let needs = change.needs.iter().filter_map(|need| match &need.of {
            Needed::Change(name) => Some(ShownNeed {
                change: name,
                known_from: &need.known_from,
            }),
            // Changes that need something else are never arranged.
            Needed::Outside(_) => None,
        });
        Self {
            name: &change.name,
            revision: &change.revision,
            title: &composed.title,
            item: composed.item.as_ref().map(ToString::to_string),
            needs: needs.collect(),
        }
    }

    fn line(&self) -> String {
        let mut line = format!("{} at {}", self.name, short(self.revision));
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
fn short(revision: &Revision) -> &str {
    let whole = revision.as_str();
    whole.get(..SHORT).unwrap_or(whole)
}

/// `time` in the largest unit that says it whole.
fn spoken(time: Duration) -> String {
    let seconds = time.as_secs();
    let (count, unit) = match seconds {
        _ if seconds.is_multiple_of(3600) => (seconds / 3600, "hour"),
        _ if seconds.is_multiple_of(60) => (seconds / 60, "minute"),
        _ => (seconds, "second"),
    };
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{ending}")
}
