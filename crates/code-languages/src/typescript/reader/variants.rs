//! The variants of a type of the file, and what tells them apart: the value of a member that each
//! has, or a member that only some have.

use std::collections::HashMap;
use std::rc::Rc;

use tree_sitter::Node;
use yw_code_model::facts::{ModuleRef, NameGround, NamePath};
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::values::{Tag, Value};
use super::{Reader, terms};
use crate::parts::checks::{Check, Checks};
use crate::parts::scopes::Narrowing;
use crate::typescript::outline::{BindingId, Kind};
use crate::typescript::written::{
    Fixed, child_of, first_child, fixed, has_token, member_name, named_children,
};

/// A type with more variants than this is not looked into.
const MOST_VARIANTS: usize = 64;

/// What was found of the types of the file.
#[derive(Debug, Default)]
pub(super) struct Shapes<'t> {
    shapes: HashMap<BindingId, Rc<Shape<'t>>>,
    /// The types that another name of a type stands for.
    aliases: HashMap<BindingId, Rc<Term>>,
}

/// The members of a class, an interface or a type of an object.
#[derive(Debug, Default)]
struct Shape<'t> {
    members: HashMap<&'t str, Own<'t>>,
    /// Whether it may have more members than its own text tells.
    is_open: bool,
}

#[derive(Debug)]
struct Own<'t> {
    /// The values that it may have; none when others are possible.
    values: Option<Vec<Fixed<'t>>>,
    is_optional: bool,
}

struct Variant<'t> {
    term: Term,
    shape: Rc<Shape<'t>>,
}

impl<'t> Reader<'t, '_> {
    /// What it says that a member has one of these values, or none of them.
    pub(super) fn told_by_tag(&mut self, tag: Tag<'t>, values: &[Fixed<'t>]) -> Checks<'t> {
        self.told_apart(tag.of, tag.at, |shape| {
            let Some(own) = shape.members.get(tag.member) else {
                return Some((true, false));
            };
            let Some(own) = &own.values else {
                return Some((true, false));
            };
            let may_be = own.iter().any(|value| values.contains(value));
            let is_surely = own.iter().all(|value| values.contains(value));
            Some((may_be, is_surely))
        })
    }

    /// What `'name' in x` says.
    pub(super) fn told_by_member(&mut self, name: &Value<'t>, of: &Value<'t>) -> Checks<'t> {
        let (Some(Fixed::Text(name)), Some(place)) = (name.fixed, of.place) else {
            return Checks::default();
        };
        self.told_apart(place, of.at, |shape| match shape.members.get(name) {
            Some(own) => Some((true, !own.is_optional)),
            None => (!shape.is_open).then_some((false, false)),
        })
    }

    /// Takes away the variants that cannot be meant, and those that surely are when it is not so.
    /// `ask` says of a variant whether it may be meant and whether it surely is.
    fn told_apart(
        &mut self,
        place: &'t str,
        at: Span,
        ask: impl Fn(&Shape<'t>) -> Option<(bool, bool)>,
    ) -> Checks<'t> {
        let Some(variants) = self.variants_of(place) else {
            return Checks::default();
        };
        let (mut others, mut meant) = (Vec::new(), Vec::new());
        for variant in variants {
            let Some((may_be, is_surely)) = ask(&variant.shape) else {
                return Checks::default();
            };
            if !may_be {
                others.push(variant.term);
            } else if is_surely {
                meant.push(variant.term);
            }
        }
        let without = |all: Vec<Term>| -> Vec<Check<'t>> {
            let removed = terms::union(all, at).into_iter();
            removed
                .map(|removed| Check {
                    name: place,
                    narrowing: Narrowing::Without(removed),
                    at,
                })
                .collect()
        };
        Checks {
            when_true: without(others),
            when_false: without(meant),
        }
    }

    /// The variants of the type of a variable; none unless the file declares each of them.
    fn variants_of(&mut self, place: &str) -> Option<Vec<Variant<'t>>> {
        let id = self.lookup(place, false)?;
        let whole = self.whole.get(&id).or_else(|| self.scopes.get(place))?;
        let mut waiting = vec![(whole.clone(), 0_usize)];
        let mut found = Vec::new();
        while let Some((term, depth)) = waiting.pop() {
            if depth > MOST_VARIANTS || found.len() + waiting.len() > MOST_VARIANTS {
                return None;
            }
            if term.kind == TermKind::Null {
                // Nobody can ask it for a member.
                continue;
            }
            if let TermKind::Without { term, .. } | TermKind::Only { term, .. } = term.kind {
                waiting.push((*term, depth + 1));
                continue;
            }
            if let TermKind::Union(parts) = term.kind {
                waiting.extend(parts.into_iter().rev().map(|part| (part, depth + 1)));
                continue;
            }
            let TermKind::Named { path, .. } = &term.kind else {
                return None;
            };
            let id = self.type_of_file(path)?;
            if let Some(alias) = self.alias(id) {
                waiting.push(((*alias).clone(), depth + 1));
                continue;
            }
            let shape = self.shape(id)?;
            found.push(Variant { term, shape });
        }
        Some(found)
    }

    /// The declaration in the file, outside every namespace, that a path leads to.
    fn type_of_file(&self, path: &NamePath) -> Option<BindingId> {
        let [own] = path.candidates.as_slice() else {
            return None;
        };
        let is_here = own.ground == NameGround::SameFile
            && matches!(&own.module, ModuleRef::Tree(parts) if parts == self.file.module);
        is_here
            .then(|| self.outline.held(0, true, &own.name))
            .flatten()
    }

    /// What another name of a type stands for; none when it is a type of its own.
    fn alias(&mut self, id: BindingId) -> Option<Rc<Term>> {
        if let Some(known) = self.shapes.aliases.get(&id) {
            return Some(Rc::clone(known));
        }
        let own = self.outline.binding(id)?;
        if !matches!(own.kind, Kind::Alias) {
            return None;
        }
        let value = own.node.child_by_field_name("value")?;
        if value.kind() == "object_type" {
            return None;
        }
        let term = Rc::new(self.type_at(value));
        self.shapes.aliases.insert(id, Rc::clone(&term));
        Some(term)
    }

    fn shape(&mut self, id: BindingId) -> Option<Rc<Shape<'t>>> {
        if let Some(known) = self.shapes.shapes.get(&id) {
            return Some(Rc::clone(known));
        }
        let own = self.outline.binding(id)?;
        let body = match own.kind {
            Kind::Class | Kind::Interface => own.node.child_by_field_name("body")?,
            Kind::Alias => own.node.child_by_field_name("value")?,
            Kind::Variable
            | Kind::Function
            | Kind::Enum
            | Kind::Namespace(_)
            | Kind::Import(_)
            | Kind::Parameter(_)
            | Kind::Said
            | Kind::Hidden => return None,
        };
        let mut shape = Shape {
            is_open: child_of(own.node, &["class_heritage", "extends_type_clause"]).is_some(),
            ..Shape::default()
        };
        for member in named_children(body) {
            let name = member
                .child_by_field_name("name")
                .or_else(|| member.child_by_field_name("property"));
            let Some(name) = name.and_then(|name| member_name(name, self.source)) else {
                // It may be named like anything.
                shape.is_open |= member.kind() != "decorator";
                continue;
            };
            // Its parameters may be fields too.
            shape.is_open |= name.text == "constructor";
            let is_optional = has_token(member, "?");
            let values = self.values_of(member).filter(|_| !is_optional);
            shape.members.insert(
                name.text,
                Own {
                    values,
                    is_optional,
                },
            );
        }
        let shape = Rc::new(shape);
        self.shapes.shapes.insert(id, Rc::clone(&shape));
        Some(shape)
    }

    /// The values that a field may have, when it can have no others.
    fn values_of(&self, member: Node<'t>) -> Option<Vec<Fixed<'t>>> {
        if let Some(own) = member.child_by_field_name("type") {
            let stated = first_child(own)?;
            let parts = self.union_parts(stated, MOST_VARIANTS).into_iter();
            return parts
                .map(|part| {
                    let own = (part.kind() == "literal_type").then(|| first_child(part));
                    fixed(own.flatten()?, self.source)
                })
                .collect();
        }
        let value = member.child_by_field_name("value")?;
        let value = has_token(member, "readonly").then(|| fixed(value, self.source));
        value.flatten().map(|value| vec![value])
    }
}
