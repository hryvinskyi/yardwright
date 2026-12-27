//! The pictures of a change: how something looked before the work, and how it looks after it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::story::{StoryError, shortened, within};
use crate::commit::CommitSha;
use crate::text::{is_sha256, is_slug, string_value};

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

/// What a picture is known by: the SHA-256 of its bytes, in 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PictureDigest(String);

/// Why a text is no digest of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a picture is known by its SHA-256, 64 lowercase hexadecimal digits")]
pub struct PictureDigestError;

impl PictureDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`PictureDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, PictureDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(PictureDigestError)
        }
    }
}

string_value!(PictureDigest, PictureDigestError);

/// The sides of a PNG picture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PngSize {
    /// From its left edge to its right one.
    pub width: u32,
    /// From its upper edge to its lower one.
    pub height: u32,
}

impl PngSize {
    /// The longest side of a picture, in pixels.
    pub const MAX_SIDE: u32 = 20_000;

    /// What every PNG file begins with, up to the sides its header tells: the signature, then the
    /// length and the name of the header.
    const BEGINNING: [u8; 16] = *b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";

    /// The sides that the header of `content` tells; `None` when it is no PNG file, or when a side has
    /// no pixel or more than [`PngSize::MAX_SIDE`]. Nothing behind the header is looked at.
    pub fn read(content: &[u8]) -> Option<Self> {
        let sides = content.strip_prefix(&Self::BEGINNING)?;
        let (width, sides) = sides.split_first_chunk()?;
        let (height, _) = sides.split_first_chunk()?;
        let size = Self {
            width: u32::from_be_bytes(*width),
            height: u32::from_be_bytes(*height),
        };
        size.is_shown().then_some(size)
    }

    fn is_shown(self) -> bool {
        let sides = 1..=Self::MAX_SIDE;
        sides.contains(&self.width) && sides.contains(&self.height)
    }
}

/// One picture: what its bytes are known by, how large it is, and the commit it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PictureFields", into = "PictureFields")]
pub struct Picture {
    sha256: PictureDigest,
    size: PngSize,
    bytes: u64,
    commit: CommitSha,
}

/// Why something told as a picture is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PictureError {
    /// A side of it has no pixel or too many.
    #[error(
        "`width` and `height` of a picture are 1 to {} pixels",
        PngSize::MAX_SIDE
    )]
    Sides,
    /// It holds nothing or too much.
    #[error("`size` of a picture is 1 to {} bytes", Picture::MAX_BYTES)]
    Bytes,
}

impl Picture {
    /// The largest picture, in bytes: 5 MiB.
    pub const MAX_BYTES: u64 = 5 * 1024 * 1024;

    /// The picture known by `sha256`, of `size` pixels and `bytes` bytes, that shows `commit`.
    ///
    /// # Errors
    /// [`PictureError`] when it is beyond a limit.
    pub fn new(
        sha256: PictureDigest,
        size: PngSize,
        bytes: u64,
        commit: CommitSha,
    ) -> Result<Self, PictureError> {
        if !size.is_shown() {
            return Err(PictureError::Sides);
        }
        if !(1..=Self::MAX_BYTES).contains(&bytes) {
            return Err(PictureError::Bytes);
        }
        Ok(Self {
            sha256,
            size,
            bytes,
            commit,
        })
    }

    /// What its bytes are known by.
    pub const fn sha256(&self) -> &PictureDigest {
        &self.sha256
    }

    /// Its sides.
    pub const fn size(&self) -> PngSize {
        self.size
    }

    /// How many bytes it has.
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The commit it shows.
    pub const fn commit(&self) -> &CommitSha {
        &self.commit
    }
}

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

/// A picture as it travels.
#[derive(Serialize, Deserialize)]
#[serde(expecting = "a picture")]
struct PictureFields {
    sha256: PictureDigest,
    width: u32,
    height: u32,
    size: u64,
    commit: CommitSha,
}

impl TryFrom<PictureFields> for Picture {
    type Error = PictureError;

    fn try_from(fields: PictureFields) -> Result<Self, Self::Error> {
        let size = PngSize {
            width: fields.width,
            height: fields.height,
        };
        Self::new(fields.sha256, size, fields.size, fields.commit)
    }
}

impl From<Picture> for PictureFields {
    fn from(picture: Picture) -> Self {
        Self {
            sha256: picture.sha256,
            width: picture.size.width,
            height: picture.size.height,
            size: picture.bytes,
            commit: picture.commit,
        }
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
