//! Classes, with what they hold and stand under.

use std::collections::HashMap;

use tree_sitter::Node;
use yw_code_model::facts::{
    DeclarationKind, LocalId, ReferenceRole, Supertype, SupertypeRole, Target,
};
use yw_code_model::place::Span;
use yw_code_model::terms::{MOST_TERM_NODES, Term};

use super::super::outline::Shape;
use super::super::terms;
use super::super::written::{is_builtin, only, parts, standard};
use super::Reader;
use super::annotations::Depth;
use super::flow::Closer;
use super::names::nowhere;

/// How many types are kept of what a name is given.
pub(super) const MOST_WRITES: usize = MOST_TERM_NODES + 1;

/// What a class is given for one of its attributes.
#[derive(Default)]
pub(super) struct FieldTypes {
    pub(super) annotated: Option<Term>,
    /// What it is given, each with whether an annotation states that.
    writes: Vec<(Term, bool)>,
}

impl FieldTypes {
    pub(super) fn write(&mut self, term: Term, is_annotated: bool) {
        if self.writes.len() < MOST_WRITES {
            self.writes.push((term, is_annotated));
        }
    }

    /// The type of the language that the attribute holds, when all that it is given agrees on one.
    pub(super) fn of_the_language(&self) -> Option<Term> {
        let given = self.writes.first().map(|(term, _)| term);
        let first = self.annotated.as_ref().or(given)?;
        let agrees =
            self.annotated.is_some() || self.writes.iter().all(|(term, _)| term.kind == first.kind);
        (agrees && terms::is_of_the_language(first)).then(|| first.clone())
    }

    /// The type that the attribute is stated to have, else that of its only value when an
    /// annotation states that one, else whatever it is given.
    fn result(self, at: Span) -> Term {
        if let Some(annotated) = self.annotated {
            return annotated;
        }
        if let [(term, true)] = self.writes.as_slice() {
            return term.clone();
        }
        let terms = self.writes.into_iter().map(|(term, _)| term);
        terms::union(terms, at).map_or_else(|| terms::unknown(at), terms::inferred)
    }
}

/// An attribute of a class that is declared.
#[derive(Clone, Copy)]
pub(super) struct Attribute {
    pub(super) id: LocalId,
    /// The statement or the definition that declared it.
    pub(super) statement: usize,
    /// Whether what it is given says its type, which a property says by itself.
    pub(super) is_given: bool,
}

/// A class that the walk is inside of.
pub(super) struct ClassFrame<'t> {
    pub(super) name: &'t str,
    /// The attributes that are declared, with the statement that each was declared by.
    pub(super) fields: HashMap<&'t str, Attribute>,
    pub(super) types: HashMap<&'t str, FieldTypes>,
}

impl<'t> Reader<'t, '_> {
    pub(super) fn enter_class(&mut self, node: Node<'t>) {
        let is_wrapped = std::mem::take(&mut self.is_wrapped);
        let above = self.above_definition.take();
        let whole = above.unwrap_or(node);
        let Some(name_node) = node.child_by_field_name("name") else {
            return;
        };
        let name = self.source.text(name_node);
        let block_id = self.blocks.last().copied().unwrap_or_default();
        let is_replaced = self
            .outline
            .block(block_id)
            .is_some_and(|block| block.is_replaced(name));
        let kind = if is_replaced {
            DeclarationKind::Constant
        } else {
            DeclarationKind::Type
        };
        let declaration = self.declare(kind, name_node, whole, whole.id());
        if let Some(id) = declaration {
            self.sources.push(id);
        }
        let kept_generics = self.generics.len();
        let mut generics = self.type_parameters(node);
        let mut names: Vec<String> = generics.iter().map(|(name, _)| name.clone()).collect();
        self.generics.append(&mut generics);
        let supertypes = self.bases(node, &mut names);
        if let Some(own) = declaration.and_then(|id| self.facts.declaration(id)) {
            own.generics = names;
            own.supertypes = supertypes;
            if is_wrapped {
                own.result = terms::unknown(own.extent);
            }
        }
        self.blocks.push(node.id());
        self.classes.push(ClassFrame {
            name,
            fields: HashMap::new(),
            types: HashMap::new(),
        });
        if let Some(shape) = self.outline.class(node.id()) {
            self.declare_fields(shape);
        }
        self.closers.push((
            node.id(),
            Closer::Class {
                generics: kept_generics,
                has_source: declaration.is_some(),
            },
        ));
    }

    /// Declares the attributes of a class, so that its methods find them.
    fn declare_fields(&mut self, shape: &Shape<'t>) {
        for site in &shape.fields {
            if shape.methods.contains(site.name) {
                continue;
            }
            let id = self.declare(
                DeclarationKind::Field,
                site.at,
                site.statement,
                site.statement.id(),
            );
            if let Some(id) = id {
                self.told.marks.declarations.insert(site.statement.id());
                self.told.marks.names.insert(site.at.id());
                if let Some(value) = site.statement.child_by_field_name("right") {
                    self.told.marks.bodies.insert(value.id());
                }
                if let Some(class) = self.classes.last_mut() {
                    let attribute = Attribute {
                        id,
                        statement: site.statement.id(),
                        is_given: true,
                    };
                    class.fields.insert(site.name, attribute);
                }
            }
        }
    }

    pub(super) fn leave_class(&mut self, generics: usize, has_source: bool) {
        self.generics.truncate(generics);
        self.blocks.pop();
        if has_source {
            self.sources.pop();
        }
        let Some(mut frame) = self.classes.pop() else {
            return;
        };
        for (name, types) in std::mem::take(&mut frame.types) {
            let Some(attribute) = frame.fields.get(name).filter(|own| own.is_given) else {
                continue;
            };
            if let Some(own) = self.facts.declaration(attribute.id)
                && own.kind == DeclarationKind::Field
            {
                own.result = types.result(own.extent);
            }
        }
    }

    /// What a class stands under, in the order of the text.
    fn bases(&mut self, class: Node<'t>, generics: &mut Vec<String>) -> Vec<Supertype> {
        let list = class.child_by_field_name("superclasses");
        let mut supertypes = Vec::new();
        for base in list.map(parts).unwrap_or_default() {
            if base.kind() == "keyword_argument" {
                if let Some(value) = base.child_by_field_name("value") {
                    self.evaluate(value);
                }
                continue;
            }
            let written = base
                .child_by_field_name("value")
                .filter(|_| base.kind() == "subscript")
                .unwrap_or(base);
            let library = self.library(written);
            let library = library.map(|(module, name)| (standard(&module) == "typing", name));
            let mut cursor = base.walk();
            let arguments: Vec<Node<'t>> = base
                .children_by_field_name("subscript", &mut cursor)
                .collect();
            if let Some((true, name @ ("Generic" | "Protocol"))) = library {
                for argument in &arguments {
                    let own = self.source.text(*argument);
                    if self.outline.type_variables.contains_key(own) {
                        generics.push(own.to_owned());
                        let bound = self.outline.type_variables.get(own).copied();
                        let bounds = self.bounds(bound.flatten());
                        self.generics.push((own.to_owned(), bounds));
                    }
                }
                if name == "Generic" {
                    continue;
                }
            }
            if self.source.text(written) == "object" {
                continue;
            }
            let (path, last) = match written.kind() {
                "identifier" | "attribute" => self.type_path(written),
                _ => {
                    self.evaluate(written);
                    (nowhere(self.source.text(written)), None)
                }
            };
            for argument in arguments {
                self.annotation(argument, Depth::TOLD);
            }
            let Some(site) = self.source.site(self.source.span(written)) else {
                continue;
            };
            let is_told = !(written.kind() == "identifier"
                && is_builtin(self.source.text(written))
                && path.candidates.is_empty());
            if let Some((name, at)) = last.filter(|_| is_told) {
                self.refer(
                    ReferenceRole::Supertype,
                    name,
                    Target::Path(path.clone()),
                    at,
                );
            }
            supertypes.push(Supertype {
                role: SupertypeRole::Extends,
                path,
                site,
            });
        }
        supertypes
    }

    /// `type Other = str`.
    pub(super) fn type_alias(&mut self, node: Node<'t>) {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        let inner = only(left).unwrap_or(left);
        let name = only(inner)
            .filter(|_| inner.kind() == "generic_type")
            .unwrap_or(inner);
        let id = self.declare(DeclarationKind::Alias, name, node, node.id());
        if id.is_some() {
            self.told.marks.declarations.insert(node.id());
            self.told.marks.names.insert(name.id());
        }
        if let Some(id) = id {
            self.sources.push(id);
        }
        let parameters: Vec<Node<'t>> = parts(inner)
            .into_iter()
            .filter(|_| inner.kind() == "generic_type")
            .skip(1)
            .flat_map(parts)
            .collect();
        let kept = self.generics.len();
        for one in parameters {
            let text = self.source.text(one);
            self.generics.push((text.to_owned(), Vec::new()));
        }
        let term = self.annotation(right, Depth::TOLD);
        self.generics.truncate(kept);
        if let Some(own) = id.and_then(|id| self.facts.declaration(id)) {
            own.result = term;
        }
        if id.is_some() {
            self.sources.pop();
        }
    }

    /// Turns the methods that are given another value into fields of nothing known.
    pub(super) fn settle_doubts(&mut self) {
        if self.doubts.is_empty() {
            return;
        }
        for id in (0..self.told.declarations.len()).filter_map(|id| u32::try_from(id).ok()) {
            let Some(own) = self.facts.declaration(LocalId(id)) else {
                continue;
            };
            if own.kind != DeclarationKind::Method {
                continue;
            }
            let (container, name) = (own.container, own.name.clone());
            let class = container.and_then(|container| self.facts.declaration(container));
            let class = class.map(|class| class.name.clone());
            if class.is_some_and(|class| self.doubts.contains(&(class, name)))
                && let Some(own) = self.facts.declaration(LocalId(id))
            {
                own.kind = DeclarationKind::Field;
                own.result = terms::unknown(own.extent);
                own.parameters.clear();
            }
        }
    }
}
