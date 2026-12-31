//! Types as the text writes them.

use tree_sitter::Node;
use yw_code_model::facts::{MOST_NAME_BYTES, ReferenceRole};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::names::{PathSoFar, Start, is_kept};
use super::{Gives, Reader, only, taken, terms};
use crate::parts::walk::Open;
use crate::rust::library::{is_marker, name_in};
use crate::rust::written::Segment;

/// The traits of `impl A + B` or `dyn A + B`, as far as they were read.
#[derive(Debug, Default)]
pub(in crate::rust) struct Bounds {
    /// Whether any type under the traits is meant, and not a value of which only they are known.
    is_any: bool,
    terms: Vec<Term>,
}

/// Whether a node of this kind is a type or a part of one.
pub(super) fn is_type(kind: &str) -> bool {
    matches!(
        kind,
        "primitive_type"
            | "type_identifier"
            | "scoped_type_identifier"
            | "generic_type"
            | "generic_type_with_turbofish"
            | "reference_type"
            | "pointer_type"
            | "tuple_type"
            | "unit_type"
            | "never_type"
            | "array_type"
            | "abstract_type"
            | "dynamic_type"
            | "bounded_type"
            | "function_type"
            | "higher_ranked_trait_bound"
            | "qualified_type"
            | "bracketed_type"
            | "type_binding"
            | "type_arguments"
            | "trait_bounds"
    )
}

impl<'t> Reader<'t, '_> {
    pub(super) fn leave_type(
        &mut self,
        left: Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Gives<'t> {
        let node = left.node;
        let gives = self.type_of(left, above);
        if let Gives::Term(_) = &gives
            && node.has_error()
        {
            let at = self.source.span(node);
            return Gives::Term(Term::unknown(GapReason::GrammarError, Some(at)));
        }
        gives
    }

    fn type_of(
        &mut self,
        mut left: Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Gives<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let around = above.map_or("", |above| above.node.kind());
        let term = match node.kind() {
            "primitive_type" => terms::builtin(self.source.text(node), at),
            "unit_type" => terms::builtin("()", at),
            "never_type" => terms::builtin("!", at),
            "type_identifier" => {
                let Some(name) = Segment::of(node, self.source) else {
                    return Gives::Term(terms::unknown(at));
                };
                return self.path_read(PathSoFar::of(name), left.field, above);
            }
            "scoped_type_identifier" => {
                let Some(path) = self.path_with_name(&mut left) else {
                    return Gives::Term(terms::unknown(at));
                };
                return self.path_read(path, left.field, above);
            }
            "generic_type" | "generic_type_with_turbofish" => {
                let Some(path) = path_with_arguments(&mut left, "type") else {
                    return Gives::Term(terms::unknown(at));
                };
                return self.path_read(path, left.field, above);
            }
            "reference_type" | "higher_ranked_trait_bound" | "type_binding" => {
                taken(&mut left, "type", self.source)
            }
            "pointer_type" => {
                let inner = taken(&mut left, "type", self.source);
                terms::nameless("*_", vec![inner], at)
            }
            // Without a comma the brackets only hold a type together.
            "tuple_type" if node.child_count() == 3 => only(&mut left, self.source),
            "tuple_type" => terms::tuple(types_in(left), at),
            "array_type" => terms::slice(taken(&mut left, "element", self.source), at),
            "function_type" => {
                let result = if node.child_by_field_name("return_type").is_some() {
                    taken(&mut left, "return_type", self.source)
                } else {
                    terms::builtin("()", at)
                };
                terms::function(result, at, Origin::Declared)
            }
            "abstract_type" | "dynamic_type" | "bounded_type" => {
                let bounds = bounds(left);
                if around == "bounded_type" || matches!(around, "abstract_type" | "dynamic_type") {
                    return Gives::Bounds(bounds);
                }
                self.type_under(bounds, node)
            }
            "bracketed_type" => {
                let start = match left.parts.pop().map(|part| part.gives) {
                    Some(Gives::Terms(both)) => {
                        let mut both = both.into_iter();
                        both.next().map(|own| Start {
                            own,
                            of_trait: both.next(),
                        })
                    }
                    Some(gives) => gives.term().map(|own| Start {
                        own,
                        of_trait: None,
                    }),
                    None => None,
                };
                return Gives::Path(PathSoFar::starting(start, false));
            }
            "qualified_type" => {
                let own = taken(&mut left, "type", self.source);
                let of_trait = taken(&mut left, "alias", self.source);
                return Gives::Terms(vec![own, of_trait]);
            }
            "type_arguments" => return Gives::Terms(types_in(left)),
            _ => return Gives::Nothing,
        };
        Gives::Term(term)
    }

    /// Hands a path on to the node above it, or says which type it is.
    fn path_read(
        &mut self,
        path: PathSoFar<'t>,
        field: Option<&str>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Gives<'t> {
        if is_kept(above, field) {
            return Gives::Path(path);
        }
        let around = above.map(|above| above.node);
        let is_header = around.is_some_and(|node| node.kind() == "impl_item");
        let is_supertype = is_header && field == Some("trait")
            || around.is_some_and(|node| self.supertraits.contains(&node.id()));
        let role = if is_supertype {
            ReferenceRole::Supertype
        } else {
            ReferenceRole::Type
        };
        Gives::Term(self.type_named(&path, role, !is_header))
    }

    /// The path in front of `::` with the name behind it.
    pub(super) fn path_with_name(&self, left: &mut Open<'t, Gives<'t>>) -> Option<PathSoFar<'t>> {
        let name = left.node.child_by_field_name("name")?;
        let mut path = match left.parts.pop() {
            Some(part) => match part.gives {
                Gives::Path(path) => path,
                Gives::Nothing
                | Gives::Never
                | Gives::Term(_)
                | Gives::Terms(_)
                | Gives::Method(..)
                | Gives::Bounds(_) => return None,
            },
            None => PathSoFar::starting(None, true),
        };
        path.push(Segment::of(name, self.source)?);
        Some(path)
    }

    /// The type that stands under these traits.
    fn type_under(&self, bounds: Bounds, node: Node<'t>) -> Term {
        let at = self.source.span(node);
        let Bounds { is_any, mut terms } = bounds;
        if terms.iter().any(|term| !is_mark(term)) {
            terms.retain(|term| !is_mark(term));
        }
        let is_single = terms.len() == 1;
        // What is known of the library's traits is what they give.
        let is_known = |term: &Term| {
            matches!(term.kind, TermKind::Function { .. })
                || matches!(&term.kind, TermKind::Named { path, arguments }
                    if name_in(path).is_some() && !arguments.is_empty())
        };
        if is_single && (!is_any || terms.first().is_some_and(is_known)) || !is_any {
            let first = terms.into_iter().next();
            return first.unwrap_or_else(|| terms::unknown(at));
        }
        let words: Vec<&str> = self.source.text(node).split_whitespace().collect();
        let name = words.join(" ");
        let end = name.floor_char_boundary(MOST_NAME_BYTES);
        let bounds = terms.iter().filter_map(terms::name_of).cloned().collect();
        let kind = TermKind::Parameter {
            name: name.get(..end).unwrap_or_default().to_owned(),
            bounds,
        };
        terms::stated(kind, at)
    }
}

/// A path with the arguments behind its last name.
pub(super) fn path_with_arguments<'t>(
    left: &mut Open<'t, Gives<'t>>,
    field: &str,
) -> Option<PathSoFar<'t>> {
    let mut path = None;
    let mut arguments = Vec::new();
    for part in left.parts.drain(..) {
        match part.gives {
            Gives::Path(own) if part.field == Some(field) => path = Some(own),
            Gives::Terms(terms) => arguments = terms,
            Gives::Path(_)
            | Gives::Nothing
            | Gives::Never
            | Gives::Term(_)
            | Gives::Method(..)
            | Gives::Bounds(_) => {}
        }
    }
    let mut path = path?;
    if let Some(last) = path.arguments.last_mut() {
        *last = arguments;
    }
    Some(path)
}

/// The types that the children of a node gave.
fn types_in(left: Open<'_, Gives<'_>>) -> Vec<Term> {
    let parts = left.parts.into_iter();
    parts.filter_map(|part| part.gives.term()).collect()
}

fn bounds(left: Open<'_, Gives<'_>>) -> Bounds {
    let mut bounds: Option<Bounds> = None;
    let is_any = left.node.kind() == "abstract_type";
    for part in left.parts {
        match part.gives {
            Gives::Bounds(own) => match &mut bounds {
                Some(bounds) => {
                    bounds.is_any |= own.is_any;
                    bounds.terms.extend(own.terms);
                }
                None => bounds = Some(own),
            },
            Gives::Term(term) => bounds.get_or_insert_default().terms.push(term),
            Gives::Nothing
            | Gives::Never
            | Gives::Terms(_)
            | Gives::Path(_)
            | Gives::Method(..) => {}
        }
    }
    let mut bounds = bounds.unwrap_or_default();
    bounds.is_any |= is_any;
    bounds
}

fn is_mark(term: &Term) -> bool {
    terms::name_of(term)
        .and_then(name_in)
        .is_some_and(is_marker)
}
