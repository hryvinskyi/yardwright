//! Labels: the words a project's members mark its items with, each in a colour. A label belongs to
//! the project, and its name is what it is known by.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize, Serializer};
use thiserror::Error;

pub use crate::text::as_it_reads;
use crate::text::{hides_or_breaks, string_value};

/// The name of a label: 1 to 40 letters and digits of any alphabet, `-`, `_`, `.`, `/`, `:` and
/// single spaces, in lowercase, with a letter or a digit first. The marks some alphabets put on a
/// letter are of the letter. With no comma in it, names can be listed with one between them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LabelName(String);

/// Why a text is not such a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "the name of a label is 1 to 40 letters, digits, '-', '_', '.', '/', ':' and spaces, starts with \
     a letter or a digit, and is not 'none'"
)]
pub struct LabelNameError;

impl LabelName {
    /// The most characters.
    pub const MAX_CHARS: usize = 40;

    /// The word that stands for having no label wherever items are chosen by their labels, so no
    /// label has it for a name.
    pub const NO_LABEL: &'static str = "none";

    /// Parses a name, which is kept [`as_it_reads`]: names that read the same are the same.
    ///
    /// # Errors
    /// [`LabelNameError`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, LabelNameError> {
        let name = as_it_reads(value);
        let fits = name.chars().count() <= Self::MAX_CHARS;
        let is_made_so = NAME.as_ref().is_ok_and(|made| made.is_match(&name));
        if fits && is_made_so && !name.contains(hides_or_breaks) && name != Self::NO_LABEL {
            Ok(Self(name))
        } else {
            Err(LabelNameError)
        }
    }

    /// Parses what items are chosen by: a name, or [`LabelName::NO_LABEL`], also in capitals, which
    /// is `None`.
    ///
    /// # Errors
    /// [`LabelNameError`] when the text is neither.
    pub fn parse_choice(value: &str) -> Result<Option<Self>, LabelNameError> {
        if value.trim().eq_ignore_ascii_case(Self::NO_LABEL) {
            return Ok(None);
        }
        Self::parse(value).map(Some)
    }
}

string_value!(LabelName, LabelNameError);

/// What a name is made of. A mark has no letter to stand on at the start, also one that counts as
/// alphabetic, as the vowel signs of many alphabets do.
static NAME: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(r"^[[\p{Alphabetic}\p{N}]--\p{M}][\p{Alphabetic}\p{N}\p{M}_./: -]*$")
});

/// Items told apart by their labels: those that have one or more of `any`, and those that have none
/// at all when `none` is asked for. Its text is the names with a comma between them, where
/// [`LabelName::NO_LABEL`] asks for the items with none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelFilter {
    /// The labels.
    pub any: BTreeSet<LabelName>,
    /// Whether an item with no label matches.
    pub none: bool,
}

impl LabelFilter {
    /// Parses its text.
    ///
    /// # Errors
    /// [`LabelNameError`] when one of the names is none.
    pub fn parse(text: &str) -> Result<Self, LabelNameError> {
        text.split(',').map(LabelName::parse_choice).collect()
    }

    /// Whether an item with these labels matches.
    pub fn matches(&self, labels: &BTreeSet<LabelName>) -> bool {
        !self.any.is_disjoint(labels) || (self.none && labels.is_empty())
    }
}

impl FromIterator<Option<LabelName>> for LabelFilter {
    /// The items with any of the names; `None` asks for those with no label.
    fn from_iter<T: IntoIterator<Item = Option<LabelName>>>(names: T) -> Self {
        let mut filter = Self::default();
        for name in names {
            match name {
                Some(name) => {
                    filter.any.insert(name);
                }
                None => filter.none = true,
            }
        }
        filter
    }
}

impl fmt::Display for LabelFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let none = self.none.then_some(LabelName::NO_LABEL);
        let names: Vec<&str> = (self.any.iter().map(LabelName::as_str))
            .chain(none)
            .collect();
        f.write_str(&names.join(","))
    }
}

impl Serialize for LabelFilter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// The colour of a label. The list is closed: each of them can be told apart on a light page and on a
/// dark one.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LabelColour {
    /// Gray, for a label nobody chose a colour for.
    #[default]
    Gray,
    /// Red.
    Red,
    /// Orange.
    Orange,
    /// Green.
    Green,
    /// Teal.
    Teal,
    /// Blue.
    Blue,
    /// Violet.
    Violet,
    /// Pink.
    Pink,
}

/// Why a text is not the name of a label's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the colour of a label is gray, red, orange, green, teal, blue, violet or pink")]
pub struct LabelColourError;

impl LabelColour {
    /// Every colour, in the order they are shown.
    pub const ALL: [Self; 8] = [
        Self::Gray,
        Self::Red,
        Self::Orange,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Violet,
        Self::Pink,
    ];

    /// The stable name (`gray`, `red`, …).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gray => "gray",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Green => "green",
            Self::Teal => "teal",
            Self::Blue => "blue",
            Self::Violet => "violet",
            Self::Pink => "pink",
        }
    }

    /// Parses a colour by its stable name.
    ///
    /// # Errors
    /// [`LabelColourError`] for any other text.
    pub fn parse(text: &str) -> Result<Self, LabelColourError> {
        Self::ALL
            .into_iter()
            .find(|colour| colour.as_str() == text)
            .ok_or(LabelColourError)
    }
}

/// A label of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    /// What it is known by.
    pub name: LabelName,
    /// Its colour.
    pub colour: LabelColour,
}

/// The most labels a project has.
pub const MOST_LABELS: usize = 100;

/// The most labels an item has.
pub const MOST_ON_ITEM: usize = 20;

/// What became of a label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "did", rename_all = "snake_case")]
pub enum LabelChange {
    /// It was made.
    Created {
        /// Its colour.
        colour: LabelColour,
    },
    /// It got another name, and so did it on every item that has it.
    Renamed {
        /// Its name until then.
        before: LabelName,
    },
    /// It got another colour.
    Recoloured {
        /// Its colour until then.
        before: LabelColour,
        /// Its colour since.
        after: LabelColour,
    },
    /// It was deleted, and taken off every item that had it.
    Deleted {
        /// How many items had it.
        items: u64,
    },
}

/// Why a label is not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavingRefused {
    /// Another label has the name.
    NameTaken,
    /// The label it was to replace is not there.
    Gone,
    /// The project has as many as it may.
    Full,
}

/// What saving a label called `name` comes to in a project that has `kept`: the changes to make, in
/// their order, none when it is kept just so. With `instead_of` it is the label of that name that is
/// saved, under `name` from then on; without it, a new one. A `colour` that is not given is
/// [`LabelColour::Gray`] for a new label, and the one it has for any other. The same saving again,
/// after an answer that was lost, finds what the first one left.
///
/// # Errors
/// [`SavingRefused`] with what is in the way.
pub fn decide_saving(
    kept: &[Label],
    name: &LabelName,
    colour: Option<LabelColour>,
    instead_of: Option<&LabelName>,
) -> Result<Vec<LabelChange>, SavingRefused> {
    let of = |name: &LabelName| kept.iter().find(|label| label.name == *name);
    let recoloured = |before: LabelColour| {
        let after = colour.filter(|after| *after != before);
        after.map(|after| LabelChange::Recoloured { before, after })
    };
    let replaced = instead_of.and_then(of);
    match (of(name), instead_of, replaced) {
        (Some(there), _, Some(replaced)) if there == replaced => {
            Ok(recoloured(there.colour).into_iter().collect())
        }
        (Some(_), _, Some(_)) => Err(SavingRefused::NameTaken),
        (Some(there), _, None) if recoloured(there.colour).is_none() => Ok(Vec::new()),
        (Some(_), None, None) => Err(SavingRefused::NameTaken),
        (_, Some(_), None) => Err(SavingRefused::Gone),
        (None, _, Some(replaced)) => {
            let renamed = LabelChange::Renamed {
                before: replaced.name.clone(),
            };
            Ok([renamed]
                .into_iter()
                .chain(recoloured(replaced.colour))
                .collect())
        }
        (None, None, None) if kept.len() >= MOST_LABELS => Err(SavingRefused::Full),
        (None, None, None) => Ok(vec![LabelChange::Created {
            colour: colour.unwrap_or_default(),
        }]),
    }
}

/// Why an item does not get the labels it was to have.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LabellingRefused {
    /// One label is to be put on it and to be taken off.
    #[error("the label '{0}' is both to be put on and to be taken off")]
    BothWays(LabelName),
    /// It would have too many.
    #[error("an item has at most {MOST_ON_ITEM} labels")]
    TooMany,
}

/// The labels of an item that has `now`, once those of `add` are put on it and those of `remove`
/// taken off. A label that is there already, or was not there, changes nothing.
///
/// # Errors
/// [`LabellingRefused`] with what is in the way.
pub fn labelled(
    now: &BTreeSet<LabelName>,
    add: &BTreeSet<LabelName>,
    remove: &BTreeSet<LabelName>,
) -> Result<BTreeSet<LabelName>, LabellingRefused> {
    if let Some(both) = add.intersection(remove).next() {
        return Err(LabellingRefused::BothWays(both.clone()));
    }
    let labels: BTreeSet<LabelName> = now
        .union(add)
        .filter(|label| !remove.contains(label))
        .cloned()
        .collect();
    if labels.len() > MOST_ON_ITEM {
        return Err(LabellingRefused::TooMany);
    }
    Ok(labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(value: &str) -> LabelName {
        LabelName::parse(value).unwrap()
    }

    fn names(values: &[&str]) -> BTreeSet<LabelName> {
        values.iter().copied().map(name).collect()
    }

    #[test]
    fn a_name_is_short_visible_and_in_small_letters_with_single_spaces() {
        let (most, over) = ("n".repeat(40), "n".repeat(41));
        for (value, called) in [
            ("Bug", Some("bug")),
            ("  Needs \t design ", Some("needs design")),
            ("area/ui: v2.0_a-b", Some("area/ui: v2.0_a-b")),
            ("Звіт", Some("звіт")),
            ("हिन्दी", Some("हिन्दी")),
            ("cafe\u{301}", Some("caf\u{e9}")),
            ("J\u{30c}", Some("\u{1f0}")),
            (most.as_str(), Some(most.as_str())),
            (over.as_str(), None),
            ("", None),
            (" ", None),
            ("-bug", None),
            ("\u{93e}a", None),
            ("bug,ui", None),
            ("why?", None),
            ("a\u{3164}b", None),
            ("None", None),
            ("none yet", Some("none yet")),
        ] {
            let parsed = LabelName::parse(value).ok();
            assert_eq!(parsed.as_ref().map(LabelName::as_str), called, "{value:?}");
        }
    }

    #[test]
    fn each_colour_is_written_and_read_by_its_name() {
        let names = [
            "gray", "red", "orange", "green", "teal", "blue", "violet", "pink",
        ];
        for (colour, name) in LabelColour::ALL.into_iter().zip(names) {
            assert_eq!(LabelColour::parse(name), Ok(colour));
            assert_eq!(serde_json::to_value(colour).unwrap(), name);
        }
        assert_eq!(LabelColour::parse("#ff0000"), Err(LabelColourError));
    }

    #[test]
    fn a_label_is_saved_as_a_new_one_or_over_the_one_it_names_and_over_no_other() {
        use LabelColour::{Blue, Gray, Red};
        let label = |called: &str, colour| Label {
            name: name(called),
            colour,
        };
        let created = |colour| Ok(vec![LabelChange::Created { colour }]);
        let renamed = |before: &str| LabelChange::Renamed {
            before: name(before),
        };
        let recoloured = |before, after| LabelChange::Recoloured { before, after };
        let as_it_is = || Ok(Vec::new());
        let few = vec![label("bug", Red), label("ui", Blue)];
        let mut full = few.clone();
        full.extend((full.len()..MOST_LABELS).map(|n| label(&format!("n{n}"), Gray)));
        let last_but_one = &full[1..];
        for (what, kept, called, colour, instead_of, comes_to) in [
            (
                "a new one",
                &few[..],
                "docs",
                Some(Blue),
                None,
                created(Blue),
            ),
            (
                "a new one of no colour",
                &few,
                "docs",
                None,
                None,
                created(Gray),
            ),
            (
                "the last that fits",
                last_but_one,
                "docs",
                None,
                None,
                created(Gray),
            ),
            (
                "one too many",
                &full,
                "docs",
                None,
                None,
                Err(SavingRefused::Full),
            ),
            ("a new one again", &full, "bug", Some(Red), None, as_it_is()),
            (
                "one that is there, of no colour",
                &full,
                "bug",
                None,
                None,
                as_it_is(),
            ),
            (
                "a name that is taken",
                &few,
                "bug",
                Some(Blue),
                None,
                Err(SavingRefused::NameTaken),
            ),
            (
                "another colour",
                &full,
                "bug",
                Some(Blue),
                Some("bug"),
                Ok(vec![recoloured(Red, Blue)]),
            ),
            (
                "the same colour",
                &few,
                "bug",
                Some(Red),
                Some("bug"),
                as_it_is(),
            ),
            (
                "another name",
                &full,
                "defect",
                None,
                Some("bug"),
                Ok(vec![renamed("bug")]),
            ),
            (
                "another name and colour",
                &few,
                "defect",
                Some(Blue),
                Some("bug"),
                Ok(vec![renamed("bug"), recoloured(Red, Blue)]),
            ),
            (
                "the name of a third",
                &few,
                "ui",
                None,
                Some("bug"),
                Err(SavingRefused::NameTaken),
            ),
            (
                "another name again",
                &few,
                "bug",
                None,
                Some("defect"),
                as_it_is(),
            ),
            (
                "in place of none",
                &few,
                "bug",
                Some(Blue),
                Some("defect"),
                Err(SavingRefused::Gone),
            ),
            (
                "a name nobody has",
                &few,
                "docs",
                None,
                Some("defect"),
                Err(SavingRefused::Gone),
            ),
            (
                "one that went",
                &few,
                "docs",
                Some(Red),
                Some("docs"),
                Err(SavingRefused::Gone),
            ),
        ] {
            let instead_of = instead_of.map(name);
            assert_eq!(
                decide_saving(kept, &name(called), colour, instead_of.as_ref()),
                comes_to,
                "{what}"
            );
        }
    }

    #[test]
    fn labels_are_put_on_and_taken_off_beside_those_an_item_has() {
        let many: Vec<String> = (0..MOST_ON_ITEM).map(|n| format!("n{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        for (what, now, add, remove, comes_to) in [
            (
                "one beside another",
                &["ui"][..],
                &["bug"][..],
                &[][..],
                Ok(names(&["bug", "ui"])),
            ),
            (
                "one that is there, and one that is not",
                &["ui"],
                &["ui"],
                &["docs"],
                Ok(names(&["ui"])),
            ),
            (
                "one for another on an item that has the most",
                &many,
                &["bug"],
                &["n0"],
                Ok(names(&[&["bug"], &many[1..]].concat())),
            ),
            (
                "one too many",
                &many,
                &["bug"],
                &[],
                Err(LabellingRefused::TooMany),
            ),
            (
                "one both ways",
                &["ui"],
                &["bug"],
                &["bug"],
                Err(LabellingRefused::BothWays(name("bug"))),
            ),
        ] {
            assert_eq!(
                labelled(&names(now), &names(add), &names(remove)),
                comes_to,
                "{what}"
            );
        }
    }
}
