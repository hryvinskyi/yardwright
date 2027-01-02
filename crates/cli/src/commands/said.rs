//! What may leave the machine of a text that is meant for its person: without the places on its disk, and
//! without what a failure repeats of a program or of the settings.

use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};

use yw_client::git_dirs::GitDirs;

use crate::context::Context;
use crate::failure::Failure;

/// What may be told elsewhere of why a command failed.
pub(super) enum Elsewhere<'a> {
    /// The message of the failure, once the places of the machine are taken out of it.
    Message(&'a str),
    /// A sentence that says all that there is to say.
    All(&'a str),
    /// A sentence that says less than the message does.
    Less(&'a str),
}

impl<'a> Elsewhere<'a> {
    /// What may be told of the `failure`.
    pub(super) fn of(failure: &'a Failure) -> Self {
        match &failure.told {
            None => Self::Message(&failure.message),
            Some(told) if *told == failure.message => Self::All(told),
            Some(told) => Self::Less(told),
        }
    }
}

/// The directories a sentence may name whose own names can hold a space, which would otherwise look
/// like the end of the path.
pub(super) fn places(ctx: &Context) -> Vec<PathBuf> {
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
pub(super) fn as_programs_name(mut places: Vec<PathBuf>) -> Vec<PathBuf> {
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

/// The `text` without the directories in `hidden`: a file or a directory in one is told by its name. Whatever else
/// looks like a path stays, for it may be an address that a program speaks of.
pub(super) fn without_folders(text: &str, hidden: &[PathBuf]) -> String {
    shortened(text, &roots(hidden))
}

/// The `text` without the directories in `hidden` or any other absolute path, each told by the name of its
/// last part.
pub(super) fn without_paths(text: &str, hidden: &[PathBuf]) -> String {
    let mut roots = roots(hidden);
    // Every absolute path goes on from here.
    roots.push("");
    shortened(text, &roots)
}

/// The directories in `hidden` by their paths, one in another before that other.
fn roots(hidden: &[PathBuf]) -> Vec<&str> {
    let mut roots: Vec<&str> = hidden.iter().filter_map(|root| root.to_str()).collect();
    roots.retain(|root| root.len() > 1);
    roots.sort_by_key(|root| Reverse(root.len()));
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
