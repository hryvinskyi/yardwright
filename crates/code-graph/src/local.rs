//! What the working tree has in the place of a definition of a commit or of the staging area.

use std::collections::BTreeMap;

use yw_code_languages::Languages;
use yw_code_languages::parts::limits::MOST_FILE_BYTES;
use yw_code_model::answer::{LocalDifference, Node};
use yw_code_model::digest::Digest;
use yw_code_model::facts::FileFacts;
use yw_code_model::names::RelativePath;
use yw_code_model::place::Span;

use crate::asking::Unlimited;
use crate::error::Result;
use crate::extractor::unread_part;
use crate::fragments::beginning;
use crate::git::{Disk, OnDisk, Repo, is_listed};

/// The files of the working tree that are asked for. Each is read and parsed once, and nothing of it is
/// kept behind the answer.
pub(crate) struct WorkingTree<'a> {
    repo: &'a Repo,
    disk: Disk<'a>,
    languages: &'a Languages,
    known: BTreeMap<RelativePath, Standing>,
}

/// What stands at the path of a file.
enum Standing {
    Nothing,
    /// The very file that is shown.
    Same,
    /// Something that is not read.
    Unread,
    Other {
        text: String,
        facts: Box<FileFacts>,
    },
}

impl<'a> WorkingTree<'a> {
    pub(crate) fn new(repo: &'a Repo, languages: &'a Languages) -> Self {
        Self {
            repo,
            disk: Disk::new(&repo.root),
            languages,
            known: BTreeMap::new(),
        }
    }

    /// How the working tree differs from a definition with this text.
    pub(crate) fn difference(&mut self, of: &Node, shown: &str) -> Option<LocalDifference> {
        let path = &of.address.path;
        if !self.known.contains_key(path) {
            let standing = self.read(path, of.address.digest);
            self.known
                .insert(path.clone(), standing.unwrap_or(Standing::Unread));
        }
        let (text, facts) = match self.known.get(path)? {
            Standing::Nothing => return Some(LocalDifference::FileMissing),
            Standing::Same => return None,
            Standing::Unread => return Some(LocalDifference::NotCompared),
            Standing::Other { text, facts } => (text, facts),
        };
        let alike = facts.declarations.iter().filter(|one| {
            let name = facts.qualified(one.id);
            one.kind == of.kind && name.as_deref() == Some(of.address.qualified.as_str())
        });
        let alike: Vec<_> = alike.collect();
        let is_the_same = |extent| {
            let text = part(text, extent);
            // Git may have written the ends of the lines in another way.
            text.is_some_and(|text| text.lines().eq(shown.lines()))
        };
        if alike.iter().any(|one| is_the_same(one.extent)) {
            return None;
        }
        Some(match alike.as_slice() {
            [] if unread_part(facts).is_none() => LocalDifference::DefinitionMissing,
            [one] => LocalDifference::Changed {
                site: one.site,
                extent: one.extent,
                text: beginning(part(text, one.extent)?),
            },
            _ => LocalDifference::NotCompared,
        })
    }

    /// Reads what stands at the path of a file that the selection chose in the other view. A path that
    /// may hold a secret is chosen in none. Git can ignore the file by now, and then its text is private
    /// to this working tree.
    fn read(&self, path: &RelativePath, shown: Digest) -> Result<Standing> {
        let (stamp, size) = match self.disk.look(path)? {
            None => return Ok(Standing::Nothing),
            Some(OnDisk::Other | OnDisk::Closed) => return Ok(Standing::Unread),
            Some(OnDisk::File { stamp, size }) => (stamp, size),
        };
        let is_large = usize::try_from(size).map_or(true, |size| size > MOST_FILE_BYTES);
        let Some(adapter) = self.languages.of(path) else {
            return Ok(Standing::Unread);
        };
        if is_large || !is_listed(self.repo, path)? {
            return Ok(Standing::Unread);
        }
        let bytes = self.disk.read(path, &stamp)?;
        if Digest::of(&bytes) == shown {
            return Ok(Standing::Same);
        }
        let facts = Box::new(adapter.extract(path, &bytes, &Unlimited)?);
        Ok(match String::from_utf8(bytes) {
            Ok(text) => Standing::Other { text, facts },
            Err(_) => Standing::Unread,
        })
    }
}

/// The part of a text that an extent names.
pub(crate) fn part(text: &str, extent: Span) -> Option<&str> {
    text.get(usize::try_from(extent.start).ok()?..usize::try_from(extent.end).ok()?)
}
