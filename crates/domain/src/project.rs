//! A project: the slug its members and their tools address it by, how it looks to a reader, and the
//! time it has left once somebody asked for it to be deleted.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use crate::colour::Colour;
use crate::ids::MemberId;
use crate::text::{has_control, hides_or_breaks, is_slug, string_value};

/// A project's slug: 1 to 32 characters, lowercase letters, digits and `-`, starting with a letter
/// or digit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectSlug(String);

/// Why a text is not a project slug.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProjectSlugError {
    /// The text breaks the slug's character rules.
    #[error(
        "a project slug is 1 to 32 characters: lowercase letters, digits and '-', starting with a letter or digit"
    )]
    Malformed,
}

impl ProjectSlug {
    /// Parses a slug.
    ///
    /// # Errors
    /// [`ProjectSlugError::Malformed`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, ProjectSlugError> {
        if is_slug(value, 32, &['-']) {
            Ok(Self(value.to_owned()))
        } else {
            Err(ProjectSlugError::Malformed)
        }
    }
}

string_value!(ProjectSlug, ProjectSlugError);

/// The name a project is shown by: 1 to 60 characters after trimming, on one line, each of them seen
/// by a reader.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectName(String);

/// Why a text is not such a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the name of a project is 1 to 60 characters on one line, with no hidden characters")]
pub struct ProjectNameError;

impl ProjectName {
    /// The most characters.
    pub const MAX_CHARS: usize = 60;

    /// Parses a name, trimming the blank space at both ends.
    ///
    /// # Errors
    /// [`ProjectNameError`] when the trimmed text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, ProjectNameError> {
        let name = value.trim();
        let fits = (1..=Self::MAX_CHARS).contains(&name.chars().count());
        if fits && !has_control(name) && !name.contains(hides_or_breaks) {
            Ok(Self(name.to_owned()))
        } else {
            Err(ProjectNameError)
        }
    }
}

string_value!(ProjectName, ProjectNameError);

/// How a project looks to a reader. Its slug stays what every checkout and every command calls it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectLook {
    /// Its name, when it was given one.
    pub name: Option<ProjectName>,
    /// Its colour.
    pub colour: Colour,
}

impl ProjectLook {
    /// What a reader sees the project called: its name, or its slug when it has none.
    pub fn shown<'a>(&'a self, slug: &'a ProjectSlug) -> &'a str {
        self.name
            .as_ref()
            .map_or(slug.as_str(), ProjectName::as_str)
    }
}

/// That a project is to be deleted. It takes no changes from then on, and when its time runs out it
/// is erased.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ends {
    /// When its time runs out.
    pub at: OffsetDateTime,
    /// The admin who asked for it; `None` when the service's operator did it from the server's
    /// command line.
    pub by: Option<MemberId>,
    /// Since when it is being erased, once that began.
    pub erasing_since: Option<OffsetDateTime>,
}

impl Ends {
    /// How long a project has from the request until it is erased.
    pub const LASTS: Duration = Duration::days(7);

    /// The end of a project that `by` asks for `now`.
    pub fn begun(now: OffsetDateTime, by: Option<MemberId>) -> Self {
        Self {
            at: now + Self::LASTS,
            by,
            erasing_since: None,
        }
    }

    /// Whether its time has run out.
    pub fn is_over(&self, now: OffsetDateTime) -> bool {
        now >= self.at
    }

    /// Whether the project can still be kept: all of it is there until the erasing begins.
    pub const fn may_be_taken_back(&self) -> bool {
        self.erasing_since.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_slug_table() {
        let long = "p".repeat(32);
        let too_long = "p".repeat(33);
        let cases: &[(&str, bool)] = &[
            ("widgets", true),
            ("acme-2", true),
            ("7", true),
            (long.as_str(), true),
            (too_long.as_str(), false),
            ("", false),
            ("-widgets", false),
            ("Widgets", false),
            ("wid_gets", false),
            ("wid gets", false),
        ];
        for (value, ok) in cases {
            assert_eq!(ProjectSlug::parse(value).is_ok(), *ok, "{value:?}");
        }
    }

    #[test]
    fn project_slug_round_trips_through_text() {
        let slug: ProjectSlug = "widgets".parse().unwrap();
        assert_eq!(slug.to_string(), "widgets");
        assert_eq!(String::from(slug.clone()), "widgets");
        assert_eq!(ProjectSlug::try_from("widgets".to_owned()), Ok(slug));
        assert_eq!(
            serde_json::from_str::<ProjectSlug>("\"Widgets\"").ok(),
            None
        );
    }

    #[test]
    fn a_projects_name_is_one_line_that_a_reader_sees_whole() {
        let (longest, too_long) = ("я".repeat(60), "я".repeat(61));
        for (text, called) in [
            ("  Widgets & Co  ", Some("Widgets & Co")),
            (&longest, Some(longest.as_str())),
            (&too_long, None),
            (" \t ", None),
            ("Widgets\nCo", None),
            ("Wid\u{200b}gets", None),
        ] {
            let parsed = ProjectName::parse(text).ok();
            assert_eq!(parsed.as_ref().map(ProjectName::as_str), called, "{text:?}");
        }
    }

    #[test]
    fn a_project_is_shown_by_its_name_and_by_its_slug_when_it_has_none() {
        let slug = ProjectSlug::parse("widgets").unwrap();
        let named = ProjectLook {
            name: Some(ProjectName::parse("The widgets shop").unwrap()),
            colour: Colour::Teal,
        };
        assert_eq!(named.shown(&slug), "The widgets shop");
        assert_eq!(ProjectLook::default().shown(&slug), "widgets");
    }

    #[test]
    fn a_project_has_a_week_and_can_be_kept_until_its_erasing_begins() {
        let asked = OffsetDateTime::UNIX_EPOCH;
        let ends = Ends::begun(asked, None);
        let runs_out = asked + Duration::days(7);
        assert_eq!(ends.at, runs_out);
        assert!(!ends.is_over(runs_out - Duration::seconds(1)));
        assert!(ends.is_over(runs_out));
        assert!(ends.may_be_taken_back());
        let erasing = Ends {
            erasing_since: Some(runs_out),
            ..ends
        };
        assert!(!erasing.may_be_taken_back());
    }
}
