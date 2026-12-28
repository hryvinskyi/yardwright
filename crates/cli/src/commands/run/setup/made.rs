//! The changes that were made here for the browser. One that is asked for twice, since its answer was
//! lost, is made once, and a page learns from this whether its own was made: the file of the settings
//! does not say what a profile was made of.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use yw_domain::item::SendingKey;

/// The file with the key of each change on a line of its own. It lies beside the settings.
const FILE: &str = "run.toml.changes";

/// How many are kept. The server gives a machine no more asks of one member at a time.
const MOST: usize = 16;

/// The last of them, the newest at the end.
pub(super) struct Made {
    path: PathBuf,
    keys: Vec<SendingKey>,
}

impl Made {
    /// Those of the file `settings`.
    pub(super) fn beside(settings: &Path) -> Self {
        let path = settings.with_file_name(FILE);
        // A file that cannot be read is not replaced either, and nothing is changed without it.
        let text = fs::read_to_string(&path).unwrap_or_else(|error| {
            if error.kind() != io::ErrorKind::NotFound {
                tracing::debug!(%error, "the changes made from the browser could not be read");
            }
            String::new()
        });
        let keys = text.lines().filter_map(|key| SendingKey::parse(key).ok());
        Self {
            keys: keys.collect(),
            path,
        }
    }

    /// The same with the change `key` made after them.
    pub(super) fn and(&self, key: &SendingKey) -> Self {
        let kept = self.keys.len().saturating_sub(MOST - 1);
        let keys = self.keys.iter().skip(kept).chain([key]);
        Self {
            keys: keys.cloned().collect(),
            path: self.path.clone(),
        }
    }

    pub(super) fn has(&self, key: &SendingKey) -> bool {
        self.keys.contains(key)
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// What the file says of them.
    pub(super) fn text(&self) -> String {
        self.keys.iter().map(|key| format!("{key}\n")).collect()
    }

    pub(super) fn into_keys(self) -> Vec<SendingKey> {
        self.keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_of_many_changes_gives_way_to_the_newest() {
        let key = |number: usize| SendingKey::parse(&format!("k-{number}")).unwrap();
        let none = Made::beside(Path::new("/nowhere/run.toml"));
        let made = (0..=MOST).fold(none, |made, number| made.and(&key(number)));
        assert_eq!(made.into_keys(), (1..=MOST).map(key).collect::<Vec<_>>());
    }
}
