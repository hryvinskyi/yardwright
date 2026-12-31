//! A failure as the one sentence that leaves the machine. The browser shows it, so it names no place
//! on the machine's disk, and says what the failure has to tell elsewhere where its own sentence
//! repeats a program or the settings.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use yw_client::git_dirs::GitDirs;

use crate::context::Context;
use crate::failure::Failure;

/// The directories a sentence may name whose own names can hold a space, which would otherwise look
/// like the end of the path.
pub(in crate::commands::run) fn places(ctx: &Context) -> Vec<PathBuf> {
    let checkout = GitDirs::around(&ctx.cwd).and_then(|dirs| dirs.main_work_tree());
    let mut places = vec![ctx.cwd.clone()];
    if let Some(checkout) = checkout {
        // The trees of its runs lie beside it.
        places.extend(checkout.parent().map(Path::to_owned));
        places.push(checkout);
    }
    if let Ok(locations) = ctx.locations() {
        places.push(locations.state_dir().to_owned());
    }
    places.extend(ctx.var("HOME").map(PathBuf::from));
    as_programs_name(places)
}

/// The `places`, and each as a program names it that follows the links on the way there. One that is gone counts
/// too: what a program said of it while it was there is still told.
pub(in crate::commands::run) fn as_programs_name(mut places: Vec<PathBuf>) -> Vec<PathBuf> {
    let followed = |place: &PathBuf| fs::canonicalize(place).ok();
    let followed: Vec<_> = places
        .iter()
        .map(|place| followed(place).unwrap_or_else(|| where_it_leads(place)))
        .collect();
    places.extend(followed);
    places
}

/// How many links are followed on the way to one place: some lead in a circle.
const MOST_LINKS: usize = 40;

/// Where the links on the way to `place` lead, though it is not there itself.
fn where_it_leads(place: &Path) -> PathBuf {
    let parts = |path: &Path| {
        let parts = path.components().rev();
        parts
            .map(|part| part.as_os_str().to_owned())
            .collect::<Vec<_>>()
    };
    let (mut found, mut ahead, mut links) = (PathBuf::new(), parts(place), 0);
    while let Some(part) = ahead.pop() {
        if part == ".." {
            found.pop();
        } else if part != "." {
            found.push(part);
            if links < MOST_LINKS
                && let Ok(to) = fs::read_link(&found)
            {
                links += 1;
                found.pop();
                ahead.extend(parts(&to));
            }
        }
    }
    found
}

/// Where whoever reads in the browser that something is kept from them finds it.
pub(in crate::commands::run) const SAID_THERE: &str =
    "The terminal of yw run listen on that machine says why.";

/// Why an order was not carried out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::commands::run) struct Refusal {
    /// The sentence the server is told.
    pub(in crate::commands::run) why: String,
    /// The whole reason, for the terminal on this machine, where the sentence keeps some of it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    here: Option<String>,
}

impl Refusal {
    /// The refusal a failure is: a sentence without the directories in `hidden`, or what the failure
    /// has to tell elsewhere. Where that is not all of it, where the rest is said follows.
    pub(in crate::commands::run) fn of(failure: &Failure, hidden: &[PathBuf]) -> Self {
        match &failure.told {
            Some(told) if *told == failure.message => told.as_str().into(),
            Some(told) => Self {
                why: format!("{told} {SAID_THERE}"),
                here: Some(failure.message.clone()),
            },
            None => for_the_server(&failure.message, hidden).into(),
        }
    }

    /// Why, for whoever is at this machine.
    pub(in crate::commands::run) fn in_full(&self) -> &str {
        self.here.as_deref().unwrap_or(&self.why)
    }
}

impl<T: Into<String>> From<T> for Refusal {
    fn from(why: T) -> Self {
        Self {
            why: why.into(),
            here: None,
        }
    }
}

/// A failure's message in one sentence without the directories in `hidden` or any other absolute
/// path, each told by the name of its last part.
fn for_the_server(message: &str, hidden: &[PathBuf]) -> String {
    let mut lines = message.trim().lines();
    let first = lines.next().unwrap_or_default().trim_end();
    let ended = |text: &str| text.ends_with(['.', '!', '?']);
    let whole = if ended(first) {
        first
    } else {
        // The line leads over to the ones below it.
        match first.rsplit_once(". ") {
            Some((sentences, _)) if lines.next().is_some() => sentences,
            _ => first,
        }
    };
    let mut said = without_paths(whole, hidden);
    if whole.starts_with('/') {
        said.insert_str(0, "The file ");
    }
    if !ended(&said) {
        said.push('.');
    }
    said
}

/// The `text` without the directories in `hidden`: a file or a directory in one is told by its name. Whatever else
/// looks like a path stays, for it may be an address that a program speaks of.
pub(in crate::commands::run) fn without_folders(text: &str, hidden: &[PathBuf]) -> String {
    shortened(text, &roots(hidden))
}

/// The `text` without the directories in `hidden` or any other absolute path, each told by the name of its
/// last part.
fn without_paths(text: &str, hidden: &[PathBuf]) -> String {
    let mut roots = roots(hidden);
    // Every absolute path goes on from here.
    roots.push("");
    shortened(text, &roots)
}

/// The directories in `hidden` by their paths, one in another before that other.
fn roots(hidden: &[PathBuf]) -> Vec<&str> {
    let mut roots: Vec<&str> = hidden.iter().filter_map(|root| root.to_str()).collect();
    roots.retain(|root| root.len() > 1);
    roots.sort_by_key(|root| std::cmp::Reverse(root.len()));
    roots
}

/// The `text` with every path below one of the `roots` told by the name of its last part.
fn shortened(text: &str, roots: &[&str]) -> String {
    let mut said = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('/') {
        let (before, path) = rest.split_at(at);
        said.push_str(before);
        let length = path_length(&said, path, roots);
        let (path, after) = path.split_at(length);
        said.push_str(match Path::new(path).file_name() {
            Some(name) if length > 1 => name.to_str().unwrap_or_default(),
            _ => path,
        });
        rest = after;
    }
    said + rest
}

/// How much of `text`, which begins with a slash, is a path below one of the `roots`; the slash alone when
/// it is none, as in an address or between two numbers.
fn path_length(before: &str, text: &str, roots: &[&str]) -> usize {
    let begins = match before.chars().next_back() {
        None => true,
        Some(':') => !text.starts_with("//"),
        Some(last) => last.is_whitespace() || "'\"`(<[=,".contains(last),
    };
    if !begins {
        return 1;
    }
    let root = roots.iter().find_map(|root| {
        let rest = text.strip_prefix(root)?;
        (rest.starts_with('/') || ends_path(rest)).then_some((root.len(), rest))
    });
    let Some((known, rest)) = root else {
        return 1;
    };
    let more = rest
        .char_indices()
        .find(|(at, _)| ends_path(rest.get(*at..).unwrap_or_default()))
        .map_or(rest.len(), |(at, _)| at);
    (known + more).max(1)
}

/// Whether a path does not go on with `rest`.
fn ends_path(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        None => true,
        Some('.') => chars.next().is_none_or(char::is_whitespace),
        Some(next) => next.is_whitespace() || "'\"`)>],;:".contains(next),
    }
}

#[cfg(test)]
#[path = "said_tests.rs"]
mod tests;
