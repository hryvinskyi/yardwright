//! Requirements as a line writes them, and the other files that are made of lines.

use std::ops::Range;

use yw_code_model::gaps::Gap;
use yw_code_model::names::RelativePath;

use super::pyproject::Declared;
use crate::manifests::text::ManifestText;

/// Whether a file of this name is one that lists requirements.
pub(super) fn is_requirements(file_name: &str) -> bool {
    file_name.starts_with("requirements") && file_name.ends_with(".txt")
}

/// The name of a requirement and what it admits; none when the text does not start with a name.
pub(super) fn named(written: &str) -> Option<(&str, Option<String>)> {
    let written = written.trim();
    let is_of_name = |letter: char| letter.is_ascii_alphanumeric() || "-_.".contains(letter);
    let end = written
        .find(|letter| !is_of_name(letter))
        .unwrap_or(written.len());
    let (name, rest) = written.split_at_checked(end)?;
    if !name.starts_with(|letter: char| letter.is_ascii_alphanumeric()) {
        return None;
    }
    let mut rest = rest.trim_start();
    // The extras that are asked for say nothing of the versions.
    if rest.starts_with('[') {
        rest = rest.split_once(']')?.1.trim_start();
    }
    if !(rest.is_empty() || rest.starts_with(['<', '>', '=', '!', '~', '(', '@', ';'])) {
        return None;
    }
    let admitted = rest.split_once(';').map_or(rest, |(admitted, _)| admitted);
    let admitted = admitted
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')');
    let admitted = admitted.trim();
    Some((name, (!admitted.is_empty()).then(|| admitted.to_owned())))
}

/// The lines of a file with those that end in `\` put to the next one, each with where it starts.
fn lines(text: &str) -> Vec<(String, Range<usize>)> {
    let mut found: Vec<(String, Range<usize>)> = Vec::new();
    let mut held: Option<(String, Range<usize>)> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let end = at + line.trim_end_matches(['\r', '\n']).len();
        let (mut whole, span) = held.take().unwrap_or_else(|| (String::new(), at..end));
        match line.trim_end().strip_suffix('\\') {
            Some(part) => {
                whole.push_str(part);
                held = Some((whole, span.start..end));
            }
            None => {
                whole.push_str(line.trim_end());
                found.push((whole, span.start..end));
            }
        }
        at += line.len();
    }
    found.extend(held);
    found
}

/// What a file of requirements names. A line that is an option, a path or an address names no
/// distribution.
pub(super) fn read(path: &RelativePath, bytes: &[u8]) -> Result<Vec<Declared>, Gap> {
    let text = ManifestText::read(path, bytes)?;
    let development = ["dev", "test"]
        .iter()
        .any(|word| path.file_name().contains(word));
    let mut found = Vec::new();
    for (line, span) in lines(text.all()) {
        let line = line.split(" #").next().unwrap_or_default();
        let line = line.split(" --").next().unwrap_or_default();
        if let Some((name, requirement)) = named(line) {
            found.push(Declared {
                name: name.to_owned(),
                requirement,
                path: None,
                development,
                site: text.site(span),
                manifest: path.clone(),
            });
        }
    }
    Ok(found)
}

/// The name that the `[metadata]` section of a `setup.cfg` gives.
pub(super) fn setup_name(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut section = "";
    for line in text.lines() {
        if let Some(named) = line.strip_prefix('[') {
            section = named.split(']').next().unwrap_or_default();
        } else if section == "metadata"
            && let Some((key, value)) = line.split_once(['=', ':'])
            && key.trim_end() == "name"
        {
            let value = value.trim();
            // What is taken from the code when the package is built is not written here.
            let is_written = !value.is_empty() && !value.contains(':');
            return is_written.then(|| value.to_owned());
        }
    }
    None
}
