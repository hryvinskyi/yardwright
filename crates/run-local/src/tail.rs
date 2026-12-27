//! Reading what a program prints while it still works.

use std::fs::File;
use std::io::{self, Read as _};
use std::path::Path;

/// How much is read at once.
const CHUNK: usize = 64 * 1024;

/// The longest line handed over. A longer one is passed by: nobody can use a part of it.
const MAX_LINE: usize = 4 * 1024 * 1024;

/// Follows a file a program writes to, and hands over each line once it is whole.
pub(crate) struct Tail {
    file: File,
    /// The beginning of the line that has not ended yet.
    begun: Vec<u8>,
    /// Whether that line is too long to be handed over.
    passed_by: bool,
}

impl Tail {
    /// Follows the file at `path` from its beginning.
    ///
    /// # Errors
    /// The file cannot be opened.
    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        Ok(Self {
            file: File::open(path)?,
            begun: Vec::new(),
            passed_by: false,
        })
    }

    /// Hands `take` every line that ended since the last time.
    ///
    /// # Errors
    /// The file cannot be read.
    pub(crate) fn lines(&mut self, take: &mut dyn FnMut(&str)) -> io::Result<()> {
        let mut chunk = vec![0; CHUNK];
        loop {
            let read = self.file.read(&mut chunk)?;
            if read == 0 {
                return Ok(());
            }
            let mut parts = chunk[..read].split(|byte| *byte == b'\n').peekable();
            while let Some(part) = parts.next() {
                self.go_on_with(part);
                if parts.peek().is_some() {
                    self.end_line(take);
                }
            }
        }
    }

    /// Hands `take` what is left once the program has ended, its last line included when no newline
    /// closes it.
    ///
    /// # Errors
    /// The file cannot be read.
    pub(crate) fn finish(mut self, take: &mut dyn FnMut(&str)) -> io::Result<()> {
        self.lines(take)?;
        self.end_line(take);
        Ok(())
    }

    fn go_on_with(&mut self, part: &[u8]) {
        self.passed_by |= self.begun.len() + part.len() > MAX_LINE;
        if self.passed_by {
            self.begun.clear();
        } else {
            self.begun.extend_from_slice(part);
        }
    }

    fn end_line(&mut self, take: &mut dyn FnMut(&str)) {
        let line = std::mem::take(&mut self.begun);
        if !std::mem::take(&mut self.passed_by) && !line.is_empty() {
            take(&String::from_utf8_lossy(&line));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn a_line_is_handed_over_once_it_is_whole_and_the_last_one_at_the_end() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let mut tail = Tail::of(file.path()).unwrap();
        let mut heard = Vec::new();
        file.write_all(b"first\nsec").unwrap();
        tail.lines(&mut |line| heard.push(line.to_owned())).unwrap();
        assert_eq!(heard, ["first"]);

        file.write_all("ond щ\n\nthird".as_bytes()).unwrap();
        tail.lines(&mut |line| heard.push(line.to_owned())).unwrap();
        assert_eq!(heard, ["first", "second щ"]);

        tail.finish(&mut |line| heard.push(line.to_owned()))
            .unwrap();
        assert_eq!(heard, ["first", "second щ", "third"]);
    }

    #[test]
    fn a_line_too_long_to_use_is_passed_by_and_the_next_one_is_not() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&vec![b'a'; MAX_LINE + 1]).unwrap();
        file.write_all(b"\nnext\n").unwrap();
        let mut heard = Vec::new();
        Tail::of(file.path())
            .unwrap()
            .finish(&mut |line| heard.push(line.len()))
            .unwrap();
        assert_eq!(heard, [4]);
    }
}
