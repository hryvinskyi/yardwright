//! Declarations of a file or a namespace that are no functions and no variables.

use std::collections::HashSet;

use tree_sitter::Node;
use yw_code_model::digest::Digest;
use yw_code_model::facts::{Declaration, DeclarationKind, LocalId, SupertypeRole, Visibility};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::flow::Opened;
use super::members::{Class, Shape};
use super::variables::seen;
use super::{Reader, Variants, terms};
use crate::parts::digests::Portion;
use crate::parts::limits::is_name;
use crate::parts::scopes::Reach;
use crate::typescript::comments::Comment;
use crate::typescript::outline::Kind;
use crate::typescript::written::{
    child_of, first_child, literal, member_name, named_children, token,
};

/// What makes two parts of the text one declaration.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Key {
    container: Option<LocalId>,
    space: usize,
    kind: DeclarationKind,
    is_static: bool,
    name: String,
}

impl Key {
    /// What holds the declaration, and its name there.
    pub(super) fn member(&self) -> (Option<LocalId>, &str) {
        (self.container, &self.name)
    }
}

/// A declaration that is about to be added.
pub(super) struct New<'n, 't> {
    /// The node that its digests are taken of; none for one that stands in a comment.
    pub(super) node: Option<Node<'t>>,
    /// The node of its name.
    pub(super) named: Option<Node<'t>>,
    /// Its whole text, where that is more than the node.
    pub(super) extent: Option<Span>,
    pub(super) name: &'n str,
    pub(super) at: Span,
    pub(super) kind: DeclarationKind,
    pub(super) generics: Vec<String>,
    pub(super) visibility: Visibility,
    pub(super) replaceable: bool,
    pub(super) is_static: bool,
    pub(super) container: Option<LocalId>,
    pub(super) space: usize,
    pub(super) result: Option<Term>,
}

impl<'n, 't> New<'n, 't> {
    pub(super) const fn of(node: Node<'t>, name: &'n str, at: Span, kind: DeclarationKind) -> Self {
        Self {
            node: Some(node),
            named: None,
            extent: None,
            name,
            at,
            kind,
            generics: Vec::new(),
            visibility: Visibility::Private,
            replaceable: false,
            is_static: false,
            container: None,
            space: 0,
            result: None,
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// The namespace of this place.
    pub(super) fn space(&self) -> usize {
        self.spaces.last().copied().unwrap_or_default()
    }

    /// Adds a declaration, or a part to one that was written in part already.
    pub(super) fn declare(&mut self, new: New<'_, 't>) -> Option<LocalId> {
        let site = self.source.site(new.at)?;
        if !is_name(new.name) {
            return None;
        }
        let outline = self.outline;
        let path = outline.spaces.get(new.space)?.path.as_ref()?;
        let extent = new
            .extent
            .or_else(|| new.node.map(|node| self.source.span(node)))?;
        if let Some(node) = new.node {
            self.mark(node, Portion::Declaration);
        }
        if let Some(name) = new.named.filter(|_| new.named != new.node) {
            self.mark(name, Portion::Name);
        }
        let key = Key {
            container: new.container,
            space: new.space,
            kind: new.kind,
            is_static: new.is_static,
            name: new.name.to_owned(),
        };
        let node = new.node.map(|node| node.id());
        if let Some(id) = self.keys.get(&key).copied() {
            let place = usize::try_from(id.0).ok()?;
            self.nodes.get_mut(place)?.extend(node);
            let own = self.facts.declaration(id)?;
            // A container may be written anywhere again, and what stands between is none of it.
            if matches!(
                new.kind,
                DeclarationKind::Function | DeclarationKind::Method | DeclarationKind::Field
            ) {
                own.extent.end = own.extent.end.max(extent.end);
            }
            return Some(id);
        }
        let id = self.facts.declare(Declaration {
            id: LocalId(0),
            container: new.container,
            module: path.iter().map(|&part| part.to_owned()).collect(),
            name: new.name.to_owned(),
            generics: new.generics,
            kind: new.kind,
            visibility: new.visibility,
            test: self.file.is_test,
            replaceable: new.replaceable,
            rebound: false,
            on_type: new.is_static,
            conditions: Vec::new(),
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
        self.nodes.push(node.into_iter().collect());
        self.keys.insert(key, id);
        Some(id)
    }

    /// Declares what a name of the block around a node stands for. A name that nothing is declared
    /// under is kept, so that a search for it does not claim that it is not there.
    pub(super) fn declare_named(
        &mut self,
        node: Node<'t>,
        named: Node<'t>,
        kind: DeclarationKind,
    ) -> Option<LocalId> {
        let id = self.declare_in_block(node, named, kind);
        if id.is_none() {
            self.facts.word(self.source.text(named));
        }
        id
    }

    fn declare_in_block(
        &mut self,
        node: Node<'t>,
        named: Node<'t>,
        kind: DeclarationKind,
    ) -> Option<LocalId> {
        let name = self.source.text(named);
        let is_type = matches!(kind, DeclarationKind::Interface | DeclarationKind::Alias);
        let outline = self.outline;
        let own = outline.binding(self.lookup(name, is_type)?)?;
        let container = self.held.last().copied().filter(|_| !own.is_item);
        if container.is_none() && !own.is_item && !outline.is_only(name) {
            // It would look like one that the whole file sees.
            return None;
        }
        let id = self.declare(New {
            named: Some(named),
            generics: self.generics(node),
            visibility: if own.is_item {
                seen(own)
            } else {
                Visibility::Private
            },
            container,
            space: own.space,
            ..New::of(node, name, self.source.span(named), kind)
        });
        self.rebound.note(id, own.is_changed);
        id
    }

    /// Goes into the members of a type.
    pub(super) fn hold(&mut self, node: Node<'t>, body: Option<Node<'t>>, class: Class<'t>) {
        if let Some(id) = class.id {
            self.held.push(id);
            self.later(node, Opened::Held);
            if let Some(body) = body {
                self.mark(body, Portion::Members);
            }
        }
        self.classes.push(class);
        self.later(node, Opened::Class);
    }

    pub(super) fn enter_interface(&mut self, node: Node<'t>) {
        let name = node.child_by_field_name("name");
        let id = name.and_then(|name| self.declare_named(node, name, DeclarationKind::Interface));
        self.see_names(node, Reach::Block);
        let body = node.child_by_field_name("body");
        self.hold(node, body, Class::of(id, body, Shape::Interface));
        if let Some(clause) = child_of(node, &["extends_type_clause"]) {
            for own in named_children(clause) {
                self.stand_under(id, own, SupertypeRole::Extends);
            }
        }
    }

    pub(super) fn enter_alias(&mut self, node: Node<'t>) {
        let value = node.child_by_field_name("value");
        let members = value.filter(|value| value.kind() == "object_type");
        let kind = if members.is_some() {
            DeclarationKind::Interface
        } else {
            DeclarationKind::Alias
        };
        let name = node.child_by_field_name("name");
        let id = name.and_then(|name| self.declare_named(node, name, kind));
        self.see_names(node, Reach::Block);
        self.hold(node, members, Class::of(id, members, Shape::Interface));
        if members.is_none()
            && let Some(value) = value
        {
            let term = self.type_at(value);
            if let Some(own) = id.and_then(|id| self.facts.declaration(id)) {
                own.result = term;
            }
        }
    }

    pub(super) fn enter_enum(&mut self, node: Node<'t>) {
        let name = node.child_by_field_name("name");
        let id = name.and_then(|name| self.declare_named(node, name, DeclarationKind::Enum));
        let body = node.child_by_field_name("body");
        let own = name.and_then(|name| self.lookup(self.source.text(name), false));
        let path = own.map(|own| self.path(own));
        self.tell_namespace_beside(name);
        if let Some(id) = id {
            let named = body.map(named_children).unwrap_or_default().into_iter();
            let named = named.map(|own| own.child_by_field_name("name").unwrap_or(own));
            let named = named.filter_map(|own| member_name(own, self.source));
            let depth = self.functions.len();
            let own = self.variants.entry(id).or_insert_with(|| Variants {
                names: HashSet::new(),
                depth,
            });
            own.names.extend(named.map(|own| own.text));
        }
        self.hold(
            node,
            body,
            Class {
                path,
                ..Class::of(id, body, Shape::Enum)
            },
        );
    }

    /// Leaves a gap at the name of a class or an enum to which a namespace beside it gives more
    /// members. Another file that takes the name in cannot tell which of the two holds one.
    pub(super) fn tell_namespace_beside(&mut self, name: Option<Node<'t>>) {
        let own = name.and_then(|name| self.lookup(self.source.text(name), false));
        let own = own.and_then(|id| self.outline.binding(id));
        let space = own.and_then(|own| own.beside);
        if let Some(name) = name.filter(|_| space.is_some_and(|own| self.outline.gives_values(own)))
        {
            self.gap(GapReason::DynamicRegistration, self.source.span(name));
        }
    }

    pub(super) fn enter_variant(&mut self, node: Node<'t>) {
        let named = node.child_by_field_name("name").unwrap_or(node);
        let Some((name, at)) = self.member_name(named) else {
            return;
        };
        let own = self.classes.last();
        let own = own.and_then(|class| Some((class.id?, class.path.clone()?)));
        let id = own.and_then(|(container, path)| {
            self.declare(New {
                named: Some(named),
                container: Some(container),
                visibility: Visibility::Public,
                result: Some(terms::named(path, Vec::new(), at)),
                // It is taken from the enum itself, and not from a value of it.
                is_static: true,
                space: self.space(),
                ..New::of(node, name, at, DeclarationKind::Variant)
            })
        });
        let Some(id) = id else {
            self.facts.word(name);
            return;
        };
        if let Some(value) = node.child_by_field_name("value") {
            self.mark(value, Portion::Body);
        }
        self.held.push(id);
        self.later(node, Opened::Held);
    }

    /// Marks the statements of a namespace that are no declarations, and the words `declare`,
    /// `const`, `let` and `var` before those that are. What only runs is its body.
    fn mark_statements(&mut self, body: Node<'t>) {
        for statement in named_children(body) {
            let offered = statement.child_by_field_name("declaration");
            let mut own = offered.unwrap_or(statement);
            if own.kind() == "ambient_declaration" {
                if let Some(word) = token(own, "declare") {
                    self.mark(word, Portion::Nothing);
                }
                own = first_child(own).unwrap_or(own);
            }
            match own.kind() {
                "lexical_declaration" | "variable_declaration" => {
                    let mut words = ["const", "let", "var"].into_iter();
                    if let Some(word) = words.find_map(|word| token(own, word)) {
                        self.mark(word, Portion::Nothing);
                    }
                }
                "import_statement" | "import_alias" | "empty_statement" if offered.is_none() => {
                    self.mark(own, Portion::Nothing);
                }
                // A namespace inside this one stands in a statement.
                "expression_statement" if child_of(own, &["internal_module"]).is_some() => {}
                kind if kind.ends_with("_statement") && kind != "export_statement" => {
                    self.mark(own, Portion::Body);
                }
                _ => {}
            }
        }
    }

    /// Declares a namespace, and with `A.B` both.
    pub(super) fn enter_namespace(&mut self, node: Node<'t>) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        if let Some(body) = node.child_by_field_name("body") {
            self.mark(body, Portion::Members);
            self.mark_statements(body);
        }
        let text = literal(name, self.source);
        let start = text.map_or(name.start_byte(), |own| own.start);
        let written = text.map_or_else(|| self.source.text(name), |own| own.text);
        let parts: Vec<&'t str> = if text.is_some() {
            vec![written]
        } else {
            written.split('.').collect()
        };
        let outline = self.outline;
        let first = self.lookup(parts.first().map_or("", |own| own.trim()), false);
        let first = first.and_then(|id| outline.binding(id));
        let mut visibility = match first {
            Some(own) if own.beside.is_some() || matches!(own.kind, Kind::Namespace(_)) => {
                seen(own)
            }
            _ => Visibility::Private,
        };
        let mut space = self.space();
        let mut at = start;
        for part in parts {
            let own = part.trim();
            let from = at + (part.len() - part.trim_start().len());
            let span = self.source.between(from, from + own.len());
            self.declare(New {
                named: (own.len() == name.byte_range().len()).then_some(name),
                visibility,
                space,
                ..New::of(node, own, span, DeclarationKind::Module)
            });
            at += part.len() + 1;
            visibility = Visibility::Public;
            let Some(next) = outline.space_of_name(space, own) else {
                return;
            };
            space = next;
        }
    }

    /// Declares the types that a comment states.
    pub(super) fn declare_said(&mut self, node: Node<'t>) {
        let comment = Comment::of(node, self.source);
        let said = self.hear(|source, meaning| comment.typedefs(source, meaning));
        for own in said {
            self.declare(New {
                node: None,
                extent: Some(own.extent),
                visibility: Visibility::Public,
                result: Some(own.term),
                ..New::of(node, own.name, own.at, DeclarationKind::Alias)
            });
        }
    }
}
