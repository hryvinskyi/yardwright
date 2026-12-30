//! Classes and objects with a name, and their members.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;
use yw_code_model::facts::{DeclarationKind, LocalId, NamePath, SupertypeRole, Visibility};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Callee, Term, TermKind};

use super::flow::Opened;
use super::functions::Receiver;
use super::items::New;
use super::values::{Value, taken};
use super::{Given, Left, Reader, terms};
use crate::parts::digests::Portion;
use crate::parts::scopes::Reach;
use crate::typescript::comments::Comment;
use crate::typescript::written::{
    Holds, child_of, has_token, holds, inner, member_name, named_children,
};

/// What holds members.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Class,
    Interface,
    Enum,
    /// An object that a constant holds.
    Object,
}

/// The declaration that holds a member, and what it is.
pub(super) type Holder = (LocalId, Shape);

/// A type with members that the walk is in.
#[derive(Debug)]
pub(super) struct Class<'t> {
    pub(super) id: Option<LocalId>,
    /// The node that its members stand in.
    pub(super) body: Option<usize>,
    pub(super) shape: Shape,
    /// Where its own name leads.
    pub(super) path: Option<NamePath>,
    pub(super) parent: Option<NamePath>,
    /// The members that its text declares.
    pub(super) names: HashSet<&'t str>,
    /// Its fields of which nobody states a type.
    pub(super) untyped: HashMap<&'t str, LocalId>,
    /// What its own code puts into its fields.
    pub(super) put: HashMap<&'t str, Vec<Term>>,
}

impl<'t> Class<'t> {
    pub(super) fn of(id: Option<LocalId>, body: Option<Node<'t>>, shape: Shape) -> Self {
        Self {
            id,
            body: body.map(|body| body.id()),
            shape,
            path: None,
            parent: None,
            names: HashSet::new(),
            untyped: HashMap::new(),
            put: HashMap::new(),
        }
    }
}

/// The words before a member.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Modifiers {
    access: Option<Visibility>,
    pub(super) is_static: bool,
    pub(super) is_getter: bool,
    pub(super) is_setter: bool,
    /// Whether they make a field of a parameter.
    pub(super) is_property: bool,
}

impl Modifiers {
    /// Who sees a member of this name.
    pub(super) fn seen(self, name: &str) -> Visibility {
        if name.starts_with('#') {
            return Visibility::Private;
        }
        self.access.unwrap_or(Visibility::Public)
    }

    /// Whether what stands under its type may put another one in its place.
    pub(super) fn is_replaceable(self, name: &str, shape: Shape) -> bool {
        matches!(shape, Shape::Class | Shape::Interface)
            && self.seen(name) != Visibility::Private
            && name != "constructor"
    }
}

impl<'t> Reader<'t, '_> {
    pub(super) fn modifiers(&self, node: Node<'t>) -> Modifiers {
        let mut found = Modifiers::default();
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "accessibility_modifier" => {
                    found.is_property = true;
                    found.access = match self.source.text(child) {
                        "private" => Some(Visibility::Private),
                        "protected" => Some(Visibility::Package),
                        _ => Some(Visibility::Public),
                    };
                }
                "readonly" | "override_modifier" => found.is_property = true,
                "static" => found.is_static = true,
                "get" => found.is_getter = true,
                "set" => found.is_setter = true,
                "async" | "*" | "abstract" | "declare" | "accessor" | "decorator" | "comment" => {}
                // The words end where the declaration begins.
                _ => break,
            }
        }
        found
    }

    /// The type that the members of a node belong to.
    pub(super) fn holder(&self, around: Option<Node<'t>>) -> Option<Holder> {
        let class = self.classes.last()?;
        let is_own = class.body.is_some() && class.body == around.map(|around| around.id());
        is_own.then_some((class.id?, class.shape))
    }

    pub(super) fn enter_class(&mut self, node: Node<'t>) {
        let given = self.given.remove(&node.id()).and_then(|given| given.id);
        let name = node.child_by_field_name("name");
        let named = name.filter(|_| node.kind() != "class");
        let (id, path) = if let Some(name) = named {
            let id = self.declare_named(node, name, DeclarationKind::Type);
            let own = self.lookup(self.source.text(name), false);
            (id, own.map(|own| self.path(own)))
        } else if let Some(id) = given {
            let own = self.facts.declaration(id).map(|own| own.name.clone());
            (Some(id), own.map(|own| self.own_path(self.space(), &own)))
        } else {
            let name = self.name_by_place();
            let mut cursor = node.walk();
            let word = node.children(&mut cursor).find(|own| own.kind() == "class");
            let at = self.source.span(word.unwrap_or(node));
            let id = self.declare(New {
                generics: self.generics(node),
                space: self.space(),
                ..New::of(node, &name, at, DeclarationKind::Type)
            });
            (id, id.map(|_| self.own_path(self.space(), &name)))
        };
        self.see_names(node, Reach::Block);
        let body = node.child_by_field_name("body");
        let mut class = Class {
            path,
            ..Class::of(id, body, Shape::Class)
        };
        for member in body.map(named_children).unwrap_or_default() {
            let name = member
                .child_by_field_name("name")
                .or_else(|| member.child_by_field_name("property"));
            let name = name.and_then(|name| member_name(name, self.source));
            class.names.extend(name.map(|name| name.text));
        }
        self.hold(node, body, class);
        self.tell_heritage(node, id);
    }

    /// States the types that a class stands under.
    fn tell_heritage(&mut self, node: Node<'t>, id: Option<LocalId>) {
        let Some(heritage) = child_of(node, &["class_heritage"]) else {
            return;
        };
        for clause in named_children(heritage) {
            match clause.kind() {
                "implements_clause" => {
                    for own in named_children(clause) {
                        self.stand_under(id, own, SupertypeRole::Implements);
                    }
                }
                "extends_clause" => {
                    if let Some(own) = clause.child_by_field_name("value") {
                        self.extend(id, own);
                    }
                }
                // In JavaScript the class that is extended stands there by itself.
                _ => self.extend(id, clause),
            }
        }
    }

    fn extend(&mut self, id: Option<LocalId>, own: Node<'t>) {
        self.stand_under(id, own, SupertypeRole::Extends);
        let parent = self.path_of_supertype(own).map(|(path, _)| path);
        if let Some(class) = self.classes.last_mut() {
            class.parent = parent;
        }
    }

    /// Names a class that has no name by its place, as `class@Shop.open` for the first one in the
    /// method `open` of `Shop`.
    fn name_by_place(&mut self) -> String {
        let own = self.held.last().and_then(|id| {
            let own = self.facts.declaration(*id)?;
            Some((own.name.clone(), own.container))
        });
        let place = own.map(|(name, container)| {
            let class = container.and_then(|id| self.facts.declaration(id));
            class.map_or_else(|| name.clone(), |class| format!("{}.{name}", class.name))
        });
        let place = place.unwrap_or_default();
        let count = self.nameless.entry(place.clone()).or_default();
        *count += 1;
        match (*count, place.as_str()) {
            (1, place) => format!("class@{place}"),
            (count, "") => format!("class@{count}"),
            (count, place) => format!("class@{place}.{count}"),
        }
    }

    /// A class that is written as a value.
    pub(super) fn class_value(&self, node: Node<'t>) -> Value<'t> {
        let at = self.source.span(node);
        let path = self.classes.last().and_then(|class| class.path.clone());
        let term = path.map(|path| terms::class(terms::named(path, Vec::new(), at)));
        Value {
            called: Some(terms::unknown(at)),
            ..Value::of(term.unwrap_or_else(|| terms::unknown(at)), at)
        }
    }

    pub(super) fn enter_field(
        &mut self,
        node: Node<'t>,
        around: Option<Node<'t>>,
        comment: Comment<'t>,
    ) {
        let written = self.modifiers(node);
        let receiver = if written.is_static {
            Receiver::Class
        } else {
            Receiver::Object
        };
        let Some((container, shape)) = self.holder(around) else {
            return;
        };
        self.receive(node, receiver);
        let own = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("property"));
        let Some((own, (name, at))) = own.and_then(|own| Some((own, self.member_name(own)?)))
        else {
            return;
        };
        let native = node.child_by_field_name("type").map(|own| {
            let term = self.type_at(own);
            if has_token(node, "?") {
                terms::or_null(term, terms::null(at), at)
            } else {
                term
            }
        });
        let said = self.hear(|source, meaning| comment.stated(source, meaning));
        let stated = native.or(said);
        let value = node.child_by_field_name("value");
        let function = value
            .map(|value| inner(value, self.source))
            .filter(|value| holds(*value) == Some(Holds::Function));
        let result = stated.as_ref().and_then(|term| {
            let TermKind::Function { result } = &term.kind else {
                return None;
            };
            Some((**result).clone())
        });
        let is_method = function.is_some() || result.is_some();
        let has_result = result.is_some();
        let id = self.declare(New {
            named: Some(own),
            container: Some(container),
            visibility: written.seen(name),
            replaceable: written.is_replaceable(name, shape),
            is_static: written.is_static,
            result: if is_method { result } else { stated.clone() },
            space: self.space(),
            ..New::of(
                node,
                name,
                at,
                if is_method {
                    DeclarationKind::Method
                } else {
                    DeclarationKind::Field
                },
            )
        });
        if let Some(function) = function {
            self.loose.extend(id);
            let given = Given {
                id,
                comment,
                has_result,
                receiver,
            };
            self.given.insert(function.id(), given);
        } else {
            if let Some(value) = value {
                self.mark(value, Portion::Body);
            }
            if let (None, Some(id), Some(class)) = (stated, id, self.classes.last_mut()) {
                class.untyped.insert(name, id);
            }
        }
        if let Some(id) = id {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
    }

    pub(super) fn leave_field(&mut self, left: &mut Left<'t>) {
        let own = left
            .node
            .child_by_field_name("name")
            .or_else(|| left.node.child_by_field_name("property"));
        let Some((name, _)) = own.and_then(|own| self.member_name(own)) else {
            return;
        };
        if let (Some(value), Some(class)) = (taken(left, "value"), self.classes.last_mut()) {
            class.put.entry(name).or_default().push(value.term);
        }
    }

    /// Notes what is given to a member. In JavaScript that declares a field of the present object.
    pub(super) fn put(&mut self, target: Node<'t>, term: Term) {
        let name = target.child_by_field_name("property");
        let Some((name, at)) = name.and_then(|name| self.member_name(name)) else {
            return;
        };
        let object = target.child_by_field_name("object");
        let is_own = object.is_some_and(|object| object.kind() == "this")
            && self.receivers.last() == Some(&Receiver::Object);
        if !is_own {
            let of = object.and_then(|object| object.child_by_field_name("property"));
            if of.is_some_and(|of| self.source.text(of) == "prototype") {
                self.patched.insert(name.to_owned());
            }
            self.replaced.insert((None, name.to_owned()));
            return;
        }
        if !is_bound(&term, name) {
            let class = self.classes.last().and_then(|class| class.id);
            self.replaced
                .extend(class.map(|class| (Some(class), name.to_owned())));
        }
        let is_script = self.file.hears;
        let Some(class) = self.classes.last_mut() else {
            return;
        };
        if class.shape != Shape::Class {
            return;
        }
        class.put.entry(name).or_default().push(term);
        if !is_script || class.id.is_none() || !class.names.insert(name) {
            return;
        }
        let container = class.id;
        let id = self.declare(New {
            node: None,
            extent: Some(self.source.span(target)),
            container,
            visibility: Modifiers::default().seen(name),
            replaceable: Modifiers::default().is_replaceable(name, Shape::Class),
            space: self.space(),
            ..New::of(target, name, at, DeclarationKind::Field)
        });
        if let (Some(id), Some(class)) = (id, self.classes.last_mut()) {
            class.untyped.insert(name, id);
        }
    }

    /// What is given another value is a field, whatever function or class it held at first: a name
    /// that is called leads to no field, and one that is read still does.
    pub(super) fn doubt_replaced(&mut self) {
        for (key, id) in &self.keys {
            let Some(own) = self.facts.declaration(*id) else {
                continue;
            };
            let (container, name) = key.member();
            let is_doubted = match own.kind {
                DeclarationKind::Function | DeclarationKind::Type | DeclarationKind::Constant => {
                    self.renamed.contains(id)
                }
                DeclarationKind::Method => {
                    let is_loose = self.loose.contains(id);
                    self.patched.contains(name)
                        || self.replaced.contains(&(container, name.to_owned()))
                        || (is_loose && self.replaced.contains(&(None, name.to_owned())))
                }
                DeclarationKind::Field
                | DeclarationKind::Interface
                | DeclarationKind::Trait
                | DeclarationKind::Enum
                | DeclarationKind::Variant
                | DeclarationKind::Alias
                | DeclarationKind::Module
                | DeclarationKind::Implementation
                | DeclarationKind::Other => false,
            };
            if is_doubted {
                own.kind = DeclarationKind::Field;
                own.result = terms::unknown(own.site.span);
                own.parameters = Vec::new();
            }
        }
    }

    /// Gives the fields without a type what the code of their class puts into them.
    pub(super) fn leave_class(&mut self) {
        let Some(mut class) = self.classes.pop() else {
            return;
        };
        for (name, id) in class.untyped {
            let put = class.put.remove(name);
            let own = self.facts.declaration(id);
            if let (Some(put), Some(own)) = (put, own)
                && let Some(term) = terms::union(put, own.site.span)
            {
                own.result = terms::inferred(term);
            }
        }
    }

    /// Goes into an object that a constant holds.
    pub(super) fn enter_object(&mut self, node: Node<'t>) {
        let Some(id) = self.given.remove(&node.id()).and_then(|given| given.id) else {
            return;
        };
        self.hold(
            node,
            Some(node),
            Class::of(Some(id), Some(node), Shape::Object),
        );
        for member in named_children(node) {
            if member.kind() == "spread_element" {
                self.mark(member, Portion::Body);
            }
        }
    }

    /// `name: value` in an object.
    pub(super) fn enter_pair(
        &mut self,
        node: Node<'t>,
        around: Option<Node<'t>>,
        comment: Comment<'t>,
    ) {
        let (Some(key), Some(value)) = (
            node.child_by_field_name("key"),
            node.child_by_field_name("value"),
        ) else {
            return;
        };
        let value = inner(value, self.source);
        if around.is_some_and(|around| self.passes_on.contains(&around.id())) {
            if let Some((name, at)) = self.member_name(key) {
                self.export_value(node, (name, at, Some(key)), value, comment);
            } else {
                self.gap(GapReason::DynamicName, self.source.span(key));
            }
            return;
        }
        let Some((container, _)) = self.holder(around) else {
            return;
        };
        let Some((name, at)) = self.member_name(key) else {
            self.mark(node, Portion::Body);
            return;
        };
        let is_function = holds(value) == Some(Holds::Function);
        let id = self.declare(New {
            named: Some(key),
            container: Some(container),
            visibility: Visibility::Public,
            space: self.space(),
            ..New::of(
                node,
                name,
                at,
                if is_function {
                    DeclarationKind::Method
                } else {
                    DeclarationKind::Field
                },
            )
        });
        if is_function {
            self.loose.extend(id);
            let given = Given {
                id,
                comment,
                receiver: Receiver::Object,
                has_result: false,
            };
            self.given.insert(value.id(), given);
        } else {
            self.mark(value, Portion::Body);
            self.results.extend(id.map(|id| (node.id(), id)));
        }
        if let Some(id) = id {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
    }

    /// `name` in an object, which is a member with the value of the variable.
    pub(super) fn enter_shorthand(&mut self, node: Node<'t>, around: Option<Node<'t>>) {
        let Some((container, _)) = self.holder(around) else {
            return;
        };
        let (name, at) = (self.source.text(node), self.source.span(node));
        let id = self.declare(New {
            container: Some(container),
            visibility: Visibility::Public,
            space: self.space(),
            ..New::of(node, name, at, DeclarationKind::Field)
        });
        self.results.extend(id.map(|id| (node.id(), id)));
    }

    /// Gives a declaration the type of the value that stands for it.
    pub(super) fn settle(&mut self, node: Node<'t>, value: Option<&Value<'t>>) {
        let id = self.results.remove(&node.id());
        if let (Some(own), Some(value)) = (id.and_then(|id| self.facts.declaration(id)), value) {
            own.result = if node.kind() == "export_statement" {
                value.term.clone()
            } else {
                // Other code can put something else there.
                terms::inferred(value.term.clone())
            };
        }
    }

    pub(super) fn leave_pair(&mut self, left: &mut Left<'t>) {
        let value = taken(left, "value");
        self.settle(left.node, value.as_ref());
    }
}

/// Whether a value is a member of the present object that is bound to it, as many hand one to a
/// listener. It is still the same function.
fn is_bound(term: &Term, name: &str) -> bool {
    let TermKind::ResultOf(Callee::Member {
        receiver,
        name: called,
    }) = &term.kind
    else {
        return false;
    };
    let TermKind::Member {
        receiver: object,
        name: own,
    } = &receiver.kind
    else {
        return false;
    };
    called == "bind" && own == name && object.kind == TermKind::This
}
