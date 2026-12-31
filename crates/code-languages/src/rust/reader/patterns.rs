//! Patterns: what they bind, and what they name.

use tree_sitter::Node;
use yw_code_model::facts::{NamePath, ReferenceRole};
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::names::{PathSoFar, Use};
use super::{Reader, terms};
use crate::rust::library::name_in;
use crate::rust::outline::{ItemKind, Shape, Space};
use crate::rust::written::{Segment, Written, is_type_name};

impl<'t> Reader<'t, '_> {
    /// Binds the variables of a pattern to the parts of a value of this type. Without a type they
    /// wait for their first value.
    pub(super) fn bind(&mut self, pattern: Node<'t>, term: Option<Term>) {
        if pattern.has_error() {
            self.broken(pattern);
            return;
        }
        let mut waiting = vec![(pattern, term)];
        while let Some((node, term)) = waiting.pop() {
            let at = self.source.span(node);
            let start = waiting.len();
            match node.kind() {
                "identifier" => self.bind_name(node, term),
                "self" => self.bind_variable("self", at, term),
                "scoped_identifier" => self.name_value(node, at),
                "range_pattern" => {
                    for side in ["left", "right"] {
                        let own = node.child_by_field_name(side);
                        if let Some(own) = own.filter(|own| own.kind().ends_with("identifier")) {
                            self.name_value(own, at);
                        }
                    }
                }
                "macro_invocation" => self.hidden_macro(node),
                "mut_pattern" | "ref_pattern" | "reference_pattern" | "or_pattern"
                | "generic_pattern" => {
                    for child in parts(node) {
                        waiting.push((child, term.clone()));
                    }
                }
                "captured_pattern" => {
                    let mut children = parts(node).into_iter();
                    if let Some(name) = children.next() {
                        let rest = children.next();
                        let is_rest = rest.is_some_and(|rest| rest.kind() == REST);
                        let own = if is_rest {
                            Some(terms::unknown(at))
                        } else {
                            term.clone()
                        };
                        waiting.push((name, own));
                        waiting.extend(rest.map(|rest| (rest, term)));
                    }
                }
                "tuple_pattern" => {
                    waiting.extend(parted(parts(node), &known(term, at), at));
                }
                "slice_pattern" => {
                    let element = terms::element(known(term, at), at);
                    let children = parts(node).into_iter();
                    waiting.extend(children.map(|child| (child, Some(element.clone()))));
                }
                "tuple_struct_pattern" => {
                    let mut children = parts(node);
                    let named = node.child_by_field_name("type");
                    children.retain(|child| Some(*child) != named);
                    let value = known(term, at);
                    let held = named.and_then(|named| self.held_by(named, &value, at));
                    waiting.extend(match held {
                        Some(Held::Whole(held)) => children
                            .into_iter()
                            .map(|child| (child, Some(held.clone())))
                            .collect(),
                        Some(Held::Parts(of)) => parted(children, &of, at),
                        None => parted(children, &terms::unknown(at), at),
                    });
                }
                "struct_pattern" => waiting.extend(self.fields(node, &known(term, at), at)),
                _ => {}
            }
            // The last one is read first, and the text is to be gone through in its order.
            if let Some(added) = waiting.get_mut(start..) {
                added.reverse();
            }
        }
    }

    /// Binds a name, unless it is that of a constant or of something else that a value can be.
    fn bind_name(&mut self, node: Node<'t>, term: Option<Term>) {
        let at = self.source.span(node);
        let Some(name) = Segment::of(node, self.source) else {
            self.broken(node);
            return;
        };
        let leads = self.leads(&Written::single(name), Space::Value);
        let is_value = match leads
            .item()
            .and_then(|item| self.lookup.outline().items.get(item))
        {
            Some(item) => matches!(
                item.kind,
                ItemKind::Constant(_) | ItemKind::Struct(Shape::Unit)
            ),
            None => is_type_name(name.name) || self.lookup.member(&leads).is_some(),
        };
        if is_value {
            self.value_named(&PathSoFar::of(name), Use::Read, at);
        } else {
            self.bind_variable(name.name, at, term);
        }
    }

    fn bind_variable(&mut self, name: &str, at: Span, term: Option<Term>) {
        if self.is_quiet {
            return;
        }
        self.scopes.bind(name, term.clone());
        self.state_local(name, at, term.unwrap_or_else(|| terms::unknown(at)));
    }

    /// States the use of a constant or a variant without parts.
    fn name_value(&mut self, node: Node<'t>, at: Span) {
        if let Some(path) = self.plain_path(node) {
            self.value_named(&path, Use::Read, at);
        }
    }

    /// A path as a pattern names it.
    fn plain_path(&mut self, node: Node<'t>) -> Option<PathSoFar<'t>> {
        let Some(written) = Written::of(node, self.source) else {
            self.broken(node);
            return None;
        };
        let mut path = PathSoFar::starting(None, written.absolute);
        for segment in written.segments {
            path.push(segment);
        }
        Some(path)
    }

    /// What the parts of a pattern like `Some(x)` are taken of.
    fn held_by(&mut self, named: Node<'t>, value: &Term, at: Span) -> Option<Held> {
        let path = self.plain_path(named)?;
        let last = path.path.segments.last()?.name;
        if matches!(last, "Some" | "Ok" | "Err") && self.is_of_library(&path) {
            self.value_named(&path, Use::Read, at);
            return Some(Held::Whole(if last == "Err" {
                terms::second(value, at)
            } else {
                terms::element(value.clone(), at)
            }));
        }
        let own = self.type_named(&path, ReferenceRole::Value, false);
        Some(Held::Parts(nearer(value, own)))
    }

    /// Whether a variant is one of `Option` or `Result`.
    fn is_of_library(&self, path: &PathSoFar<'t>) -> bool {
        let written = &path.path;
        let is_known =
            |own: &NamePath, names: &[&str]| name_in(own).is_some_and(|name| names.contains(&name));
        if let [.., owner, _] = written.segments.as_slice() {
            let own = self.path_of_type(&Written::single(*owner));
            return is_known(&own, &["Option", "Result"]);
        }
        let leads = self.leads(written, Space::Value);
        let own = self.lookup.path(&leads, "", &[]);
        is_known(&own, &["Some", "Ok", "Err"])
    }

    fn fields(&mut self, node: Node<'t>, value: &Term, at: Span) -> Vec<(Node<'t>, Option<Term>)> {
        let own = node
            .child_by_field_name("type")
            .and_then(|named| self.plain_path(named))
            .map(|path| self.type_named(&path, ReferenceRole::Type, false));
        let receiver = own.map_or_else(|| terms::unknown(at), |own| nearer(value, own));
        let mut waiting = Vec::new();
        for field in parts(node) {
            let name = field.child_by_field_name("name");
            let Some(name) = name.and_then(|name| Segment::of(name, self.source)) else {
                continue;
            };
            let at = self.source.span(name.node);
            self.refer_to_member(ReferenceRole::Field, name, receiver.clone());
            let term = Some(terms::member(receiver.clone(), name.name, at));
            match field.child_by_field_name("pattern") {
                Some(pattern) => waiting.push((pattern, term)),
                None => self.bind_variable(name.name, at, term),
            }
        }
        waiting
    }
}

/// What a pattern takes apart.
enum Held {
    /// The one part has this type.
    Whole(Term),
    /// Each part is a member of this type.
    Parts(Term),
}

const REST: &str = "remaining_field_pattern";

/// The patterns inside a pattern.
fn parts(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|child| child.is_named() && !child.is_extra() || child.kind() == "_")
        .filter(|child| !matches!(child.kind(), "mutable_specifier" | "type_arguments"))
        .collect()
}

/// Each pattern with the part of a type that stands at its position. Behind `..` the position is
/// known only when the number of all parts is.
fn parted<'t>(patterns: Vec<Node<'t>>, of: &Term, at: Span) -> Vec<(Node<'t>, Option<Term>)> {
    let count = patterns.len();
    let whole = terms::tuple_parts(of).map(<[Term]>::len);
    let mut is_behind = false;
    let mut parted = Vec::with_capacity(count);
    for (position, pattern) in patterns.into_iter().enumerate() {
        if pattern.kind() == REST {
            is_behind = true;
            continue;
        }
        let position = if is_behind {
            whole.and_then(|whole| (whole + position).checked_sub(count))
        } else {
            Some(position)
        };
        let term = position.map_or_else(
            || terms::unknown(at),
            |position| terms::part(of.clone(), position, at),
        );
        parted.push((pattern, Some(term)));
    }
    parted
}

fn known(term: Option<Term>, at: Span) -> Term {
    term.unwrap_or_else(|| terms::unknown(at))
}

/// Of the type of a value and the type that a pattern names the one that says more: the value's has
/// the arguments of a generic type.
fn nearer(value: &Term, named: Term) -> Term {
    match (&value.kind, &named.kind) {
        (TermKind::Named { path, .. }, TermKind::Named { path: own, .. })
            if path.name() == own.name() =>
        {
            value.clone()
        }
        _ => named,
    }
}
