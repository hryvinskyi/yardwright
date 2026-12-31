//! Allowing a program: a person at a terminal looks at which file it is and says yes, the program says
//! once what it can do, and both are written down.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, value};
use yw_client::private_file::{self, Principal};
use yw_code_model::adapter::Operation;
use yw_code_model::digest::Digest;
use yw_code_model::names::{AdapterId, Language};
use yw_secret::model::shown;

use super::file;
use super::group::Groups;
use super::host::{self, Hello};
use super::listing::Listed;
use super::settings::{self, Entry, Kind};
use crate::cli::AllowAdapter;
use crate::commands::code::telling::laid_out;
use crate::commands::secret_input::{TokenInput, is_yes};
use crate::commands::work::quoted;
use crate::failure::Failure;

/// Where a program is allowed.
pub(super) struct Place<'a> {
    /// The settings that name it.
    pub(super) file: &'a Path,
    /// The root of the checkout.
    pub(super) root: &'a Path,
    pub(super) env: &'a HashMap<String, String>,
    pub(super) groups: &'a Arc<Groups>,
}

/// What a person looks at before the yes.
struct LookedAt<'a> {
    id: &'a AdapterId,
    program: &'a Path,
    digest: Digest,
    kind: Kind,
    arguments: &'a [String],
    /// Whether it is started in the checkout.
    trust_checkout: bool,
}

/// What a program is written down with, besides what the person gave.
struct Marks {
    program: PathBuf,
    digest: Digest,
    kind: Kind,
    version: String,
    languages: Vec<Language>,
    operations: Vec<Operation>,
}

/// Allows a program, or a new file of one that was allowed before. What its entry holds and nobody
/// names now stays.
///
/// # Errors
/// A [`Failure`] when nobody said yes, or the program cannot be used as it is wanted.
pub(super) fn allow(
    wanted: AllowAdapter,
    place: &Place<'_>,
    input: &mut dyn TokenInput,
    say: &mut dyn FnMut(&str),
) -> Result<Listed, Failure> {
    let entries = settings::read(place.file)?;
    let before = entries.iter().find(|entry| *entry.id() == wanted.id);
    let program = wanted
        .program
        .clone()
        .or_else(|| before.map(|entry| entry.file.clone()))
        .ok_or_else(|| {
            Failure::config(
                "program_missing",
                format!(
                    "Nothing is allowed as {} yet: name its file with --program.",
                    wanted.id
                ),
            )
        })?;
    if !program.is_absolute() {
        return Err(unfit("--program has to be an absolute path"));
    }
    let kind = match (wanted.is_language_server, before) {
        (true, _) => Kind::LanguageServer,
        (false, Some(entry)) => entry.kind,
        (false, None) => Kind::Facts,
    };
    let digest = file::digest(&program).map_err(|why| unfit(&why))?;
    let arguments = if wanted.arguments.is_empty() {
        before.map_or(&[][..], |entry| &entry.arguments)
    } else {
        &wanted.arguments
    };
    let looked_at = LookedAt {
        id: &wanted.id,
        program: &program,
        digest,
        kind,
        arguments,
        trust_checkout: wanted.trust_checkout || before.is_some_and(|entry| entry.trust_checkout),
    };
    ask(&looked_at, input, say)?;

    let hello = host::greet(&wanted, before, &program, digest, kind, place)
        .map_err(|fault| unfit(&fault.in_full()))?;
    let marks = marks(&wanted, before, program, digest, kind, hello)?;
    let text = match fs::read_to_string(place.file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(unwritten(&error.to_string())),
    };
    let text = written(&text, &wanted, &marks)?;
    let entries = settings::parse(&text).map_err(|why| not_allowed(&laid_out(&why)))?;
    let entry = entries.iter().find(|entry| *entry.id() == wanted.id);
    let entry = entry.ok_or_else(|| unwritten("its entry could not be found again"))?;
    if let Some(directory) = place.file.parent() {
        fs::create_dir_all(directory).map_err(|error| unwritten(&error.to_string()))?;
    }
    let principal = Principal::from_env(&|key| place.env.get(key).cloned());
    private_file::write(place.file, &text, &principal)
        .map_err(|error| unwritten(&error.to_string()))?;
    Ok(Listed::of(entry))
}

fn unfit(why: &str) -> Failure {
    not_allowed(&shown(why))
}

/// The same for a reason that is safe to print as it is.
fn not_allowed(why: &str) -> Failure {
    Failure::config(
        "adapter_unfit",
        format!("The program was not allowed: {why}."),
    )
}

fn unwritten(why: &str) -> Failure {
    not_written(&shown(why))
}

/// The same for a reason that is safe to print as it is.
fn not_written(why: &str) -> Failure {
    Failure::config(
        "adapter_unwritten",
        format!("The entry could not be written: {why}."),
    )
}

/// Shows a person which file it is and what that means, and waits for a yes.
fn ask(
    LookedAt {
        id,
        program,
        digest,
        kind,
        arguments,
        trust_checkout,
    }: &LookedAt<'_>,
    input: &mut dyn TokenInput,
    say: &mut dyn FnMut(&str),
) -> Result<(), Failure> {
    if !input.is_terminal() {
        return Err(Failure::config(
            "no_terminal",
            "A person allows a program, at a terminal: this one has nobody to ask.",
        ));
    }
    let file = shown(&program.display().to_string());
    say(&format!(
        "{id} is the file {file}\nwith the SHA-256 {digest}.\nIt runs with your rights: it can read and change what you can."
    ));
    if !arguments.is_empty() {
        let arguments: Vec<_> = arguments.iter().map(|one| shown(&quoted(one))).collect();
        say(&format!(
            "It is started with: {}\nThe SHA-256 is of the program alone: a file that an argument names can change without a word.",
            arguments.join(" ")
        ));
    }
    match kind {
        Kind::Facts if *trust_checkout => say(
            "It is started in the checkout: a relative argument, and a setting that it looks for there, are files of whatever branch is checked out, and run with your rights.",
        ),
        Kind::Facts => {}
        Kind::LanguageServer => say(
            "A language server runs code of the checkout: the build scripts, macros and plugins of whatever branch is checked out, with your rights.",
        ),
    }
    let line = input.visible_line("Allow it? Write yes: ");
    let line = line.map_err(|error| unfit(&error.to_string()))?;
    if is_yes(&line) {
        return Ok(());
    }
    Err(Failure::refused(
        "not_allowed",
        "Nothing was written, and the program was not started.",
    ))
}

/// What is written down: what the person named, else what the entry held, else all that the program does.
fn marks(
    wanted: &AllowAdapter,
    before: Option<&Entry>,
    program: PathBuf,
    digest: Digest,
    kind: Kind,
    hello: Hello,
) -> Result<Marks, Failure> {
    let held = before.map(Entry::as_program);
    let languages = if !wanted.languages.is_empty() {
        wanted.languages.clone()
    } else if let Some(held) = &held {
        held.languages.iter().cloned().collect()
    } else {
        hello.languages.clone().ok_or_else(|| {
            unfit("a language server does not say its languages: name them with --language")
        })?
    };
    let operations = if !wanted.operations.is_empty() {
        wanted.operations.clone()
    } else if let Some(held) = &held {
        held.operations.iter().copied().collect()
    } else {
        hello.operations.clone()
    };
    if let Some(why) = hello.unfit(&languages, &operations) {
        return Err(unfit(&why));
    }
    Ok(Marks {
        program,
        digest,
        kind,
        version: hello.version,
        languages,
        operations,
    })
}

/// The text of the settings with the entry in it. Everything else stays as it was written.
fn written(text: &str, wanted: &AllowAdapter, marks: &Marks) -> Result<String, Failure> {
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| not_written(&laid_out(&error.to_string())))?;
    let entries = document
        .entry("adapter")
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or_else(|| unwritten("the entries have to be written as [[adapter]]"))?;
    let id = wanted.id.as_str();
    let is_it = |entry: &Table| entry.get("id").and_then(Item::as_str) == Some(id);
    if !entries.iter().any(is_it) {
        let mut entry = Table::new();
        entry.insert("id", value(id));
        entries.push(entry);
    }
    let entry = entries.iter_mut().find(|entry| is_it(entry));
    let entry = entry.ok_or_else(|| unwritten("its entry could not be found again"))?;
    let program = marks.program.to_str();
    let program = program.ok_or_else(|| unwritten("the path of the program is not UTF-8"))?;
    entry.insert("program", value(program));
    entry.insert("sha256", value(marks.digest.to_string()));
    entry.insert("version", value(marks.version.as_str()));
    match marks.kind {
        Kind::Facts => {}
        Kind::LanguageServer => {
            entry.insert("kind", value("language-server"));
        }
    }
    entry.insert(
        "languages",
        list(marks.languages.iter().map(Language::as_str)),
    );
    entry.insert(
        "operations",
        list(marks.operations.iter().map(|one| one.name())),
    );
    for (key, texts) in [
        ("endings", &wanted.endings),
        ("arguments", &wanted.arguments),
        ("environment", &wanted.environment),
    ] {
        if !texts.is_empty() {
            entry.insert(key, list(texts.iter().map(String::as_str)));
        }
    }
    for (key, is_so) in [
        ("prefer", wanted.prefer),
        ("trust_checkout", wanted.trust_checkout),
    ] {
        if is_so {
            entry.insert(key, value(true));
        }
    }
    Ok(document.to_string())
}

fn list<'a>(texts: impl Iterator<Item = &'a str>) -> Item {
    value(texts.collect::<Array>())
}

#[cfg(test)]
#[cfg(unix)]
#[path = "allow_tests.rs"]
mod tests;
