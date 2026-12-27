//! The story of a change: what it is called, why it is made, what a person who uses the project gets
//! from it, and which checks passed. A person understands the change by it without the diff.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::view::{Picture, ShownView, Views};
use crate::review::PrRef;
use crate::text::{has_control, hides_or_breaks, one_line, without_hidden};

/// The story of a change, each text of it on one line, within its limit and without a character that
/// a reader would not see. It says why the change is
/// made or what it brings, or both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "StoryFields", into = "StoryFields")]
pub struct Story {
    title: String,
    why: Option<String>,
    changes: Vec<String>,
    checks: Vec<String>,
    more_checks: u32,
    views: Views,
}

/// Why something told as a story is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum StoryError {
    /// A text of it has several lines, holds a character that a reader would not see, or is too long.
    #[error("`{field}` of a story is one line of at most {most} characters, none of them hidden")]
    Text {
        /// The field that holds the text.
        field: &'static str,
        /// The most characters the text has.
        most: usize,
    },
    /// A list of it has too many entries.
    #[error("`{field}` of a story has at most {most} entries")]
    Entries {
        /// The field that holds the list.
        field: &'static str,
        /// The most entries the list has.
        most: usize,
    },
    /// It says neither why the change is made nor what it brings.
    #[error("a story has a `why` or at least one of `changes`")]
    Silent,
    /// Two of its views have one name.
    #[error("`views` of a story have different names")]
    SameView,
    /// A view has both a picture from after the work and a reason why there is none, or neither.
    #[error(
        "a view of a story has either `after` or `missing`, which says why there is no picture"
    )]
    After,
}

impl Story {
    /// The longest title, in characters.
    pub const MAX_TITLE_CHARS: usize = 200;

    /// The longest reason for the change, in characters.
    pub const MAX_WHY_CHARS: usize = 400;

    /// The longest of the changes, in characters.
    pub const MAX_CHANGE_CHARS: usize = 200;

    /// The most changes a story tells.
    pub const MAX_CHANGES: usize = 5;

    /// The longest name of a check, in characters.
    pub const MAX_CHECK_CHARS: usize = 100;

    /// The most checks a story names.
    pub const MAX_CHECKS: usize = 6;

    /// The most views a story shows.
    pub const MAX_VIEWS: usize = Views::MOST;

    /// The most characters of why a story shows none.
    pub const MAX_NO_VIEWS_CHARS: usize = Views::MAX_NONE_CHARS;

    /// The story of the change called `title`, made because of `why`, which brings `changes` and
    /// passed `checks`; `None` when neither `why` nor a change says anything. Characters that a reader
    /// would not see are left out. What is longer than a story takes is cut at a word and ends with
    /// `…`, the first entries of a list that is too long are kept, and the checks beyond those are
    /// counted.
    pub fn new(title: &str, why: &str, changes: &[String], checks: &[String]) -> Option<Self> {
        let why = shortened(why, Self::MAX_WHY_CHARS);
        let changes: Vec<String> = changes
            .iter()
            .filter_map(|change| shortened(change, Self::MAX_CHANGE_CHARS))
            .take(Self::MAX_CHANGES)
            .collect();
        if why.is_none() && changes.is_empty() {
            return None;
        }
        let mut checks: Vec<String> = checks
            .iter()
            .filter_map(|check| shortened(check, Self::MAX_CHECK_CHARS))
            .collect();
        let more_checks = checks.len().saturating_sub(Self::MAX_CHECKS);
        checks.truncate(Self::MAX_CHECKS);
        Some(Self {
            title: shortened(title, Self::MAX_TITLE_CHARS).unwrap_or_default(),
            why,
            changes,
            checks,
            more_checks: u32::try_from(more_checks).unwrap_or(u32::MAX),
            views: Views::default(),
        })
    }

    /// The story with the pictures of `views`, the first of each name as far as a story shows them.
    /// `no_views` says why there is nothing to see, and is kept only without a view.
    #[must_use]
    pub fn with_views(self, views: Vec<ShownView>, no_views: &str) -> Self {
        Self {
            views: Views::new(views, no_views),
            ..self
        }
    }

    /// The change in one line; empty when nobody named it.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Why the change is made.
    pub fn why(&self) -> Option<&str> {
        self.why.as_deref()
    }

    /// What a person who uses the project gets, one thing each.
    pub fn changes(&self) -> &[String] {
        &self.changes
    }

    /// The names of the checks that passed, the first ones when there are many.
    pub fn checks(&self) -> &[String] {
        &self.checks
    }

    /// How many checks passed beyond those named.
    pub const fn more_checks(&self) -> u32 {
        self.more_checks
    }

    /// The views that show the change, in the order of its author.
    pub fn views(&self) -> &[ShownView] {
        self.views.shown()
    }

    /// Why there is nothing to see.
    pub fn no_views(&self) -> Option<&str> {
        self.views.none()
    }

    /// The pictures of its views, each once however many views show it.
    pub fn pictures(&self) -> Vec<&Picture> {
        let mut known = BTreeSet::new();
        self.views()
            .iter()
            .flat_map(ShownView::pictures)
            .filter(|picture| known.insert(picture.sha256()))
            .collect()
    }
}

/// The story of a change that is on a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(expecting = "a story and its pull request")]
pub struct PublishedStory {
    /// The story.
    #[serde(flatten)]
    pub story: Story,
    /// The pull request that holds the change.
    pub pull: PrRef,
    /// Whether members other than the one who runs the work may read it.
    #[serde(default)]
    pub shared: bool,
}

/// The words of `line`, which single spaces part, as far as they fit in `most` characters. A word
/// that is longer than `most` by itself is cut between two characters.
pub fn cut_at_word(line: &str, most: usize) -> String {
    let mut cut = String::new();
    let mut left = most;
    for word in line.split(' ') {
        let space = usize::from(!cut.is_empty());
        let long = word.chars().count();
        let fits = left.saturating_sub(space);
        if fits == 0 || long > fits && long <= most {
            break;
        }
        if space > 0 {
            cut.push(' ');
        }
        cut.extend(word.chars().take(fits));
        if long > fits {
            break;
        }
        left = fits - long;
    }
    cut
}

/// The words of `text` on one line, without the characters that a reader would not see; empty when it
/// says nothing.
pub fn plain_line(text: &str) -> String {
    one_line(&without_hidden(text), usize::MAX).unwrap_or_default()
}

/// `text` on one line of at most `most` characters, with a mark at its end where something is
/// missing; `None` when it says nothing.
pub(super) fn shortened(text: &str, most: usize) -> Option<String> {
    let line = plain_line(text);
    if line.chars().count() > most {
        return Some(format!("{}…", cut_at_word(&line, most.saturating_sub(1))));
    }
    (!line.is_empty()).then_some(line)
}

/// A story as it travels.
#[derive(Serialize, Deserialize)]
#[serde(expecting = "a story")]
struct StoryFields {
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    why: Option<String>,
    changes: Vec<String>,
    checks: Vec<String>,
    #[serde(default, skip_serializing_if = "is_none_left")]
    more_checks: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    views: Vec<ShownView>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    no_views: String,
}

const fn is_none_left(more: &u32) -> bool {
    *more == 0
}

impl TryFrom<StoryFields> for Story {
    type Error = StoryError;

    fn try_from(fields: StoryFields) -> Result<Self, Self::Error> {
        let title = within("title", &fields.title, Self::MAX_TITLE_CHARS)?;
        let why = within("why", &fields.why.unwrap_or_default(), Self::MAX_WHY_CHARS)?;
        let changes = all_within(
            "changes",
            &fields.changes,
            Self::MAX_CHANGES,
            Self::MAX_CHANGE_CHARS,
        )?;
        let checks = all_within(
            "checks",
            &fields.checks,
            Self::MAX_CHECKS,
            Self::MAX_CHECK_CHARS,
        )?;
        if why.is_none() && changes.is_empty() {
            return Err(StoryError::Silent);
        }
        Ok(Self {
            title: title.unwrap_or_default(),
            why,
            changes,
            checks,
            more_checks: fields.more_checks,
            views: Views::told(fields.views, &fields.no_views)?,
        })
    }
}

impl From<Story> for StoryFields {
    fn from(story: Story) -> Self {
        let (views, no_views) = story.views.into_parts();
        Self {
            title: story.title,
            why: story.why,
            changes: story.changes,
            checks: story.checks,
            more_checks: story.more_checks,
            views,
            no_views,
        }
    }
}

/// `text` of `field` without the blank space around it; `None` when it says nothing.
pub(super) fn within(
    field: &'static str,
    text: &str,
    most: usize,
) -> Result<Option<String>, StoryError> {
    let text = text.trim();
    let is_shown = !has_control(text) && !text.chars().any(hides_or_breaks);
    if !is_shown || text.chars().count() > most {
        return Err(StoryError::Text { field, most });
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

/// The entries of `field` that say something.
fn all_within(
    field: &'static str,
    texts: &[String],
    most: usize,
    most_chars: usize,
) -> Result<Vec<String>, StoryError> {
    let entries: Vec<String> = texts
        .iter()
        .filter_map(|text| within(field, text, most_chars).transpose())
        .collect::<Result<_, _>>()?;
    if entries.len() > most {
        return Err(StoryError::Entries { field, most });
    }
    Ok(entries)
}
