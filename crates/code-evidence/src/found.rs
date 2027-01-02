//! What a look for an address ends with.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::Used;
use yw_code_model::touched::{Side, touched};

use crate::paths::parts_of;
use crate::proof::{Located, Place};

/// What stands for an address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
    /// This place.
    Here(Located),
    /// It names code, and there surely is none.
    Gone(Gone),
    /// It is not known whether it is there, or which one it is.
    Unsure(Doubt),
    /// There is nothing of the name, which by its form may be no name of code at all: that of a package
    /// elsewhere, of a page, or two words with a slash between them.
    Nothing,
}

/// Why there is no such code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gone {
    NoFile,
    /// The file, or the type, is there and has no such symbol.
    NoSymbol,
    /// The path is right but for upper and lower case, which some systems do not tell apart.
    LetterCase {
        right: String,
    },
}

/// Why nothing sure can be said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doubt {
    /// Several places are called so.
    Several {
        places: Vec<Place>,
        /// Whether there are others.
        more: bool,
    },
    /// The graph leaves such files out, so that it cannot say whether this one is there.
    NotInGraph,
    /// Not all of the file, or nothing but its words, was read.
    Unread,
    /// Something on the way to the symbol is not known.
    Unproven(GapReason),
    /// The time was over, or a limit was reached.
    NotFinished,
}

/// Something that an answer rests on, whether or not there was anything.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ground {
    /// Which paths have a part of this name, in lower case and without the ending of a file.
    Part(String),
    /// What a question to the graph asked for.
    Code(Used),
    /// Where the code uses something by this name.
    Called(String),
}

/// What answers may be others once the file at `path` turns from one state into the other. A side is none where
/// there is no such file.
pub fn woken(
    path: &RelativePath,
    before: Option<&Side<'_>>,
    after: Option<&Side<'_>>,
) -> BTreeSet<Ground> {
    let code = touched(path, before, after).into_iter().map(Ground::Code);
    let mut grounds: BTreeSet<Ground> = code.collect();
    if before.is_none() || after.is_none() {
        grounds.extend(parts_of(path));
    }
    let [old, new] = [before, after].map(|side| side.map(called_in).unwrap_or_default());
    let changed = old.symmetric_difference(&new);
    grounds.extend(changed.map(|name| Ground::Called((*name).to_owned())));
    grounds
}

fn called_in<'f>(side: &Side<'f>) -> BTreeSet<&'f str> {
    let references = side.facts.references.iter();
    references.map(|one| one.name.as_str()).collect()
}

/// An answer with all that it rests on. It holds until one of these changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    pub found: Found,
    pub grounds: BTreeSet<Ground>,
}
