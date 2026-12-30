//! `code.toml` in the Git directory that the worktrees of a repository share: the programs that a person
//! allowed on this machine to answer questions of its code. Nothing of a branch gets there.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_code_graph::Languages;
use yw_code_graph::ports::{Program, Sees};
use yw_code_model::adapter::{AdapterProgram, Operation};
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::names::{AdapterId, Language};
use yw_domain::config_names;
use yw_secret::model::shown;

use crate::commands::code::telling::laid_out;
use crate::failure::Failure;

/// The name of the file.
const NAME: &str = "code.toml";

/// How long a program has for one answer, unless its entry says otherwise.
pub(super) const TIMEOUT: Duration = Duration::from_secs(10);

/// How long it has to begin.
pub(super) const START: Duration = Duration::from_secs(60);

/// The longest that an entry can give for either, an hour.
const MOST_MS: u64 = 60 * 60 * 1000;

/// What a program speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Kind {
    /// The contract of yw.
    #[default]
    Facts,
    /// The language server protocol.
    LanguageServer,
}

/// A program that was allowed.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    program: Program,
    /// Its file.
    pub(super) file: PathBuf,
    /// The digest of the file alone.
    pub(super) digest: Digest,
    pub(super) arguments: Vec<String>,
    pub(super) kind: Kind,
    pub(super) timeout: Duration,
    pub(super) start: Duration,
    /// The variables that it gets beside `PATH` and `HOME`.
    pub(super) environment: Vec<String>,
    /// What a language server is given when it begins.
    pub(super) initialization: Option<toml::Table>,
    /// Whether it may run code of the checkout. It is started there only then.
    pub(super) trust_checkout: bool,
}

/// The file as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(default)]
    adapter: Vec<WrittenEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenEntry {
    id: AdapterId,
    program: PathBuf,
    sha256: String,
    version: String,
    #[serde(default)]
    arguments: Vec<String>,
    #[serde(default)]
    kind: Kind,
    languages: BTreeSet<Language>,
    operations: BTreeSet<Operation>,
    #[serde(default)]
    endings: BTreeSet<String>,
    #[serde(default)]
    environment: Vec<String>,
    timeout_ms: Option<u64>,
    start_ms: Option<u64>,
    #[serde(default)]
    prefer: bool,
    initialization: Option<toml::Table>,
    #[serde(default)]
    trust_checkout: bool,
}

impl Entry {
    /// The entry as the graph knows a program.
    pub(super) fn as_program(&self) -> Program {
        self.program.clone()
    }

    pub(super) const fn id(&self) -> &AdapterId {
        self.program.program.id()
    }
}

/// Where the file of a repository is.
pub(super) fn path_of(dirs: &GitDirs) -> PathBuf {
    own_dir(&plain(dirs.common_dir())).join(NAME)
}

/// The programs of a repository; none when there is no file.
///
/// # Errors
/// A [`Failure`] when the file cannot be read or used.
pub(super) fn read(path: &Path) -> Result<Vec<Entry>, Failure> {
    // `why` is safe to print as it is.
    let refused = |why: &str| {
        let path = shown(&path.display().to_string());
        Failure::config(
            "invalid_code_settings",
            format!("{path} cannot be used: {why}"),
        )
        .telling("The settings of the code graph of this checkout cannot be used.")
    };
    match fs::read_to_string(path) {
        Ok(text) => parse(&text).map_err(|why| refused(&laid_out(&why))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(refused(&shown(&error.to_string()))),
    }
}

/// Reads the text of the file.
///
/// # Errors
/// What is wrong with it, for the person who wrote it.
pub(super) fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let written: Written = toml::from_str(text).map_err(|error| error.to_string())?;
    let known = Languages::standard().census().languages;
    let known: BTreeSet<Language> = known.into_iter().map(|entry| entry.language).collect();
    let mut entries: Vec<Entry> = Vec::new();
    for one in written.adapter {
        let id = one.id.clone();
        if entries.iter().any(|entry| *entry.id() == id) {
            return Err(format!("two entries have the id {id}"));
        }
        let entry = checked(one, &known).map_err(|why| format!("the entry {id}: {why}"))?;
        entries.push(entry);
    }
    without_a_choice(&entries).map_or(Ok(entries), Err)
}

fn checked(written: WrittenEntry, known: &BTreeSet<Language>) -> Result<Entry, String> {
    let WrittenEntry {
        id,
        program: file,
        sha256,
        version,
        arguments,
        kind,
        languages,
        operations,
        endings,
        environment,
        timeout_ms,
        start_ms,
        prefer,
        initialization,
        trust_checkout,
    } = written;
    if !file.is_absolute() {
        return Err("program has to be an absolute path".to_owned());
    }
    let digest = Digest::parse(&sha256).map_err(|error| format!("sha256: {error}"))?;
    if languages.is_empty() {
        return Err("languages names none".to_owned());
    }
    if languages.contains(&Language::text()) {
        return Err("text is no language that a program can be asked about".to_owned());
    }
    if operations.is_empty() {
        return Err("operations names none".to_owned());
    }
    if operations.contains(&Operation::Facts) {
        let unknown = languages.iter().find(|language| !known.contains(language));
        match unknown {
            Some(language) if endings.is_empty() => {
                return Err(format!(
                    "yw does not know which files are {language}: name their endings, as in endings = [\"{language}\"]"
                ));
            }
            Some(_) if languages.len() > 1 => {
                return Err(
                    "endings are those of one language: give each language an entry of its own"
                        .to_owned(),
                );
            }
            _ => {}
        }
    }
    if kind == Kind::LanguageServer {
        for operation in &operations {
            if !is_of_a_server(*operation) {
                return Err(format!("a language server cannot be asked for {operation}"));
            }
        }
        if operations.contains(&Operation::References)
            && !operations.contains(&Operation::Definition)
        {
            return Err("references need definition beside them, which confirms each".to_owned());
        }
    }
    if let Some(name) = environment.iter().find(|name| !may_pass(name)) {
        return Err(format!("environment cannot pass {name}"));
    }
    let started = Started {
        file: &file,
        digest,
        arguments: &arguments,
        environment: &environment,
        kind,
        initialization: initialization.as_ref(),
        trust_checkout,
    };
    let program = Program {
        program: AdapterProgram::new(id, &version, started.mark()?)
            .map_err(|error| error.to_string())?,
        sees: match kind {
            Kind::Facts => Sees::TheView,
            Kind::LanguageServer => Sees::TheDisk,
        },
        languages,
        operations,
        endings,
        preferred: prefer,
    };
    Ok(Entry {
        program,
        file,
        digest,
        arguments,
        kind,
        timeout: limit("timeout_ms", timeout_ms, TIMEOUT)?,
        start: limit("start_ms", start_ms, START)?,
        environment,
        initialization,
        trust_checkout,
    })
}

/// What decides, as far as an entry tells, what a program states.
struct Started<'a> {
    file: &'a Path,
    digest: Digest,
    arguments: &'a [String],
    environment: &'a [String],
    kind: Kind,
    initialization: Option<&'a toml::Table>,
    trust_checkout: bool,
}

impl Started<'_> {
    fn mark(&self) -> Result<Digest, String> {
        let mut mark = Digester::new();
        mark.part(self.digest.as_bytes())
            // The directory that it is started in follows from these two.
            .part(self.file.as_os_str().as_encoded_bytes())
            .number(u64::from(self.trust_checkout));
        for texts in [self.arguments, self.environment] {
            mark.number(u64::try_from(texts.len()).unwrap_or(u64::MAX));
            for text in texts {
                mark.part(text.as_bytes());
            }
        }
        mark.number(match self.kind {
            Kind::Facts => 0,
            Kind::LanguageServer => 1,
        });
        if let Some(initialization) = self.initialization {
            let text = toml::to_string(initialization);
            let text = text.map_err(|error| format!("initialization: {error}"))?;
            mark.part(text.as_bytes());
        }
        Ok(mark.finish())
    }
}

fn limit(key: &str, written: Option<u64>, otherwise: Duration) -> Result<Duration, String> {
    let Some(limit) = written else {
        return Ok(otherwise);
    };
    if (1..=MOST_MS).contains(&limit) {
        return Ok(Duration::from_millis(limit));
    }
    Err(format!("{key} is from 1 to {MOST_MS}"))
}

/// Whether a language server has something for an operation.
const fn is_of_a_server(operation: Operation) -> bool {
    match operation {
        Operation::Definition | Operation::References | Operation::Implementations => true,
        Operation::Facts | Operation::Consumers | Operation::Overview => false,
    }
}

/// Whether a variable may be passed on. Those of yw itself hold its token and lead to its files.
pub(super) fn may_pass(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    let is_own = [config_names::PREFIX, config_names::OLD_PREFIX]
        .iter()
        .any(|prefix| upper.starts_with(prefix));
    !name.is_empty() && !name.contains(['=', '\0']) && !is_own
}

/// Two programs for one operation and language of which neither, or both, stand before the other.
fn without_a_choice(entries: &[Entry]) -> Option<String> {
    let mut takers: BTreeMap<(Operation, &Language), Vec<&Program>> = BTreeMap::new();
    for entry in entries {
        let program = &entry.program;
        for operation in &program.operations {
            for language in &program.languages {
                let takers = takers.entry((*operation, language)).or_default();
                takers.push(program);
            }
        }
    }
    let ids = |programs: &[&Program]| {
        let ids = programs.iter().map(|one| one.program.id().to_string());
        ids.collect::<Vec<_>>().join(" and ")
    };
    takers.into_iter().find_map(|((operation, language), all)| {
        let preferred = all.iter().filter(|one| one.preferred).count();
        (all.len() > 1 && preferred != 1).then(|| {
            format!(
                "{} are both allowed to give {operation} for {language}: write prefer = true into the entry of one of them",
                ids(&all)
            )
        })
    })
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
