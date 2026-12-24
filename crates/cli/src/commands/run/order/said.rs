//! A failure as the one sentence that leaves the machine. The browser shows it, so it names no place
//! on the machine's disk and repeats nothing a program printed.

use std::path::{Path, PathBuf};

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
    let canonical: Vec<_> = places
        .iter()
        .filter_map(|place| std::fs::canonicalize(place).ok())
        .collect();
    places.extend(canonical);
    places
}

/// The failure in one sentence without the directories in `hidden` or any other absolute path, each
/// told by the name of its last part.
pub(in crate::commands::run) fn for_the_server(failure: &Failure, hidden: &[PathBuf]) -> String {
    // What the forge's program answered is part of its message.
    if failure.code == "forge_publication" {
        return "The forge did not do what the run asked of it.".to_owned();
    }
    let mut lines = failure.message.trim().lines();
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

fn without_paths(text: &str, hidden: &[PathBuf]) -> String {
    let mut roots: Vec<&str> = hidden.iter().filter_map(|root| root.to_str()).collect();
    roots.retain(|root| root.len() > 1);
    roots.sort_by_key(|root| std::cmp::Reverse(root.len()));
    let mut said = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('/') {
        let (before, path) = rest.split_at(at);
        said.push_str(before);
        let length = path_length(&said, path, &roots);
        let (path, after) = path.split_at(length);
        said.push_str(match Path::new(path).file_name() {
            Some(name) if length > 1 => name.to_str().unwrap_or_default(),
            _ => path,
        });
        rest = after;
    }
    said + rest
}

/// How much of `text`, which begins with a slash, is an absolute path; the slash alone when it is
/// none, as in an address or between two numbers.
fn path_length(before: &str, text: &str, roots: &[&str]) -> usize {
    let begins = match before.chars().next_back() {
        None => true,
        Some(':') => !text.starts_with("//"),
        Some(last) => last.is_whitespace() || "'\"`(<[=,".contains(last),
    };
    if !begins {
        return 1;
    }
    let root = roots
        .iter()
        .find_map(|root| text.strip_prefix(root).map(|rest| (root.len(), rest)))
        .filter(|(_, rest)| rest.is_empty() || rest.starts_with('/') || ends_path(rest));
    let (known, rest) = root.unwrap_or((0, text));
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
