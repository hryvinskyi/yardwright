//! The digests the model's files must have, read from the list the image build and CI check the
//! files against, so the three places can never disagree.

use crate::error::DigestError;
use crate::files::{CONFIG_FILE, ModelFile, TOKENIZER_FILE, WEIGHTS_FILE};

/// The model's three files with the digests `text` gives them, in the order they are checked.
/// Blank lines are skipped, and lines naming other files are left alone.
///
/// # Errors
/// [`DigestError::Malformed`] for a line that is not a lowercase hexadecimal SHA-256 followed by
/// a file name; [`DigestError::Missing`] for one of the three files no line names.
pub(crate) fn expected_files(text: &str) -> Result<[ModelFile<'_>; 3], DigestError> {
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let malformed = DigestError::Malformed { line: index + 1 };
        let (digest, name) = line
            .trim()
            .split_once(char::is_whitespace)
            .ok_or(malformed)?;
        let name = name.trim_start();
        let name = name.strip_prefix('*').unwrap_or(name);
        let hexadecimal = digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if !hexadecimal || name.is_empty() {
            return Err(malformed);
        }
        lines.push((name, digest));
    }
    let digest_of = |file: &'static str| {
        lines
            .iter()
            .find(|(name, _)| *name == file)
            .map(|(_, digest)| ModelFile {
                name: file,
                sha256: digest,
            })
            .ok_or(DigestError::Missing(file))
    };
    Ok([
        digest_of(CONFIG_FILE)?,
        digest_of(TOKENIZER_FILE)?,
        digest_of(WEIGHTS_FILE)?,
    ])
}
