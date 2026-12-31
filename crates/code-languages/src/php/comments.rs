//! What the comments before a declaration or a statement say of types.
//!
//! Nothing holds a program to its comments, so every type here is an assumed one.

mod types;

use std::collections::HashSet;

use tree_sitter::Node;
use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::written::is_identifier;
use crate::parts::comments::{Tag, TagsBegin, tags};
use crate::parts::source::Source;
use crate::parts::terms;
use types::Types;

/// Says what a name in a comment stands for.
pub(super) type Meaning<'m> = dyn Fn(&str, Span) -> Term + 'm;

/// The tags of a comment, each with the text behind it.
#[derive(Debug, Default, Clone)]
pub(super) struct Comment<'t> {
    tags: Vec<Told<'t>>,
}

/// A tag, and whether it is for a tool that reads more than the common tags say.
#[derive(Debug, Clone, Copy)]
struct Told<'t> {
    tag: Tag<'t>,
    is_special: bool,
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
        let found = tags(source.text(node), node.start_byte(), TagsBegin::Lines).into_iter();
        let tags = found.map(|tag| {
            let common = ["phpstan-", "psalm-"]
                .iter()
                .find_map(|tool| tag.name.strip_prefix(tool));
            let name = common.unwrap_or(tag.name);
            Told {
                tag: Tag { name, ..tag },
                is_special: common.is_some(),
            }
        });
        Self {
            tags: tags.collect(),
        }
    }

    fn named(&self, names: &'static [&'static str]) -> impl Iterator<Item = &Tag<'t>> {
        // What a tool is told comes last, so that it counts where both speak of one name.
        let all = |special| {
            let tags = self.tags.iter();
            let tags = tags.filter(move |own| own.is_special == special);
            tags.map(|own| &own.tag)
                .filter(|tag| names.contains(&tag.name))
        };
        all(false).chain(all(true))
    }

    /// The parameters of the function, by name.
    pub(super) fn parameters(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Said<'t>>> {
        let mut said = Vec::new();
        let mut names = Vec::new();
        for tag in self.named(&["param"]) {
            let mut own = NameFirst::of(tag, source, meaning);
            // `$id Product identifier` describes the parameter and states no type.
            if own.is_alone {
                names.append(&mut own.names);
                said.extend(own.said);
            } else {
                said.push(typed_first(tag, source, meaning, &mut names));
            }
        }
        Heard { said, names }
    }

    /// The variables or the property that the comment states. Of a variable the name may stand
    /// before the type; a name without a type states nothing.
    pub(super) fn variables(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Said<'t>>> {
        let mut said = Vec::new();
        let mut names = Vec::new();
        for tag in self.named(&["var"]) {
            let first = tag.text.split_whitespace().next().unwrap_or_default();
            let mut own = NameFirst::of(tag, source, meaning);
            // `$this` is a type too, behind which a description may stand.
            let is_name = first.starts_with('$') && (first != "$this" || own.is_alone);
            if is_name {
                names.append(&mut own.names);
                said.extend(own.said);
            } else {
                said.push(typed_first(tag, source, meaning, &mut names));
            }
        }
        Heard { said, names }
    }

    /// What the function gives.
    pub(super) fn result(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Option<Term>> {
        let mut said = None;
        let mut names = Vec::new();
        for tag in self.named(&["return"]) {
            said = Some(typed_first(tag, source, meaning, &mut names).term);
        }
        Heard { said, names }
    }

    /// The parameters of the type that is declared, in their order.
    pub(super) fn templates(&self) -> Vec<Template<'t>> {
        let mut found: Vec<Template<'t>> = Vec::new();
        let mut names = HashSet::new();
        for Told { tag, .. } in &self.tags {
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

/// What a tag states when the name in it stands before the type.
struct NameFirst<'t> {
    said: Option<Said<'t>>,
    /// Whether it states a type and says nothing more on the line of that.
    is_alone: bool,
    names: Vec<&'t str>,
}

impl<'t> NameFirst<'t> {
    fn of(tag: &Tag<'t>, source: &Source<'t>, meaning: &Meaning<'_>) -> Self {
        let mut types = Types::new(tag.text, tag.start, source, meaning);
        let name = types.variable();
        let term = types.read().filter(|_| name.is_some());
        Self {
            is_alone: term.is_some() && types.ends_line(),
            said: term.map(|term| Said { name, term }),
            names: types.names,
        }
    }
}

/// What a tag states whose type stands before the name.
fn typed_first<'t>(
    tag: &Tag<'t>,
    source: &Source<'t>,
    meaning: &Meaning<'_>,
    names: &mut Vec<&'t str>,
) -> Said<'t> {
    let mut types = Types::new(tag.text, tag.start, source, meaning);
    let term = types.read();
    let name = term.is_some().then(|| types.variable()).flatten();
    names.append(&mut types.names);
    let term = term.unwrap_or_else(|| terms::unknown(tag.span(source)));
    Said { name, term }
}
