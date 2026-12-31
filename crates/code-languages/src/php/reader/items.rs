//! Classes, their members, and constants.

use std::collections::HashMap;

use tree_sitter::Node;
use yw_code_model::digest::Digest;
use yw_code_model::facts::{
    Condition, Declaration, DeclarationKind, LocalId, NamePath, ReferenceRole, Supertype,
    SupertypeRole, Visibility,
};
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::flow::Opened;
use super::names::Relative;
use super::{Gives, Reader, taken, terms};
use crate::parts::limits::is_name;
use crate::parts::walk::Open;
use crate::php::comments::Comment;
use crate::php::names::{NameKind, Written, own_type};
use crate::php::written::{defined, last_name, segments, variable};

/// A class, or what is written like one, that the walk is in.
#[derive(Debug, Default)]
pub(super) struct Class<'t> {
    id: Option<LocalId>,
    /// How it is named by itself. None in a trait, whose text means the class that uses it.
    pub(super) own: Option<NamePath>,
    pub(super) parent: Option<NamePath>,
    /// Whether nothing can extend it.
    pub(super) is_closed: bool,
    is_test: bool,
    /// Its properties of which nobody states a type.
    untyped: HashMap<&'t str, LocalId>,
    /// What its own code puts into its properties.
    put: HashMap<&'t str, Vec<Term>>,
}

/// A class that is written where it is made, as it was declared.
#[derive(Debug)]
pub(super) struct Nameless {
    id: Option<LocalId>,
    own: Option<NamePath>,
}

/// What the properties or the constants of one statement have in common.
#[derive(Debug, Default)]
pub(super) struct Members {
    written: Modifiers,
    /// What a comment says of their type.
    said: Option<Term>,
    /// The type of the last one.
    pub(super) term: Option<Term>,
    last: Option<LocalId>,
    is_of_class: bool,
}

/// The words before a member.
#[derive(Debug, Clone, Copy)]
pub(super) struct Modifiers {
    pub(super) visibility: Visibility,
    is_final: bool,
    pub(super) is_static: bool,
}

/// A declaration that is about to be added.
pub(super) struct New<'n, 't> {
    pub(super) node: Node<'t>,
    pub(super) name: &'n str,
    pub(super) at: Span,
    pub(super) kind: DeclarationKind,
    pub(super) generics: Vec<String>,
    pub(super) visibility: Visibility,
    pub(super) replaceable: bool,
    pub(super) container: Option<LocalId>,
    pub(super) result: Option<Term>,
    /// The namespace, where it is not the present one.
    pub(super) module: Option<Vec<String>>,
}

impl Default for Modifiers {
    fn default() -> Self {
        Self {
            visibility: Visibility::Public,
            is_final: false,
            is_static: false,
        }
    }
}

impl<'n, 't> New<'n, 't> {
    pub(super) const fn of(node: Node<'t>, name: &'n str, at: Span, kind: DeclarationKind) -> Self {
        Self {
            node,
            name,
            at,
            kind,
            generics: Vec::new(),
            visibility: Visibility::Public,
            replaceable: false,
            container: None,
            result: None,
            module: None,
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// Adds a declaration. A template has none.
    pub(super) fn declare(&mut self, new: New<'_, 't>) -> Option<LocalId> {
        let extent = self.source.span(new.node);
        self.add(new, extent, Vec::new())
    }

    /// Adds a member of the present class. Without a class that is told, it would be one of the
    /// namespace.
    pub(super) fn declare_member(&mut self, new: New<'_, 't>) -> Option<LocalId> {
        let container = Some(self.holder()?);
        self.declare(New { container, ..new })
    }

    fn add(
        &mut self,
        new: New<'_, 't>,
        extent: Span,
        conditions: Vec<Condition>,
    ) -> Option<LocalId> {
        let site = self.source.site(new.at)?;
        if !self.declares || !is_name(new.name) {
            return None;
        }
        let is_in_test = self.classes.last().is_some_and(|class| class.is_test);
        let is_test = self.is_test || is_in_test || is_class_for_tests(new.kind, new.name);
        let module = new.module.unwrap_or_else(|| {
            let space = self.outline.spaces.get(self.space);
            let path = space.map(|space| space.path.as_slice()).unwrap_or_default();
            path.iter().map(|&part| part.to_owned()).collect()
        });
        let id = self.facts.declare(Declaration {
            id: LocalId(0),
            container: new.container,
            module,
            name: new.name.to_owned(),
            generics: new.generics,
            kind: new.kind,
            visibility: new.visibility,
            test: is_test,
            replaceable: new.replaceable,
            rebound: false,
            on_type: false,
            conditions,
            site,
            extent,
            signature: Digest::of(&[]),
            body: Digest::of(&[]),
            tokens: 0,
            result: new.result.unwrap_or_else(|| terms::unknown(new.at)),
            parameters: Vec::new(),
            supertypes: Vec::new(),
            target: None,
            contract: None,
            attributes: Vec::new(),
        })?;
        self.nodes.push(Some(new.node.id()));
        Some(id)
    }

    /// The class that holds the members of this place.
    pub(super) fn holder(&self) -> Option<LocalId> {
        self.classes.last().and_then(|class| class.id)
    }

    pub(super) fn modifiers(&self, node: Node<'t>) -> Modifiers {
        let mut found = Modifiers::default();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match child.kind() {
                // `private(set)` says who may write it, and not who may name it.
                "visibility_modifier" if child.child_count() == 1 => {
                    found.visibility = self.visibility(child);
                }
                "final_modifier" => found.is_final = true,
                "static_modifier" => found.is_static = true,
                "comment"
                | "attribute_list"
                | "abstract_modifier"
                | "readonly_modifier"
                | "var_modifier"
                | "visibility_modifier" => {}
                // The words end where the declaration begins.
                _ => break,
            }
        }
        found
    }

    fn visibility(&self, modifier: Node<'t>) -> Visibility {
        let word = self.source.text(modifier).to_ascii_lowercase();
        match word.as_str() {
            "private" => Visibility::Private,
            "protected" => Visibility::Package,
            _ => Visibility::Public,
        }
    }

    /// Whether what extends the class of a member can put no other in its place.
    pub(super) fn is_closed(&self, written: &Modifiers) -> bool {
        written.is_final
            || written.visibility == Visibility::Private
            || self.classes.last().is_none_or(|class| class.is_closed)
    }

    pub(super) fn enter_class(&mut self, node: Node<'t>, comment: &Comment<'t>) {
        let Some(own) = node.child_by_field_name("name") else {
            return;
        };
        let name = self.source.text(own);
        let kind = match node.kind() {
            "interface_declaration" => DeclarationKind::Interface,
            "trait_declaration" => DeclarationKind::Trait,
            "enum_declaration" => DeclarationKind::Enum,
            _ => DeclarationKind::Type,
        };
        let (generics, bounds) = self.templates(comment);
        let is_closed = kind == DeclarationKind::Enum || self.modifiers(node).is_final;
        let id = self.declare(New {
            generics,
            ..New::of(node, name, self.source.span(own), kind)
        });
        let path = self.leads(&Written::of(name), NameKind::Class);
        self.generics.push(bounds);
        self.later(node, Opened::Generics);
        self.hold_class(
            node,
            id,
            Class {
                own: (kind != DeclarationKind::Trait).then_some(path),
                is_closed,
                is_test: is_class_for_tests(kind, name),
                ..Class::default()
            },
        );
        self.read_clauses(node);
        self.tell_members(node, comment);
    }

    /// A class that is written where it is made. It is named by its place, as `class@Shop.open` for
    /// the first one in the method `open` of `Shop`. What it is made with belongs to the code around
    /// it, so that it is not the present class yet.
    pub(super) fn enter_nameless_class(&mut self, node: Node<'t>) {
        let place = self.place().unwrap_or_default();
        let count = self.nameless.entry(place.clone()).or_default();
        *count += 1;
        let name = match (*count, place.as_str()) {
            (1, "") => "class@".to_owned(),
            (1, place) => format!("class@{place}"),
            (count, "") => format!("class@{count}"),
            (count, place) => format!("class@{place}.{count}"),
        };
        let mut cursor = node.walk();
        let word = node.children(&mut cursor).find(|own| own.kind() == "class");
        let at = self.source.span(word.unwrap_or(node));
        let id = self.declare(New {
            visibility: Visibility::Private,
            ..New::of(node, &name, at, DeclarationKind::Type)
        });
        let space = self.outline.spaces.get(self.space);
        let own = space
            .map(|space| own_type(space, &name))
            .filter(|_| id.is_some());
        self.unnamed.push(Nameless { id, own });
    }

    /// The attributes or the members of a class without a name begin, in which it is the present
    /// class. `whole` is the class where what it stands under is to be read too.
    pub(super) fn enter_part_of_nameless_class(&mut self, part: Node<'t>, whole: Option<Node<'t>>) {
        let Some(Nameless { id, own }) = self.unnamed.last() else {
            return;
        };
        let (id, own) = (*id, own.clone());
        self.hold_class(
            part,
            id,
            Class {
                own,
                is_closed: true,
                ..Class::default()
            },
        );
        if let Some(whole) = whole {
            self.read_clauses(whole);
        }
    }

    /// The declaration that this place is in, with the name of its class before its own.
    fn place(&mut self) -> Option<String> {
        let own = self.facts.declaration(*self.held.last()?)?;
        let (name, container) = (own.name.clone(), own.container);
        let class = container.and_then(|id| self.facts.declaration(id));
        Some(class.map_or_else(|| name.clone(), |class| format!("{}.{name}", class.name)))
    }

    /// The type of the class that is written where it is made.
    pub(super) fn leave_nameless_class(&mut self, node: Node<'t>) -> Option<Term> {
        let at = self.source.span(node);
        let own = self.unnamed.pop()?.own?;
        Some(terms::named(own, Vec::new(), at))
    }

    fn hold_class(&mut self, node: Node<'t>, id: Option<LocalId>, class: Class<'t>) {
        self.classes.push(Class { id, ..class });
        self.later(node, Opened::Class);
        if let Some(id) = id {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
    }

    /// States what the present class stands under.
    fn read_clauses(&mut self, node: Node<'t>) {
        let mut cursor = node.walk();
        let clauses: Vec<_> = node
            .named_children(&mut cursor)
            .filter_map(|child| match child.kind() {
                "base_clause" => Some((child, SupertypeRole::Extends)),
                "class_interface_clause" => Some((child, SupertypeRole::Implements)),
                _ => None,
            })
            .collect();
        for (clause, role) in clauses {
            self.stand_under(clause, role);
        }
    }

    /// States the types that a class stands under by one clause.
    fn stand_under(&mut self, clause: Node<'t>, role: SupertypeRole) {
        let mut cursor = clause.walk();
        let names: Vec<_> = clause
            .named_children(&mut cursor)
            .filter(|own| matches!(own.kind(), "name" | "qualified_name" | "relative_name"))
            .collect();
        for own in names {
            let path = self.refer_to(own, NameKind::Class, ReferenceRole::Supertype);
            if role == SupertypeRole::Extends
                && let Some(class) = self.classes.last_mut()
            {
                class.parent.get_or_insert_with(|| path.clone());
            }
            let site = self.source.site(self.source.span(last_name(own)));
            let id = self.holder();
            if let (Some(site), Some(class)) = (site, id.and_then(|id| self.facts.declaration(id)))
            {
                class.supertypes.push(Supertype { role, path, site });
            }
        }
    }

    /// Takes the members of traits in, with what is said where two of them have one name.
    pub(super) fn mix_in(&mut self, node: Node<'t>) {
        self.stand_under(node, SupertypeRole::Mixes);
        let mut cursor = node.walk();
        let list = node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "use_list");
        let Some(list) = list else { return };
        let mut cursor = list.walk();
        let rules: Vec<_> = list.named_children(&mut cursor).collect();
        for rule in rules {
            self.adapt(rule);
        }
    }

    /// `T::go as run` and `T::go insteadof U`.
    fn adapt(&mut self, rule: Node<'t>) {
        let mut cursor = rule.walk();
        let parts: Vec<_> = rule
            .named_children(&mut cursor)
            .filter(|part| !part.is_extra())
            .collect();
        let Some((first, others)) = parts.split_first() else {
            return;
        };
        let at = self.source.span(*first);
        let (receiver, method) = if first.kind() == "class_constant_access_expression" {
            let (Some(class), Some(method)) = (first.named_child(0), first.named_child(1)) else {
                return;
            };
            let path = self.refer_to(class, NameKind::Class, ReferenceRole::Type);
            let own = terms::named(path, Vec::new(), self.source.span(class));
            (terms::class(own), method)
        } else {
            (terms::stated(TermKind::This, at), *first)
        };
        let name = self.source.text(method);
        self.refer_to_method(receiver.clone(), name, method.start_byte());
        let mut written = Modifiers::default();
        for other in others {
            match (rule.kind(), other.kind()) {
                ("use_as_clause", "visibility_modifier") => {
                    written.visibility = self.visibility(*other);
                }
                ("use_as_clause", "name") => {
                    let result = terms::result_of_member(receiver.clone(), name, at);
                    self.declare_member(New {
                        visibility: written.visibility,
                        replaceable: !self.is_closed(&written),
                        result: Some(terms::inferred(result)),
                        ..New::of(
                            rule,
                            self.source.text(*other),
                            self.source.span(*other),
                            DeclarationKind::Method,
                        )
                    });
                }
                (_, "name" | "qualified_name" | "relative_name") => {
                    self.refer_to(*other, NameKind::Class, ReferenceRole::Type);
                }
                _ => {}
            }
        }
    }

    /// States the members of which only the comment of the class tells. They are there as far as
    /// that comment is right, which is their condition.
    fn tell_members(&mut self, node: Node<'t>, comment: &Comment<'t>) {
        let members = self.hear(|meaning, source| comment.members(source, meaning));
        let Some(container) = self.holder() else {
            return;
        };
        for own in members {
            let (kind, tag) = if own.is_method {
                (DeclarationKind::Method, "@method")
            } else {
                (DeclarationKind::Field, "@property")
            };
            let new = New {
                container: Some(container),
                result: Some(own.result.clone()),
                ..New::of(node, own.name, own.at, kind)
            };
            let id = self.add(new, own.extent, vec![Condition::of(tag)]);
            // Its text is a comment, so that only its type tells of a change.
            if let Some(last) = self.nodes.last_mut().filter(|_| id.is_some()) {
                *last = None;
            }
        }
    }

    pub(super) fn enter_members(&mut self, node: Node<'t>, around: &str, comment: &Comment<'t>) {
        let said = self.hear(|meaning, source| comment.variables(source, meaning));
        self.members = Members {
            written: self.modifiers(node),
            said: said.into_iter().next().map(|said| said.term),
            is_of_class: matches!(around, "declaration_list" | "enum_declaration_list"),
            ..Members::default()
        };
    }

    /// The type that the statement around a property or a constant states for it.
    fn stated_type(&self, above: Option<&Open<'t, Gives<'t>>>) -> Option<Term> {
        match above?.gave("type")? {
            Gives::Type(term) => Some(term.clone()),
            Gives::Value(_) | Gives::Arguments(_) | Gives::Element(..) => None,
        }
    }

    pub(super) fn enter_property(&mut self, node: Node<'t>, above: Option<&Open<'t, Gives<'t>>>) {
        let own = node.child_by_field_name("name");
        let Some((own, name)) = own.and_then(|own| Some((own, variable(own, self.source)?))) else {
            return;
        };
        let at = self.source.span(own.named_child(0).unwrap_or(own));
        let native = self.stated_type(above);
        let term = terms::settled(native, self.members.said.clone(), at);
        let whole = above.map_or(node, |above| above.node);
        let id = self.declare_part(node, whole, name, at, DeclarationKind::Field, term.clone());
        if let (None, Some(id), Some(class)) = (&term, id, self.classes.last_mut()) {
            class.untyped.insert(name, id);
        }
        self.members.term = term;
    }

    pub(super) fn leave_property(&mut self, left: &mut Open<'t, Gives<'t>>) {
        let own = left.node.child_by_field_name("name");
        let default = taken(left, "default_value").and_then(Gives::into_value);
        if let Some(name) = own.and_then(|own| variable(own, self.source))
            && let (Some(default), Some(class)) = (default, self.classes.last_mut())
        {
            class.put.entry(name).or_default().push(default.term);
        }
    }

    pub(super) fn enter_constant(&mut self, node: Node<'t>, above: Option<&Open<'t, Gives<'t>>>) {
        let Some(own) = node.named_child(0) else {
            return;
        };
        let at = self.source.span(own);
        let term = terms::settled(self.stated_type(above), self.members.said.clone(), at);
        let whole = above.map_or(node, |above| above.node);
        let name = self.source.text(own);
        self.declare_part(
            node,
            whole,
            name,
            at,
            DeclarationKind::Constant,
            term.clone(),
        );
        self.members.term = term;
    }

    pub(super) fn leave_constant(&mut self, left: &mut Open<'t, Gives<'t>>) {
        let value = left.parts.pop().and_then(|part| part.gives.into_value());
        if self.members.term.is_none()
            && let Some(value) = value
            && let Some(own) = self.members.last.and_then(|id| self.facts.declaration(id))
        {
            // Only that of a class may be another one, in a child.
            own.result = if self.members.is_of_class {
                terms::inferred(value.term)
            } else {
                value.term
            };
        }
    }

    /// Declares one of the properties or constants of a statement.
    fn declare_part(
        &mut self,
        node: Node<'t>,
        whole: Node<'t>,
        name: &str,
        at: Span,
        kind: DeclarationKind,
        term: Option<Term>,
    ) -> Option<LocalId> {
        let written = self.members.written;
        let is_of_class = self.members.is_of_class;
        let new = New {
            visibility: written.visibility,
            replaceable: is_of_class && !self.is_closed(&written),
            result: term,
            ..New::of(whole, name, at, kind)
        };
        let id = if is_of_class {
            self.declare_member(new)
        } else {
            self.declare(new)
        };
        self.members.last = id;
        if let Some(id) = id {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
        id
    }

    /// What the code of a property uses is used by the property.
    pub(super) fn hold_hooks(&mut self, node: Node<'t>) {
        if let Some(id) = self.members.last {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
    }

    pub(super) fn enter_case(&mut self, node: Node<'t>) {
        let Some(own) = node.child_by_field_name("name") else {
            return;
        };
        let at = self.source.span(own);
        let id = self.declare_member(New {
            result: Some(self.relative(Relative::Own, at)),
            ..New::of(node, self.source.text(own), at, DeclarationKind::Variant)
        });
        if let Some(id) = id {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
    }

    /// Declares the constant that a call of `define` writes out. Its own name says in which
    /// namespace it is.
    pub(super) fn define(&mut self, node: Node<'t>) {
        let Some((_, text)) = defined(node, self.source) else {
            return;
        };
        let parts = segments(text.text);
        let Some((name, module)) = parts.split_last() else {
            return;
        };
        let end = text.start + text.text.len();
        let id = self.declare(New {
            module: Some(module.iter().map(|&part| part.to_owned()).collect()),
            ..New::of(
                node,
                name,
                self.source.between(end - name.len(), end),
                DeclarationKind::Constant,
            )
        });
        self.defined.extend(id.map(|id| (node.id(), id)));
    }

    /// Notes the value that a call of `define` gives to its constant.
    pub(super) fn settle_defined(&mut self, node: Node<'t>, value: Option<&Term>) {
        let own = self.defined.pop_if(|(own, _)| *own == node.id());
        if let (Some((_, id)), Some(value)) = (own, value)
            && let Some(own) = self.facts.declaration(id)
        {
            own.result = terms::inferred(value.clone());
        }
    }

    /// Notes what is given to a property of the present object or of its class.
    pub(super) fn put(&mut self, target: Node<'t>, term: Term) {
        let mut target = target;
        let mut is_part = false;
        while target.kind() == "subscript_expression" {
            let Some(inner) = target.named_child(0) else {
                return;
            };
            target = inner;
            is_part = true;
        }
        let Some(name) = self.own_property(target) else {
            return;
        };
        let term = if is_part {
            terms::unknown(self.source.span(target))
        } else {
            term
        };
        if let Some(class) = self.classes.last_mut() {
            class.put.entry(name).or_default().push(term);
        }
    }

    /// The name of the property of the present object or of its class that an expression stands for.
    fn own_property(&self, target: Node<'t>) -> Option<&'t str> {
        let name = target.child_by_field_name("name")?;
        match target.kind() {
            "member_access_expression" => {
                let object = target.child_by_field_name("object")?;
                let is_own = self.source.text(object) == "$this" && name.kind() == "name";
                is_own.then(|| self.source.text(name))
            }
            "scoped_property_access_expression" => {
                let scope = self.source.text(target.child_by_field_name("scope")?);
                let is_own = match Relative::of(scope) {
                    Some(Relative::Own | Relative::Static) => true,
                    Some(Relative::Parent) => false,
                    None => {
                        let own = self.classes.last()?.own.as_ref();
                        own.is_some_and(|own| {
                            let named = self.leads(&Written::of(scope), NameKind::Class);
                            named.candidates == own.candidates
                        })
                    }
                };
                variable(name, self.source).filter(|_| is_own)
            }
            _ => None,
        }
    }

    /// Gives the properties without a type what the code of their class puts into them.
    pub(super) fn settle_properties(&mut self) {
        let Some(class) = self.classes.last_mut() else {
            return;
        };
        let mut found = Vec::new();
        for (name, id) in std::mem::take(&mut class.untyped) {
            if let Some(put) = class.put.remove(name) {
                found.push((id, put));
            }
        }
        for (id, put) in found {
            let Some(own) = self.facts.declaration(id) else {
                continue;
            };
            let at = own.site.span;
            if let Some(term) = terms::union(put, at) {
                own.result = terms::inferred(term);
            }
        }
    }
}

/// Whether a class holds tests by the name that PHP gives such classes.
fn is_class_for_tests(kind: DeclarationKind, name: &str) -> bool {
    kind == DeclarationKind::Type && name.ends_with("Test")
}
