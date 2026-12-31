//! Declarations: functions, classes and what they hold.

use std::collections::HashMap;

use tree_sitter::Node;
use yw_code_model::digest::Digest;
use yw_code_model::facts::{
    Declaration, DeclarationKind, LocalId, NamePath, Parameter, Visibility,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Term, TermKind};

use super::super::outline::{Kind, parameter_name};
use super::super::terms;
use super::super::written::{is_builtin, is_dunder, keeps, only, parts, standard};
use super::annotations::Depth;
use super::classes::{Attribute, MOST_WRITES};
use super::flow::Closer;
use super::{Declared, Reader};
use crate::parts::scopes::Reach;

/// A function that the walk is inside of.
pub(super) struct Frame<'t> {
    declaration: Option<LocalId>,
    /// What the returns give.
    pub(super) returns: Vec<Term>,
    pub(super) yields: bool,
    /// The name by which a method names its object or its class.
    pub(super) receiver: Option<&'t str>,
    is_async: bool,
    is_property: bool,
    /// Whether it is the method that makes its object.
    pub(super) is_constructor: bool,
    annotated: Option<Term>,
    /// The attributes of its object of which a check was reached, each with the types that it may be
    /// of beside what its class gives it.
    pub(super) checked: HashMap<&'t str, Vec<Term>>,
    /// The types that annotations state of its variables.
    pub(super) annotations: HashMap<&'t str, Term>,
}

/// What a decorator means for what it stands on.
#[derive(Default)]
struct Decorated<'t> {
    is_property: bool,
    is_static: bool,
    is_class_method: bool,
    is_overload: bool,
    /// The property that it adds a way of writing to.
    adds_to: Option<&'t str>,
}

/// A type parameter that can be seen, with its bounds.
#[derive(Debug)]
pub(super) struct TypeParameter {
    pub(super) name: String,
    pub(super) bounds: Vec<NamePath>,
    /// Whether it is a variable of the file, which is declared where that is given its value.
    pub(super) is_variable: bool,
}

impl<'t> Reader<'t, '_> {
    /// Adds a declaration; its parts are not read yet.
    pub(super) fn declare(
        &mut self,
        kind: DeclarationKind,
        name_node: Node<'t>,
        extent: Node<'t>,
        nodes: usize,
    ) -> Option<LocalId> {
        let name = self.source.name(name_node)?;
        let site = self.source.site(self.source.span(name_node))?;
        let extent = self.source.span(extent);
        let is_held = self.block_kind() == Kind::Class;
        let at_module = self.holder().is_none();
        let is_held_name = !(name.starts_with("__") && !name.ends_with("__")) && name != "__init__";
        let conditions = if at_module {
            self.standing.conditions()
        } else {
            Vec::new()
        };
        let can_be_replaced = matches!(kind, DeclarationKind::Method | DeclarationKind::Field);
        let id = self.facts.declare(Declaration {
            id: LocalId(0),
            container: self.holder(),
            module: Vec::new(),
            name: name.to_owned(),
            generics: Vec::new(),
            kind,
            visibility: self.visibility(name, at_module),
            test: self.file.is_test,
            replaceable: is_held && can_be_replaced && is_held_name,
            rebound: false,
            on_type: false,
            conditions,
            site,
            extent,
            signature: Digest::of(&[]),
            body: Digest::of(&[]),
            tokens: 0,
            result: terms::unknown(extent),
            parameters: Vec::new(),
            supertypes: Vec::new(),
            target: None,
            contract: None,
            attributes: Vec::new(),
        })?;
        self.told.declarations.push(Declared {
            nodes: vec![nodes],
            more: Vec::new(),
        });
        Some(id)
    }

    fn visibility(&self, name: &str, at_module: bool) -> Visibility {
        let listed = self.outline.listed.as_ref().filter(|_| at_module);
        match listed {
            Some(listed) if listed.contains(name) => Visibility::Public,
            Some(_) => Visibility::Private,
            None if name.starts_with('_') && (at_module || !is_dunder(name)) => Visibility::Private,
            None => Visibility::Public,
        }
    }

    /// What a decorator is called, with the module that brings it, when the text says so.
    fn decorator_name(&self, expression: Node<'t>) -> (Option<String>, &'t str) {
        let expression = expression
            .child_by_field_name("function")
            .filter(|_| expression.kind() == "call")
            .unwrap_or(expression);
        if let Some((module, name)) = self.library(expression) {
            return (Some(module), name);
        }
        (None, self.source.text(expression))
    }

    /// A decorator that may not give back what it stands on leaves a gap, and the name below it may
    /// stand for something else.
    ///
    /// Tells whether the decorator is read: one that only names its property adds nothing.
    pub(super) fn meet_decorator(&mut self, node: Node<'t>) -> bool {
        let Some(expression) = only(node) else {
            return true;
        };
        if self.property_of(expression).is_some() {
            return false;
        }
        if !self.keeps_what_it_decorates(expression) {
            self.gap(GapReason::DynamicRegistration, self.source.span(node));
            self.is_wrapped = true;
        }
        true
    }

    /// Whether a decorator is one of the language or of its library that gives back what it stands on.
    pub(super) fn keeps_what_it_decorates(&self, expression: Node<'t>) -> bool {
        let (module, name) = self.decorator_name(expression);
        match &module {
            Some(module) => keeps(Some(module), name),
            None => keeps(None, name) && is_builtin(name),
        }
    }

    fn property_of(&self, expression: Node<'t>) -> Option<&'t str> {
        let object = expression.child_by_field_name("object")?;
        let attribute = expression.child_by_field_name("attribute")?;
        if !matches!(self.source.text(attribute), "setter" | "deleter" | "getter") {
            return None;
        }
        let name = self.source.text(object);
        let class = self.classes.last()?;
        class.fields.contains_key(name).then_some(name)
    }

    fn decorators(&self, above: Option<Node<'t>>) -> Decorated<'t> {
        let mut decorated = Decorated::default();
        let above = above.filter(|above| above.kind() == "decorated_definition");
        let all = above.map(parts).unwrap_or_default();
        let all = all.into_iter().filter(|child| child.kind() == "decorator");
        for expression in all.filter_map(only) {
            let (module, name) = self.decorator_name(expression);
            let module = module.as_deref().map(standard);
            match (module, name) {
                (None, "property") | (Some("functools"), "cached_property") => {
                    decorated.is_property = true;
                }
                (None, "staticmethod") => decorated.is_static = true,
                (None, "classmethod") => decorated.is_class_method = true,
                (Some("typing"), "overload") => decorated.is_overload = true,
                _ => {}
            }
            decorated.adds_to = decorated.adds_to.or_else(|| self.property_of(expression));
        }
        decorated
    }

    /// Whether a function of this name stands in the block without the mark of an overload.
    fn has_implementation(&self, name: &str) -> bool {
        let block = self
            .blocks
            .last()
            .and_then(|block| self.outline.block(*block));
        let own = block.and_then(|block| block.bindings.get(name));
        own.is_some_and(|own| own.has_implementation)
    }

    /// The type parameters that stand in brackets behind a name. They can be seen from here on, also in
    /// each other's bounds.
    pub(super) fn type_parameters(&mut self, list: Option<Node<'t>>) -> Vec<String> {
        let mut names = Vec::new();
        let mut stated = Vec::new();
        for one in list.map(parts).unwrap_or_default() {
            let inner = only(one).filter(|_| one.kind() == "type").unwrap_or(one);
            let (name, bound) = match inner.kind() {
                "constrained_type" => {
                    let mut sides = parts(inner).into_iter();
                    let name = sides.next().and_then(only);
                    (name, sides.next())
                }
                "splat_type" => (only(inner), None),
                _ => (Some(inner), None),
            };
            if let Some(name) = name.and_then(|name| self.source.name(name)) {
                let bounds = self.bounds(bound);
                names.push(name.to_owned());
                self.generics.push(TypeParameter {
                    name: name.to_owned(),
                    bounds,
                    is_variable: false,
                });
            }
            stated.extend(bound);
        }
        for bound in stated {
            self.annotation(bound, Depth::TOLD);
        }
        names
    }

    pub(super) fn enter_function(&mut self, node: Node<'t>, above: Option<Node<'t>>) {
        let decorated = self.decorators(above);
        let outer = above.filter(|above| above.kind() == "decorated_definition");
        let whole = outer.unwrap_or(node);
        let is_wrapped = std::mem::take(&mut self.is_wrapped);
        let Some(name_node) = node.child_by_field_name("name") else {
            return;
        };
        let name = self.source.text(name_node);
        let block_id = self.blocks.last().copied().unwrap_or_default();
        let is_method = self.block_kind() == Kind::Class;
        if matches!(name, "__getattr__" | "__getattribute__") && is_method {
            self.gap(GapReason::DynamicRegistration, self.source.span(name_node));
        }
        let block = self.outline.block(block_id);
        let is_rebound = is_wrapped || block.is_some_and(|block| block.is_rebound(name));
        let is_signature = decorated.is_overload && self.has_implementation(name);
        let joined = decorated
            .adds_to
            .filter(|adds_to| *adds_to == name)
            .and_then(|name| self.classes.last()?.fields.get(name))
            .map(|attribute| attribute.id)
            .or_else(|| {
                let same = self.overload_heads.get(&(block_id, name));
                same.copied().filter(|_| decorated.is_overload)
            });
        let declaration = if is_signature {
            None
        } else if let Some(joined) = joined {
            if let Some(told) = usize::try_from(joined.0)
                .ok()
                .and_then(|at| self.told.declarations.get_mut(at))
            {
                told.nodes.push(whole.id());
            }
            Some(joined)
        } else {
            let kind = match (is_method, decorated.is_property) {
                (true, true) => DeclarationKind::Field,
                (true, false) => DeclarationKind::Method,
                (false, _) => DeclarationKind::Function,
            };
            let id = self.declare(kind, name_node, whole, whole.id());
            if let Some(id) = id {
                if decorated.is_overload {
                    self.overload_heads.insert((block_id, name), id);
                }
                if decorated.is_property {
                    self.properties.insert(id);
                }
                if decorated.is_property
                    && let Some(class) = self.classes.last_mut()
                {
                    let attribute = Attribute {
                        id,
                        statement: node.id(),
                        is_given: false,
                        is_by_methods: false,
                    };
                    class.fields.insert(name, attribute);
                }
                if let Some(more) = self.overloads.remove(&(block_id, name))
                    && let Some(told) = self.told.declarations.last_mut()
                {
                    told.more = more;
                }
            }
            id
        };
        // A function that only adds to a property may stand under a decorator of its own.
        if let Some(own) = declaration.and_then(|id| self.facts.declaration(id)) {
            own.rebound |= is_rebound;
        }
        let is_first = joined.is_none();
        let receiver = self
            .outline
            .block(node.id())
            .and_then(|block| block.receiver);
        let is_nested = self.block_kind() == Kind::Function;
        let declaration_of_source = declaration.is_some();
        if let Some(id) = declaration {
            self.sources.push(id);
        }
        let kept_generics = self.generics.len();
        let names = self.type_parameters(node.child_by_field_name("type_parameters"));
        self.defaults(node);
        // Annotations too are read around the function: its own names mean nothing in them.
        let stated = self.stated_by_parameters(node);
        let annotated = node.child_by_field_name("return_type");
        let annotated = annotated.map(|written| self.annotation(written, Depth::TOLD));
        self.blocks.push(node.id());
        if is_nested {
            self.scopes.fork();
            self.scopes.branch();
            self.scopes.open(Reach::Closure);
        } else {
            self.scopes.open(Reach::Function);
        }
        self.bind_names(node.id());
        let parameters = self.parameters(node, receiver, decorated.is_class_method, stated);
        if is_signature {
            let more = self.overloads.entry((block_id, name)).or_default();
            more.extend(parameters.iter().map(|parameter| parameter.term.clone()));
            more.extend(annotated.clone());
            more.truncate(MOST_WRITES);
        }
        let declaration = declaration.filter(|_| is_first);
        if let Some(own) = declaration.and_then(|id| self.facts.declaration(id)) {
            own.generics = names;
            own.parameters = parameters;
        }
        let is_async = node.child(0).is_some_and(|first| first.kind() == "async");
        self.frames.push(Frame {
            declaration,
            returns: Vec::new(),
            yields: false,
            receiver,
            is_async,
            is_property: decorated.is_property,
            is_constructor: is_method && name == "__init__",
            annotated,
            checked: HashMap::new(),
            annotations: HashMap::new(),
        });
        self.closers.push((
            node.id(),
            Closer::Function {
                generics: kept_generics,
                is_nested,
                has_source: declaration_of_source,
            },
        ));
    }

    /// Reads the default values, which run where the function stands.
    fn defaults(&mut self, function: Node<'t>) {
        let parameters = function.child_by_field_name("parameters");
        for parameter in parameters.map(parts).unwrap_or_default() {
            if let Some(value) = parameter.child_by_field_name("value") {
                self.evaluate(value);
            }
        }
    }

    /// The types that annotations state of the parameters, one for each of them.
    fn stated_by_parameters(&mut self, function: Node<'t>) -> Vec<Option<Term>> {
        let list = function.child_by_field_name("parameters");
        let mut stated = Vec::new();
        for parameter in list.map(parts).unwrap_or_default() {
            let written = parameter.child_by_field_name("type");
            stated.push(written.map(|written| self.annotation(written, Depth::TOLD)));
        }
        stated
    }

    /// Declares every name that a block of code binds, before it has a value.
    pub(super) fn bind_names(&mut self, node: usize) {
        let Some(block) = self.outline.block(node) else {
            return;
        };
        let mut names: Vec<&str> = block
            .bindings
            .keys()
            .copied()
            .filter(|name| !block.globals.contains(name) && !block.nonlocals.contains(name))
            .collect();
        names.sort_unstable();
        for name in names {
            self.scopes.bind(name, None);
        }
    }

    /// The parameters of a function with the types that are stated of them, without the one for the
    /// object of a method.
    fn parameters(
        &mut self,
        function: Node<'t>,
        receiver: Option<&str>,
        is_class_method: bool,
        stated: Vec<Option<Term>>,
    ) -> Vec<Parameter> {
        let list = function.child_by_field_name("parameters");
        let mut found = Vec::new();
        let list = list.map(parts).unwrap_or_default().into_iter().zip(stated);
        for (position, (parameter, annotation)) in list.enumerate() {
            let Some(name_node) = parameter_name(parameter) else {
                continue;
            };
            let name = self.source.text(name_node);
            let at = self.source.span(name_node);
            let is_receiver = position == 0 && receiver == Some(name);
            let splat = match parameter.kind() {
                "typed_parameter" => only(parameter).map_or("", |inner| inner.kind()),
                kind => kind,
            };
            let term = if is_receiver {
                let this = terms::stated(TermKind::This, at);
                if is_class_method {
                    terms::class(this)
                } else {
                    this
                }
            } else {
                let term = annotation.clone().unwrap_or_else(|| terms::unknown(at));
                match splat {
                    "list_splat_pattern" => terms::tuple_of_any(term, at),
                    "dictionary_splat_pattern" => {
                        let key = terms::builtin("str", at);
                        terms::nameless("dict", vec![key, term], at)
                    }
                    _ => term,
                }
            };
            self.scopes.assign(name, term.clone());
            self.local(name, at, term.clone());
            if annotation.is_some()
                && let Some(block) = self.blocks.last()
            {
                self.annotated.insert((*block, name));
            }
            if !is_receiver && let Some(name) = self.source.name(name_node) {
                found.push(Parameter {
                    name: name.to_owned(),
                    term,
                });
            }
        }
        found
    }

    /// Ends a function: states what it gives.
    pub(super) fn leave_function(&mut self, generics: usize, is_nested: bool, has_source: bool) {
        self.generics.truncate(generics);
        self.blocks.pop();
        self.scopes.close();
        if is_nested {
            self.scopes.branch();
            self.scopes.join();
        }
        let Some(frame) = self.frames.pop() else {
            return;
        };
        if has_source {
            self.sources.pop();
        }
        let Some(own) = frame.declaration.and_then(|id| self.facts.declaration(id)) else {
            return;
        };
        let at = own.extent;
        let result = match frame.annotated {
            Some(annotated) => annotated,
            None if frame.yields => terms::unknown(at),
            None => {
                terms::union(frame.returns, at).map_or_else(|| terms::unknown(at), terms::inferred)
            }
        };
        own.result = if frame.is_async && !frame.is_property {
            terms::coroutine(result, at)
        } else {
            result
        };
    }
}
