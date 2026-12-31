//! What the comments before a declaration or a value say of types in JavaScript.
//!
//! Nothing holds a program to its comments, so every type here is an assumed one.

mod types;

use tree_sitter::Node;
use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::terms;
use crate::parts::comments::{Cursor, Tag, TagsBegin, tags};
use crate::parts::source::Source;
use types::Types;

/// A name in a comment.
#[derive(Debug, Clone, Copy)]
pub(super) enum Written<'t> {
    /// As it stands, with the namespaces before it.
    Plain(&'t str),
    /// Of the module that `import('…')` names.
    Of(&'t str, &'t str),
}

/// Says what a name in a comment stands for.
pub(super) type Meaning<'m> = dyn Fn(Written<'_>, Span) -> Term + 'm;

/// The tags of a comment, each with the text behind it.
#[derive(Debug, Default, Clone)]
pub(super) struct Comment<'t> {
    tags: Vec<Tag<'t>>,
}

/// What is said of one name.
#[derive(Debug, Clone)]
pub(super) struct Said<'t> {
    pub(super) name: &'t str,
    pub(super) at: Span,
    /// The whole tag.
    pub(super) extent: Span,
    pub(super) term: Term,
}

/// What a comment says, with the names that it writes.
#[derive(Debug)]
pub(super) struct Heard<'t, T> {
    pub(super) said: T,
    pub(super) names: Vec<&'t str>,
}

/// The names of the types that a comment states.
pub(super) fn typedefs<'t>(node: Node<'t>, source: &Source<'t>) -> Vec<&'t str> {
    let comment = Comment::of(node, source);
    let own = comment.tags.iter().filter(|tag| tag.name == "typedef");
    own.filter_map(|tag| {
        let mut cursor = Cursor::new(tag.text, tag.start);
        cursor.blanks();
        cursor.skip_brackets()?;
        Some(name(&mut cursor)?.0)
    })
    .collect()
}

/// The name behind a type, and whether it may be left out: `name`, `[name]` or `[name=value]`.
fn name<'t>(cursor: &mut Cursor<'t>) -> Option<(&'t str, usize, bool)> {
    cursor.blanks();
    let is_optional = cursor.eat("[");
    cursor.blanks();
    let ends = |letter: char| !letter.is_alphanumeric() && letter != '_' && letter != '$';
    let rest = cursor.rest();
    let length = rest.find(ends).unwrap_or(rest.len());
    let from = cursor.at;
    let own = cursor.take(length)?;
    // What stands behind a dot is a part of a parameter that has a line of its own.
    (!cursor.rest().starts_with('.')).then_some((own, from, is_optional))
}

impl<'t> Comment<'t> {
    /// The tags of a comment that is there for tools; none of any other.
    pub(super) fn of(node: Node<'t>, source: &Source<'t>) -> Self {
        Self {
            tags: tags(source.text(node), node.start_byte(), TagsBegin::Words),
        }
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.tags.is_empty()
    }

    fn named(&self, names: &'static [&'static str]) -> impl Iterator<Item = &Tag<'t>> {
        self.tags.iter().filter(|tag| names.contains(&tag.name))
    }

    /// What is said of names, each with a type before it.
    fn said(
        &self,
        tags: &'static [&'static str],
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Said<'t>>> {
        let (mut said, mut names) = (Vec::new(), Vec::new());
        for tag in self.named(tags) {
            let mut types = Types::new(tag, source, meaning);
            let term = types.between_braces();
            names.append(&mut types.names);
            let mut cursor = types.cursor;
            let Some((own, from, is_optional)) = name(&mut cursor) else {
                continue;
            };
            let at = source.between(tag.start + from, tag.start + from + own.len());
            let term = term.unwrap_or_else(|| terms::unknown(at));
            let term = if is_optional {
                terms::assumed(terms::or_null(term, terms::assumed(terms::null(at)), at))
            } else {
                term
            };
            said.push(Said {
                name: own,
                at,
                extent: source.between(tag.tag_start, tag.end()),
                term,
            });
        }
        Heard { said, names }
    }

    /// The parameters of the function.
    pub(super) fn parameters(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Said<'t>>> {
        self.said(&["param", "arg", "argument"], source, meaning)
    }

    /// The types that it declares.
    pub(super) fn typedefs(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Vec<Said<'t>>> {
        self.said(&["typedef"], source, meaning)
    }

    fn one(
        &self,
        tags: &'static [&'static str],
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Option<Term>> {
        let Some(tag) = self.named(tags).last() else {
            return Heard {
                said: None,
                names: Vec::new(),
            };
        };
        let mut types = Types::new(tag, source, meaning);
        let term = types.between_braces();
        Heard {
            said: Some(term.unwrap_or_else(|| terms::unknown(tag.span(source)))),
            names: types.names,
        }
    }

    /// What the function gives.
    pub(super) fn result(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Option<Term>> {
        self.one(&["returns", "return"], source, meaning)
    }

    /// The type of the variable, the field or the value.
    pub(super) fn stated(
        &self,
        source: &Source<'t>,
        meaning: &Meaning<'_>,
    ) -> Heard<'t, Option<Term>> {
        self.one(&["type"], source, meaning)
    }
}
