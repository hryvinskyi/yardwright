//! Classes, with what they hold and stand under.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;
use yw_code_model::facts::{
    DeclarationKind, LocalId, ReferenceRole, Supertype, SupertypeRole, Target,
};
use yw_code_model::place::Span;
use yw_code_model::terms::{MOST_TERM_NODES, Term, TermKind};

use super::super::outline::{FieldSite, Shape};
use super::super::terms;
use super::super::written::{is_builtin, only, parts, standard};
use super::Reader;
use super::annotations::Depth;
use super::flow::Closer;
use super::items::TypeParameter;
use super::names::{Meaning, nowhere};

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
    /// Whether only methods give it, so that no annotation of theirs states its type firmly.
    pub(super) is_by_methods: bool,
}

/// A class that the walk is inside of.
pub(super) struct ClassFrame<'t> {
    pub(super) name: &'t str,
    /// The attributes that are declared, with the statement that each was declared by.
    pub(super) fields: HashMap<&'t str, Attribute>,
    pub(super) types: HashMap<&'t str, FieldTypes>,
    /// The attributes that the constructor gives the object whichever way it goes.
    pub(super) given: HashSet<&'t str>,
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
        let block = self.outline.block(block_id);
        let is_rebound = is_wrapped || block.is_some_and(|block| block.is_rebound(name));
        let declaration = self.declare(DeclarationKind::Type, name_node, whole, whole.id());
        if let Some(id) = declaration {
            self.sources.push(id);
        }
        let kept_generics = self.generics.len();
        let mut names = self.type_parameters(node.child_by_field_name("type_parameters"));
        let supertypes = self.bases(node, &mut names);
        if let Some(own) = declaration.and_then(|id| self.facts.declaration(id)) {
            own.generics = names;
            own.supertypes = supertypes;
            own.rebound = is_rebound;
        }
        self.blocks.push(node.id());
        self.classes.push(ClassFrame {
            name,
            fields: HashMap::new(),
            types: HashMap::new(),
            given: HashSet::new(),
        });
        let may_inherit = self.may_inherit(node);
        if let Some(shape) = self.outline.class(node.id()) {
            if let Some(class) = self.classes.last_mut() {
                class.given.clone_from(&shape.by_constructor);
            }
            self.declare_fields(shape, may_inherit);
        }
        self.closers.push((
            node.id(),
            Closer::Class {
                generics: kept_generics,
                has_source: declaration.is_some(),
            },
        ));
    }

    /// Whether a class stands under one that may have a member of any name.
    fn may_inherit(&self, class: Node<'t>) -> bool {
        let list = class.child_by_field_name("superclasses");
        let bases = list.map(parts).unwrap_or_default().into_iter();
        let mut bases = bases.filter(|base| base.kind() != "keyword_argument");
        bases.any(|base| {
            let written = base
                .child_by_field_name("value")
                .filter(|_| base.kind() == "subscript")
                .unwrap_or(base);
            // These have no members that an attribute could be meant for.
            let is_bare = self.library(written).is_some_and(|(module, name)| {
                matches!(
                    (standard(&module), name),
                    ("typing", "Protocol" | "Generic") | ("abc", "ABC")
                )
            });
            !is_bare && self.source.text(written) != "object"
        })
    }

    /// Declares the attributes of a class, so that its methods find them.
    fn declare_fields(&mut self, shape: &Shape<'t>, may_inherit: bool) {
        for site in &shape.fields {
            let is_always_given =
                shape.by_constructor.contains(site.name) || shape.by_body.contains(site.name);
            let site = if shape.methods.contains(site.name) {
                // Beside a method only what the constructor always gives the object is an attribute
                // of its own. A property is written to by its own function, which makes none.
                let given = shape.given.get(site.name).filter(|_| {
                    shape.by_constructor.contains(site.name)
                        && !shape.properties.contains(site.name)
                });
                let Some(given) = given else {
                    continue;
                };
                given
            } else {
                site
            };
            // Where an object may be left without it, the name means what a class above has.
            self.declare_field(*site, may_inherit && !is_always_given, false);
        }
        if !may_inherit {
            return;
        }
        for site in &shape.by_methods {
            let is_declared = self
                .classes
                .last()
                .is_some_and(|class| class.fields.contains_key(site.name));
            if !is_declared && !shape.methods.contains(site.name) {
                self.declare_field(*site, true, true);
            }
        }
    }

    fn declare_field(&mut self, site: FieldSite<'t>, is_rebound: bool, is_by_methods: bool) {
        let id = self.declare(
            DeclarationKind::Field,
            site.at,
            site.statement,
            site.statement.id(),
        );
        let Some(id) = id else {
            return;
        };
        if let Some(own) = self.facts.declaration(id) {
            own.rebound = is_rebound;
        }
        self.told.marks.declarations.insert(site.statement.id());
        self.told.marks.names.insert(site.at.id());
        // The value of an assignment, or of the `setattr` that does the same.
        let arguments = site.statement.child_by_field_name("arguments");
        let value = site
            .statement
            .child_by_field_name("right")
            .or_else(|| arguments.and_then(|arguments| parts(arguments).get(2).copied()));
        if let Some(value) = value {
            self.told.marks.bodies.insert(value.id());
        }
        if let Some(class) = self.classes.last_mut() {
            let attribute = Attribute {
                id,
                statement: site.statement.id(),
                is_given: true,
                is_by_methods,
            };
            class.fields.insert(site.name, attribute);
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
                let result = types.result(own.extent);
                own.result = if attribute.is_by_methods {
                    terms::inferred(result)
                } else {
                    result
                };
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
                        self.generics.push(TypeParameter {
                            name: own.to_owned(),
                            bounds,
                            is_variable: true,
                        });
                    }
                }
                if name == "Generic" {
                    for argument in arguments {
                        self.annotation(argument, Depth::TOLD);
                    }
                    continue;
                }
            }
            if self.source.text(written) == "object" {
                continue;
            }
            let (path, last) = match written.kind() {
                "identifier" | "attribute" => {
                    let told = self.type_path(written);
                    // What is taken of anything but a name is read as every other expression.
                    if told.1.is_none() {
                        self.evaluate(written);
                    }
                    told
                }
                _ => {
                    self.evaluate(written);
                    (nowhere(self.source.text(written)), None)
                }
            };
            self.tell_owners(written);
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
        if !matches!(inner.kind(), "identifier" | "generic_type") {
            self.write_through_type(inner, right);
            return;
        }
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
        let kept = self.generics.len();
        let parameters = parts(inner).into_iter();
        let mut parameters = parameters.filter(|part| part.kind() == "type_parameter");
        self.type_parameters(parameters.next());
        let term = self.annotation(right, Depth::TOLD);
        self.generics.truncate(kept);
        if let Some(own) = id.and_then(|id| self.facts.declaration(id)) {
            own.result = term;
        }
        if id.is_some() {
            self.sources.pop();
        }
    }

    /// `type(self).name = value`, which the grammar takes for an alias of a type. Python takes it
    /// for one only when a name follows `type`, so this writes into what `type` gives.
    fn write_through_type(&mut self, target: Node<'t>, value: Node<'t>) {
        if let Some(value) = only(value) {
            self.evaluate(value);
        }
        // With an annotation the grammar holds the two together.
        let target = Some(target)
            .filter(|target| target.kind() != "constrained_type")
            .or_else(|| only(target).and_then(only));
        let Some(target) = target else {
            return;
        };
        let object = target.child_by_field_name("object").and_then(only);
        let attribute = target.child_by_field_name("attribute");
        let (Some(object), Some(attribute)) = (object, attribute) else {
            return;
        };
        if !self.is_receiver(object)
            || !matches!(self.meaning("type", object.start_byte()), Meaning::Builtin)
        {
            return;
        }
        let name = self.source.text(attribute);
        let at = self.source.span(attribute);
        let class = terms::class(terms::stated(TermKind::This, at));
        self.doubt(&class, name);
        let target = Target::Member {
            receiver: class,
            name: name.to_owned(),
        };
        self.refer(ReferenceRole::Field, name, target, at);
    }

    /// Marks the methods and the classes inside a class that are given another value in or through
    /// it, and the properties that are given one through the class.
    pub(super) fn settle_doubts(&mut self) {
        if self.doubts.is_empty() {
            return;
        }
        for id in (0..self.told.declarations.len()).filter_map(|id| u32::try_from(id).ok()) {
            let Some(own) = self.facts.declaration(LocalId(id)) else {
                continue;
            };
            // What an object is given, the function of a property takes.
            let needs_the_class = self.properties.contains(&LocalId(id));
            if !needs_the_class
                && !matches!(own.kind, DeclarationKind::Method | DeclarationKind::Type)
            {
                continue;
            }
            let (container, name) = (own.container, own.name.clone());
            let class = container.and_then(|container| self.facts.declaration(container));
            let class = class.map(|class| class.name.clone());
            let written = class.and_then(|class| self.doubts.get(&(class, name)));
            if written.is_some_and(|through_the_class| *through_the_class || !needs_the_class)
                && let Some(own) = self.facts.declaration(LocalId(id))
            {
                own.rebound = true;
            }
        }
    }
}
