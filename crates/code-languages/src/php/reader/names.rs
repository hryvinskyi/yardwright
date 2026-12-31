//! Names of classes and constants, imports, and the types that `self`, `static` and `parent` mean.

use tree_sitter::Node;
use yw_code_model::facts::{Import, NamePath, ReferenceRole, Target};
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::types::of_language;
use super::values::Value;
use super::{Gives, Reader, terms};
use crate::parts::limits::is_name;
use crate::parts::walk::Open;
use crate::php::names::{NameKind, Written};
use crate::php::written::{is_identifier, last_name, literal, used};

/// The words that stand for a class by where they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Relative {
    Own,
    Static,
    Parent,
}

impl Relative {
    pub(super) fn of(word: &str) -> Option<Self> {
        if word.eq_ignore_ascii_case("self") {
            Some(Self::Own)
        } else if word.eq_ignore_ascii_case("static") {
            Some(Self::Static)
        } else if word.eq_ignore_ascii_case("parent") {
            Some(Self::Parent)
        } else {
            None
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// Where a name leads from here.
    pub(super) fn leads(&self, written: &Written<'_>, kind: NameKind) -> NamePath {
        self.outline.spaces.get(self.space).map_or_else(
            || NamePath {
                candidates: Vec::new(),
                written: written.name().to_owned(),
            },
            |space| space.leads(written, kind, &self.outline.declared),
        )
    }

    /// States a name that stands in the text, and gives where it leads.
    pub(super) fn refer_to(
        &mut self,
        node: Node<'t>,
        kind: NameKind,
        role: ReferenceRole,
    ) -> NamePath {
        let written = Written::of(self.source.text(node));
        let path = self.leads(&written, kind);
        let at = self.source.span(last_name(node));
        self.refer(role, written.name(), Target::Path(path.clone()), at);
        path
    }

    /// The type that a word stands for by where it is written.
    pub(super) fn relative(&self, word: Relative, at: Span) -> Term {
        let Some(class) = self.classes.last() else {
            return terms::unknown(at);
        };
        match (word, &class.own) {
            (Relative::Own, Some(own)) => terms::named(own.clone(), Vec::new(), at),
            // A trait stands for the class that uses it.
            (Relative::Own, None) | (Relative::Static, _) => terms::stated(TermKind::This, at),
            (Relative::Parent, _) => terms::stated(TermKind::Parent, at),
        }
    }

    /// The type before `::` that a word stands for. The parent is told by itself, because its
    /// members run for the same object.
    pub(super) fn relative_scope(&self, node: Node<'t>) -> Term {
        let at = self.source.span(node);
        match Relative::of(self.source.text(node)) {
            Some(Relative::Parent) => self.relative(Relative::Parent, at),
            Some(word) => terms::class(self.relative(word, at)),
            None => terms::unknown(at),
        }
    }

    /// The type that a name of a class stands for, which is stated as such.
    fn type_named(&mut self, node: Node<'t>, role: ReferenceRole) -> Term {
        let at = self.source.span(node);
        let text = self.source.text(node);
        if let Some(word) = Relative::of(text) {
            return self.relative(word, at);
        }
        if let Some(term) = of_language(text, at) {
            return term;
        }
        let path = self.refer_to(node, NameKind::Class, role);
        terms::named(path, Vec::new(), at)
    }

    /// Reads a name by what it is of the node above it.
    pub(super) fn name(
        &mut self,
        left: &Open<'t, Gives<'t>>,
        above: &Open<'t, Gives<'t>>,
    ) -> Option<Gives<'t>> {
        let node = left.node;
        let around = above.node;
        let is_first = around.start_byte() == node.start_byte();
        match around.kind() {
            "named_type" | "attribute" => {
                Some(Gives::Type(self.type_named(node, ReferenceRole::Type)))
            }
            "object_creation_expression" => Some(Gives::Type(self.made(node))),
            "scoped_call_expression" | "scoped_property_access_expression"
                if left.field == Some("scope") =>
            {
                let own = self.type_named(node, ReferenceRole::Type);
                Some(Gives::Type(as_scope(own)))
            }
            "class_constant_access_expression" if is_first => {
                let member = around.child(around.child_count().saturating_sub(1));
                let is_name =
                    member.is_some_and(|own| self.source.text(own).eq_ignore_ascii_case("class"));
                let role = if is_name {
                    ReferenceRole::Value
                } else {
                    ReferenceRole::Type
                };
                let own = self.type_named(node, role);
                Some(Gives::Type(as_scope(own)))
            }
            "class_constant_access_expression" => None,
            "binary_expression"
                if left.field == Some("right") && self.operator(around) == "instanceof" =>
            {
                Some(Gives::Type(self.type_named(node, ReferenceRole::Type)))
            }
            "const_element" if is_first => None,
            // `get` or `set`.
            "property_hook" if left.field != Some("body") => None,
            "goto_statement" | "function_definition" | "function_call_expression"
                if left.field != Some("arguments") =>
            {
                None
            }
            _ if matches!(left.field, Some("name" | "alias")) => None,
            _ => Gives::value(self.constant(node)),
        }
    }

    /// The type of what `new` makes of a name. Which class `static` is, only a closed class tells.
    fn made(&mut self, node: Node<'t>) -> Term {
        let text = self.source.text(node);
        let at = self.source.span(node);
        let Some(word) = Relative::of(text) else {
            return self.type_named(node, ReferenceRole::Call);
        };
        let path = self.classes.last().and_then(|class| match word {
            Relative::Own => class.own.clone(),
            Relative::Static => class.own.clone().filter(|_| class.is_closed),
            Relative::Parent => class.parent.clone(),
        });
        if let Some(path) = path {
            self.refer(ReferenceRole::Call, text, Target::Path(path), at);
        }
        self.relative(word, at)
    }

    /// A constant that is read. Its value is as fixed as a text that is written out.
    fn constant(&mut self, node: Node<'t>) -> Value<'t> {
        let at = self.source.span(node);
        let text = self.source.text(node);
        let is_magic = text.starts_with("__") && text.ends_with("__");
        let term = if is_magic {
            terms::unknown(at)
        } else {
            let path = self.refer_to(node, NameKind::Constant, ReferenceRole::Value);
            terms::value_of(path, at)
        };
        Value {
            is_fixed: true,
            ..Value::of(term, at)
        }
    }

    pub(super) fn operator(&self, node: Node<'t>) -> &'t str {
        let operator = node.child_by_field_name("operator");
        operator.map_or("", |operator| self.source.text(operator))
    }

    /// States what a `use` at the top of the file takes in.
    pub(super) fn take_in(&mut self, node: Node<'t>) {
        for own in used(node, self.source) {
            let text = format!("\\{}", own.path.join("\\"));
            let path = self.leads(&Written::of(&text), own.kind);
            let at = self.source.span(own.node);
            let Some(site) = self.source.site(at) else {
                continue;
            };
            self.refer(
                ReferenceRole::Import,
                self.source.text(own.node),
                Target::Path(path.clone()),
                at,
            );
            self.facts.import(Import {
                name: Some(own.name.to_owned()).filter(|name| is_name(name)),
                exported: false,
                path,
                everything: false,
                conditions: Vec::new(),
                site,
            });
        }
    }

    /// The name that a member is taken by: written as such, or as a text between braces. None when
    /// the program makes it while it runs.
    pub(super) fn member_name(&self, node: Node<'t>) -> Option<(&'t str, Span)> {
        if node.kind() == "name" {
            return Some((self.source.text(node), self.source.span(node)));
        }
        let own = literal(node, self.source)?;
        let at = self.source.between(own.start, own.start + own.text.len());
        is_identifier(own.text).then_some((own.text, at))
    }
}

/// A type before `::`. The parent is told by itself.
fn as_scope(term: Term) -> Term {
    if term.kind == TermKind::Parent {
        term
    } else {
        terms::class(term)
    }
}
