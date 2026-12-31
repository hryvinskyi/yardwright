//! A checkout's pool of worktrees as this machine keeps it: the settings that declare the pool, and
//! the mark of each worktree of it that was prepared.
//!
//! Both live in the repository's git directories, never in a work tree. The settings are the
//! `[worktrees]` table of `yw/worktrees.toml` in the repository's common directory (`.git/` of an
//! ordinary clone): where the worktrees live, how many there are and which commands of the project
//! prepare, reset and stop one. Those commands run on the machine of whoever reads the file, so the
//! file is one no branch can carry — git never tracks, pulls or checks out what lies in its own
//! directory — and a command in it is only ever the member's own. A worktree of the pool is marked
//! prepared by `yw/pool-worktree.toml` in its own git directory (`.git/worktrees/<id>/`), whose
//! `[pool_worktree]` table names the checkout that lends it and its name, so nothing yw writes
//! about a worktree lies in its tree.
//!
//! In either git directory, the `yw` directory is the one in use when it exists; otherwise a `dibs`
//! directory there, the program's older name for it, is read and written in its place; otherwise
//! `yw` is created when something is written ([`own_dir`]).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::Duration;

use yw_domain::worktree::settings::rules;
use yw_domain::worktree::{PoolId, PoolIdError, WorktreeName};

use crate::checkout::{CheckoutError, lexical};
use crate::git_dirs::GitDirs;
use crate::paths::{own_dir, plain, resolved};

mod file;
mod marker;
mod place;

pub use file::{PoolChangeRefused, PoolEdit, PoolFile};
pub use marker::{MARKER_FILE, PoolWorktree, marker_file, read_marker, write_marker};

/// Where a repository's pool settings live, from its common directory, as the program names the
/// file when it has none to point at.
pub const SETTINGS_FILE: &str = "yw/worktrees.toml";

/// The name of the settings file, in the program's directory of the common directory.
const SETTINGS_NAME: &str = "worktrees.toml";

/// The pool of worktrees a checkout lends: `<prefix>1` to `<prefix><count>` under `root`, and the
/// project's commands that prepare a missing one, reset a reused one and stop the environment of
/// one left idle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeSettings {
    /// The directory the worktrees live in, absolute and in its ordinary spelling
    /// ([`plain`]): by default beside the checkout, `<checkout>-worktrees`.
    pub root: PathBuf,
    /// How many worktrees there are, 1 to [`WorktreeSettings::MAX_COUNT`].
    pub count: u8,
    /// What each worktree's name starts with; `worktree` by default.
    pub prefix: String,
    /// What a worktree is reset to; `origin/main` by default.
    pub base: String,
    /// The command that makes a worktree missing on disk ready to work in.
    pub prepare: String,
    /// The command that brings a reused worktree back to the base.
    pub reset: String,
    /// The command that stops the environment of a worktree left free, when the project has one.
    pub idle: Option<String>,
    /// How long a worktree stays free before its environment is stopped; 30 minutes by default.
    pub idle_after: Duration,
}

impl WorktreeSettings {
    /// The most worktrees one pool has.
    pub const MAX_COUNT: u8 = rules::MAX_COUNT;

    /// The names of the worktrees, in order: `<prefix>1` to `<prefix><count>`.
    pub fn names(&self) -> Vec<WorktreeName> {
        rules::names(&self.prefix, self.count).unwrap_or_default()
    }

    /// The directory of the worktree `name`.
    pub fn path_of(&self, name: &WorktreeName) -> PathBuf {
        self.root.join(name.as_str())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    worktrees: Option<WorktreesTable>,
}

/// The table as it is written; `None` for a key that is not there.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WorktreesTable {
    root: Option<String>,
    count: Option<i64>,
    prefix: Option<String>,
    base: Option<String>,
    prepare: Option<String>,
    reset: Option<String>,
    idle: Option<String>,
    idle_after: Option<String>,
}

/// The file of the pool settings of the repository `dirs` is a work tree of, in its ordinary
/// spelling, in the program's directory in use of its common directory.
pub fn settings_file(dirs: &GitDirs) -> PathBuf {
    own_dir(&plain(dirs.common_dir())).join(SETTINGS_NAME)
}

/// The pool settings of the repository `dirs` is a work tree of, for the checkout whose main work
/// tree is `checkout`; `None` when the file does not exist or holds no `[worktrees]` table.
///
/// # Errors
/// [`CheckoutError`] naming the file when it cannot be read or is not valid.
pub fn read_settings(
    dirs: &GitDirs,
    checkout: &Path,
) -> Result<Option<WorktreeSettings>, CheckoutError> {
    let path = settings_file(dirs);
    let text = text_of(&path)?;
    text.map_or(Ok(None), |text| parse_settings(&path, &text, checkout))
}

/// The text of the settings file at `path`; `None` when there is no such file.
fn text_of(path: &Path) -> Result<Option<String>, CheckoutError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(CheckoutError::Unreadable {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Parses the pool settings at `path`, of the checkout whose main work tree is `checkout`: a
/// relative `root` and the default one are taken from the checkout.
///
/// # Errors
/// [`CheckoutError::Invalid`] naming the file and the first rule broken.
pub fn parse_settings(
    path: &Path,
    text: &str,
    checkout: &Path,
) -> Result<Option<WorktreeSettings>, CheckoutError> {
    table_of(path, text)?
        .map(|table| worktree_settings(checkout, table))
        .transpose()
        .map_err(|reason| invalid(path, reason))
}

/// The `[worktrees]` table of the `text` at `path`, when there is one.
fn table_of(path: &Path, text: &str) -> Result<Option<WorktreesTable>, CheckoutError> {
    toml::from_str(text)
        .map(|file: SettingsFile| file.worktrees)
        .map_err(|error| invalid(path, error.message().to_owned()))
}

fn invalid(path: &Path, reason: String) -> CheckoutError {
    CheckoutError::Invalid {
        path: path.to_path_buf(),
        reason,
    }
}

/// The `[worktrees]` table, its defaults filled in for the checkout at `directory`.
fn worktree_settings(directory: &Path, table: WorktreesTable) -> Result<WorktreeSettings, String> {
    let count = table
        .count
        .ok_or("worktrees: count is required: how many worktrees the pool has")?;
    let count = rules::count(count)
        .map_err(|_| format!("worktrees: count is 1 to {}", WorktreeSettings::MAX_COUNT))?;
    let prefix = table.prefix.unwrap_or_else(|| rules::PREFIX.to_owned());
    if rules::names(&prefix, count).is_err() {
        return Err(format!(
            "worktrees: prefix '{prefix}' does not make worktree names: a name is 1 to 64 lowercase \
             letters, digits, '.', '_' or '-', starting with a letter or a digit"
        ));
    }
    if let Some(root) = &table.root {
        rules::root(root).map_err(|_| "worktrees: root is a directory")?;
    }
    let root = root_of(directory, table.root.as_deref())
        .ok_or("worktrees: the checkout has no directory name to put its pool beside; set root")?;
    if is_inside(directory, &root) {
        return Err(format!(
            "worktrees: root {} is the checkout or lies inside it; the worktrees live outside it",
            root.display()
        ));
    }
    let base = table.base.unwrap_or_else(|| rules::BASE.to_owned());
    if rules::base(&base).is_err() {
        return Err(format!(
            "worktrees: base '{base}' is no ref a worktree can be reset to"
        ));
    }
    let command = |name: &str, text: Option<String>| -> Result<Option<String>, String> {
        if let Some(text) = &text {
            rules::command(text)
                .map_err(|_| format!("worktrees: {name} is a command, not empty"))?;
        }
        Ok(text)
    };
    let prepare = command("prepare", table.prepare)?.ok_or(
        "worktrees: prepare is required: the command that makes a worktree ready to work in",
    )?;
    let reset = command("reset", table.reset)?.ok_or(
        "worktrees: reset is required: the command that brings a reused worktree back to the base",
    )?;
    let idle = command("idle", table.idle)?;
    let idle_after = match table.idle_after {
        Some(text) => rules::idle_after(&text)
            .map_err(|_| format!("worktrees: idle_after '{text}' is no duration like '30m'"))?,
        None => rules::IDLE_AFTER,
    };
    Ok(WorktreeSettings {
        root,
        count,
        prefix,
        base,
        prepare,
        reset,
        idle,
        idle_after,
    })
}

/// Where the worktrees of the checkout at `directory` live when its file says `root`, or none: a relative
/// one is taken from the checkout. `None` when the default is wanted and the checkout has no name.
fn root_of(directory: &Path, root: Option<&str>) -> Option<PathBuf> {
    let root = match root {
        Some(root) => lexical(&directory.join(root)),
        None => default_root(directory)?,
    };
    Some(plain(&root))
}

/// Whether `root` is the checkout at `directory` or lies inside it, as both are spelled.
fn is_inside(directory: &Path, root: &Path) -> bool {
    root.starts_with(plain(&lexical(directory)))
}

/// `<checkout>-worktrees`, beside the checkout.
fn default_root(directory: &Path) -> Option<PathBuf> {
    let directory = lexical(directory);
    let mut sibling = directory.file_name()?.to_os_string();
    sibling.push("-worktrees");
    Some(directory.with_file_name(sibling))
}

/// The id of the pool whose worktrees live in `root`: a digest of the directory as the file
/// system resolves it, as far as it exists, so every spelling of one directory — through a link,
/// with `..` — names one pool, and two checkouts of one project on one machine name two.
///
/// # Errors
/// None in practice: the digest is always written as a valid id.
pub fn pool_id(root: &Path) -> Result<PoolId, PoolIdError> {
    let resolved = resolved(&lexical(root));
    let digest = Sha256::digest(resolved.to_string_lossy().as_bytes());
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    PoolId::parse(&hex)
}

#[cfg(test)]
mod tests;
