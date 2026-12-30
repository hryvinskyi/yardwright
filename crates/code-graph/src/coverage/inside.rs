//! Which function a line that ran is the inside of.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use yw_code_model::facts::{Declaration, DeclarationKind, FileFacts, LocalId};
use yw_code_model::names::Language;

use super::lcov::Section;

/// The functions and the methods of one file by the lines of it.
pub(super) struct Inside {
    functions: Vec<Function>,
    /// The function that each line is the inside of. Lines that are of none are left out.
    owners: BTreeMap<u32, LocalId>,
    last_line: u32,
}

struct Function {
    id: LocalId,
    /// The lines on which it can be said to begin: from what stands before its name to the name.
    head: RangeInclusive<u32>,
}

/// What a report counted of a function itself.
enum Counted {
    Ran,
    DidNotRun,
    /// Nothing, or not of this one alone.
    Unsettled,
}

impl Inside {
    pub(super) fn of(facts: &FileFacts, text: &str) -> Self {
        let lines = &facts.lines;
        let line_of = |offset| lines.place(offset).map_or(1, |place| place.line);
        let mut all: Vec<&Declaration> =
            facts.declarations.iter().filter(|one| runs(one)).collect();
        // What stands in another one comes behind it.
        all.sort_by_key(|one| (one.extent.start, std::cmp::Reverse(one.extent.end)));
        let mut inside = Self {
            functions: Vec::new(),
            owners: BTreeMap::new(),
            last_line: line_of(lines.length()),
        };
        for one in all {
            let named = line_of(one.site.span.start);
            let last = line_of(one.extent.end);
            inside.functions.push(Function {
                id: one.id,
                head: line_of(one.extent.start)..=named,
            });
            if named == last {
                // The line is its own as much as it is that of whoever holds it.
                inside.owners.remove(&named);
                continue;
            }
            let Some(begins) = line_of_the_body(one, named, &facts.language, text) else {
                continue;
            };
            for line in begins.saturating_add(1)..=last {
                inside.owners.insert(line, one.id);
            }
            if is_followed(one, text) {
                inside.owners.remove(&last);
            }
        }
        inside
    }

    /// The functions that a section saw run. An error is a line that the file does not have.
    pub(super) fn ran(&self, section: &Section) -> Result<BTreeSet<LocalId>, u32> {
        let named = section.functions.iter().map(|(line, _)| *line);
        let counted = section.lines.iter().map(|(line, _)| *line);
        if let Some(line) = named.chain(counted).find(|line| *line > self.last_line) {
            return Err(line);
        }
        let calls = counts(section);
        let mut ran = BTreeSet::new();
        let mut did_not = BTreeSet::new();
        for function in &self.functions {
            match self.counted(function, &calls) {
                Counted::Ran => {
                    ran.insert(function.id);
                }
                Counted::DidNotRun => {
                    did_not.insert(function.id);
                }
                Counted::Unsettled => {}
            }
        }
        let lines = section.lines.iter().filter(|(_, times)| *times > 0);
        let owners = lines.filter_map(|(line, _)| self.owners.get(line));
        ran.extend(owners.filter(|owner| !did_not.contains(owner)));
        Ok(ran)
    }

    fn counted(&self, function: &Function, calls: &[(u32, u64)]) -> Counted {
        let own: Vec<_> = calls
            .iter()
            .filter(|(line, _)| function.head.contains(line))
            .collect();
        if own.is_empty() {
            return Counted::Unsettled;
        }
        if own.iter().all(|(_, times)| *times == 0) {
            return Counted::DidNotRun;
        }
        // Of two functions that begin on one line the report does not say which one it counted.
        let is_alone = |line: &u32| {
            let all = self.functions.iter();
            all.filter(|other| other.head.contains(line)).count() == 1
        };
        if own.iter().all(|(line, times)| *times > 0 && is_alone(line)) {
            Counted::Ran
        } else {
            Counted::Unsettled
        }
    }
}

/// How often the functions of a section ran, by the line that they begin at. A name that two of them
/// have says of neither how often it ran.
fn counts(section: &Section) -> Vec<(u32, u64)> {
    let mut lines: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
    for (line, name) in &section.functions {
        lines.entry(name).or_default().push(*line);
    }
    let calls = section.calls.iter();
    calls
        .filter_map(|(name, times)| match lines.get(name.as_str())?.as_slice() {
            [line] => Some((*line, *times)),
            _ => None,
        })
        .collect()
}

const fn runs(declaration: &Declaration) -> bool {
    match declaration.kind {
        DeclarationKind::Function | DeclarationKind::Method => true,
        DeclarationKind::Field
        | DeclarationKind::Constant
        | DeclarationKind::Type
        | DeclarationKind::Interface
        | DeclarationKind::Trait
        | DeclarationKind::Enum
        | DeclarationKind::Variant
        | DeclarationKind::Alias
        | DeclarationKind::Module
        | DeclarationKind::Implementation
        | DeclarationKind::Other => false,
    }
}

/// The line on which the body of a function begins. What stands before the body can run when the file is
/// loaded, as the value of a parameter does in Python. The body begins with the first brace that
/// stands in no other bracket, in Python with such a colon.
fn line_of_the_body(
    function: &Declaration,
    named: u32,
    language: &Language,
    text: &str,
) -> Option<u32> {
    let is_python = *language == Language::python();
    let opening = if is_python { ':' } else { '{' };
    let mut line = named;
    let mut depth = 0_i32;
    let mut quote = None;
    for one in part(text, function.site.span.start, function.extent.end)?.chars() {
        if one == '\n' {
            line = line.saturating_add(1);
        }
        if quote.is_some() {
            quote = quote.filter(|quote| *quote != one);
            continue;
        }
        match one {
            _ if one == opening && depth == 0 => return Some(line),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            // Elsewhere such a mark can be another thing, as that of a lifetime is.
            '"' | '\'' if is_python => quote = Some(one),
            _ => {}
        }
    }
    None
}

/// Whether anything but a comment stands behind the end of a function on its last line. Such a line can
/// be counted for what it closes besides the function.
fn is_followed(function: &Declaration, text: &str) -> bool {
    let end = u32::try_from(text.len()).unwrap_or(u32::MAX);
    let rest = part(text, function.extent.end, end);
    let rest = rest
        .and_then(|rest| rest.lines().next())
        .unwrap_or_default();
    let rest = rest.trim_start();
    !(rest.is_empty() || rest.starts_with('#') || rest.starts_with("//"))
}

fn part(text: &str, from: u32, to: u32) -> Option<&str> {
    text.get(usize::try_from(from).ok()?..usize::try_from(to).ok()?)
}
