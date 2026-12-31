//! The changes that were made here for the browser. One that is asked for twice, since its answer was
//! lost, is made once, and a page learns from this whether its own was made: the file of the settings
//! does not say what a profile was made of.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use yw_domain::item::SendingKey;

/// What the name of the settings file is followed by in that of the file with the key of each change on a
/// line of its own, which lies beside it.
const ENDS: &str = ".changes";

/// How many are kept. The server gives a machine no more asks of one member at a time.
const MOST: usize = 16;

/// The longest file with so many keys, in bytes: each has 64 at most, and ends its line.
const MOST_BYTES: u64 = 65 * MOST as u64;

/// The last of them, the newest at the end.
pub(super) struct Made {
    path: PathBuf,
    keys: Vec<SendingKey>,
}

impl Made {
    /// Those of the file `settings`; none where their own file cannot be read, or is not what yw writes.
    pub(super) fn beside(settings: &Path) -> Self {
        let mut name = settings.file_name().unwrap_or_default().to_owned();
        name.push(ENDS);
        let path = settings.with_file_name(name);
        let text = read(&path).unwrap_or_else(|error| {
            tracing::debug!(%error, "the changes made from the browser could not be read");
            String::new()
        });
        let keys = text.lines().filter_map(|key| SendingKey::parse(key).ok());
        let mut keys: Vec<_> = keys.collect();
        keys.drain(..keys.len().saturating_sub(MOST));
        Self { path, keys }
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

/// The text of the file at `path`; an empty one when nothing is there.
fn read(path: &Path) -> io::Result<String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        // The browser is told what it holds, and that is nothing of another file.
        Ok(about) if !about.is_file() => Err(io::Error::other("it is a link or no file")),
        Ok(about) if about.len() > MOST_BYTES => Err(io::Error::other("it is too long")),
        Ok(_) | Err(_) => fs::read_to_string(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file beside `run.toml`.
    const FILE: &str = "run.toml.changes";

    #[test]
    fn the_oldest_of_many_changes_gives_way_to_the_newest() {
        let key = |number: usize| SendingKey::parse(&format!("k-{number}")).unwrap();
        let none = Made::beside(Path::new("/nowhere/run.toml"));
        let made = (0..=MOST).fold(none, |made, number| made.and(&key(number)));
        assert_eq!(made.into_keys(), (1..=MOST).map(key).collect::<Vec<_>>());
    }

    #[test]
    fn a_page_is_told_the_newest_of_a_file_with_more_changes() {
        let dir = tempfile::tempdir().unwrap();
        let written: Vec<_> = (0..=MOST).map(|number| format!("k-{number}")).collect();
        fs::write(dir.path().join(FILE), written.join("\n")).unwrap();
        let made = Made::beside(&dir.path().join("run.toml"));
        let told: Vec<_> = made.into_keys().iter().map(ToString::to_string).collect();
        assert_eq!(told, written[1..]);
    }

    #[test]
    fn each_settings_file_has_its_own_changes() {
        let dir = tempfile::tempdir().unwrap();
        let [runs, pool] = ["run.toml", "worktrees.toml"].map(|name| dir.path().join(name));
        let key = SendingKey::parse("k-1").unwrap();
        let made = Made::beside(&runs).and(&key);
        fs::write(made.path(), made.text()).unwrap();
        assert!(Made::beside(&runs).has(&key));
        assert!(!Made::beside(&pool).has(&key));
    }

    #[cfg(unix)]
    #[test]
    fn a_page_is_told_nothing_of_a_file_that_yw_does_not_write() {
        let dir = tempfile::tempdir().unwrap();
        let [settings, other] = ["run.toml", "other"].map(|name| dir.path().join(name));
        fs::write(&other, "a-word\n").unwrap();
        let keys = || Made::beside(&settings).into_keys();
        fs::copy(&other, dir.path().join(FILE)).unwrap();
        assert_eq!(keys(), [SendingKey::parse("a-word").unwrap()]);
        fs::write(dir.path().join(FILE), "a-word\n".repeat(200)).unwrap();
        assert_eq!(keys(), []);
        fs::remove_file(dir.path().join(FILE)).unwrap();
        std::os::unix::fs::symlink(&other, dir.path().join(FILE)).unwrap();
        assert_eq!(keys(), []);
    }
}
