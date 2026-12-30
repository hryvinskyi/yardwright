//! Which part of a text is the value of a password, of a key or of another secret, so that none of its
//! words is told.
//!
//! No grammar of the text is known. What a name is given that speaks of a secret is found by one rule for
//! settings and by another for programs. A name may be a value too, with the value of its own in a setting
//! beside it. A private key is known by its first line, whether or not a name has it. Where it cannot be told
//! how far a value reaches, more of the text is left out rather than less.

use std::collections::BTreeSet;

use super::carried::{end_of_key, is_statement, private_key};
use super::configuration;
use super::kinds::Kind;
use super::lines::comment;
use super::programs::{self, Given, Step};
use super::settings::value_setting;

/// Reads a text line by line, and leaves the values of secrets out of it.
pub(super) struct Secrets {
    kind: Kind,
    /// The lines whose `value` is that of a secret.
    values: BTreeSet<usize>,
    /// How many lines were read.
    lines: usize,
    /// Whether the text is markup, by its first sign; none before that.
    is_markup: Option<bool>,
    text: Reader,
    /// Reads the comment that the last line was of, as a text of its own: what a comment opens ends with it.
    comment: Reader,
    /// How many values were left out.
    pub(super) count: usize,
}

/// What is known of the lines so far.
#[derive(Default)]
struct Reader {
    /// A value that may go on in the next line.
    open: Option<Open>,
    /// How many brackets are open behind a name of a program that was given nothing yet.
    waiting: usize,
    /// Whether some of the value that is open was left out already.
    is_counted: bool,
}

enum Open {
    InSettings(configuration::Open),
    InProgram(programs::Open),
}

/// What is known of a line beside its text.
#[derive(Clone, Copy)]
struct Context {
    kind: Kind,
    /// Whether it stands in a text of markup.
    is_markup: bool,
    /// Whether its `value` is that of a secret.
    is_value: bool,
}

/// What of a line may be told, and whether a value was left out of it that was in no line before.
pub(super) struct Told<'l> {
    pub(super) text: &'l str,
    pub(super) is_first: bool,
}

impl Secrets {
    /// For a text of this kind, with the lines whose `value` is that of a secret.
    pub(super) fn of(kind: Kind, values: BTreeSet<usize>) -> Self {
        Self {
            kind,
            values,
            lines: 0,
            is_markup: None,
            text: Reader::default(),
            comment: Reader::default(),
            count: 0,
        }
    }

    /// The part of the next line that is of no secret.
    pub(super) fn read<'l>(&mut self, line: &'l str) -> Told<'l> {
        let is_value = self.values.contains(&self.lines);
        self.lines += 1;
        let begins = line.trim_start_matches('\u{feff}').trim_start();
        if self.is_markup.is_none() && !begins.is_empty() {
            self.is_markup = Some(begins.starts_with('<'));
        }
        let context = Context {
            kind: self.kind,
            is_markup: self.is_markup == Some(true),
            is_value,
        };
        let told = if let Some(told) = self.text.go_on(line) {
            told
        } else if let Some(body) = comment(line, self.kind) {
            let known = self.comment.go_on(body);
            known.unwrap_or_else(|| self.comment.read(body, context))
        } else {
            self.comment = Reader::default();
            self.text.read(line, context)
        };
        self.count += usize::from(told.is_first);
        told
    }
}

impl Reader {
    /// Leaves out a line that is of the value of an earlier one; none when it is not.
    fn go_on<'l>(&mut self, line: &str) -> Option<Told<'l>> {
        let next = match self.open.take()? {
            Open::InSettings(open) => Open::InSettings(open.take(line)?),
            Open::InProgram(open) => match open.take(line) {
                Step::Of(open) => Open::InProgram(open),
                Step::Beside(open) => {
                    self.open = Some(Open::InProgram(open));
                    return None;
                }
                Step::Over => return None,
            },
        };
        self.open = Some(next);
        Some(Told {
            text: "",
            is_first: self.leaves_out(line),
        })
    }

    /// Reads a line that is of no earlier value.
    fn read<'l>(&mut self, line: &'l str, context: Context) -> Told<'l> {
        let Context {
            kind,
            is_markup,
            is_value,
        } = context;
        let named = match kind {
            Kind::Settings => {
                let cut = configuration::cut(line, is_markup);
                cut.map(|(before, open)| (before, Open::InSettings(open)))
            }
            Kind::Program => {
                let read = programs::read(line, self.waiting);
                self.waiting = read.waiting;
                let cut = read.cut;
                cut.map(|(before, open)| (before, Open::InProgram(open)))
            }
        };
        let beside = if is_value {
            value_setting(line).map(|setting| {
                let (before, value) = (setting.before, setting.value);
                (before, behind_value(line, before, value, kind))
            })
        } else {
            None
        };
        let key = private_key(line).map(|(before, key)| {
            let until = end_of_key(key);
            let open = match kind {
                Kind::Settings => Open::InSettings(configuration::Open::of_key(line, until)),
                Kind::Program => Open::InProgram(programs::Open::of_key(until)),
            };
            (before, open)
        });
        let cuts = key.into_iter().chain(beside).chain(named);
        let Some((before, open)) = cuts.min_by_key(|(before, _)| before.len()) else {
            return Told {
                text: line,
                is_first: false,
            };
        };
        self.open = Some(open);
        self.is_counted = false;
        let left_out = line.strip_prefix(before).unwrap_or(line);
        Told {
            text: before,
            is_first: self.leaves_out(left_out),
        }
    }

    /// Whether this is the first text of a value that could hold a word.
    fn leaves_out(&mut self, text: &str) -> bool {
        let is_first = !self.is_counted && text.contains(char::is_alphanumeric);
        self.is_counted |= is_first;
        is_first
    }
}

/// What is open behind the line of a setting that is called `value`.
fn behind_value(line: &str, before: &str, value: &str, kind: Kind) -> Open {
    match kind {
        Kind::Settings => Open::InSettings(configuration::behind_sign(line, before, value)),
        Kind::Program => {
            let sign = line.strip_prefix(before).unwrap_or_default();
            let given = if sign.starts_with(':') && !sign.starts_with(":=") {
                Given::Colon
            } else {
                Given::Equal
            };
            let is_statement = is_statement(before);
            Open::InProgram(programs::Open::behind_sign(is_statement, value, given))
        }
    }
}
