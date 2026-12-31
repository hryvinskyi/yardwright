//! Types: those that the code states, and those that comments speak of.

use std::collections::HashMap;

use yw_code_model::facts::NamePath;
use yw_code_model::place::Span;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::names::Relative;
use super::{Gives, Reader, terms};
use crate::parts::source::Source;
use crate::parts::walk::Open;
use crate::php::comments::{Comment, Heard, Meaning};
use crate::php::names::{NameKind, Written};

/// The types that the language names itself, in whatever case they are written.
const OF_LANGUAGE: [&str; 13] = [
    "array", "bool", "callable", "false", "float", "int", "iterable", "mixed", "never", "object",
    "string", "true", "void",
];

/// A type that the language names itself.
pub(super) fn of_language(text: &str, at: Span) -> Option<Term> {
    if text.eq_ignore_ascii_case("null") {
        return Some(terms::null(at));
    }
    let own = OF_LANGUAGE
        .iter()
        .find(|own| text.eq_ignore_ascii_case(own));
    own.map(|own| terms::builtin(own, at))
}

impl<'t> Reader<'t, '_> {
    /// The type that a node states.
    pub(super) fn type_of(&self, left: &mut Open<'t, Gives<'t>>) -> Option<Term> {
        let node = left.node;
        let at = self.source.span(node);
        if matches!(node.kind(), "primitive_type" | "bottom_type") {
            return of_language(self.source.text(node), at);
        }
        let mut parts = left
            .parts
            .drain(..)
            .filter_map(|part| part.gives.into_type());
        match node.kind() {
            "optional_type" => {
                let own = parts.next()?;
                terms::union([own, terms::null(at)], at)
            }
            "intersection_type" => {
                let first = parts.next()?;
                Some(parts.fold(first, |term, kept| {
                    let (term, kept) = (Box::new(term), Box::new(kept));
                    terms::stated(TermKind::Only { term, kept }, at)
                }))
            }
            "union_type" | "disjunctive_normal_form_type" | "type_list" => terms::union(parts, at),
            _ => parts.next(),
        }
    }

    /// What a name in a comment stands for here.
    fn meant(&self, name: &str, at: Span) -> Term {
        let word = name.strip_prefix('$').unwrap_or(name);
        if word == "this" {
            return terms::stated(TermKind::This, at);
        }
        if let Some(word) = Relative::of(word) {
            return self.relative(word, at);
        }
        let own = self.generics.iter().rev().find_map(|own| own.get(name));
        if let Some(bounds) = own {
            let kind = TermKind::Parameter {
                name: name.to_owned(),
                bounds: bounds.clone(),
            };
            return Term::new(kind, Some(at), Origin::Declared);
        }
        let path = self.leads(&Written::of(name), NameKind::Class);
        terms::named(path, Vec::new(), at)
    }

    /// Reads something out of a comment, and keeps the names in it to be searched for.
    pub(super) fn hear<T>(
        &mut self,
        read: impl FnOnce(&Meaning<'_>, &Source<'t>) -> Heard<'t, T>,
    ) -> T {
        let heard = read(&|name, at| self.meant(name, at), self.source);
        for name in heard.names {
            self.facts.word(Written::of(name).name());
        }
        heard.said
    }

    /// The parameters that the comment of a declaration gives to its type or function.
    pub(super) fn templates(
        &mut self,
        comment: &Comment<'t>,
    ) -> (Vec<String>, HashMap<&'t str, Vec<NamePath>>) {
        let own = comment.templates();
        let names = own.iter().map(|own| own.name.to_owned()).collect();
        let bounds = own
            .iter()
            .map(|own| {
                let bound = own
                    .bound
                    .map(|bound| self.leads(&Written::of(bound), NameKind::Class));
                (own.name, bound.into_iter().collect())
            })
            .collect();
        (names, bounds)
    }
}
