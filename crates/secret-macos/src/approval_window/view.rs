//! What the approval window shows and offers, and what an answer means, apart from AppKit.

use std::num::NonZeroUsize;

use time::UtcOffset;
use yw_secret::model::{
    AbsolutePath, Approval, Argument, BoundUse, Declined, Delivery, Fixed, Output, Permissions,
    ProcessIdentity, Scope, ShownText, shown, shown_lines,
};
use yw_secret::ports::ApprovalAsk;

use crate::widgets::Face;

/// The titles of the buttons, each at its place: [`REFUSE`] and [`ALLOW`].
pub(super) const BUTTONS: [&str; 2] = ["Don\u{2019}t allow", "Allow"];
pub(super) const REFUSE: usize = 0;
pub(super) const ALLOW: usize = 1;

/// The most characters of a file's name in a line that says more than the name.
const NAME_CHARS: usize = 40;

/// What a shell takes as it is, beside ASCII letters and digits.
const PLAIN: &str = "_@%+=:,./-";

/// One thing a control offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Choice<T> {
    /// What it says.
    pub(super) words: String,
    /// What the line of the settings says while it is picked.
    short: String,
    /// What it means.
    pub(super) value: T,
}

/// Which choice of each control is picked, by its place. The default is how the window starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Picked {
    pub(super) fixed: usize,
    pub(super) output: usize,
    pub(super) delivery: usize,
    pub(super) scope: usize,
}

/// A fact the person decides by, seen without a click. The asker chooses words of the text and none of
/// the label, so the window shows the two apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) label: &'static str,
    pub(super) face: Face,
    pub(super) text: String,
}

/// A text that is one click away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Folded {
    /// What says that it is there. It is seen without a click.
    pub(super) line: String,
    pub(super) text: String,
}

/// What the approval window says and offers. Every text in it is safe to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalView {
    /// The question.
    pub(super) question: String,
    /// What the person decides by.
    pub(super) rows: Vec<Row>,
    /// What was checked, then the text of the script and of each argument's file. The first of them is
    /// always there, however many files the asker names.
    pub(super) folded: Vec<Folded>,
    /// How many arguments stay as they are, the strictest choice first.
    pub(super) fixed: Vec<Choice<Fixed>>,
    /// Where the output goes, the strictest choice first.
    pub(super) output: Vec<Choice<Output>>,
    /// How the program gets the values, the strictest choice first.
    pub(super) delivery: Vec<Choice<Delivery>>,
    /// How long the run may be allowed for, the shortest first.
    scopes: Vec<Scope>,
    /// Until when an approval for the task lasts, where there is a process to tie it to.
    task_ends: Option<String>,
}

impl ApprovalView {
    /// The window for `ask`.
    pub fn of(ask: &ApprovalAsk<'_>) -> Self {
        let bound = ask.bound;
        Self {
            question: question(bound),
            rows: vec![
                Row {
                    label: "Secret",
                    face: Face::Words,
                    text: secrets(bound),
                },
                Row {
                    label: "Runs",
                    face: Face::Code,
                    text: command(bound),
                },
                Row {
                    label: "Asker\u{2019}s reason",
                    face: Face::Words,
                    text: shown(ask.reason.as_str()),
                },
            ],
            folded: std::iter::once(checked(ask)).chain(files(bound)).collect(),
            fixed: kept(bound.fixed_arguments().len()),
            output: vec![
                choice(
                    "The output stays private: only you can open it",
                    "output stays private",
                    Output::Private,
                ),
                choice(
                    "The output comes back to the asker, with the values taken out",
                    "output comes back to the asker",
                    Output::Returned,
                ),
            ],
            delivery: vec![
                choice(
                    "The program gets the values through a descriptor that only it has",
                    "values through a descriptor",
                    Delivery::Descriptor,
                ),
                choice(
                    "The program gets the values in the environment: your other programs can read them",
                    "values in the environment",
                    Delivery::Environment,
                ),
            ],
            scopes: [
                Some(Scope::Once),
                ask.task.map(|_| Scope::Task),
                Some(Scope::Always),
            ]
            .into_iter()
            .flatten()
            .collect(),
            task_ends: ask.task.map(|task| {
                let program = match &task.program {
                    Some(program) => format!("\u{201c}{}\u{201d}", name(program)),
                    None => "its program is not known any more".to_owned(),
                };
                format!("until process {} ends ({program})", task.id.get())
            }),
        }
    }

    /// The line of the settings: each of them as it is picked. One that is picked nowhere is left out,
    /// and such an answer allows nothing.
    pub(super) fn settings(&self, picked: Picked) -> String {
        let now = [
            short(&self.fixed, picked.fixed),
            short(&self.output, picked.output),
            short(&self.delivery, picked.delivery),
        ];
        let now: Vec<&str> = now.into_iter().flatten().collect();
        format!("Settings: {}", now.join("; "))
    }

    /// What each choice of how long says: its name, and what it lets run while the other controls are
    /// as `picked`.
    pub(super) fn reaches(&self, picked: Picked) -> Vec<String> {
        let fixed = self.fixed.get(picked.fixed).map(|choice| choice.value);
        let what = match fixed {
            Some(Fixed::First(first)) if first.get() == 1 => {
                "this run with any arguments after the first".to_owned()
            }
            Some(Fixed::First(first)) => {
                format!("this run with any arguments after the first {first}")
            }
            Some(Fixed::All) | None => "this same run".to_owned(),
        };
        let task_ends = self.task_ends.as_deref().unwrap_or_default();
        self.scopes
            .iter()
            .map(|scope| match scope {
                Scope::Once => "Only this time: this run".to_owned(),
                Scope::Task => format!("For this task: {what}, {task_ends}"),
                Scope::Always => {
                    format!(
                        "Always: {what}, any task, until you revoke it or set one of its secrets"
                    )
                }
            })
            .collect()
    }

    /// What the button at the place `button` means with these choices.
    ///
    /// # Errors
    /// [`Declined::Refused`] for the button that refuses, and [`Declined::Unavailable`] for a place
    /// where the window has none.
    pub(super) fn approval(&self, button: usize, picked: Picked) -> Result<Approval, Declined> {
        match button {
            REFUSE => Err(Declined::Refused),
            ALLOW => Ok(Approval {
                scope: *self.scopes.get(picked.scope).ok_or(Declined::Unavailable)?,
                fixed: value(&self.fixed, picked.fixed)?,
                permissions: Permissions {
                    delivery: value(&self.delivery, picked.delivery)?,
                    output: value(&self.output, picked.output)?,
                },
            }),
            _ => Err(Declined::Unavailable),
        }
    }
}

fn value<T: Copy>(choices: &[Choice<T>], place: usize) -> Result<T, Declined> {
    choices
        .get(place)
        .map(|choice| choice.value)
        .ok_or(Declined::Unavailable)
}

fn short<T>(choices: &[Choice<T>], place: usize) -> Option<&str> {
    choices.get(place).map(|choice| choice.short.as_str())
}

fn choice<T>(words: impl Into<String>, short: impl Into<String>, value: T) -> Choice<T> {
    Choice {
        words: words.into(),
        short: short.into(),
        value,
    }
}

/// How many of `count` arguments may stay as they are, from all of them down to the first alone.
fn kept(count: usize) -> Vec<Choice<Fixed>> {
    let all = match count {
        0 => choice(
            "No arguments, and none may be added",
            "no arguments",
            Fixed::All,
        ),
        1 => choice(
            "Exactly this argument, and no other",
            "exactly this argument",
            Fixed::All,
        ),
        _ => choice(
            format!("Exactly these {count} arguments, and no others"),
            format!("exactly these {count} arguments"),
            Fixed::All,
        ),
    };
    let fewer = (1..=count).rev().filter_map(NonZeroUsize::new);
    std::iter::once(all)
        .chain(fewer.map(|first| {
            let these = if first.get() == 1 {
                "the first argument".to_owned()
            } else {
                format!("the first {first} arguments")
            };
            choice(
                format!("Only {these} as shown: after that, anything may follow"),
                format!("{these}, then anything"),
                Fixed::First(first),
            )
        }))
        .collect()
}

fn question(bound: &BoundUse) -> String {
    let mut secrets: Vec<_> = bound.mappings().iter().map(|(_, secret)| secret).collect();
    secrets.sort_unstable();
    secrets.dedup();
    let secrets = match secrets.as_slice() {
        [secret] => format!("\u{201c}{secret}\u{201d}"),
        several => format!("{} secrets", several.len()),
    };
    let program = name(&bound.program().real_path);
    format!("Let \u{201c}{program}\u{201d} use {secrets}?")
}

/// The name of the file at `path`, safe to show, and cut where it is long: its length is the asker's
/// choice too. What is whole stands elsewhere in the window.
fn name(path: &AbsolutePath) -> String {
    let path = path.as_str();
    let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
    let fits = |text: &String| text.chars().count() <= NAME_CHARS;
    let whole = shown(name);
    if fits(&whole) {
        return whole;
    }
    let beginnings = name
        .char_indices()
        .map(|(end, _)| shown(name.split_at(end).0));
    beginnings.take_while(fits).last().unwrap_or_default() + "\u{2026}"
}

/// Each secret with the variable it comes as.
fn secrets(bound: &BoundUse) -> String {
    let secrets = bound.mappings().iter();
    let lines: Vec<_> = secrets
        .map(|(variable, secret)| format!("{secret} as {variable}"))
        .collect();
    lines.join("\n")
}

/// The program and every argument, whole, on one line.
fn command(bound: &BoundUse) -> String {
    let arguments = bound.fixed_arguments().iter().map(Argument::text);
    let words: Vec<_> = std::iter::once(bound.program().real_path.as_str())
        .chain(arguments)
        .map(|word| shown(&quoted(word)))
        .collect();
    words.join(" ")
}

/// `word` as a shell reads it back as one word.
fn quoted(word: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || PLAIN.as_bytes().contains(&byte);
    // A shell may look up a command for what follows a `=` at the start.
    if !word.is_empty() && !word.starts_with('=') && word.bytes().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// `how_many` of `what`, in words.
fn count(how_many: usize, what: &str) -> String {
    match how_many {
        0 => format!("no {what}s"),
        1 => format!("1 {what}"),
        _ => format!("{how_many} {what}s"),
    }
}

/// Everything that is compared before a run goes ahead unasked, and what an approval for the task
/// would cover. A heading is the only kind of line that starts at the margin.
fn checked(ask: &ApprovalAsk<'_>) -> Folded {
    let bound = ask.bound;
    let mut named = vec!["program".to_owned()];
    let mut sections = vec![section(
        "Program",
        [shown(bound.program().real_path.as_str())],
    )];
    if let Some(script) = bound.script() {
        let interpreter = &script.interpreter;
        named.push("interpreter".to_owned());
        sections.push(section(
            "It is a script, read by",
            std::iter::once(shown(interpreter.file.real_path.as_str())).chain(
                interpreter
                    .argument
                    .iter()
                    .map(|argument| format!("with the argument {}", text_or_empty(argument))),
            ),
        ));
    }
    named.push("folder".to_owned());
    sections.push(section("In the folder", [shown(bound.folder().as_str())]));
    named.push(count(bound.fixed_arguments().len(), "argument"));
    sections.push(arguments(bound.fixed_arguments()));
    if !bound.bound().is_empty() {
        named.push(count(bound.bound().len(), "bound file"));
        sections.push(section(
            "Only while these bound files hold what they hold now",
            bound
                .bound()
                .iter()
                .map(|file| shown(file.real_path.as_str())),
        ));
    }
    if let Some(task) = ask.task {
        named.push("what \u{201c}For this task\u{201d} covers".to_owned());
        sections.push(covered_by_task(task));
    }
    Folded {
        line: format!("Checked: {}", named.join(", ")),
        text: sections.join("\n\n"),
    }
}

fn covered_by_task(task: &ProcessIdentity) -> String {
    let since = task.started.to_offset(UtcOffset::UTC);
    section(
        "\u{201c}For this task\u{201d} covers everything started under",
        [
            match &task.program {
                Some(program) => shown(program.as_str()),
                None => "a program that is not known any more".to_owned(),
            },
            format!(
                "process {}, which runs since {} {:02}:{:02}:{:02} UTC, until it ends",
                task.id.get(),
                since.date(),
                since.hour(),
                since.minute(),
                since.second(),
            ),
        ],
    )
}

fn section(heading: &str, lines: impl IntoIterator<Item = String>) -> String {
    lines
        .into_iter()
        .fold(heading.to_owned(), |section, line| section + "\n  " + &line)
}

/// Each argument on a line of its own, after how many there are. Where one of them names a file, the last
/// line says what the program can do with it. Which of the files are copied is settled only at the start, so
/// the line holds for those that are and for those that are not.
fn arguments(arguments: &[Argument]) -> String {
    let heading = match arguments.len() {
        0 => "No arguments".to_owned(),
        some => count(some, "argument"),
    };
    let width = arguments.len().to_string().len();
    let names_a_file = arguments.iter().any(|argument| argument.file().is_some());
    let copied = names_a_file.then(|| {
        "Where your account could change such a file, the program gets a private copy, which it can read \
         but not write to, and which is deleted after the run."
            .to_owned()
    });
    section(
        &heading,
        (1..)
            .zip(arguments)
            .flat_map(|(number, argument)| {
                let file = argument.file().map(|file| {
                    format!(
                        "{:width$}  which is the file {}",
                        "",
                        shown(file.real_path.as_str())
                    )
                });
                std::iter::once(format!(
                    "{number:>width$}  {}",
                    text_or_empty(argument.text())
                ))
                .chain(file)
            })
            .chain(copied),
    )
}

/// `text`, safe to show, or a mark no text can imitate where there is none.
fn text_or_empty(text: &str) -> String {
    if text.is_empty() {
        "\u{27e8}empty\u{27e9}".to_owned()
    } else {
        shown(text)
    }
}

/// The text of the script, and of each argument's file.
fn files(bound: &BoundUse) -> impl Iterator<Item = Folded> {
    let script = bound.script().map(|script| {
        let path = &bound.program().real_path;
        text_of("The script", path, &script.text)
    });
    let named = (1..).zip(bound.fixed_arguments());
    let named = named.filter_map(|(number, argument)| {
        let (file, held) = argument.file().zip(argument.shown())?;
        let whose = format!("The file of argument {number}");
        Some(text_of(&whose, &file.real_path, held))
    });
    script.into_iter().chain(named)
}

/// What the file at `path` holds, its own lines numbered. The line it is folded under ends with the
/// file's name, so that a name can take the place of nothing else in it.
fn text_of(whose: &str, path: &AbsolutePath, held: &ShownText) -> Folded {
    let (whole, left_out) = (held.whole(), held.left_out());
    let (size, text) = match held.text() {
        None => (
            format!("not text, its {whole} bytes are not shown"),
            format!("It is not text, so its {whole} bytes are not shown."),
        ),
        Some("") if left_out == 0 => ("empty".to_owned(), "It is empty.".to_owned()),
        Some(text) => {
            let lines = shown_lines(text);
            let how_many = count(lines.lines().count(), "line");
            if left_out == 0 {
                (how_many, lines)
            } else {
                let missing = format!("{left_out} of its {whole} bytes are not shown");
                let shown = lines.lines().map(str::to_owned);
                let shown: Vec<_> = shown.chain([format!("{missing}.")]).collect();
                (format!("{how_many}, {missing}"), shown.join("\n"))
            }
        }
    };
    Folded {
        line: format!("{whose}, {size}: \u{201c}{}\u{201d}", name(path)),
        text: format!("{}\n{text}", shown(path.as_str())),
    }
}

#[cfg(test)]
mod tests;
