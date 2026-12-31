//! What the last check of an item's work came to, as the item's page, its window and its card show it.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::use_cases::NamedQaOutcome;
use yw_domain::ids::HoldId;
use yw_domain::item::{QaResult, QaStanding};

use crate::ui::item::holds::short;
use crate::ui::links::{LinkContext, LinkedText, PersonView};
use crate::ui::moments::{Moment, moment};

/// How a word stands out: `review` for what went well, `bad` and `warn` for what somebody has to look
/// at, and `plain` for what may not be so any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui) enum Tone {
    /// The accent of the page.
    Review,
    /// A failure.
    Bad,
    /// Something stands still.
    Warn,
    /// No emphasis.
    Plain,
}

impl Tone {
    /// The class of a tag in this tone.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Review => "tag tag--review",
            Self::Bad => "tag tag--bad",
            Self::Warn => "tag tag--warn",
            Self::Plain => "tag",
        }
    }
}

/// The outcome of the last check.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct QaRow {
    /// What it came to, in words that say whether it speaks of the work as it stands.
    pub words: &'static str,
    /// How the words stand out.
    pub tone: Tone,
    /// Whether it speaks of the work as it stands.
    pub standing: QaStanding,
    /// Why it does not, when it does not.
    pub note: Option<&'static str>,
    /// The first characters of the commit that was checked.
    pub commit: Option<String>,
    /// What the check found.
    pub summary: LinkedText,
    /// Who told it.
    pub by: PersonView,
    /// When.
    pub at: Moment,
    /// The hold it left for a person, while it stands.
    pub hold: Option<HoldId>,
}

impl QaRow {
    /// The row of an outcome, seen at `now`.
    pub fn of(named: &NamedQaOutcome, links: &LinkContext, now: OffsetDateTime) -> Self {
        let report = &named.outcome.report;
        let (words, tone) = words(report.result, named.standing);
        Self {
            words,
            tone,
            standing: named.standing,
            note: note(named.standing),
            commit: report.commit.as_ref().map(short),
            summary: LinkedText::of(report.summary.as_str(), None, links),
            by: PersonView::of(&named.by),
            at: moment(named.outcome.at, now),
            hold: named.waits.as_ref().map(|hold| hold.id),
        }
    }
}

/// What an outcome is called, and how that stands out.
fn words(result: QaResult, standing: QaStanding) -> (&'static str, Tone) {
    match (standing, result) {
        (QaStanding::Current, QaResult::Passed) => (tr!("QA passed"), Tone::Review),
        (QaStanding::Current, QaResult::Failed) => (tr!("QA failed"), Tone::Bad),
        (QaStanding::Current, QaResult::Blocked) => (tr!("QA blocked"), Tone::Warn),
        (QaStanding::OtherCommit, QaResult::Passed) => {
            (tr!("QA passed another commit"), Tone::Plain)
        }
        (QaStanding::OtherCommit, QaResult::Failed) => {
            (tr!("QA failed another commit"), Tone::Plain)
        }
        (QaStanding::OtherCommit, QaResult::Blocked) => {
            (tr!("QA blocked on another commit"), Tone::Plain)
        }
        (QaStanding::WentBack, QaResult::Passed) => (tr!("Earlier QA: passed"), Tone::Plain),
        (QaStanding::WentBack, QaResult::Failed) => (tr!("Earlier QA: failed"), Tone::Plain),
        (QaStanding::WentBack, QaResult::Blocked) => (tr!("Earlier QA: blocked"), Tone::Plain),
    }
}

/// Why an outcome may not be so any more.
fn note(standing: QaStanding) -> Option<&'static str> {
    match standing {
        QaStanding::Current => None,
        QaStanding::OtherCommit => Some(tr!("The pull request is at another commit.")),
        QaStanding::WentBack => Some(tr!("The work went back since this check.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outcome_is_said_plainly_with_the_reason_once_it_may_not_be_so_any_more() {
        use QaResult::{Blocked, Failed, Passed};
        use QaStanding::{Current, OtherCommit, WentBack};
        let other = Some("The pull request is at another commit.");
        let back = Some("The work went back since this check.");
        for (result, standing, said, tone, why) in [
            (Passed, Current, "QA passed", Tone::Review, None),
            (Failed, Current, "QA failed", Tone::Bad, None),
            (Blocked, Current, "QA blocked", Tone::Warn, None),
            (
                Passed,
                OtherCommit,
                "QA passed another commit",
                Tone::Plain,
                other,
            ),
            (
                Failed,
                OtherCommit,
                "QA failed another commit",
                Tone::Plain,
                other,
            ),
            (
                Blocked,
                OtherCommit,
                "QA blocked on another commit",
                Tone::Plain,
                other,
            ),
            (Passed, WentBack, "Earlier QA: passed", Tone::Plain, back),
            (Failed, WentBack, "Earlier QA: failed", Tone::Plain, back),
            (Blocked, WentBack, "Earlier QA: blocked", Tone::Plain, back),
        ] {
            assert_eq!(words(result, standing), (said, tone));
            assert_eq!(note(standing), why, "{said}");
        }
    }
}
