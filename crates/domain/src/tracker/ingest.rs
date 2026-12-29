//! What yw makes of what it reads back from the tracker: the title and summary of an item made
//! from an issue, the note made from a comment, the markers that show yw wrote something itself,
//! what is done with a board row yw finds, the stage a row taken as it stands gives an item, and
//! which item field value a board's value names.

use super::board::{OptionMatch, match_option};
use super::values::{ITEM_MARKER_START as MARKER_START, KEYED_MARKER_START};
use crate::ids::ItemId;
use crate::item::{NoteText, Severity, Stage, Summary, Title};
use crate::member::ExternalLogin;
use crate::settings::Columns;
use crate::tracker::IssueNumber;

/// The most characters of a title an item made from an issue keeps.
const LONGEST_TITLE: usize = 200;

/// The line that ends a text cut from a longer one of the tracker.
const CUT_CLOSING: &str = "\n\n… The full text is on the issue.";

/// The title of the item made from issue `number` titled `title`: its first 200 characters on
/// one line, every control character a space; `Issue #<number>` when nothing is left.
pub fn issue_title(title: &str, number: IssueNumber) -> Title {
    let one_line: String = title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let cut: String = one_line.trim().chars().take(LONGEST_TITLE).collect();
    Title::parse(&cut).unwrap_or_else(|_| Title::of_issue(number.get()))
}

/// The summary of the item made from an issue whose body is `body`, as [`within`] makes it fit a
/// summary. Empty for an issue with no text.
pub fn issue_summary(body: &str) -> Summary {
    Summary::parse(&within(body, Summary::LONGEST)).unwrap_or_default()
}

/// The note made from a comment whose text is `body`, as [`within`] makes it fit a note. `None` for
/// a comment with no text.
pub fn comment_note(body: &str) -> Option<NoteText> {
    NoteText::parse(&within(body, NoteText::LONGEST)).ok()
}

/// A text of the tracker in at most `longest` characters, `\r\n` folded to a line break and every
/// control character but a line break and a tab removed: all of it when it fits, else its start and
/// a closing line saying the full text is on the issue.
fn within(text: &str, longest: usize) -> String {
    let cleaned: String = text
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    let whole = cleaned.trim();
    if whole.chars().count() <= longest {
        return whole.to_owned();
    }
    let room = longest.saturating_sub(CUT_CLOSING.chars().count());
    let start: String = whole.chars().take(room).collect();
    format!("{}{CUT_CLOSING}", start.trim_end())
}

/// The item an issue whose text is `body`, opened by `author`, is the issue of: the one whose
/// marker the body carries, `<!-- yw item <id> -->` as yw writes it into the issues it opens, when
/// one of `filers`, the logins yw opens issues under, opened it. GitHub tells logins apart by their
/// letters, never by their case. An issue anyone else opened, or whose account is gone, is no
/// item's issue whatever it carries; and a comment's marker, which names more than the item, names
/// none.
pub fn marked_item(
    body: &str,
    author: Option<&ExternalLogin>,
    filers: &[ExternalLogin],
) -> Option<ItemId> {
    let author = author?;
    if !filers.iter().any(|filer| filer.is_same_as(author)) {
        return None;
    }
    body.match_indices(MARKER_START).find_map(|(at, _)| {
        let rest = &body[at + MARKER_START.len()..];
        let (id, _) = rest.split_once(" -->")?;
        id.parse::<u64>().ok().map(ItemId)
    })
}

/// Whether a comment whose text is `body` was posted by yw: it carries one of yw's markers.
pub fn written_by_yw(body: &str) -> bool {
    body.contains(MARKER_START) || body.contains(KEYED_MARKER_START)
}

/// A board row as the ingest finds it, beside what yw knows of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowSeen<'a> {
    /// The column yw last wrote on the row or took as written, when it did either: `Some(None)`
    /// for a row it wrote with no column.
    pub written: Option<Option<&'a str>>,
    /// The column the row stands in, when it stands in one.
    pub shown: Option<&'a str>,
    /// The stage of the row's item.
    pub stage: Stage,
    /// Whether the row's issue is closed.
    pub closed: bool,
    /// Whether a write of the row by yw waits to be made.
    pub fields_waiting: bool,
}

/// What the ingest does with a board row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowVerdict {
    /// yw never saw the row: it takes it as it stands and writes nothing.
    Adopt,
    /// Someone moved the row out of the column yw wrote: yw writes its own back.
    WriteBack,
    /// Nothing to do.
    Leave,
}

/// What is done with a row seen as `seen`, the project's columns being `columns`. A row seen for
/// the first time is adopted; one of a closed issue, one whose item is at a stage the project maps
/// no column to, one in no column the project maps (the board's own, `Done` among them), and one
/// yw is about to write are left as they are; one in a mapped column other than the one yw wrote
/// is written back.
pub fn row_verdict(seen: &RowSeen<'_>, columns: &Columns) -> RowVerdict {
    let Some(written) = seen.written else {
        return RowVerdict::Adopt;
    };
    let Some(shown) = seen.shown else {
        return RowVerdict::Leave;
    };
    if seen.closed
        || seen.fields_waiting
        || columns.of(seen.stage).is_none()
        || !is_mapped(shown, columns)
    {
        return RowVerdict::Leave;
    }
    if written.is_some_and(|written| shows(shown, written)) {
        RowVerdict::Leave
    } else {
        RowVerdict::WriteBack
    }
}

/// Whether `shown`, a column of the board, is one the project maps a stage to.
fn is_mapped(shown: &str, columns: &Columns) -> bool {
    [
        &columns.published,
        &columns.claimed,
        &columns.in_review,
        &columns.ready_for_qa,
    ]
    .into_iter()
    .flatten()
    .any(|column| shows(shown, column.as_str()))
}

/// Whether the board's option `shown` is the one yw's name `name` stands for, as yw matches a
/// name to an option when it writes: the whole name in any case, or the option it begins.
fn shows(shown: &str, name: &str) -> bool {
    matches!(
        match_option(std::slice::from_ref(&shown.to_owned()), name),
        OptionMatch::Found(_)
    )
}

/// The stage a claimed item moves to when its row, taken as it stands, is in the column the
/// project maps `ready_for_qa` to: `ready_for_qa`, for an item claimed or in review. `None`
/// when the stage stays.
pub fn adopted_stage(shown: Option<&str>, columns: &Columns, stage: Stage) -> Option<Stage> {
    let ready = columns.ready_for_qa.as_ref()?;
    let moves = matches!(stage, Stage::Claimed | Stage::InReview);
    (moves && shown.is_some_and(|shown| shows(shown, ready.as_str()))).then_some(Stage::ReadyForQa)
}

/// The one name of `names` the board's value `shown` is, in any case, or else begins with.
pub fn listed_name<'a>(names: &'a [String], shown: &str) -> Option<&'a str> {
    let wanted = shown.to_lowercase();
    if let Some(exact) = names.iter().find(|name| name.to_lowercase() == wanted) {
        return Some(exact);
    }
    let begun: Vec<&String> = names
        .iter()
        .filter(|name| wanted.starts_with(&name.to_lowercase()))
        .collect();
    match begun.as_slice() {
        [one] => Some(one.as_str()),
        _ => None,
    }
}

/// The severity the board's value `shown` starts with, such as `S1` in `S1 - critical`.
pub fn shown_severity(shown: &str) -> Option<Severity> {
    let first: String = shown
        .trim()
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    Severity::parse(&first).ok()
}

/// `steps` in the order a pass takes them: from `stopped_at`, the step the last pass stopped
/// at, to the end, then from the start to it; all of them in order when it names none of them.
pub fn resume_order<T: PartialEq + Clone>(steps: &[T], stopped_at: Option<&T>) -> Vec<T> {
    let from = stopped_at
        .and_then(|stopped| steps.iter().position(|step| step == stopped))
        .unwrap_or(0);
    steps[from..]
        .iter()
        .chain(&steps[..from])
        .cloned()
        .collect()
}
