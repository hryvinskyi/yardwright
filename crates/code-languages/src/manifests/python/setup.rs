//! What a `setup.cfg` says of a package.

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;

use super::pyproject::Declared;
use super::requirements::named;
use crate::manifests::text::ManifestText;

/// The beginnings of a value that stands in another file or in the code.
const ELSEWHERE: [&str; 2] = ["file:", "attr:"];

/// What a `setup.cfg` says of a package. One that only configures tools says nothing.
pub(super) struct Setup {
    pub(super) name: Option<String>,
    pub(super) dependencies: Vec<Declared>,
    /// The requirements that it leaves to another file.
    pub(super) gaps: Vec<Gap>,
}

/// A value of a section.
struct Value<'t> {
    section: &'t str,
    key: &'t str,
    /// The text behind the key and the lines that hang below it, each with where it starts.
    /// Comments and empty lines are left out.
    lines: Vec<(usize, &'t str)>,
    /// Whether lines hang below it.
    hangs: bool,
}

impl Setup {
    pub(super) fn read(path: &RelativePath, bytes: &[u8]) -> Result<Self, Gap> {
        let text = ManifestText::read(path, bytes)?;
        let mut own = Self {
            name: None,
            dependencies: Vec::new(),
            gaps: Vec::new(),
        };
        for value in values(text.all()) {
            // The older spelling of these names has a dash.
            let section = value.section.replace('-', "_");
            let key = value.key.replace('-', "_");
            match (section.as_str(), key.as_str()) {
                ("metadata", "name") => own.name = own.name.or_else(|| value.name()),
                ("options", "install_requires") | ("options.extras_require", _) => {
                    own.take_in(&value, &text);
                }
                _ => {}
            }
        }
        Ok(own)
    }

    /// Takes in the requirements that a value lists.
    fn take_in(&mut self, value: &Value<'_>, text: &ManifestText<'_>) {
        if let Some((at, first)) = value.lines.first()
            && ELSEWHERE.iter().any(|begins| first.starts_with(begins))
        {
            let gap = text.gap(GapReason::NotStated, Some(*at..at + first.len()), first);
            self.gaps.push(gap);
            return;
        }
        for (at, written) in value.listed() {
            // A comment may stand behind a requirement.
            let own = written.split(" #").next().unwrap_or_default();
            if let Some((name, requirement)) = named(own) {
                self.dependencies.push(Declared {
                    name: name.to_owned(),
                    requirement,
                    path: None,
                    development: false,
                    site: text.site(at..at + own.len()),
                    manifest: text.path().clone(),
                });
            }
        }
    }
}

impl<'t> Value<'t> {
    /// The name that it is; none when it is taken from the code when the package is built.
    fn name(&self) -> Option<String> {
        let (_, name) = self.lines.first()?;
        (!name.contains(':')).then(|| (*name).to_owned())
    }

    /// The entries of a list, each with where it starts: one on each line, or parted by `;` when
    /// they all stand behind the key.
    fn listed(&self) -> Vec<(usize, &'t str)> {
        if self.hangs {
            return self.lines.clone();
        }
        let mut found = Vec::new();
        for (start, line) in &self.lines {
            let mut at = *start;
            for part in line.split(';') {
                found.push(trimmed(at, part));
                at += part.len() + 1;
            }
        }
        found
    }
}

/// The values of a text that parts them into sections.
fn values(text: &str) -> Vec<Value<'_>> {
    let mut found: Vec<Value<'_>> = Vec::new();
    let mut section = "";
    let mut is_open = false;
    let mut next = 0;
    for line in text.split_inclusive('\n') {
        let start = next;
        next += line.len();
        let (at, own) = trimmed(start, line);
        if own.is_empty() || own.starts_with(['#', ';']) {
            continue;
        }
        if at > start && is_open {
            if let Some(value) = found.last_mut() {
                value.lines.push((at, own));
                value.hangs = true;
            }
        } else if let Some(named) = own.strip_prefix('[') {
            section = named.split(']').next().unwrap_or_default();
            is_open = false;
        } else if let Some((key, value)) = own.split_once(['=', ':']) {
            let first = trimmed(at + key.len() + 1, value);
            found.push(Value {
                section,
                key: key.trim_end(),
                lines: Some(first)
                    .filter(|(_, own)| !own.is_empty())
                    .into_iter()
                    .collect(),
                hangs: false,
            });
            is_open = true;
        }
    }
    found
}

/// A text without the space around it, with where it starts then.
fn trimmed(at: usize, text: &str) -> (usize, &str) {
    let own = text.trim_start();
    (at + text.len() - own.len(), own.trim_end())
}
