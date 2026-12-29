//! What the browser reads and changes of the pool of a checkout, as the settings file says it. A changed
//! file comes out as a text; nothing here writes one.

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use thiserror::Error;
use toml_edit::{Document, DocumentMut, Item, RawString, Table};

use yw_domain::item::SendingKey;
use yw_domain::worktree::settings::{
    PoolChange, PoolDefaults, PoolDigest, PoolFault, PoolField, PoolFieldRefused, PoolFields,
    PoolPlace, PoolSays, PoolWorktrees, StandingField, StandingPool, WantedPool,
};
use yw_settings_text::{
    Cut, Place, TextRefused, edited, has_windows_ends, sha256_of, value_of, without,
};

use super::place::check_root;
use super::{
    SETTINGS_NAME, WorktreeSettings, WorktreesTable, default_root, invalid, is_inside, pool_id,
    root_of, settings_file, table_of, text_of, worktree_settings,
};
use crate::checkout::CheckoutError;
use crate::git_dirs::GitDirs;

/// The table of the file that declares the pool.
const TABLE: &str = "worktrees";

/// Why the settings of a pool were not changed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PoolChangeRefused {
    /// They are no longer those the person was shown.
    #[error("the settings of the pool are no longer those that were shown")]
    Changed,
    /// This field cannot be so.
    #[error(transparent)]
    Field(#[from] PoolFieldRefused),
    /// The text cannot be changed alone.
    #[error("{SETTINGS_NAME} {0}")]
    Text(#[from] TextRefused),
}

/// The pool of a checkout with the text that declares it, or a text that declares none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolFile {
    path: PathBuf,
    checkout: PathBuf,
    text: String,
    said: Option<WorktreesTable>,
    pool: Option<Declared>,
    digest: PoolDigest,
}

/// A pool that a file declares.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Declared {
    settings: WorktreeSettings,
    place: PoolPlace,
}

impl Declared {
    fn by(checkout: &Path, said: &WorktreesTable) -> Result<Self, String> {
        let settings = worktree_settings(checkout, said.clone())?;
        let pool = pool_id(&settings.root).map_err(|error| error.to_string())?;
        Ok(Self {
            place: PoolPlace {
                pool,
                prefix: settings.prefix.clone(),
                count: settings.count,
            },
            settings,
        })
    }
}

/// A change of a pool, or the making of one, before it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolEdit {
    /// The file as it is to be.
    pub file: PoolFile,
    /// The fields for which it says something else; none when it says all that is wanted already.
    pub fields: BTreeSet<PoolField>,
    /// What happens to the worktrees.
    pub change: PoolChange,
    /// Where they are to live.
    root: PathBuf,
}

impl PoolEdit {
    /// Whether it changes how a worktree is made or brought back to its base, so that one which could not
    /// be may be ready now.
    pub fn changes_preparing(&self) -> bool {
        [PoolField::Prepare, PoolField::Reset, PoolField::Base]
            .iter()
            .any(|field| self.fields.contains(field))
    }

    /// Whether the worktrees can be made in their directory, where they do not live in it already.
    ///
    /// # Errors
    /// The refusal of the root.
    pub fn root_can_be_used(&self) -> Result<(), PoolFieldRefused> {
        let before = self.change.before.as_ref();
        if before.is_some_and(|before| before.pool == self.change.after.pool) {
            return Ok(());
        }
        check_root(&self.file.checkout, &self.root).map_err(|why| PoolField::Root.refused(why))
    }
}

impl PoolFile {
    /// The pool of the checkout whose main work tree is `checkout` and whose repository `dirs` is a work
    /// tree of, as its file is now.
    ///
    /// # Errors
    /// [`CheckoutError`] naming the file when it cannot be read or is not valid.
    pub fn at(dirs: &GitDirs, checkout: &Path) -> Result<Self, CheckoutError> {
        let path = settings_file(dirs);
        let text = text_of(&path)?;
        Self::read(&path, text, checkout)
    }

    /// The pool by the `text` of the file at `path`, `None` when there is no such file, of the checkout
    /// whose main work tree is `checkout`.
    ///
    /// # Errors
    /// [`CheckoutError::Invalid`] naming the file and the first rule broken.
    pub fn read(path: &Path, text: Option<String>, checkout: &Path) -> Result<Self, CheckoutError> {
        let text = text.unwrap_or_default();
        let said = table_of(path, &text)?;
        let pool = said.as_ref().map(|said| Declared::by(checkout, said));
        let digest = sha256_of(&said).map_err(|error| invalid(path, error.to_string()))?;
        let digest = PoolDigest::parse(&digest);
        Ok(Self {
            path: path.to_path_buf(),
            checkout: checkout.to_path_buf(),
            pool: pool.transpose().map_err(|reason| invalid(path, reason))?,
            digest: digest.map_err(|error| invalid(path, error.to_string()))?,
            text,
            said,
        })
    }

    /// The file, whether it is there or not.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The text of the file; an empty one when there is none.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The pool with its defaults filled in; `None` when there is none.
    pub fn settings(&self) -> Option<&WorktreeSettings> {
        self.pool.as_ref().map(|pool| &pool.settings)
    }

    /// What tells whether the pool is still this one, or there is still none.
    pub const fn digest(&self) -> &PoolDigest {
        &self.digest
    }

    /// The pool as a page is told it, beside the changes that were `made`, how far its `worktrees` are
    /// and where those of the pool as it was are `left_in`.
    pub fn standing(
        &self,
        made: Vec<SendingKey>,
        worktrees: Option<PoolWorktrees>,
        left_in: Option<String>,
    ) -> StandingPool {
        let root = default_root(&self.checkout);
        StandingPool {
            says: match (&self.said, &self.pool) {
                (Some(said), Some(pool)) => PoolSays::Fields(said.shown(&pool.settings)),
                (None, _) | (_, None) => PoolSays::None,
            },
            defaults: PoolDefaults::with_root(root.map(|root| root.to_string_lossy().into_owned())),
            digest: self.digest.clone(),
            made,
            worktrees,
            left_in,
        }
    }

    /// This file with the pool made what is `wanted`, asked for by a person who was shown the one that
    /// `seen` tells. What the disk says of its directory is not asked.
    ///
    /// # Errors
    /// [`PoolChangeRefused`] when the pool was changed since, when a field cannot be so, and when the text
    /// cannot be changed alone.
    pub fn changed(
        &self,
        seen: &PoolDigest,
        wanted: &WantedPool,
    ) -> Result<PoolEdit, PoolChangeRefused> {
        if *seen != self.digest {
            return Err(PoolChangeRefused::Changed);
        }
        let is = self.becomes(wanted)?;
        let root = root_of(&self.checkout, is.root.as_deref())
            .ok_or(PoolField::Root.refused(PoolFault::Empty))?;
        if is_inside(&self.checkout, &root) {
            return Err(PoolField::Root.refused(PoolFault::InsideCheckout).into());
        }
        let fields = is.differs_from(self.said.as_ref());
        let as_on_windows = has_windows_ends(&self.text);
        let text = edited(&self.text, |document| {
            edit(document, &is, &fields, as_on_windows)
        })?;
        let file = Self::read(&self.path, Some(text), &self.checkout);
        let file = file.map_err(|_| TextRefused::Unsafe)?;
        let pool = file
            .pool
            .as_ref()
            .filter(|_| file.said.as_ref() == Some(&is));
        let after = pool.ok_or(TextRefused::Unsafe)?.place.clone();
        let before = self.pool.as_ref().map(|pool| pool.place.clone());
        Ok(PoolEdit {
            fields,
            change: PoolChange { before, after },
            root,
            file,
        })
    }

    /// What the table is to say. A field that the form does not show has nothing typed in it, and stays.
    fn becomes(&self, wanted: &WantedPool) -> Result<WorktreesTable, PoolFieldRefused> {
        let text = |field: PoolField| {
            let had = self.said.as_ref().and_then(|said| said.text(field));
            let kept = had.filter(|had| StandingField::of(field, (*had).to_owned()).is_in_file());
            match (wanted.text(field), kept) {
                (Some(_), Some(_)) => Err(field.refused(PoolFault::InFile)),
                (None, None) if field.is_required() => Err(field.refused(PoolFault::Empty)),
                (is, kept) => Ok(is.or(kept).map(str::to_owned)),
            }
        };
        Ok(WorktreesTable {
            count: Some(wanted.count().into()),
            prepare: text(PoolField::Prepare)?,
            reset: text(PoolField::Reset)?,
            idle: text(PoolField::Idle)?,
            idle_after: text(PoolField::IdleAfter)?,
            root: text(PoolField::Root)?,
            prefix: text(PoolField::Prefix)?,
            base: text(PoolField::Base)?,
        })
    }
}

impl WorktreesTable {
    /// What stands under the key of `field`; `None` for the count, which is no text.
    fn text(&self, field: PoolField) -> Option<&str> {
        match field {
            PoolField::Count => None,
            PoolField::Prepare => self.prepare.as_deref(),
            PoolField::Reset => self.reset.as_deref(),
            PoolField::Idle => self.idle.as_deref(),
            PoolField::IdleAfter => self.idle_after.as_deref(),
            PoolField::Root => self.root.as_deref(),
            PoolField::Prefix => self.prefix.as_deref(),
            PoolField::Base => self.base.as_deref(),
        }
    }

    /// The fields for which it says something else than `other`; every one that it names where there is no
    /// other.
    fn differs_from(&self, other: Option<&Self>) -> BTreeSet<PoolField> {
        let differs = |field: &PoolField| match field {
            PoolField::Count => other.is_none_or(|other| other.count != self.count),
            PoolField::Prepare
            | PoolField::Reset
            | PoolField::Idle
            | PoolField::IdleAfter
            | PoolField::Root
            | PoolField::Prefix
            | PoolField::Base => other.and_then(|other| other.text(*field)) != self.text(*field),
        };
        PoolField::ALL.into_iter().filter(differs).collect()
    }

    /// What it says as the table of a pool with these `settings`, as far as the form shows it.
    fn shown(&self, settings: &WorktreeSettings) -> PoolFields {
        let shown = |field, text: &str| StandingField::of(field, text.to_owned());
        let of = |field| self.text(field).map(|text| shown(field, text));
        PoolFields {
            count: settings.count,
            prepare: shown(PoolField::Prepare, &settings.prepare),
            reset: shown(PoolField::Reset, &settings.reset),
            idle: of(PoolField::Idle),
            idle_after: of(PoolField::IdleAfter),
            root: of(PoolField::Root),
            prefix: of(PoolField::Prefix),
            base: of(PoolField::Base),
        }
    }
}

/// Has the `document` say of these `fields` what the table `is` to; `None` when it holds the pool in a
/// form that is no table.
fn edit(
    document: &mut DocumentMut,
    is: &WorktreesTable,
    fields: &BTreeSet<PoolField>,
    as_on_windows: bool,
) -> Option<()> {
    if !document.contains_key(TABLE) {
        add_table(document);
    }
    let mut pool = Place::of(document.get_mut(TABLE)?)?;
    let mut gone = Vec::new();
    for field in fields {
        let key = field.as_str();
        if *field == PoolField::Count {
            pool.set(key, is.count?);
        } else if let Some(text) = is.text(*field) {
            pool.set(key, value_of(text, as_on_windows)?);
        } else {
            gone.push(key);
        }
    }
    if !gone.is_empty() {
        *document = without_keys(document.to_string(), &gone)?.parse().ok()?;
    }
    Some(())
}

/// Adds an empty table for the pool below everything that the `document` says.
fn add_table(document: &mut DocumentMut) {
    let above = document.trailing().as_str().unwrap_or_default().to_owned();
    let mut table = Table::new();
    if !above.is_empty() {
        let is_parted = above.ends_with("\n\n");
        let blank = if is_parted { "" } else { "\n" };
        table.decor_mut().set_prefix(above + blank);
        document.set_trailing(RawString::default());
    }
    document.insert(TABLE, Item::Table(table));
}

/// The `text` without these keys of the pool and what is written about them.
fn without_keys(text: String, keys: &[&str]) -> Option<String> {
    let cuts = {
        let document = Document::parse(text.as_str()).ok()?;
        let pool = document.as_table().get(TABLE)?;
        let cuts = keys.iter().map(|key| Cut::of_key(&text, pool, key));
        cuts.collect::<Option<Vec<_>>>()?
    };
    without(text, cuts)
}
