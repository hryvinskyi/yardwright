//! A part of an output, as much as a person is given at once: it begins with a whole line and ends with
//! a whole character.

use std::io::{self, Read as _, Seek as _, SeekFrom};

use yw_run::output::{OutputPart, OutputPlace, WantedOutput};

use super::Outputs;

impl Outputs {
    /// The part `wanted`; `None` when the list names no such output or its file is gone.
    ///
    /// # Errors
    /// The list or the file cannot be read.
    pub fn part(&self, wanted: WantedOutput) -> io::Result<Option<OutputPart>> {
        let Some((mut file, has_ended)) = self.found(wanted.number)? else {
            return Ok(None);
        };
        let size = file.metadata()?.len();
        let most = u64::try_from(OutputPart::MAX_BYTES).unwrap_or(u64::MAX);
        let (from, to) = match wanted.place {
            OutputPlace::End => (size.saturating_sub(most), size),
            OutputPlace::Before(place) => {
                let to = place.min(size);
                (to.saturating_sub(most), to)
            }
            OutputPlace::After(place) => {
                let from = place.min(size);
                (from, from.saturating_add(most).min(size))
            }
        };
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.take(to - from).read_to_end(&mut bytes)?;
        let begins = match wanted.place {
            OutputPlace::End | OutputPlace::Before(_) if from > 0 => first_whole_line(&bytes),
            OutputPlace::End | OutputPlace::Before(_) | OutputPlace::After(_) => 0,
        };
        let ends = match wanted.place {
            // It ends where another part begins.
            OutputPlace::Before(_) => bytes.len(),
            OutputPlace::End | OutputPlace::After(_) if has_ended && to == size => bytes.len(),
            OutputPlace::End | OutputPlace::After(_) => bytes.len() - unfinished(&bytes),
        };
        let from = from + u64::try_from(begins).map_err(io::Error::other)?;
        let whole = bytes.get(begins..ends).unwrap_or_default();
        OutputPart::of(wanted.number, from, whole)
            .map(Some)
            .map_err(io::Error::other)
    }
}

/// Where the first whole line of `bytes` begins; the first whole character when there is no other
/// line.
fn first_whole_line(bytes: &[u8]) -> usize {
    match bytes.iter().position(|byte| *byte == b'\n') {
        Some(end) if end + 1 < bytes.len() => end + 1,
        Some(_) | None => bytes
            .iter()
            .take(3)
            .take_while(|byte| (0x80..=0xbf).contains(*byte))
            .count(),
    }
}

/// How many bytes at the end begin a character whose rest is still to come.
fn unfinished(bytes: &[u8]) -> usize {
    let last = bytes
        .utf8_chunks()
        .last()
        .map_or(&[][..], |last| last.invalid());
    match str::from_utf8(last) {
        Err(error) if error.error_len().is_none() => last.len(),
        Ok(_) | Err(_) => 0,
    }
}
