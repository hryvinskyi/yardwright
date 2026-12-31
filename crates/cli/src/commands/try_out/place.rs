//! The repository a try is made in: the settings file at its top, and the line by which git does not list
//! that file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use yw_client::checkout::FILE_NAME;
use yw_client::git_dirs::GitDirs;

/// A work tree of a git repository.
pub struct Place {
    dirs: GitDirs,
}

impl Place {
    /// The work tree at or above `dir`; none outside a git repository.
    pub fn around(dir: &Path) -> Option<Self> {
        GitDirs::around(dir).map(|dirs| Self { dirs })
    }

    /// Its top.
    pub fn root(&self) -> &Path {
        self.dirs.work_tree()
    }

    /// The settings file at the top.
    pub fn settings_file(&self) -> PathBuf {
        self.root().join(FILE_NAME)
    }

    /// The settings file's text; none when there is no file.
    ///
    /// # Errors
    /// When it is there and cannot be read.
    pub fn settings(&self) -> io::Result<Option<String>> {
        found(fs::read_to_string(self.settings_file()))
    }

    /// Writes the settings file, never over one that is there.
    ///
    /// # Errors
    /// When it is there already or cannot be written.
    pub fn write_settings(&self, text: &str) -> io::Result<()> {
        let path = self.settings_file();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(text.as_bytes()).inspect_err(|_| {
            // Half a file would govern the checkout and stand in the way of the next try.
            if let Err(error) = fs::remove_file(&path) {
                tracing::debug!(%error, "a file that was not written whole is left");
            }
        })
    }

    /// Whether the repository's own list of ignored files names the settings file.
    ///
    /// # Errors
    /// When the list is there and cannot be read.
    pub fn is_hidden(&self) -> io::Result<bool> {
        let list = found(fs::read(self.ignored_list()))?.unwrap_or_default();
        Ok(list.split(|&byte| byte == b'\n').any(names_settings))
    }

    /// Adds the settings file to that list. The list is of this clone alone and is never committed.
    ///
    /// # Errors
    /// When the list cannot be written.
    pub fn hide(&self) -> io::Result<()> {
        let path = self.ignored_list();
        let before = found(fs::read(&path))?.unwrap_or_default();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let line_end = if before.is_empty() || before.ends_with(b"\n") {
            ""
        } else {
            "\n"
        };
        let mut list = OpenOptions::new().append(true).create(true).open(&path)?;
        list.write_all(format!("{line_end}{}\n", pattern()).as_bytes())
    }

    /// Takes the last line that names the settings file out of that list.
    ///
    /// # Errors
    /// When the list cannot be read or written.
    pub fn unhide(&self) -> io::Result<()> {
        let path = self.ignored_list();
        let Some(list) = found(fs::read(&path))? else {
            return Ok(());
        };
        let mut lines: Vec<&[u8]> = list.split_inclusive(|&byte| byte == b'\n').collect();
        let Some(at) = lines.iter().rposition(|line| names_settings(line)) else {
            return Ok(());
        };
        lines.remove(at);
        fs::write(path, lines.concat())
    }

    fn ignored_list(&self) -> PathBuf {
        self.dirs.common_dir().join("info").join("exclude")
    }
}

/// The settings file at the top of a work tree, as a pattern of git.
fn pattern() -> String {
    format!("/{FILE_NAME}")
}

fn names_settings(line: &[u8]) -> bool {
    line.trim_ascii() == pattern().as_bytes()
}

/// What was read, none where there is no file.
fn found<T>(read: io::Result<T>) -> io::Result<Option<T>> {
    match read {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(ignored: &[u8]) -> (tempfile::TempDir, Place) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git/info")).unwrap();
        fs::write(dir.path().join(".git/info/exclude"), ignored).unwrap();
        let place = Place::around(dir.path()).unwrap();
        (dir, place)
    }

    #[test]
    fn the_line_joins_the_ignored_files_of_the_person_and_leaves_them_as_they_were() {
        // The third list holds a byte that is no UTF-8.
        for before in [&b""[..], b"*.log\n/build\n", b"\xffnotes\n"] {
            let (_dir, place) = place(before);
            assert!(!place.is_hidden().unwrap());
            place.hide().unwrap();
            assert!(place.is_hidden().unwrap());
            place.unhide().unwrap();
            assert_eq!(fs::read(place.ignored_list()).unwrap(), before);
        }
    }

    #[test]
    fn a_last_line_that_does_not_end_stays_a_line_of_its_own() {
        let (_dir, place) = place(b"*.log");
        place.hide().unwrap();
        let list = fs::read_to_string(place.ignored_list()).unwrap();
        assert_eq!(list, "*.log\n/.yw.toml\n");
    }

    #[test]
    fn a_settings_file_that_is_there_is_never_written_over() {
        let (_dir, place) = place(b"");
        fs::write(place.settings_file(), "mine").unwrap();
        assert!(place.write_settings("other").is_err());
        assert_eq!(place.settings().unwrap().unwrap(), "mine");
    }
}
