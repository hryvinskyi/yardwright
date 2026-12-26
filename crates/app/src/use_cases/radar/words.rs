//! What the messages and the escalations about an overlap say.

use std::collections::BTreeSet;

use yw_domain::claim::Claim;
use yw_domain::escalation::EscalationReason;
use yw_domain::handle::Handle;
use yw_domain::ids::MemberId;
use yw_domain::paths::RepoPath;
use yw_domain::radar::{BranchName, Landing, OrderRule, Overlap, OverlapKind};

use super::LISTED_PATHS;
use crate::error::AppError;
use crate::named::{ItemName, Names};
use crate::ports::StoreError;

/// How a message about an overlap describes one claim it names: its item, its holder, and the
/// branches its work is on in the repositories of the overlap's paths, as far as they are
/// recorded.
pub(super) struct Side {
    pub(super) item: ItemName,
    pub(super) holder: Handle,
    pub(super) branches: Vec<BranchName>,
}

impl Side {
    /// The reader's own branches: `your branch alice/1-x`, or `your branch` when none is recorded.
    fn yours(&self) -> String {
        match self.branches.as_slice() {
            [] => "your branch".to_owned(),
            [one] => format!("your branch {one}"),
            many => format!("your branches {}", joined(many)),
        }
    }

    /// Another member's claim: `work item gh:acme/widgets#42 "Title" (alice, on alice/42-x)`.
    fn described(&self) -> String {
        let on = if self.branches.is_empty() {
            String::new()
        } else {
            format!(", on {}", joined(&self.branches))
        };
        format!(
            "work item {} \"{}\" ({}{on})",
            self.item.label(),
            self.item.title,
            self.holder
        )
    }

    /// Another member's claim, named again once described: `work item gh:acme/widgets#42`.
    fn named(&self) -> String {
        format!("work item {}", self.item.label())
    }
}

/// Who decides the order of a collision the rule ties, as yw settled it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Settling {
    /// The project's arbiters, in an escalation yw raised or added the tie to. `outside` are the
    /// tie's holders who do not read that escalation's conversation. `before` is set when the
    /// escalation already carried the pair, so that nothing was put to the arbiters now.
    Arbiters {
        outside: BTreeSet<MemberId>,
        before: bool,
    },
    /// The holders between them: no arbiter would receive the question.
    Holders,
    /// The holders between them: an escalation about the tie's lower item stands, and one of the
    /// holders is among its arbiters.
    HolderArbitrates,
}

impl Settling {
    /// Who decides, as the holder `reader` is told.
    fn for_reader(&self, reader: MemberId) -> TieSettling {
        match self {
            Self::Arbiters {
                outside,
                before: true,
            } => TieSettling::AskedBefore {
                reads: !outside.contains(&reader),
            },
            Self::Arbiters { outside, .. } if outside.contains(&reader) => {
                TieSettling::ArbitersWriting
            }
            Self::Arbiters { .. } => TieSettling::Arbiters,
            Self::Holders => TieSettling::Holders,
            Self::HolderArbitrates => TieSettling::HolderArbitrates,
        }
    }
}

/// Who decides the order of a collision the rule ties, as one holder is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TieSettling {
    /// The project's arbiters, in an escalation the holder reads.
    Arbiters,
    /// The project's arbiters, in an escalation the holder does not read: they were asked to write
    /// their answer to the holder.
    ArbitersWriting,
    /// The project's arbiters, who were asked about these two claims before, in an escalation the
    /// holder reads or not.
    AskedBefore { reads: bool },
    /// The holders between them: no arbiter would receive the question.
    Holders,
    /// The holders between them: one of them is among the arbiters of the escalation that stands.
    HolderArbitrates,
}

impl TieSettling {
    /// The sentence that says who decides; `write` is how to write to the other holders.
    fn then(self, write: &str) -> String {
        match self {
            Self::Arbiters => "yw asked the project's arbiters.".to_owned(),
            Self::ArbitersWriting => "yw asked the project's arbiters in an escalation you do not read, and asked them to write their answer to you.".to_owned(),
            Self::AskedBefore { reads: true } => {
                "yw already asked the project's arbiters about these two claims.".to_owned()
            }
            Self::AskedBefore { reads: false } => "yw already asked the project's arbiters about these two claims, in an escalation you do not read.".to_owned(),
            Self::Holders => {
                format!("No arbiter can be asked, so {write} and agree on the order.")
            }
            Self::HolderArbitrates => format!(
                "An escalation about one of these work items already stands and one of you is among its arbiters, so {write} and agree on the order."
            ),
        }
    }
}

/// Where the reader of a notice stands in the overlap's order, as the notice tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// There is no order to tell: a moved base, or a collision whose order is not known.
    Unordered,
    /// The reader's claim lands first, by this step of the rule.
    First(OrderRule),
    /// The other claim lands first, by this step of the rule.
    Second(OrderRule),
    /// The rule ties.
    Tied {
        /// Whether both claims are in review; otherwise both are at work.
        in_review: bool,
        /// Who decides.
        settling: TieSettling,
    },
}

/// Where the holder of `reader`'s claim stands in the overlap's order. A tie that went to nobody
/// is left to the holders.
pub(super) fn standing(overlap: &Overlap, reader: &Claim, settling: Option<&Settling>) -> Standing {
    match overlap.landing(reader.item) {
        Landing::First { because } => Standing::First(because),
        Landing::Second { because, .. } => Standing::Second(because),
        Landing::Tied => Standing::Tied {
            in_review: reader.state.is_in_review(),
            settling: settling.map_or(TieSettling::Holders, |settled| {
                settled.for_reader(reader.member)
            }),
        },
        Landing::Unknown => Standing::Unordered,
    }
}

/// How the notices word a collision of one kind.
pub(super) struct CollisionWords {
    /// Where the two changes meet, given the paths: `change the same files: a.rs`.
    meet: fn(&str) -> String,
    /// What the claim that lands second does once the first merges, as the first is told.
    follows: &'static str,
    /// What the holder of the claim that lands second is asked to do, given how the shared files
    /// are named.
    second: fn(&str) -> String,
}

fn same_file_meet(paths: &str) -> String {
    format!("change the same files: {paths}")
}

fn same_file_second(files: &str) -> String {
    format!(
        "once it merges, rebase onto the base and resolve {files}, then say in this conversation that you rebased."
    )
}

fn contract_meet(paths: &str) -> String {
    format!(
        "meet at a published contract: one changes {paths}, and the other works where that contract is used"
    )
}

fn contract_second(_files: &str) -> String {
    "read the other change and build on it once it merges, then say in this conversation that you rebased.".to_owned()
}

const SAME_FILE_WORDS: CollisionWords = CollisionWords {
    meet: same_file_meet,
    follows: "rebases onto it",
    second: same_file_second,
};

const CONTRACT_WORDS: CollisionWords = CollisionWords {
    meet: contract_meet,
    follows: "builds on it",
    second: contract_second,
};

/// How the notices word an overlap of the kind; `None` for a moved base, which is no collision.
pub(super) fn collision_words(kind: OverlapKind) -> Option<&'static CollisionWords> {
    match kind {
        OverlapKind::SameFile => Some(&SAME_FILE_WORDS),
        OverlapKind::Contract => Some(&CONTRACT_WORDS),
        OverlapKind::MainMoved => None,
    }
}

/// What a notice says of a collision's order to one holder.
struct OrderWords<'a> {
    words: &'a CollisionWords,
    /// The other claims, named again: `work item gh:acme/widgets#2`.
    other: &'a str,
    /// How to write to their holders.
    write: &'a str,
}

impl OrderWords<'_> {
    /// The sentences that say who lands first and why, and what the reader does, starting in lower
    /// case. `now` goes before `lands first` (`now ` for an order that changed), `which` is how a
    /// tie names what cannot be decided, and `files` how the claim landing second is asked to
    /// resolve the shared files.
    fn sentences(&self, standing: Standing, now: &str, which: &str, files: &str) -> String {
        let other = self.other;
        match standing {
            Standing::First(rule) => format!(
                "yours {now}lands first, because {}. {} {} once it merges; go on with your work.",
                rule.why(),
                capitalized(other),
                self.words.follows
            ),
            Standing::Second(rule) => format!(
                "{other} {now}lands first, because {}. {}",
                rule.why(),
                capitalized(&(self.words.second)(files))
            ),
            Standing::Tied {
                in_review,
                settling,
            } => {
                format!(
                    "{} {}",
                    undecided(which, in_review),
                    settling.then(self.write)
                )
            }
            Standing::Unordered => format!("{} to agree which lands first.", self.write),
        }
    }
}

/// Why the order rule cannot decide `which`: both claims are in review or both at work, and their
/// work, with that of the claims linked to them by shared pull requests, directly or through
/// others, has the same priority and was claimed at the same time.
fn undecided(which: &str, in_review: bool) -> String {
    let state = if in_review { "in review" } else { "at work" };
    format!(
        "the order rule cannot decide {which}: both are {state}, their work has the same priority and was claimed at the same time."
    )
}

/// The text with its first letter in upper case.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The names joined with `and`.
fn joined(names: &[impl ToString]) -> String {
    names
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" and ")
}

/// The overlap's paths for a sentence: the first `most` by name, then how many more.
fn listed(paths: &BTreeSet<RepoPath>, most: usize) -> String {
    let named: Vec<String> = paths.iter().take(most).map(ToString::to_string).collect();
    let more = paths.len().saturating_sub(most);
    if more == 0 {
        named.join(", ")
    } else {
        format!("{} and {more} more", named.join(", "))
    }
}

/// The other claims a notice names, described once and then named again, and how to write to
/// their holders. The holders do not share a conversation, so a collision says how to write to
/// the others.
fn others_words(others: &[&Side]) -> (String, String, String) {
    if others.is_empty() {
        return (
            "another claim".to_owned(),
            "the other claim".to_owned(),
            "write to its holder".to_owned(),
        );
    }
    let described: Vec<String> = others.iter().map(|side| side.described()).collect();
    let named: Vec<String> = others.iter().map(|side| side.named()).collect();
    let ways: Vec<String> = others
        .iter()
        .map(|side| format!("{} (yw send {})", side.holder, side.holder))
        .collect();
    (
        joined(&described),
        joined(&named),
        format!("write to {}", joined(&ways)),
    )
}

/// What the holder of the claim `reader` is told of the overlap, which names the claims `others`
/// too: it opens with what happened and says what the overlap is from the reader's side. A
/// collision then says which claim lands first and why, and what the reader does: go on with the
/// work, or rebase once the other merges; a tie says who decides. A moved base asks for a rebase
/// when the claim is next worked on.
pub(super) fn wording(
    overlap: &Overlap,
    reader: &Side,
    others: &[&Side],
    standing: Standing,
) -> String {
    let yours = reader.yours();
    let paths = listed(overlap.paths(), LISTED_PATHS);
    let Some(words) = collision_words(overlap.kind()) else {
        return format!(
            "Base moved: pull request {} was merged into the base after {yours} took its base, and it changed files that branch changes too: {paths}. Rebase onto the base when you next work on this claim.",
            overlap.pr().map(ToString::to_string).unwrap_or_default()
        );
    };
    let (theirs, other, write) = others_words(others);
    let order = OrderWords {
        words,
        other: &other,
        write: &write,
    };
    format!(
        "Overlap: {yours} and the branch of {theirs} {}. {}",
        (words.meet)(&paths),
        capitalized(&order.sentences(standing, "", "which lands first", "these files"))
    )
}

/// What the holder of a claim is told when its collision's order changed: who lands first now and
/// why, and what to do, or that the rule ties now and who decides.
pub(super) fn reordered_wording(
    words: &CollisionWords,
    overlap: &Overlap,
    others: &[&Side],
    standing: Standing,
) -> String {
    let (_, other, write) = others_words(others);
    let order = OrderWords {
        words,
        other: &other,
        write: &write,
    };
    let which = format!("whether yours or {other} lands first");
    let files = format!(
        "the shared files ({})",
        listed(overlap.paths(), LISTED_PATHS)
    );
    format!(
        "The order changed: {}",
        order.sentences(standing, "now ", &which, &files)
    )
}

/// The most paths an escalation of a tie lists by name.
const REASON_PATHS: usize = 5;

/// Why yw raises a tie with the arbiters, as the escalation opens.
pub(super) const TIE_WHY: &str = "the order rule cannot tell two colliding claims apart, so the arbiters of this project decide which one lands first.";

/// What the holders of a tie do until an arbiter answers, as the escalation yw raised says.
pub(super) const TIE_MEANWHILE: &str = "Only the order is undecided, not the area: both holders read this conversation, go on with their work and follow the arbiter's answer here.";

/// How yw opens a tie it adds to an escalation that stands.
pub(super) const TIE_ADDED: &str = "yw adds a question to this escalation; nobody asked: the order rule cannot tell the two colliding claims named below apart, so the arbiters of this project decide which of them lands first as well. ";

/// What the holders of a tie added to an escalation do until an arbiter answers.
pub(super) const TIE_ADDED_MEANWHILE: &str =
    "Only the order is undecided, not the area: both holders go on with their work.";

/// The sentence naming the holders of a tie added to an escalation who do not read its
/// conversation, with how to write to them; empty when every holder reads it.
pub(super) fn names_outside(
    names: &Names,
    outside: &BTreeSet<MemberId>,
) -> Result<String, AppError> {
    let handles = outside
        .iter()
        .map(|member| names.handle(*member))
        .collect::<Result<Vec<_>, _>>()?;
    if handles.is_empty() {
        return Ok(String::new());
    }
    let ways: Vec<String> = handles
        .iter()
        .map(|handle| format!("yw send {handle}"))
        .collect();
    let verb = if handles.len() == 1 { "does" } else { "do" };
    Ok(format!(
        "{} {verb} not read this conversation: write the answer to them as well ({}). ",
        joined(&handles),
        ways.join(", ")
    ))
}

/// Why yw raises a tie with the arbiters: which two work items, where their changes meet, and
/// why the order rule cannot decide. Its first paths are named while the reason stays within its
/// limit; otherwise they are only counted.
pub(super) fn tie_reason(
    overlap: &Overlap,
    items: &[ItemName],
    in_review: bool,
) -> Result<EscalationReason, AppError> {
    let Some(words) = collision_words(overlap.kind()) else {
        return Err(unwritable());
    };
    let named: Vec<String> = items
        .iter()
        .map(|item| format!("{} \"{}\"", item.label(), item.title))
        .collect();
    let text = |paths: &str| {
        format!(
            "Work items {} {}. {}",
            joined(&named),
            (words.meet)(paths),
            capitalized(&undecided("which lands first", in_review))
        )
    };
    let count = match overlap.paths().len() {
        1 => "one path, too long to name here".to_owned(),
        many => format!("{many} paths, too long to name here"),
    };
    EscalationReason::parse(&text(&listed(overlap.paths(), REASON_PATHS)))
        .or_else(|_| EscalationReason::parse(&text(&count)))
        .map_err(|_| unwritable())
}

/// A reason yw writes for an escalation that does not make one.
fn unwritable() -> AppError {
    AppError::Store(StoreError::Corrupt {
        what: "the reason of an escalation yw writes is not valid".to_owned(),
    })
}

#[cfg(test)]
mod tests;
