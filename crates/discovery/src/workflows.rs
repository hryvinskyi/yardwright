//! The commands of the project's workflows on GitHub.

use crate::found::{NotRead, Source};
use crate::look::Opened;
use crate::tree::{Tree, led_to, parted};
use crate::yaml::Value;

const FOLDER: &str = ".github/workflows";

/// Files at the top that name commands as well, in ways that nothing here reads.
pub(crate) const UNREAD: [&str; 12] = [
    ".buildkite/pipeline.yml",
    ".circleci/config.yml",
    ".drone.yml",
    ".gitlab-ci.yml",
    ".travis.yml",
    "GNUmakefile",
    "Jenkinsfile",
    "Justfile",
    "Makefile",
    "azure-pipelines.yml",
    "bitbucket-pipelines.yml",
    "justfile",
];

/// Whether `name` is a workflow.
pub(crate) fn is_one(name: &str) -> bool {
    let (folder, file) = parted(name);
    let is_yaml = |file: &str| file.ends_with(".yml") || file.ends_with(".yaml");
    folder == FOLDER && is_yaml(file)
}

/// A command of a workflow that is one line of plain words.
pub(crate) struct Step {
    words: Vec<String>,
    /// The folder it is run in.
    pub(crate) folder: String,
    pub(crate) said_by: Source,
}

impl Step {
    pub(crate) fn words(&self) -> Vec<&str> {
        self.words.iter().map(String::as_str).collect()
    }
}

/// The commands of a workflow.
#[derive(Default)]
pub(crate) struct Steps {
    pub(crate) plain: Vec<Step>,
    /// How many others there are.
    pub(crate) others: usize,
}

/// The commands of each workflow, by its name. The answer of the look says which could not be read.
pub(crate) fn all<'t>(tree: &'t Tree, opened: &Opened<'_>) -> Vec<(&'t str, Steps)> {
    let names = tree.names().filter(|name| is_one(name));
    let read = names.filter_map(|name| {
        let text = opened.read_or_tell(name)?;
        let steps = steps(name, &text, tree).map_err(|why| opened.tell("", name, why));
        Some((name, steps.ok()?))
    });
    read.collect()
}

/// The commands of the workflow `name`, which says `text`.
///
/// # Errors
/// [`NotRead::Malformed`] when the text is no YAML.
fn steps(name: &str, text: &str, tree: &Tree) -> Result<Steps, NotRead> {
    let workflow = Value::read(text).map_err(NotRead::Malformed)?;
    let around = settings_of(&workflow);
    let mut steps = Steps::default();
    for (_, job) in workflow.at("jobs").into_iter().flat_map(Value::entries) {
        let around = settings_of(job).or(around);
        for step in job.at("steps").map(Value::values).unwrap_or_default() {
            let Some(command) = step.at("run") else {
                continue;
            };
            let own = Settings {
                folder: step.at("working-directory"),
                shell: step.at("shell"),
            };
            match plain(name, command, own.or(around), tree) {
                Some(step) => steps.plain.push(step),
                None => steps.others += 1,
            }
        }
    }
    Ok(steps)
}

/// How the commands of a workflow are run.
#[derive(Clone, Copy)]
struct Settings<'a> {
    folder: Option<&'a Value>,
    shell: Option<&'a Value>,
}

impl Settings<'_> {
    /// These, with those `around` them for what they do not say.
    fn or(self, around: Self) -> Self {
        Self {
            folder: self.folder.or(around.folder),
            shell: self.shell.or(around.shell),
        }
    }
}

/// What a workflow or a job says for all its commands.
fn settings_of(value: &Value) -> Settings<'_> {
    let run = value.at("defaults").and_then(|defaults| defaults.at("run"));
    Settings {
        folder: run.and_then(|run| run.at("working-directory")),
        shell: run.and_then(|run| run.at("shell")),
    }
}

fn plain(file: &str, command: &Value, how: Settings<'_>, tree: &Tree) -> Option<Step> {
    let is_usual_shell = match how.shell {
        Some(shell) => matches!(shell.text()?, "bash" | "sh"),
        None => true,
    };
    let folder = match how.folder {
        Some(folder) => led_to("", folder.text()?)?,
        None => String::new(),
    };
    let text = command.text()?.trim();
    (is_usual_shell && tree.has_folder(&folder) && text.chars().all(is_plain)).then_some(())?;
    let words: Vec<_> = text.split_ascii_whitespace().map(str::to_owned).collect();
    (!words.is_empty()).then(|| Step {
        words,
        folder,
        said_by: Source {
            file: file.to_owned(),
            line: command.line(),
        },
    })
}

/// Whether a shell takes the character for itself, and one line has it.
fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(c, ' ' | '_' | '-' | '.' | '/' | ':' | '=' | '@' | ',' | '+')
}
