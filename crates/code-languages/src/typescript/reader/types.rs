//! Types: those that the code states, and those that comments speak of.

use tree_sitter::Node;
use yw_code_model::facts::{ModuleRef, NameGround, NamePath, ReferenceRole, Target};
use yw_code_model::place::Span;
use yw_code_model::terms::{Call, Callee, DEEPEST_TERM, MOST_TERM_NODES, Origin, Term, TermKind};

use super::names::{Within, imported_from, nowhere, path_of_import};
use super::{Left, Reader, terms};
use crate::parts::source::Source;
use crate::typescript::comments::{Heard, Meaning, Written};
use crate::typescript::modules::module_named;
use crate::typescript::outline::{Kind, What};
use crate::typescript::written::{
    DEFAULT, child_of, first_child, is_no_expression, literal, member_name, named_children,
    own_child,
};

impl<'t> Reader<'t, '_> {
    /// The type that a node states.
    pub(super) fn type_at(&self, node: Node<'t>) -> Term {
        self.type_within(node, DEEPEST_TERM)
    }

    /// The same up to a depth. What lies deeper would be kept by no type.
    fn type_within(&self, node: Node<'t>, depth: usize) -> Term {
        let at = self.source.span(node);
        let Some(depth) = depth.checked_sub(1) else {
            return terms::unknown(at);
        };
        let first = || {
            let own = first_child(node);
            own.map_or_else(|| terms::unknown(at), |own| self.type_within(own, depth))
        };
        match node.kind() {
            "type_annotation" | "constraint" | "parenthesized_type" | "readonly_type"
            | "rest_type" => first(),
            "optional_type" | "flow_maybe_type" => terms::or_null(first(), terms::null(at), at),
            "type_identifier" | "identifier" => {
                self.type_named(self.source.text(node), Vec::new(), at)
            }
            "nested_type_identifier" => self.type_nested(node, Vec::new(), at),
            "generic_type" => self.generic(node, depth, at),
            "predefined_type" => match self.source.text(node) {
                "any" | "unknown" => terms::unknown(at),
                "void" | "undefined" => terms::null(at),
                name => terms::builtin(name, at),
            },
            "literal_type" => self.literal_type(node, at),
            "template_literal_type" => terms::builtin("string", at),
            "this_type" => terms::stated(TermKind::This, at),
            "union_type" => {
                let parts = self.union_parts(node, MOST_TERM_NODES + 1).into_iter();
                let parts = parts.map(|part| self.type_within(part, depth));
                terms::union(parts, at).unwrap_or_else(|| terms::unknown(at))
            }
            "intersection_type" => {
                let mut parts = named_children(node).into_iter();
                let (Some(term), Some(kept)) = (parts.next(), parts.next()) else {
                    return first();
                };
                let term = Box::new(self.type_within(term, depth));
                let kept = Box::new(self.type_within(kept, depth));
                terms::stated(TermKind::Only { term, kept }, at)
            }
            "array_type" => terms::array_of(first(), at),
            "tuple_type" => self.tuple_type(node, depth, at),
            "function_type" => {
                let result = node.child_by_field_name("return_type");
                let result = result.map(|own| self.type_within(own, depth));
                let result = result.unwrap_or_else(|| terms::unknown(at));
                terms::function(result, at, Origin::Declared)
            }
            "type_predicate" | "type_predicate_annotation" => terms::builtin("boolean", at),
            "asserts" | "asserts_annotation" => terms::null(at),
            "type_query" => self.type_of_value(node, at),
            "member_expression" => {
                let path = self.path_of_supertype(node).map(|(path, _)| path);
                path.map_or_else(
                    || terms::unknown(at),
                    |path| terms::named(path, Vec::new(), at),
                )
            }
            "lookup_type" => {
                let index = named_children(node).get(1).copied().and_then(first_child);
                let index = index.and_then(|own| literal(own, self.source));
                index.map_or_else(
                    || terms::unknown(at),
                    |index| terms::member(first(), index.text, at),
                )
            }
            _ => terms::unknown(at),
        }
    }

    /// The variants of a type that is written with `|`, which stand in each other, up to so many.
    pub(super) fn union_parts(&self, node: Node<'t>, most: usize) -> Vec<Node<'t>> {
        let mut found = Vec::new();
        let mut waiting = vec![node];
        while let Some(node) = waiting.pop() {
            if node.kind() != "union_type" {
                found.push(node);
                continue;
            }
            // The last variant stands beside all the others, so that they are found from the end.
            waiting.extend(named_children(node));
            if found.len() == most {
                break;
            }
        }
        found.reverse();
        found
    }

    /// `[A, B]`. With `...` in it only what may stand at any place is told.
    fn tuple_type(&self, node: Node<'t>, depth: usize, at: Span) -> Term {
        let mut has_rest = false;
        let mut parts = Vec::new();
        for part in named_children(node).into_iter().take(MOST_TERM_NODES) {
            let name = part.child_by_field_name("name");
            let own = part.child_by_field_name("type").unwrap_or(part);
            let term = self.type_within(own, depth);
            let is_rest = part.kind() == "rest_type"
                || name.is_some_and(|name| name.kind() == "rest_pattern");
            has_rest |= is_rest;
            parts.push(if is_rest {
                terms::element(&term, at)
            } else if part.kind() == "optional_parameter" {
                terms::or_null(term, terms::null(at), at)
            } else {
                term
            });
        }
        if !has_rest {
            return terms::tuple(parts, at);
        }
        let any = terms::union(parts, at);
        terms::array_of(any.unwrap_or_else(|| terms::unknown(at)), at)
    }

    fn literal_type(&self, node: Node<'t>, at: Span) -> Term {
        let own = first_child(node);
        match own.map_or("", |own| own.kind()) {
            "string" => terms::builtin("string", at),
            "number" | "unary_expression" => terms::builtin("number", at),
            "true" => terms::builtin("true", at),
            "false" => terms::builtin("false", at),
            "null" | "undefined" => terms::null(at),
            _ => terms::unknown(at),
        }
    }

    fn generic(&self, node: Node<'t>, depth: usize, at: Span) -> Term {
        let Some(name) = node.child_by_field_name("name") else {
            return terms::unknown(at);
        };
        let given = node.child_by_field_name("type_arguments");
        let given = given.map(named_children).unwrap_or_default().into_iter();
        let given = given.take(MOST_TERM_NODES);
        let given = given.map(|own| self.type_within(own, depth)).collect();
        if name.kind() == "nested_type_identifier" {
            return self.type_nested(name, given, at);
        }
        self.type_named(self.source.text(name), given, at)
    }

    pub(super) fn type_arguments(&self, node: Node<'t>) -> Vec<Term> {
        let given = node.child_by_field_name("type_arguments");
        let given = given.map(named_children).unwrap_or_default().into_iter();
        given
            .take(MOST_TERM_NODES)
            .map(|own| self.type_at(own))
            .collect()
    }

    /// The type that a name states with what is given to it.
    fn type_named(&self, name: &str, given: Vec<Term>, at: Span) -> Term {
        let known = self.lookup(name, true);
        let Some((id, own)) = known.and_then(|id| Some((id, self.outline.binding(id)?))) else {
            return terms::of_library(name, &given, at)
                .unwrap_or_else(|| terms::nameless(name, given, at));
        };
        match &own.kind {
            Kind::Parameter(bound) => {
                let bound = bound.and_then(|bound| self.path_of_bound(bound));
                let kind = TermKind::Parameter {
                    name: name.to_owned(),
                    bounds: bound.into_iter().collect(),
                };
                terms::stated(kind, at)
            }
            Kind::Class | Kind::Interface | Kind::Alias | Kind::Enum | Kind::Said => {
                terms::named(self.path(id), given, at)
            }
            Kind::Import(import) => match import.what {
                What::Named(_) => terms::named(path_of_import(import, name), given, at),
                What::Required => {
                    let path = imported_from(import.module.as_ref(), DEFAULT, name);
                    terms::named(path, given, at)
                }
                What::Whole => terms::unknown(at),
            },
            Kind::Hidden => {
                let path = Some(self.path(id)).filter(|path| !path.candidates.is_empty());
                path.map_or_else(|| terms::unknown(at), |path| terms::named(path, given, at))
            }
            Kind::Variable | Kind::Function | Kind::Namespace(_) => terms::unknown(at),
        }
    }

    /// The type that a parameter stands under. What that is given is not looked at, as it may be the
    /// parameter itself.
    fn path_of_bound(&self, bound: Node<'t>) -> Option<NamePath> {
        let own = match bound.kind() {
            "constraint" => first_child(bound)?,
            _ => bound,
        };
        let (path, name) = self.path_of_supertype(own)?;
        let id = self.lookup(self.source.text(name), true);
        let known = id.and_then(|id| self.outline.binding(id));
        let is_parameter = known.is_some_and(|own| matches!(own.kind, Kind::Parameter(_)));
        (!is_parameter).then_some(path)
    }

    /// `typeof x` where a type stands.
    fn type_of_value(&self, node: Node<'t>, at: Span) -> Term {
        let known = first_child(node).and_then(|own| match own.kind() {
            "identifier" => self.term_of(self.lookup(self.source.text(own), false)?, at),
            "member_expression" => {
                let path = self.path_of_supertype(own).map(|(path, _)| path);
                path.map(|path| terms::value_of(path, at))
            }
            _ => None,
        });
        known.unwrap_or_else(|| terms::unknown(at))
    }

    /// The type that a name with others before it states. A member of an enum is a value of it.
    fn type_nested(&self, node: Node<'t>, given: Vec<Term>, at: Span) -> Term {
        let path = self.path_of_nested(node);
        let module = node.child_by_field_name("module");
        let holder = module.filter(|_| path.candidates.is_empty());
        let holder = holder.and_then(|own| self.holder_of(self.source.text(own), at));
        match holder.map(|own| own.kind) {
            Some(TermKind::Class(of)) => *of,
            _ => terms::named(path, given, at),
        }
    }

    /// What names with dots between them stand for whose members only the graph finds in a type: an
    /// enum, or something of another file.
    fn holder_of(&self, names: &str, at: Span) -> Option<Term> {
        let mut parts = names.split('.').map(str::trim);
        if parts.clone().nth(DEEPEST_TERM).is_some() {
            return None;
        }
        let mut id = self.lookup(parts.next()?, false)?;
        loop {
            let own = self.outline.binding(id)?;
            let Some(name) = parts.next() else {
                let is_open = matches!(own.kind, Kind::Enum | Kind::Import(_));
                return self.term_of(id, at).filter(|_| is_open);
            };
            if let Kind::Import(import) = &own.kind {
                let first = match import.what {
                    What::Named(_) => terms::member(self.term_of(id, at)?, name, at),
                    What::Whole | What::Required => {
                        let path = imported_from(import.module.as_ref(), name, name);
                        terms::value_of(path, at)
                    }
                };
                return Some(parts.fold(first, |of, name| terms::member(of, name, at)));
            }
            let space = self.within_named(own)?.space?;
            id = self.outline.held(space, false, name)?;
        }
    }

    /// What names with dots between them stand under when they name a module or a namespace.
    fn within_of(&self, names: &str) -> Option<Within> {
        let mut parts = names.split('.').map(str::trim);
        let first = self.lookup(parts.next()?, false)?;
        let own = self.outline.binding(first)?;
        let mut within = match &own.kind {
            Kind::Namespace(_) | Kind::Class | Kind::Function | Kind::Enum => {
                self.within_named(own)?
            }
            Kind::Import(import) if !matches!(import.what, What::Named(_)) => {
                Within::of_module(import.module.clone()?)
            }
            Kind::Import(_)
            | Kind::Variable
            | Kind::Interface
            | Kind::Alias
            | Kind::Parameter(_)
            | Kind::Said
            | Kind::Hidden => return None,
        };
        for part in parts {
            // What another file holds in a namespace is not told apart from a class there.
            let next = self.outline.space_of_name(within.space?, part)?;
            within = self.within_space(next, false)?;
        }
        Some(within)
    }

    fn path_of_nested(&self, node: Node<'t>) -> NamePath {
        let written = self.source.text(node);
        let (Some(module), Some(name)) = (
            node.child_by_field_name("module"),
            node.child_by_field_name("name"),
        ) else {
            return nowhere(written);
        };
        let name = self.source.text(name);
        self.path_within(self.source.text(module), true, name)
            .unwrap_or_else(|| nowhere(name))
    }

    /// Where a type or a value leads that names of a module or a namespace stand before.
    fn path_within(&self, names: &str, is_type: bool, name: &str) -> Option<NamePath> {
        let within = self.within_of(names);
        let within = within.filter(|within| self.is_within(within, is_type, name))?;
        Some(match within.space {
            Some(space) => self.own_path(space, name),
            None => imported_from(Some(&within.module), name, name),
        })
    }

    /// Where a name leads that `import a = B.c` gives to something, whether that is a type or a value.
    pub(super) fn path_of_renamed(&self, target: &str) -> NamePath {
        let known = match target.rsplit_once('.') {
            Some((names, name)) => {
                let name = name.trim();
                self.path_within(names, true, name)
                    .or_else(|| self.path_within(names, false, name))
            }
            None => {
                let id = self.lookup(target, true);
                let id = id.or_else(|| self.lookup(target, false));
                id.map(|id| self.path(id))
            }
        };
        known.unwrap_or_else(|| nowhere(target))
    }

    pub(super) fn refer_to_nested_type(&mut self, node: Node<'t>) {
        let role = self.roles.remove(&node.id());
        let role = role.unwrap_or(ReferenceRole::Type);
        let text = self.source.text(node);
        let mut start = 0;
        for part in text.split('.') {
            let name = part.trim();
            let from = node.start_byte() + start + (part.len() - part.trim_start().len());
            let at = self.source.between(from, from + name.len());
            // The dot stands between what is before the name and the name.
            let before = start.checked_sub(1).and_then(|end| text.get(..end));
            start += part.len() + 1;
            if start > text.len() {
                let own = before.and_then(|before| self.target_within(before, true, name, at));
                let own = own.unwrap_or_else(|| Target::Path(nowhere(name)));
                self.refer(role, name, own, at);
                return;
            }
            let own = match before {
                None => {
                    let own = self.lookup(name, false);
                    own.map(|id| Target::Path(self.path(id)))
                }
                Some(before) => self.target_within(before, false, name, at),
            };
            match own {
                Some(own) => self.refer(ReferenceRole::Value, name, own, at),
                None => self.facts.word(name),
            }
        }
    }

    /// Where a name in a type leads that others stand before.
    fn target_within(&self, before: &str, is_type: bool, name: &str, at: Span) -> Option<Target> {
        if let Some(path) = self.path_within(before, is_type, name) {
            return Some(Target::Path(path));
        }
        let receiver = self.holder_of(before, at)?;
        Some(Target::Member {
            receiver,
            name: name.to_owned(),
        })
    }

    /// States the members that `A['x']` and `A['x' | 'y']` ask a type for.
    pub(super) fn refer_to_looked_up(&mut self, node: Node<'t>) {
        let [of, index] = named_children(node)[..] else {
            return;
        };
        let receiver = self.type_at(of);
        for own in self.union_parts(index, usize::MAX) {
            let own = first_child(own).filter(|own| own.kind() == "string");
            if let Some((name, at)) = own.and_then(|own| self.member_name(own)) {
                let goes_to = Target::Member {
                    receiver: receiver.clone(),
                    name: name.to_owned(),
                };
                self.refer(ReferenceRole::Value, name, goes_to, at);
            }
        }
    }

    /// States a name of a type, unless it is declared there or is a parameter.
    pub(super) fn refer_to_type(&mut self, left: &Left<'t>, around: Option<Node<'t>>) {
        let node = left.node;
        let role = self.roles.remove(&node.id());
        let is_declared = left.field == Some("name")
            && around.is_some_and(|around| around.kind() != "generic_type");
        if is_declared || around.is_some_and(|around| around.kind() == "infer_type") {
            return;
        }
        let (name, at) = (self.source.text(node), self.source.span(node));
        let known = self.lookup(name, true);
        let is_parameter = known.is_some_and(|id| {
            let own = self.outline.binding(id);
            own.is_some_and(|own| matches!(own.kind, Kind::Parameter(_)))
        });
        if is_parameter {
            return;
        }
        let path = match known {
            Some(id) => self.path_told(id, at),
            None => nowhere(name),
        };
        self.refer(
            role.unwrap_or(ReferenceRole::Type),
            name,
            Target::Path(path),
            at,
        );
    }

    /// The parameters of a type or a function, in their order.
    pub(super) fn generics(&self, node: Node<'t>) -> Vec<String> {
        let own = child_of(node, &["type_parameters"]);
        let own = own.map(named_children).unwrap_or_default().into_iter();
        own.filter_map(|own| self.source.name(own.child_by_field_name("name")?))
            .map(str::to_owned)
            .collect()
    }

    /// Whether waiting for a value of a type may give another one. A class of the file is no promise,
    /// and neither is what `new` makes of it.
    pub(super) fn may_be_promise(&self, term: &Term) -> bool {
        let (path, is_used) = if let TermKind::Named { path, .. } = &term.kind {
            (path, false)
        } else if let TermKind::ResultOf(Call {
            callee: Callee::Path(path),
            ..
        }) = &term.kind
        {
            (path, true)
        } else {
            let is_open = matches!(term.kind, TermKind::Parameter { .. } | TermKind::This);
            return is_open || terms::is_deferred(term);
        };
        let Some(own) = path.candidates.first() else {
            return is_used;
        };
        if own.ground != NameGround::SameFile {
            return true;
        }
        let is_of_file = matches!(&own.module, ModuleRef::Tree(parts) if parts == self.file.module);
        let known = is_of_file.then(|| self.outline.held(0, !is_used, &own.name));
        let known = known.flatten().and_then(|id| self.outline.binding(id));
        !known.is_some_and(|own| match own.kind {
            Kind::Class => true,
            Kind::Enum | Kind::Interface => !is_used,
            Kind::Variable
            | Kind::Function
            | Kind::Alias
            | Kind::Namespace(_)
            | Kind::Import(_)
            | Kind::Parameter(_)
            | Kind::Said
            | Kind::Hidden => false,
        })
    }

    /// What a name in a comment stands for here.
    fn meant(&self, name: Written<'_>, at: Span) -> Term {
        match name {
            Written::Of(module, name) => {
                let module = module_named(self.file.directory, module);
                let path = imported_from(module.as_ref(), name, name);
                terms::named(path, Vec::new(), at)
            }
            Written::Plain(name) => {
                let Some((first, last)) = name.split_once('.') else {
                    return self.type_named(name, Vec::new(), at);
                };
                let known = self.lookup(first, false);
                let own = known.and_then(|id| self.outline.binding(id));
                if let Some(Kind::Import(import)) = own.map(|own| &own.kind)
                    && !matches!(import.what, What::Named(_))
                    && member_word(last)
                {
                    let path = imported_from(import.module.as_ref(), last, name);
                    return terms::named(path, Vec::new(), at);
                }
                terms::nameless(name, Vec::new(), at)
            }
        }
    }

    /// Reads something out of a comment, and keeps the names in it to be searched for.
    pub(super) fn hear<T>(
        &mut self,
        read: impl FnOnce(&Source<'t>, &Meaning<'_>) -> Heard<'t, T>,
    ) -> T {
        let heard = read(self.source, &|name, at| self.meant(name, at));
        for name in heard.names {
            for word in name.split('.') {
                self.facts.word(word);
            }
        }
        heard.said
    }

    /// Notes what the names of a clause are for that states what a type stands under.
    pub(super) fn mark_supertypes(&mut self, clause: Node<'t>) {
        for own in named_children(clause) {
            if let Some(name) = name_of_type(own) {
                self.roles.insert(name.id(), ReferenceRole::Supertype);
            }
        }
    }

    /// Where the name leads that a clause states a type by; none when it is no name.
    pub(super) fn path_of_supertype(&self, node: Node<'t>) -> Option<(NamePath, Node<'t>)> {
        let own = name_of_type(node)?;
        let path = match own.kind() {
            "nested_type_identifier" => self.path_of_nested(own),
            "member_expression" => {
                let object = own_child(own, "object")?;
                let name = own_child(own, "property")?;
                let name = member_name(name, self.source)?.text;
                match self.module_in_type(object) {
                    Some(module) => imported_from(Some(&module), name, name),
                    None => self.path_within(self.source.text(object), false, name)?,
                }
            }
            _ => {
                let name = self.source.text(own);
                // A class is a value where another one extends it.
                let is_type = own.kind() == "type_identifier";
                match self.lookup(name, is_type) {
                    None => nowhere(name),
                    Some(id) => match &self.outline.binding(id)?.kind {
                        Kind::Import(import) if matches!(import.what, What::Required) => {
                            imported_from(import.module.as_ref(), DEFAULT, name)
                        }
                        Kind::Import(_)
                        | Kind::Variable
                        | Kind::Function
                        | Kind::Class
                        | Kind::Interface
                        | Kind::Alias
                        | Kind::Enum
                        | Kind::Namespace(_)
                        | Kind::Parameter(_)
                        | Kind::Said
                        | Kind::Hidden => self.path(id),
                    },
                }
            }
        };
        let last = own
            .child_by_field_name("name")
            .or_else(|| own_child(own, "property"));
        Some((path, last.unwrap_or(own)))
    }

    /// The module that `import('./x')` names in a type. Anywhere else it gives a promise.
    fn module_in_type(&self, node: Node<'t>) -> Option<ModuleRef> {
        let function = own_child(node, "function").filter(|_| is_no_expression(node))?;
        let arguments = own_child(node, "arguments").filter(|_| function.kind() == "import")?;
        self.module(first_child(arguments)?)
    }
}

fn member_word(name: &str) -> bool {
    !name.is_empty() && !name.contains('.')
}

/// The node of the name in a type or in what a class extends; none when it is something else.
fn name_of_type(node: Node<'_>) -> Option<Node<'_>> {
    let own = match node.kind() {
        "generic_type" => node.child_by_field_name("name")?,
        _ => node,
    };
    matches!(
        own.kind(),
        "type_identifier" | "nested_type_identifier" | "identifier" | "member_expression"
    )
    .then_some(own)
}
