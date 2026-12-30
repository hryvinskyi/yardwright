//! What the comments before a declaration or a statement say of types.
//!
//! Nothing holds a program to its comments, so every type here is an assumed one.

mod types;

use std::collections::HashSet;

use tree_sitter::Node;
use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::written::is_identifier;
use crate::parts::source::Source;
use crate::parts::terms;
use types::Types;

/// Says what a name in a comment stands for.
pub(super) type Meaning<'m> = dyn Fn(&str, Span) -> Term + 'm;

/// The tags of a comment, each with the text behind it.
#[derive(Debug, Default, Clone)]
pub(super) struct Comment<'t> {
    tags: Vec<Tag<'t>>,
}

#[derive(Debug, Clone, Copy)]
struct Tag<'t> {
    /// Without the name of the tool that it is for.
    name: &'t str,
    /// Whether it is for a tool that reads more than the common tags say.
    is_special: bool,
    text: &'t str,
    /// Where the text starts in the file.
    start: usize,
    /// Where the tag starts in the file.
    tag_start: usize,
}

/// What is said of one name.
#[derive(Debug, Clone)]
pub(super) struct Said<'t> {
    pub(super) name: Option<&'t str>,
    pub(super) term: Term,
}

/// A parameter of a type.
#[derive(Debug, Clone, Copy)]
pub(super) struct Template<'t> {
    pub(super) name: &'t str,
    /// The type that every argument for it stands under.
    pub(super) bound: Option<&'t str>,
}

/// A member that only the comment of a class tells of.
#[derive(Debug, Clone)]
pub(super) struct Member<'t> {
    pub(super) is_method: bool,
    pub(super) name: &'t str,
    pub(super) at: Span,
    pub(super) extent: Span,
    pub(super) result: Term,
}

/// What a comment says, with the names that it writes.
#[derive(Debug)]
pub(super) struct Heard<'t, T> {
    pub(super) said: T,
    pub(super) names: Vec<&'t str>,
}

impl<'t> Comment<'t> {
    /// The tags of a comment that is there for tools; none of any other.
    pub(super) fn of(node: Node<'t>, source: &Source<'t>) -> Self {
        let text = source.text(node);
        let Some(inner) = text
            .strip_prefix("/**")
            .map(|rest| rest.strip_suffix("*/").unwrap_or(rest))
        else {
            return Self::default();
        };
        let mut tags: Vec<Tag<'t>> = Vec::new();
        let first = node.start_byte() + 3;
        let mut line_start = 0;
        let mut open: Option<(usize, usize)> = None;
        for line in inner.split_inclusive('\n') {
            let said =
                line.trim_start_matches(|letter: char| letter.is_whitespace() || letter == '*');
            if said.starts_with('@') {
                let at = line_start + (line.len() - said.len());
                if let Some((from, _)) = open.replace((at, at)) {
                    tags.extend(tag(inner, from, at, first));
                }
            }
            line_start += line.len();
        }
        if let Some((from, _)) = open {
            tags.extend(tag(inner, from, inner.len(), first));
        }
        Self { tags }
    }

    fn named(&self, names: &'static [&'static str]) -> impl Iterator<Item = &Tag<'t>> {
        // What a tool is told comes last, so that it counts where both speak of one name.
        let all = |special| {
            let tags = self.tags.iter();
            tags.filter(move |tag| tag.is_special == special && names.contains(&tag.name))
        };
        all(false).chain(all(true))
    }

    /// The parameters of the function, by name.
    pub(super) fn parameters(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Said<'t>>> {
        self.said(&["param"], source, meaning)
    }

    /// The variables or the property that the comment states.
    pub(super) fn variables(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Said<'t>>> {
        self.said(&["var"], source, meaning)
    }

    fn said(
        &self,
        tags: &'static [&'static str],
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Said<'t>>> {
        let mut said: Vec<Said<'t>> = Vec::new();
        let mut names = Vec::new();
        for tag in self.named(tags) {
            let mut types = Types::new(tag.text, tag.start, source, meaning);
            let term = types.read();
            let name = term.is_some().then(|| types.variable()).flatten();
            names.append(&mut types.names);
            let term = term.unwrap_or_else(|| terms::unknown(tag.span(source)));
            said.push(Said { name, term });
        }
        Heard { said, names }
    }

    /// What the function gives.
    pub(super) fn result(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Option<Term>> {
        let heard = self.said(&["return"], source, meaning);
        Heard {
            said: heard.said.into_iter().last().map(|said| said.term),
            names: heard.names,
        }
    }

    /// The parameters of the type that is declared, in their order.
    pub(super) fn templates(&self) -> Vec<Template<'t>> {
        let mut found: Vec<Template<'t>> = Vec::new();
        let mut names = HashSet::new();
        for tag in &self.tags {
            if !tag.name.starts_with("template") {
                continue;
            }
            let mut words = tag.text.split_whitespace();
            let Some(name) = words.next().filter(|name| is_identifier(name)) else {
                continue;
            };
            let bound = words
                .next()
                .filter(|word| matches!(*word, "of" | "as"))
                .and_then(|_| words.next())
                .filter(|bound| {
                    bound
                        .split('\\')
                        .all(|part| part.is_empty() || is_identifier(part))
                });
            if names.insert(name) {
                found.push(Template { name, bound });
            }
        }
        found
    }

    /// The members that only this comment tells of.
    pub(super) fn members(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Member<'t>>> {
        let mut said = Vec::new();
        let mut names = Vec::new();
        for tag in self.named(&["property", "property-read", "property-write", "method"]) {
            let is_method = tag.name == "method";
            let mut types = Types::new(tag.text, tag.start, source, meaning);
            let found = if is_method {
                types.method()
            } else {
                let term = types.read();
                term.and_then(|term| Some((types.variable()?, types.last(), term)))
            };
            names.append(&mut types.names);
            if let Some((name, at, result)) = found {
                said.push(Member {
                    is_method,
                    name,
                    at,
                    extent: source.between(tag.tag_start, tag.end()),
                    result,
                });
            }
        }
        Heard { said, names }
    }
}

impl Tag<'_> {
    const fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn span(&self, source: &Source<'_>) -> Span {
        source.between(self.start, self.end())
    }
}

/// The tag between two places of a comment.
fn tag(inner: &str, from: usize, to: usize, first: usize) -> Option<Tag<'_>> {
    let whole = inner.get(from..to)?.trim_end();
    let word = whole.split(|letter: char| letter.is_whitespace()).next()?;
    let name = word.strip_prefix('@')?;
    let common = ["phpstan-", "psalm-"]
        .iter()
        .find_map(|tool| name.strip_prefix(tool));
    Some(Tag {
        name: common.unwrap_or(name),
        is_special: common.is_some(),
        text: whole.strip_prefix(word)?,
        start: first + from + word.len(),
        tag_start: first + from,
    })
}
