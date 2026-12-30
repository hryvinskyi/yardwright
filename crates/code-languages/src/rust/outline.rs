//! What a file declares and imports, scope by scope. It is read before anything else, since a name may
//! be used before the text comes to its declaration.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::facts::Condition;
use yw_code_model::reader::Budget;

use super::imports::{Leaf, leaves};
use super::place::FilePlace;
use super::standing::{Own, Standing};
use super::written::{Written, plain};
use crate::parts::limits::MOST_SEGMENTS;
use crate::parts::source::Source;
use crate::parts::walk::{Open, Visitor, Walked, Way, walk};

/// The name spaces of Rust. Two items of one name stand beside each other when they are in two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Space {
    /// Types, traits and modules.
    Type,
    /// Functions, constants and what builds a value.
    Value,
    Macro,
    Any,
}

/// The file as a set of scopes, the first of which is the file itself.
#[derive(Debug)]
pub(super) struct Outline<'t> {
    pub(super) place: FilePlace,
    pub(super) scopes: Vec<Scope<'t>>,
    pub(super) items: Vec<Item<'t>>,
    pub(super) imports: Vec<Imported<'t>>,
    /// The scope that a module or a block opens, by the id of its node.
    pub(super) opened: HashMap<usize, usize>,
    /// The imports of a declaration of imports, by the id of its node.
    pub(super) imported_by: HashMap<usize, Range<usize>>,
    /// The macros that the file declares. They are seen across its modules.
    pub(super) macros: HashMap<&'t str, usize>,
    /// The calls of macros, each with the scope it stands in.
    pub(super) macro_calls: Vec<(Node<'t>, usize)>,
    /// The members that types have by implementations of their own, by the names of both.
    pub(super) inherent: HashSet<(&'t str, &'t str)>,
    /// How many items and imports there are of each name.
    pub(super) times: HashMap<&'t str, usize>,
}

/// A part of the text with names of its own.
#[derive(Debug)]
pub(super) struct Scope<'t> {
    /// The modules inside the file that it is in.
    pub(super) path: Vec<&'t str>,
    /// Whether it is a module and not a block.
    pub(super) is_module: bool,
    /// The scope around it, or the nearest one that holds a name.
    pub(super) around: Option<usize>,
    /// The module it is in; itself when it is one.
    pub(super) module: usize,
    /// Whether an attribute says where the files of its modules stand.
    pub(super) moved: bool,
    pub(super) items: HashMap<&'t str, Vec<usize>>,
    pub(super) imports: HashMap<&'t str, Vec<usize>>,
    pub(super) globs: Vec<usize>,
}

#[derive(Debug)]
pub(super) struct Item<'t> {
    pub(super) name: &'t str,
    pub(super) kind: ItemKind<'t>,
    pub(super) scope: usize,
}

#[derive(Debug)]
pub(super) enum ItemKind<'t> {
    /// A module inside the file, with its scope.
    Inside(usize),
    /// A module in another file. That of one that was moved is not known.
    Child {
        moved: bool,
    },
    Struct(Shape),
    Enum(HashSet<&'t str>),
    Trait,
    Alias,
    Function,
    /// A constant or a static value, with its type.
    Constant(Option<Node<'t>>),
    Macro,
}

/// How a value of a structure is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    /// With the names of its fields.
    Fields,
    /// Like a call.
    Tuple,
    /// By its name alone.
    Unit,
}

/// One name, or everything of a module, that the file takes in.
#[derive(Debug)]
pub(super) struct Imported<'t> {
    pub(super) leaf: Leaf<'t>,
    pub(super) exported: bool,
    pub(super) conditions: Vec<Condition>,
    pub(super) scope: usize,
}

impl ItemKind<'_> {
    fn is_in(&self, space: Space) -> bool {
        match (self, space) {
            (_, Space::Any)
            | (
                Self::Inside(_)
                | Self::Child { .. }
                | Self::Struct(_)
                | Self::Enum(_)
                | Self::Trait
                | Self::Alias,
                Space::Type,
            )
            | (
                Self::Struct(Shape::Tuple | Shape::Unit) | Self::Function | Self::Constant(_),
                Space::Value,
            )
            | (Self::Macro, Space::Macro) => true,
            (
                Self::Inside(_)
                | Self::Child { .. }
                | Self::Struct(_)
                | Self::Enum(_)
                | Self::Trait
                | Self::Alias
                | Self::Function
                | Self::Constant(_)
                | Self::Macro,
                Space::Type | Space::Value | Space::Macro,
            ) => false,
        }
    }

    /// Whether it is a type or a trait, whose members are named behind it.
    pub(super) const fn is_type(&self) -> bool {
        match self {
            Self::Struct(_) | Self::Enum(_) | Self::Trait | Self::Alias => true,
            Self::Inside(_)
            | Self::Child { .. }
            | Self::Function
            | Self::Constant(_)
            | Self::Macro => false,
        }
    }
}

impl<'t> Outline<'t> {
    pub(super) fn new(place: FilePlace) -> Self {
        let file = Scope {
            path: Vec::new(),
            is_module: true,
            around: None,
            module: 0,
            moved: false,
            items: HashMap::new(),
            imports: HashMap::new(),
            globs: Vec::new(),
        };
        Self {
            place,
            scopes: vec![file],
            items: Vec::new(),
            imports: Vec::new(),
            opened: HashMap::new(),
            imported_by: HashMap::new(),
            macros: HashMap::new(),
            macro_calls: Vec::new(),
            inherent: HashSet::new(),
            times: HashMap::new(),
        }
    }

    /// Reads a tree whose names are looked for in a scope. False when the budget ended first.
    pub(super) fn read(
        &mut self,
        root: Node<'t>,
        scope: usize,
        source: &Source<'t>,
        budget: &dyn Budget,
    ) -> bool {
        let mut reading = Reading {
            outline: self,
            source,
            standing: Standing::default(),
            scopes: vec![scope],
            holders: Vec::new(),
        };
        walk(root, &mut reading, budget) != Walked::Stopped
    }

    /// Leaves out the scopes without a name from the way outward, once everything was read.
    pub(super) fn close(&mut self) {
        for at in 0..self.scopes.len() {
            let Some(around) = self.scopes.get(at).and_then(|scope| scope.around) else {
                continue;
            };
            // A scope stands behind the one around it, whose own way is short already.
            if let Some(outer) = self.scopes.get(around)
                && !outer.is_module
                && !outer.has_names()
            {
                let further = outer.around;
                if let Some(scope) = self.scopes.get_mut(at) {
                    scope.around = further;
                }
            }
        }
    }

    /// The items of a name in one scope.
    pub(super) fn items_in(&self, scope: usize, name: &str, space: Space) -> Vec<usize> {
        let found = self.scopes.get(scope).and_then(|own| own.items.get(name));
        found
            .into_iter()
            .flatten()
            .copied()
            .filter(|item| {
                self.items
                    .get(*item)
                    .is_some_and(|item| item.kind.is_in(space))
            })
            .collect()
    }
}

impl Scope<'_> {
    fn has_names(&self) -> bool {
        !(self.items.is_empty() && self.imports.is_empty() && self.globs.is_empty())
    }
}

struct Reading<'t, 'o> {
    outline: &'o mut Outline<'t>,
    source: &'o Source<'t>,
    standing: Standing<'t>,
    /// The scopes that the walk is in.
    scopes: Vec<usize>,
    /// What holds the functions here: a type by its name, a trait, or nothing.
    holders: Vec<Holder<'t>>,
}

#[derive(Debug, Clone, Copy)]
enum Holder<'t> {
    /// A module or a block, whose functions are items.
    Scope,
    /// An implementation of a type's own members.
    Type(&'t str),
    /// A trait, or an implementation of one.
    Trait,
}

impl<'t> Reading<'t, '_> {
    fn scope(&self) -> usize {
        self.scopes.last().copied().unwrap_or_default()
    }

    fn name(&self, node: Node<'t>) -> Option<&'t str> {
        let name = node.child_by_field_name("name")?;
        self.source.name(name).map(plain)
    }

    /// Opens a scope at a node.
    fn open(&mut self, node: Node<'t>, module: Option<(&'t str, Own<'t>)>) {
        let around = self.scope();
        let at = self.outline.scopes.len();
        let outer = self.outline.scopes.get(around);
        let mut path = outer.map(|outer| outer.path.clone()).unwrap_or_default();
        let mut moved = outer.is_some_and(|outer| outer.moved);
        let within = outer.map_or(0, |outer| outer.module);
        if let Some((name, own)) = module {
            path.push(name);
            moved |= own.moved.is_some();
        }
        self.outline.scopes.push(Scope {
            path,
            is_module: module.is_some(),
            around: Some(around),
            module: if module.is_some() { at } else { within },
            moved,
            items: HashMap::new(),
            imports: HashMap::new(),
            globs: Vec::new(),
        });
        self.outline.opened.insert(node.id(), at);
        self.scopes.push(at);
        self.holders.push(Holder::Scope);
    }

    fn item(&mut self, name: Option<&'t str>, kind: ItemKind<'t>) {
        let Some(name) = name else { return };
        let scope = self.scope();
        let at = self.outline.items.len();
        if matches!(kind, ItemKind::Macro) {
            self.outline.macros.insert(name, at);
        }
        self.outline.items.push(Item { name, kind, scope });
        *self.outline.times.entry(name).or_default() += 1;
        if let Some(own) = self.outline.scopes.get_mut(scope) {
            own.items.entry(name).or_default().push(at);
        }
    }

    /// Whether a function or a constant here is an item, and not a member of a type.
    fn holds_items(&self) -> bool {
        matches!(self.holders.last(), None | Some(Holder::Scope))
    }

    fn member(&mut self, name: Option<&'t str>, kind: ItemKind<'t>) {
        if self.holds_items() {
            self.item(name, kind);
        } else if let Some(Holder::Type(holder)) = self.holders.last()
            && let Some(name) = name
        {
            self.outline.inherent.insert((holder, name));
        }
    }

    fn import(&mut self, node: Node<'t>) {
        let mut cursor = node.walk();
        let exported = node
            .children(&mut cursor)
            .find(|child| child.kind() == "visibility_modifier")
            .is_some_and(|child| self.source.text(child) != "pub(self)");
        let start = self.outline.imports.len();
        let scope = self.scope();
        for leaf in leaves(node, self.source) {
            let at = self.outline.imports.len();
            if let Some(own) = self.outline.scopes.get_mut(scope) {
                if leaf.everything {
                    own.globs.push(at);
                } else if let Some(name) = leaf.name {
                    own.imports.entry(name).or_default().push(at);
                    *self.outline.times.entry(name).or_default() += 1;
                }
            }
            self.outline.imports.push(Imported {
                leaf,
                exported,
                conditions: self.standing.conditions().to_vec(),
                scope,
            });
        }
        let range = start..self.outline.imports.len();
        self.outline.imported_by.insert(node.id(), range);
    }

    fn enter_node(&mut self, node: Node<'t>, own: Own<'t>) -> Way<'t> {
        let name = self.name(node);
        match node.kind() {
            "mod_item" => {
                let depth = self.outline.scopes.get(self.scope());
                let is_deep = depth.is_none_or(|scope| scope.path.len() >= MOST_SEGMENTS);
                let moved = own.moved.is_some();
                match (node.child_by_field_name("body"), name) {
                    (Some(_), Some(name)) if !is_deep => {
                        let scope = self.outline.scopes.len();
                        self.item(Some(name), ItemKind::Inside(scope));
                        self.open(node, Some((name, own)));
                        return Way::Into;
                    }
                    (Some(_), _) => {}
                    (None, _) => {
                        let above = self.outline.scopes.get(self.scope());
                        let moved = moved || above.is_some_and(|scope| scope.moved);
                        self.item(name, ItemKind::Child { moved });
                    }
                }
            }
            "struct_item" | "union_item" => {
                let shape = match node.child_by_field_name("body").map(|body| body.kind()) {
                    None => Shape::Unit,
                    Some("ordered_field_declaration_list") => Shape::Tuple,
                    Some(_) => Shape::Fields,
                };
                self.item(name, ItemKind::Struct(shape));
            }
            "enum_item" => {
                let variants = self.variants(node);
                self.item(name, ItemKind::Enum(variants));
            }
            "type_item" => self.item(name, ItemKind::Alias),
            "macro_definition" => self.item(name, ItemKind::Macro),
            "use_declaration" | "extern_crate_declaration" => self.import(node),
            "macro_invocation" => {
                let scope = self.scope();
                self.outline.macro_calls.push((node, scope));
            }
            "trait_item" => {
                self.item(name, ItemKind::Trait);
                self.holders.push(Holder::Trait);
                return Way::Into;
            }
            "impl_item" => {
                let written = node
                    .child_by_field_name("type")
                    .and_then(|own| Written::of(own, self.source));
                let own = written.and_then(|own| own.segments.last().copied());
                self.holders.push(match own {
                    Some(own) if node.child_by_field_name("trait").is_none() => {
                        Holder::Type(own.name)
                    }
                    Some(_) | None => Holder::Trait,
                });
                return Way::Into;
            }
            "function_item" | "function_signature_item" => {
                self.member(name, ItemKind::Function);
                return Way::Into;
            }
            "const_item" | "static_item" => {
                let own = node.child_by_field_name("type");
                self.member(name, ItemKind::Constant(own));
                return Way::Into;
            }
            "block" => {
                self.open(node, None);
                return Way::Into;
            }
            _ => return Way::Into,
        }
        Way::Past
    }

    fn variants(&self, node: Node<'t>) -> HashSet<&'t str> {
        let Some(body) = node.child_by_field_name("body") else {
            return HashSet::new();
        };
        let mut cursor = body.walk();
        body.named_children(&mut cursor)
            .filter_map(|variant| self.name(variant))
            .collect()
    }
}

impl<'t> Visitor<'t> for Reading<'t, '_> {
    type Gives = ();

    fn enter(
        &mut self,
        node: Node<'t>,
        _field: Option<&'t str>,
        above: Option<&Open<'t, ()>>,
    ) -> Way<'t> {
        if !node.is_named() || node.is_extra() || node.is_error() {
            // At the root an error is the file, which may hold items all the same.
            return if above.is_none() {
                Way::Into
            } else {
                Way::Past
            };
        }
        match node.kind() {
            "attribute_item" | "inner_attribute_item" => {
                let above = above.map_or("", |above| above.node.kind());
                self.standing.attribute(node, above, self.source);
                return Way::Past;
            }
            "visibility_modifier" | "mutable_specifier" => return Way::Past,
            _ => {}
        }
        let own = self.standing.begin();
        let way = self.enter_node(node, own);
        if matches!(way, Way::Past) {
            self.standing.end();
        }
        way
    }

    fn leave(&mut self, left: Open<'t, ()>, _above: Option<&Open<'t, ()>>) -> Option<()> {
        match left.node.kind() {
            "mod_item" | "block" => {
                self.scopes.pop();
                self.holders.pop();
            }
            "trait_item" | "impl_item" => {
                self.holders.pop();
            }
            _ => {}
        }
        self.standing.end();
        None
    }
}
