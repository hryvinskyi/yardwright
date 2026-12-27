//! The views of a change: what to look at, how it looked before the work, and how it looks after it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::story::{StoryError, within};
use crate::text::{is_slug, shortened, string_value};

mod picture;

pub use picture::{Picture, PictureDigest, PictureDigestError, PictureError, PngSize};

/// The name of a view that pictures are taken of: 1 to 40 lowercase letters, digits and `-`, the
/// first a letter or a digit. It is part of the names of files.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ViewName(String);

/// Why a text is no name of a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "the name of a view is 1 to 40 lowercase letters, digits and '-', and begins with a letter or a \
     digit"
)]
pub struct ViewNameError;

impl ViewName {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 40;

    /// Parses a name.
    ///
    /// # Errors
    /// [`ViewNameError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ViewNameError> {
        if is_slug(text, Self::MAX_CHARS, &['-']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ViewNameError)
        }
    }
}

string_value!(ViewName, ViewNameError);

/// How a view looks after the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum After {
    /// A picture shows it.
    Picture(Picture),
    /// There is no picture; the line says why.
    Missing(String),
}

/// What stands in place of a picture when nobody said why there is none.
const NO_REASON: &str = "There is no picture.";

/// A view that shows what a change brings: what to look at, and its pictures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ViewFields", into = "ViewFields")]
pub struct ShownView {
    name: ViewName,
    caption: String,
    before: Option<Picture>,
    after: After,
}

impl ShownView {
    /// The longest caption, in characters.
    pub const MAX_CAPTION_CHARS: usize = 120;

    /// The longest reason why there is no picture, in characters.
    pub const MAX_MISSING_CHARS: usize = 120;

    /// The view `name` with what `caption` tells to look at, or its name when that says nothing.
    /// Characters that a reader would not see are left out, and what is longer than a view takes is
    /// cut at a word.
    pub fn new(name: ViewName, caption: &str, before: Option<Picture>, after: After) -> Self {
        let caption = shortened(caption, Self::MAX_CAPTION_CHARS);
        Self {
            caption: caption.unwrap_or_else(|| name.to_string()),
            name,
            before,
            after: match after {
                After::Missing(why) => {
                    let why = shortened(&why, Self::MAX_MISSING_CHARS);
                    After::Missing(why.unwrap_or_else(|| NO_REASON.to_owned()))
                }
                picture @ After::Picture(_) => picture,
            },
        }
    }

    /// What it is called.
    pub const fn name(&self) -> &ViewName {
        &self.name
    }

    /// What to look at.
    pub fn caption(&self) -> &str {
        &self.caption
    }

    /// How it looked before the work; `None` when no picture shows that, as of something new.
    pub const fn before(&self) -> Option<&Picture> {
        self.before.as_ref()
    }

    /// How it looks after the work.
    pub const fn after(&self) -> &After {
        &self.after
    }

    /// Its pictures, the one from before the work first.
    pub fn pictures(&self) -> impl Iterator<Item = &Picture> {
        let after = match &self.after {
            After::Picture(picture) => Some(picture),
            After::Missing(_) => None,
        };
        self.before.iter().chain(after)
    }
}

/// The views of a story.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Views {
    shown: Vec<ShownView>,
    /// Why there is nothing to see; empty beside a view.
    none: String,
}

impl Views {
    /// The most views a story shows.
    pub(super) const MOST: usize = 6;

    /// The longest reason why there is nothing to see, in characters.
    pub(super) const MAX_NONE_CHARS: usize = 200;

    /// The first of `views`, one for each name; `none` says why there is nothing to see, and counts
    /// only without a view.
    pub(super) fn new(views: Vec<ShownView>, none: &str) -> Self {
        let mut names = BTreeSet::new();
        let shown: Vec<ShownView> = views
            .into_iter()
            .filter(|view| names.insert(view.name.clone()))
            .take(Self::MOST)
            .collect();
        let none = if shown.is_empty() {
            shortened(none, Self::MAX_NONE_CHARS).unwrap_or_default()
        } else {
            String::new()
        };
        Self { shown, none }
    }

    /// The views and the reason as another machine told them.
    pub(super) fn told(shown: Vec<ShownView>, none: &str) -> Result<Self, StoryError> {
        if shown.len() > Self::MOST {
            let (field, most) = ("views", Self::MOST);
            return Err(StoryError::Entries { field, most });
        }
        let names: BTreeSet<&ViewName> = shown.iter().map(|view| &view.name).collect();
        if names.len() < shown.len() {
            return Err(StoryError::SameView);
        }
        let none = within("no_views", none, Self::MAX_NONE_CHARS)?;
        let none = none.filter(|_| shown.is_empty()).unwrap_or_default();
        Ok(Self { shown, none })
    }

    pub(super) fn shown(&self) -> &[ShownView] {
        &self.shown
    }

    pub(super) fn none(&self) -> Option<&str> {
        (!self.none.is_empty()).then_some(self.none.as_str())
    }

    pub(super) fn into_parts(self) -> (Vec<ShownView>, String) {
        (self.shown, self.none)
    }
}

/// A view as it travels: with `after`, or with `missing`, which says why there is no such picture.
#[derive(Serialize, Deserialize)]
#[serde(expecting = "a view")]
struct ViewFields {
    name: ViewName,
    caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<Picture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Picture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    missing: Option<String>,
}

impl TryFrom<ViewFields> for ShownView {
    type Error = StoryError;

    fn try_from(fields: ViewFields) -> Result<Self, Self::Error> {
        let caption = within("caption", &fields.caption, Self::MAX_CAPTION_CHARS)?;
        let after = match (fields.after, fields.missing) {
            (Some(picture), None) => After::Picture(picture),
            (None, Some(why)) => {
                let why = within("missing", &why, Self::MAX_MISSING_CHARS)?;
                After::Missing(why.unwrap_or_else(|| NO_REASON.to_owned()))
            }
            (Some(_), Some(_)) | (None, None) => return Err(StoryError::After),
        };
        Ok(Self {
            caption: caption.unwrap_or_else(|| fields.name.to_string()),
            name: fields.name,
            before: fields.before,
            after,
        })
    }
}

impl From<ShownView> for ViewFields {
    fn from(view: ShownView) -> Self {
        let (after, missing) = match view.after {
            After::Picture(picture) => (Some(picture), None),
            After::Missing(why) => (None, Some(why)),
        };
        Self {
            name: view.name,
            caption: view.caption,
            before: view.before,
            after,
            missing,
        }
    }
}
