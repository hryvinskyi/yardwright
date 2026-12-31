//! What a comparison shows, as it is answered.

use std::fmt::Write as _;

use serde::Serialize;

use yw_comparison::{
    Against, Attempt, Change, Comparison, Fitness, Money, Name, NoPrice, PerAccepted, Report,
    Standing,
};
use yw_domain::run::story::plain_line;

use super::journal::{Journal, Key};
use super::record::{Begun, Compared, Made};
use super::wording::{attempt_in_short, counted, dollars, listed, time, why_open};
use crate::output::moment;

/// What a comparison shows.
#[derive(Serialize)]
pub(super) struct Shown<'a> {
    #[serde(flatten)]
    begun: &'a Begun,
    /// How many attempts are asked for on the tasks that are done.
    asked: usize,
    /// Whether a process works with it now.
    under_way: bool,
    /// What no attempt has taken, in millionths of a dollar.
    money_left: Money,
    /// The other comparisons on this machine that are made from the same.
    same_inputs: Vec<Key>,
    /// Those that have the same tasks, but not all else the same.
    same_tasks: Vec<Key>,
    /// What the attempts show.
    shows: Report,
    /// The attempts.
    attempts: &'a [Made],
    #[serde(skip)]
    journal: &'a Journal,
}

impl<'a> Shown<'a> {
    /// What `comparison` shows, which is `begun` and `made` as `journal` keeps it, and which can be
    /// `under_way`. The `others` were made on this machine too.
    pub(super) fn of(
        begun: &'a Begun,
        made: &'a [Made],
        comparison: &Comparison,
        journal: &'a Journal,
        under_way: bool,
        others: &[Begun],
    ) -> Self {
        let shows = comparison.report(under_way);
        let (mut same_inputs, mut same_tasks) = (Vec::new(), Vec::new());
        for other in others.iter().filter(|other| other.key != begun.key) {
            if other.inputs == begun.inputs {
                same_inputs.push(other.key.clone());
            } else if other.inputs.set == begun.inputs.set {
                same_tasks.push(other.key.clone());
            }
        }
        Self {
            asked: shows.configurations.iter().map(|one| one.asked).sum(),
            under_way,
            money_left: comparison.money_left(),
            begun,
            same_inputs,
            same_tasks,
            shows,
            attempts: made,
            journal,
        }
    }

    /// It for a person.
    pub(super) fn text(&self) -> String {
        let mut text = String::new();
        self.head(&mut text);
        for standing in &self.shows.configurations {
            let compared = self.begun.configurations.iter();
            let compared = compared.clone().find(|one| one.name == standing.name);
            text.push('\n');
            standing_of(&mut text, standing, compared, self.first());
        }
        for against in &self.shows.against_first {
            text.push('\n');
            self.against(&mut text, against);
        }
        self.gaps(&mut text);
        self.all_attempts(&mut text);
        text
    }

    /// The configuration that the others are held against.
    fn first(&self) -> Option<&Name> {
        self.begun.configurations.first().map(|one| &one.name)
    }

    fn head(&self, text: &mut String) {
        let Begun {
            key,
            title,
            began_at,
            budget,
            ..
        } = self.begun;
        let _ = writeln!(
            text,
            "Comparison {key}: {title}, begun {}",
            moment(*began_at)
        );
        let made: usize = self.shows.configurations.iter().map(|one| one.made).sum();
        let judged: usize = self.shows.configurations.iter().map(|one| one.judged).sum();
        let _ = writeln!(
            text,
            "{} asked for, {made} made, {judged} with a verdict. {} of {} left.",
            counted(self.asked, "attempt", "attempts"),
            dollars(self.money_left),
            dollars(*budget)
        );
        if self.under_way {
            let _ = writeln!(text, "It is under way, so this can still change.");
        }
        if !self.same_inputs.is_empty() {
            let same = listed(&self.same_inputs);
            let _ = writeln!(text, "Made from the same as {same}.");
        }
        if !self.same_tasks.is_empty() {
            let same = listed(&self.same_tasks);
            let _ = writeln!(
                text,
                "The tasks are those of {same}; other things are not the same."
            );
        }
    }

    fn against(&self, text: &mut String, against: &Against) {
        let Some(first) = self.first() else {
            return;
        };
        let name = &against.name;
        let pairs = [
            ("accepted of both", against.both),
            (&format!("only of {first}"), against.only_first),
            (&format!("only of {name}"), against.only_this),
            ("of neither", against.neither),
            ("without a verdict of one", against.without_verdict),
        ];
        let _ = writeln!(
            text,
            "{name} beside {first}, turn by turn: {}",
            tally(&pairs)
        );
        for task in &against.tasks {
            let change = match task.change {
                Change::Same => continue,
                Change::Regression => "regression",
                Change::PossibleRegression => "possible regression",
                Change::PossibleImprovement => "possible improvement",
                Change::Improvement => "improvement",
            };
            let open = |open: usize| match open {
                0 => String::new(),
                open => format!(" and {open} without a verdict"),
            };
            let _ = writeln!(
                text,
                "  {change} on {}: {first} has {} accepted{}, {name} {}{}",
                task.task,
                task.first,
                open(task.first_open),
                task.this,
                open(task.this_open)
            );
        }
    }

    /// Whether it is this one that is made now.
    fn is_made_now(&self, attempt: &Attempt) -> bool {
        let last = self.attempts.last();
        self.under_way && last.is_some_and(|last| last.attempt.number == attempt.number)
    }

    /// What was not compared, and why.
    fn gaps(&self, text: &mut String) {
        let Report {
            unfit,
            unproven,
            left_open,
            uneven,
            ..
        } = &self.shows;
        if !unfit.is_empty() {
            let _ = writeln!(
                text,
                "\nLeft out, because no attempt of it could be judged:"
            );
            for one in unfit {
                let _ = writeln!(text, "  {}: {}", one.task, one.why);
            }
        }
        if !unproven.is_empty() {
            let _ = writeln!(
                text,
                "\nNobody showed that these can be solved, as solved_by would: {}.",
                listed(unproven)
            );
        }
        if !left_open.is_empty() {
            let _ = writeln!(text, "\nWithout a verdict:");
            let last = self.attempts.last().map(|made| &made.attempt);
            let now = last.filter(|last| self.is_made_now(last));
            for open in left_open {
                let slot = &open.slot;
                let is_made_now = now.is_some_and(|now| now.slot == *slot);
                let _ = writeln!(
                    text,
                    "  {} by {}, turn {}: {}",
                    slot.task,
                    slot.configuration,
                    slot.turn,
                    why_open(&open.why, is_made_now)
                );
            }
        }
        if *uneven {
            let _ = writeln!(
                text,
                "\nThe configurations do not have the same number of attempts with a verdict: hold them against \
                 each other turn by turn, not by their totals."
            );
        }
    }

    fn all_attempts(&self, text: &mut String) {
        if self.attempts.is_empty() {
            return;
        }
        let _ = writeln!(text, "\nAttempts:");
        for made in self.attempts {
            let slot = &made.attempt.slot;
            let _ = writeln!(
                text,
                "  {} {} by {}, turn {}: {}",
                made.attempt.number,
                slot.task,
                slot.configuration,
                slot.turn,
                attempt_in_short(&made.attempt, self.is_made_now(&made.attempt))
            );
            if !made.put_back.is_empty() {
                let _ = writeln!(
                    text,
                    "    it changed {}, judged as before the work",
                    listed(made.put_back.iter().map(|file| plain_line(file)))
                );
            }
            for left in &made.left {
                let _ = writeln!(text, "    {}", plain_line(left));
            }
        }
        let dir = self.journal.dir().join("attempts");
        let _ = writeln!(
            text,
            "What each printed and its patch are in {}.",
            dir.display()
        );
    }
}

/// A configuration by itself.
fn standing_of(
    text: &mut String,
    standing: &Standing,
    compared: Option<&Compared>,
    first: Option<&Name>,
) {
    let _ = writeln!(text, "{}", standing.name);
    if let (Some(compared), Some(first)) = (compared, first) {
        conditions_of(text, compared, first);
    }
    let _ = writeln!(
        text,
        "  accepted: {} of {} made, {} with a verdict",
        standing.accepted, standing.made, standing.judged
    );
    let refused = tally(&[
        ("ended by a limit", standing.ended_by_limit),
        ("needed a person", standing.needed_a_person),
    ]);
    if !refused.is_empty() {
        let _ = writeln!(text, "  among those not accepted: {refused}");
    }
    let open = tally(&[
        ("environment failed", standing.environment),
        ("undetermined", standing.undetermined),
    ]);
    if !open.is_empty() {
        let _ = writeln!(text, "  without a verdict: {open}");
    }
    if let Some(times) = standing.times {
        let _ = writeln!(
            text,
            "  time: median {}, from {} to {}",
            time(times.median),
            time(times.shortest),
            time(times.longest)
        );
    }
    let cost = &standing.cost;
    let unpriced = match cost.unpriced {
        0 => String::new(),
        count => format!(
            " and more: the price of {} is not known",
            counted(count, "attempt", "attempts")
        ),
    };
    let accepted = match standing.per_accepted {
        PerAccepted::Exactly(money) => format!("{} for each accepted one", dollars(money)),
        PerAccepted::AtLeast(money) => {
            format!("{} or more for each accepted one", dollars(money))
        }
        PerAccepted::Unknown(NoPrice::NothingAccepted) => "none was accepted".to_owned(),
        PerAccepted::Unknown(NoPrice::NothingPriced) => "nobody knows a price".to_owned(),
    };
    let known = dollars(cost.known);
    let _ = writeln!(text, "  cost: {known}{unpriced}; {accepted}");
}

/// Those of `counts` that are not zero, each after what it counts.
fn tally(counts: &[(&str, usize)]) -> String {
    let counts = counts.iter().filter(|(_, count)| *count > 0);
    listed(counts.map(|(what, count)| format!("{what} {count}")))
}

/// What a configuration has otherwise than the `first`, and what it could reach.
fn conditions_of(text: &mut String, compared: &Compared, first: &Name) {
    let unlike = compared.differences.len() + compared.conditions.len();
    if !compared.differences.is_empty() {
        let keys = listed(&compared.differences);
        let _ = writeln!(text, "  not as {first}: {keys}");
    }
    if !compared.conditions.is_empty() {
        let keys = listed(&compared.conditions);
        let _ = writeln!(text, "  under other conditions than {first}: {keys}");
    }
    if unlike > 1 {
        let _ = writeln!(
            text,
            "  {unlike} things differ, so nothing here says which of them made the difference"
        );
    }
    if !compared.outside.is_empty() {
        let names = listed(&compared.outside);
        let _ = writeln!(text, "  could write outside its attempts: {names}");
    }
    if !compared.not_run.is_empty() {
        let names = listed(&compared.not_run);
        let _ = writeln!(text, "  not run before a push that never came: {names}");
    }
}

/// What was found of the tasks, for a person.
pub(super) fn looked_at<'a>(tasks: impl Iterator<Item = (&'a Name, &'a Fitness)>) -> String {
    let lines = tasks.map(|(task, fitness)| match fitness {
        Fitness::Proven => format!("{task}: can be compared"),
        Fitness::Unproven => {
            format!(
                "{task}: can be compared, but nobody showed that it can be solved: name solved_by"
            )
        }
        Fitness::Unfit { why } => format!("{task}: would be left out: {why}"),
    });
    lines.collect::<Vec<_>>().join("\n")
}
