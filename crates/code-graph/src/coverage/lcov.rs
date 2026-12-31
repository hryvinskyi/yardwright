//! The LCOV format, read line by line.

use std::io::{BufRead, Read};

use sha2::{Digest as _, Sha256};
use yw_code_model::digest::Digest;

use crate::error::Result;
use crate::mismatch::Mismatch;

/// The largest report that is read, in bytes.
pub(super) const MOST_BYTES: u64 = 64 * 1024 * 1024;

/// The longest line of a report, in bytes. It holds a name or a path.
const MOST_LINE_BYTES: u64 = 16 * 1024;

/// What a report says of one file in one test.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Section {
    /// The test; none when the report does not name it.
    pub(super) test: Option<String>,
    /// The file as the report names it.
    pub(super) path: String,
    /// The functions, each with the line that it begins at.
    pub(super) functions: Vec<(u32, String)>,
    /// How often functions ran, by their names.
    pub(super) calls: Vec<(String, u64)>,
    /// How often lines ran.
    pub(super) lines: Vec<(u32, u64)>,
}

/// Reads the sections of a report one after the other, so that it is never whole in memory.
pub(super) struct Sections<R> {
    input: R,
    digester: Sha256,
    line: u64,
    /// The test that the sections from here on are of.
    test: Option<String>,
}

impl<R: BufRead> Sections<R> {
    pub(super) fn new(input: R) -> Self {
        Self {
            input,
            digester: Sha256::new(),
            line: 0,
            test: None,
        }
    }

    /// The next section; none at the end.
    pub(super) fn next(&mut self) -> Result<Option<Section>> {
        let mut open: Option<Section> = None;
        while let Some(line) = self.next_line()? {
            let wrong = || Mismatch::Line(self.line);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "end_of_record" {
                return Ok(Some(open.ok_or_else(wrong)?));
            }
            let (key, value) = line.split_once(':').ok_or_else(wrong)?;
            match key {
                "TN" if open.is_none() => {
                    self.test = Some(value.to_owned()).filter(|name| !name.is_empty());
                }
                "SF" if open.is_none() && !value.is_empty() => {
                    open = Some(Section {
                        test: self.test.clone(),
                        path: value.to_owned(),
                        ..Section::default()
                    });
                }
                "TN" | "SF" => return Err(wrong().into()),
                "FN" | "FNDA" | "DA" => {
                    let section = open.as_mut().ok_or_else(wrong)?;
                    section.add(key, value).ok_or_else(wrong)?;
                }
                // Branches, sums and what later versions of the format add.
                _ => {}
            }
        }
        if open.is_some() {
            return Err(Mismatch::Cut.into());
        }
        Ok(None)
    }

    /// The digest of everything that was read.
    pub(super) fn digest(self) -> Digest {
        Digest::from_bytes(self.digester.finalize().into())
    }

    fn next_line(&mut self) -> Result<Option<String>> {
        let mut bytes = Vec::new();
        let mut limited = self.input.by_ref().take(MOST_LINE_BYTES);
        if limited.read_until(b'\n', &mut bytes)? == 0 {
            return Ok(None);
        }
        self.line += 1;
        self.digester.update(&bytes);
        let is_whole = bytes.ends_with(b"\n") || limited.limit() > 0;
        let line = String::from_utf8(bytes).ok().filter(|_| is_whole);
        let line = line.ok_or(Mismatch::Line(self.line))?;
        Ok(Some(line.trim_end_matches(['\n', '\r']).to_owned()))
    }
}

impl Section {
    /// Takes in a line of numbers. None when they are not numbers.
    fn add(&mut self, key: &str, value: &str) -> Option<()> {
        let (first, rest) = value.split_once(',')?;
        match key {
            // `line,name` or `first line,last line,name`.
            "FN" => {
                let name = match rest.split_once(',') {
                    Some((last, name)) if last.parse::<u32>().is_ok() => name,
                    _ => rest,
                };
                self.functions.push((line(first)?, name.to_owned()));
            }
            "FNDA" => self.calls.push((rest.to_owned(), times(first)?)),
            // `line,times`, and a sum of the text in some reports.
            _ => {
                let count = rest.split_once(',').map_or(rest, |(count, _)| count);
                self.lines.push((line(first)?, times(count)?));
            }
        }
        Some(())
    }
}

fn line(text: &str) -> Option<u32> {
    text.parse().ok().filter(|line| *line > 0)
}

/// How often something ran. Programs that lose count while threads run write a number below zero.
fn times(text: &str) -> Option<u64> {
    let count: i64 = text.parse().ok()?;
    Some(u64::try_from(count).unwrap_or(0))
}
