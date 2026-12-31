//! Classes and objects with a name, and their members.

use std::collections::{HashMap, HashSet};
use std::mem::take;

use tree_sitter::Node;
use yw_code_model::facts::{DeclarationKind, LocalId, NamePath, SupertypeRole, Visibility};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Term, TermKind};

use super::flow::Opened;
use super::functions::{Frame, Receiver};
use super::items::New;
use super::names::nowhere;
use super::values::{Value, taken};
use super::{Given, Left, Reader, terms};
use crate::parts::digests::Portion;
use crate::parts::scopes::Reach;
use crate::typescript::comments::Comment;
use crate::typescript::outline::Kind;
use crate::typescript::written::{
    Holds, child_of, first_child, has_token, holds, inner, member_name, named_children,
};

/// What holds members.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Class,
    Interface,
    Enum,
    /// An object that a constant holds. It is the only one that has its members, which makes them
    /// members of the type itself.
    Object,
}

/// The declaration that holds a member, and what it is.
pub(super) type Holder = (LocalId, Shape);

/// A member by whether the type itself has it and not each object, and by its name.
type Own<'t> = (bool, &'t str);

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
    /// Whether it extends anything, named or not.
    pub(super) is_extending: bool,
    /// The members that its text declares.
    pub(super) names: HashSet<Own<'t>>,
    /// Its fields of which nobody states a type.
    pub(super) untyped: HashMap<Own<'t>, LocalId>,
    /// What its own code puts into its fields.
    pub(super) put: HashMap<Own<'t>, Vec<Term>>,
    /// The fields that an object may be without, so that it has what stands above its class.
    pub(super) unsure: HashMap<&'t str, LocalId>,
    /// The members of an object that nothing is spread behind yet.
    pub(super) members: Vec<LocalId>,
}

impl<'t> Class<'t> {
    pub(super) fn of(id: Option<LocalId>, body: Option<Node<'t>>, shape: Shape) -> Self {
        Self {
            id,
            body: body.map(|body| body.id()),
            shape,
            path: None,
            parent: None,
            is_extending: false,
            names: HashSet::new(),
            untyped: HashMap::new(),
            put: HashMap::new(),
            unsure: HashMap::new(),
            members: Vec::new(),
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
                // The grammars have a word of its own for the two when a line ends between them.
                "static get" => {
                    found.is_static = true;
                    found.is_getter = true;
                }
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
        let is_decorated = self.rebound.is_decorated(node);
        self.rebound.note(id, is_decorated);
        self.tell_namespace_beside(named);
        if named.is_none() {
            self.keep_own_name(node, given);
        }
        self.see_names(node, Reach::Block);
        let body = node.child_by_field_name("body");
        let mut class = Class {
            path,
            is_extending: child_of(node, &["class_heritage"]).is_some(),
            ..Class::of(id, body, Shape::Class)
        };
        for member in body.map(named_children).unwrap_or_default() {
            let name = member
                .child_by_field_name("name")
                .or_else(|| member.child_by_field_name("property"));
            let name = name.and_then(|name| member_name(name, self.source));
            let is_static = self.modifiers(member).is_static;
            class.names.extend(name.map(|name| (is_static, name.text)));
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
        let own = node
            .child_by_field_name("name")
            .or_else(|| node.child_by_field_name("property"));
        let own = own.and_then(|own| Some((own, self.member_name(own)?)));
        let Some((container, shape)) = self.holder(around) else {
            if let Some((_, (name, _))) = own {
                self.facts.word(name);
            }
            return;
        };
        self.receive(node, receiver);
        let value = node.child_by_field_name("value");
        let function = value
            .map(|value| inner(value, self.source))
            .filter(|value| holds(*value) == Some(Holds::Function));
        // The value of a field is what is run for it, whether or not a name is known.
        if let Some(value) = value.filter(|_| function.is_none()) {
            self.mark(value, Portion::Body);
        }
        let Some((own, (name, at))) = own else {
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
        let is_decorated = self.rebound.is_decorated(node);
        // One that holds a value states of which type that is.
        let may_be_another = is_method || has_token(node, "accessor");
        self.rebound.note(id, is_decorated && may_be_another);
        if let Some(function) = function {
            self.rebound.note_loose(id);
            let given = Given {
                id,
                comment,
                has_result,
                receiver,
            };
            self.given.insert(function.id(), given);
        } else if let (None, Some(id), Some(class)) = (stated, id, self.classes.last_mut()) {
            class.untyped.insert((written.is_static, name), id);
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
        let own = (self.modifiers(left.node).is_static, name);
        if let (Some(value), Some(class)) = (taken(left, "value"), self.classes.last_mut()) {
            class.put.entry(own).or_default().push(value.term);
        }
    }

    /// Notes what is given to a member. In JavaScript that declares a field of the present object,
    /// of which a comment before the assignment may state the type.
    pub(super) fn put(&mut self, target: Node<'t>, term: Term) {
        let said = self.said.remove(&target.id());
        let name = target.child_by_field_name("property");
        let Some((name, at)) = name.and_then(|name| self.member_name(name)) else {
            return;
        };
        let object = target.child_by_field_name("object");
        let is_own = self.is_member_of_this(target);
        self.replace(object, Some(name));
        if !is_own {
            return;
        }
        let own = (false, name);
        let is_script = self.file.hears;
        let is_sure = self.is_given_to_every_object();
        let Some(class) = self.classes.last_mut() else {
            return;
        };
        if class.shape != Shape::Class {
            return;
        }
        class.put.entry(own).or_default().push(term);
        if is_sure {
            class.unsure.remove(name);
        }
        if !is_script || class.id.is_none() || !class.names.insert(own) {
            self.state_field(own, said);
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
            class.untyped.insert(own, id);
            if class.is_extending && !is_sure {
                class.unsure.insert(name, id);
            }
        }
        self.state_field(own, said);
    }

    /// Whether a target is a member of the present object, as `this.x` is.
    fn is_member_of_this(&self, target: Node<'t>) -> bool {
        let object = target.child_by_field_name("object");
        object.is_some_and(|object| object.kind() == "this")
            && self.receivers.last() == Some(&Receiver::Object)
    }

    /// Gives a field the type that a comment states, unless one was stated of it before.
    fn state_field(&mut self, own: Own<'t>, said: Option<Term>) {
        let Some(said) = said else { return };
        let id = self.classes.last_mut();
        let id = id.and_then(|class| class.untyped.remove(&own));
        if let Some(field) = id.and_then(|id| self.facts.declaration(id)) {
            field.result = said;
        }
    }

    /// Reads what stands before and in an assignment to a member: what a comment says of the value,
    /// and the name of a function or a class that no declaration holds.
    pub(super) fn enter_member(&mut self, target: Node<'t>, value: Node<'t>) {
        let index = target.child_by_field_name("index");
        // Any other index is a value, which only a run tells.
        let index = index.filter(|index| index.kind() == "string");
        let name = target.child_by_field_name("property").or(index);
        let Some((name, _)) = name.and_then(|name| self.member_name(name)) else {
            return;
        };
        let is_own = target.kind() == "member_expression" && self.is_member_of_this(target);
        let mut value = inner(value, self.source);
        let is_function = holds(value) == Some(Holds::Function);
        if is_own && !is_function && value.kind() != "assignment_expression" {
            let comment = self.take_comment();
            let said = self.hear(|source, meaning| comment.stated(source, meaning));
            self.said.extend(said.map(|said| (target.id(), said)));
        }
        self.speak_of(value);
        // In `a.x = b.y = …` both are given the last one.
        while value.kind() == "assignment_expression"
            && let Some(right) = value.child_by_field_name("right")
        {
            value = inner(right, self.source);
        }
        if !matches!(holds(value), Some(Holds::Function | Holds::Class)) {
            return;
        }
        let is_declared = self.classes.last().is_some_and(|class| {
            let is_field = self.file.hears || class.names.contains(&(false, name));
            is_own && is_field && class.shape == Shape::Class && class.id.is_some()
        });
        if !is_declared {
            self.facts.word(name);
        }
    }

    /// Gives the comment before an assignment to the function that is assigned.
    pub(super) fn speak_of(&mut self, value: Node<'t>) {
        let value = inner(value, self.source);
        if holds(value) == Some(Holds::Function) {
            let comment = self.take_comment();
            // A name of the file may have been given the same function before.
            let given = self.given.entry(value.id());
            given.or_insert_with(|| Given {
                comment,
                ..Given::default()
            });
        }
    }

    /// Whether what is done at this place is done to each object of the class when it is made.
    fn is_given_to_every_object(&mut self) -> bool {
        let id = self.functions.last().and_then(Frame::surely_running);
        let own = id.and_then(|id| self.facts.declaration(id));
        own.is_some_and(|own| {
            own.name == "constructor" && own.kind == DeclarationKind::Method && !own.on_type
        }) && self.is_on_every_way()
    }

    /// Gives the fields without a type what the code of their class puts into them.
    pub(super) fn leave_class(&mut self) {
        let Some(mut class) = self.classes.pop() else {
            return;
        };
        for id in class.unsure.into_values() {
            self.rebound.note(Some(id), true);
        }
        for (name, id) in class.untyped {
            let put = class.put.remove(&name);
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
        let known = self.member_name(key);
        let Some((container, _)) = self.holder(around) else {
            if let Some((name, _)) = known {
                self.facts.word(name);
            }
            return;
        };
        let Some((name, at)) = known else {
            self.mark(node, Portion::Body);
            return;
        };
        let is_function = holds(value) == Some(Holds::Function);
        let id = self.declare(New {
            named: Some(key),
            container: Some(container),
            visibility: Visibility::Public,
            is_static: true,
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
        self.note_member(id);
        if is_function {
            self.rebound.note_loose(id);
            let given = Given {
                id,
                comment,
                // An arrow function has the object of the place where the whole object is written.
                receiver: if value.kind() == "arrow_function" {
                    Receiver::Nobody
                } else {
                    Receiver::Class
                },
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
        let (name, at) = (self.source.text(node), self.source.span(node));
        let Some((container, _)) = self.holder(around) else {
            // For a variable of a function no reference stands, which would hold the name.
            let own = self.lookup(name, false);
            let own = own.and_then(|id| self.outline.binding(id));
            if own.is_some_and(|own| !own.is_item && matches!(own.kind, Kind::Variable)) {
                self.facts.word(name);
            }
            return;
        };
        let id = self.declare(New {
            container: Some(container),
            visibility: Visibility::Public,
            is_static: true,
            space: self.space(),
            ..New::of(node, name, at, DeclarationKind::Field)
        });
        self.note_member(id);
        self.results.extend(id.map(|id| (node.id(), id)));
    }

    /// Notes a member that an object writes out.
    pub(super) fn note_member(&mut self, id: Option<LocalId>) {
        if let Some(class) = self.classes.last_mut()
            && class.shape == Shape::Object
        {
            class.members.extend(id);
        }
    }

    /// `...x` in an object that a constant holds. The object has the members of `x`, and those take
    /// the place of the ones that are written before it.
    pub(super) fn take_in_members(&mut self, id: LocalId, node: Node<'t>) {
        if let Some(class) = self.classes.last_mut() {
            for own in take(&mut class.members) {
                self.rebound.note(Some(own), true);
            }
        }
        let Some(value) = first_child(node) else {
            return;
        };
        let value = inner(value, self.source);
        let known = self.path_of_supertype(value);
        let known = known.filter(|_| self.may_hold_members(value));
        let (path, at) = known.unwrap_or_else(|| (nowhere(self.source.text(value)), value));
        self.add_supertype(Some(id), SupertypeRole::Mixes, path, at);
    }

    /// Whether the members of what a name stands for are found where it is declared: another file
    /// says that itself.
    fn may_hold_members(&self, value: Node<'t>) -> bool {
        if value.kind() != "identifier" {
            return value.kind() == "member_expression";
        }
        let own = self.lookup(self.source.text(value), false);
        let Some(own) = own.and_then(|id| self.outline.binding(id)) else {
            return false;
        };
        match own.kind {
            Kind::Import(_) => own.is_lasting(),
            Kind::Enum => true,
            Kind::Variable => own.is_item && own.holds(self.source) == Some(Holds::Object),
            Kind::Function
            | Kind::Class
            | Kind::Interface
            | Kind::Alias
            | Kind::Namespace(_)
            | Kind::Parameter(_)
            | Kind::Said
            | Kind::Hidden => false,
        }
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
