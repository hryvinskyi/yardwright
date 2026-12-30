//! What in a method leads other code to the object of the method, so that it can change it: the object
//! itself, a method of it, and code that is written there and names it.
//!
//! What a call is given is noted as the text stands, and looked up once the whole file was read: a
//! method may stand behind the one that hands it on, and so may what a function inside names.

use std::collections::{HashMap, HashSet};
use std::mem;

use tree_sitter::Node;

use super::super::written::parts;
use super::names::Kind;
use super::{Outline, Reading};

/// How many parts of one expression are looked at. What has more counts as the object itself.
const MOST_PARTS: usize = 1024;

/// How many names of what is around it are kept of one piece of code. One that has more counts as one
/// that names the object.
const MOST_NAMES: usize = 64;

/// Something that an expression in a method hands on.
#[derive(Debug, Clone, Copy)]
pub(super) enum Carried<'t> {
    /// The object of the method.
    Object,
    /// An attribute of it.
    Attribute(&'t str),
    /// A function, a class, a lambda or a comprehension, by its node.
    Code(usize),
    /// Whatever a name of the method stands for.
    Name(&'t str),
}

/// The names that a piece of code takes from what is around it.
#[derive(Debug, Default)]
struct Free<'t> {
    names: HashSet<&'t str>,
    are_too_many: bool,
}

impl<'t> Free<'t> {
    fn add(&mut self, name: &'t str) {
        if self.names.len() < MOST_NAMES {
            self.names.insert(name);
        } else if !self.names.contains(name) {
            self.are_too_many = true;
        }
    }
}

/// A name of a method, with what it is given somewhere.
#[derive(Debug)]
struct Holding<'t> {
    method: usize,
    name: &'t str,
    what: Vec<Carried<'t>>,
}

/// A place at which other code runs, with what that is given.
#[derive(Debug)]
struct Handing<'t> {
    method: usize,
    /// The block whose object it may change.
    block: usize,
    at: usize,
    what: Vec<Carried<'t>>,
}

/// What the methods of a file hand on.
#[derive(Debug, Default)]
pub(super) struct Carrying<'t> {
    /// The names of each piece of code that stands inside a function.
    free: HashMap<usize, Free<'t>>,
    /// The class of each method that names its object.
    classes: HashMap<usize, usize>,
    held: Vec<Holding<'t>>,
    handed: Vec<Handing<'t>>,
}

/// What of a file leads to the objects of its methods.
struct Reaching<'a, 't> {
    outline: &'a Outline<'t>,
    carrying: &'a Carrying<'t>,
    /// The attributes of each class that hold code of it.
    code: HashMap<usize, HashSet<&'t str>>,
    /// The names that do, each with its method.
    names: HashSet<(usize, &'t str)>,
}

impl<'t> Reaching<'_, 't> {
    fn leads_there(&self, what: Carried<'t>, method: usize) -> bool {
        match what {
            Carried::Object => true,
            Carried::Attribute(name) => self.is_code(name, method),
            Carried::Name(name) => self.names.contains(&(method, name)),
            Carried::Code(node) => self.carrying.free.get(&node).is_some_and(|free| {
                let own = self.outline.blocks.get(&method);
                let object = own.and_then(|own| own.receiver);
                free.are_too_many
                    || object.is_some_and(|object| free.names.contains(object))
                    || free
                        .names
                        .iter()
                        .any(|name| self.names.contains(&(method, *name)))
            }),
        }
    }

    /// Whether an attribute of the object of a method is code that can change the object. One that
    /// the class says nothing of may come from a class above it, and be so.
    fn is_code(&self, name: &str, method: usize) -> bool {
        let class = self.carrying.classes.get(&method);
        let Some((class, shape)) =
            class.and_then(|class| Some((class, self.outline.classes.get(class)?)))
        else {
            return true;
        };
        if shape.properties.contains(name) {
            return false;
        }
        let block = self.outline.blocks.get(class);
        let is_stated =
            shape.states(name) || block.is_some_and(|block| block.bindings.contains_key(name));
        shape.methods.contains(name)
            || self.code.get(class).is_some_and(|code| code.contains(name))
            || !is_stated
    }

    /// Finds the names that lead to the object, also by way of each other.
    fn follow(&mut self) {
        let held = &self.carrying.held;
        let known: HashSet<(usize, &str)> = held.iter().map(|own| (own.method, own.name)).collect();
        let mut by: HashMap<(usize, &'t str), Vec<&'t str>> = HashMap::new();
        let mut waiting = Vec::new();
        for own in held {
            for what in &own.what {
                let names: Vec<&'t str> = match what {
                    _ if self.leads_there(*what, own.method) => {
                        waiting.push((own.method, own.name));
                        continue;
                    }
                    Carried::Object | Carried::Attribute(_) => continue,
                    Carried::Name(name) => vec![*name],
                    Carried::Code(node) => {
                        let free = self.carrying.free.get(node).into_iter();
                        free.flat_map(|free| free.names.iter().copied()).collect()
                    }
                };
                for name in names {
                    if known.contains(&(own.method, name)) {
                        by.entry((own.method, name)).or_default().push(own.name);
                    }
                }
            }
        }
        while let Some(name) = waiting.pop() {
            if self.names.insert(name) {
                let users = by.get(&name).into_iter().flatten();
                waiting.extend(users.map(|user| (name.0, *user)));
            }
        }
    }
}

impl<'t> Reading<'_, 't> {
    /// Begins a block. Of one that stands in a function the names are kept that it takes from there.
    pub(super) fn enter_code(&mut self, node: usize) {
        let is_inside = self.open.last().is_some_and(|around| {
            let own = self.outline.blocks.get(around);
            match own.map(|own| own.kind) {
                Some(Kind::Function | Kind::Lambda | Kind::Comprehension) => true,
                Some(Kind::Class) => self.carrying.free.contains_key(around),
                Some(Kind::Module) | None => false,
            }
        });
        if is_inside {
            self.carrying.free.insert(node, Free::default());
        }
    }

    /// Notes a name that the present block reads or writes.
    pub(super) fn named(&mut self, node: Node<'t>) {
        let name = self.text(node);
        let block = self.open.last();
        if let Some(free) = block.and_then(|block| self.carrying.free.get_mut(block)) {
            free.add(name);
        }
    }

    /// Ends a block, which was the innermost one: what it does not bind itself it takes from what is
    /// around it.
    pub(super) fn leave_code(&mut self, node: usize) {
        let Some(mut free) = self.carrying.free.remove(&node) else {
            return;
        };
        // The functions of a class do not see its names.
        if let Some(own) = self.outline.blocks.get(&node)
            && own.kind != Kind::Class
        {
            free.names.retain(|name| {
                let is_own = own.bindings.contains_key(name) && !own.nonlocals.contains(name);
                !is_own && !own.globals.contains(name)
            });
        }
        let around = self.open.last();
        if let Some(around) = around.and_then(|around| self.carrying.free.get_mut(around)) {
            around.are_too_many |= free.are_too_many;
            for name in &free.names {
                around.add(name);
            }
        }
        self.carrying.free.insert(node, free);
    }

    /// Keeps the class of a method that names its object.
    pub(super) fn is_method_of(&mut self, method: usize, class: usize) {
        self.carrying.classes.insert(method, class);
    }

    /// The method that the present place runs in, also through a lambda or a comprehension, with the
    /// name of its object.
    pub(super) fn present_method(&self) -> Option<(usize, &'t str)> {
        let method = self.open.iter().rev().find(|block| {
            let own = self.outline.blocks.get(block);
            own.is_some_and(|own| !matches!(own.kind, Kind::Lambda | Kind::Comprehension))
        })?;
        let own = self.outline.blocks.get(method)?;
        Some((*method, own.receiver?))
    }

    /// Notes what a name of the present method is given.
    pub(super) fn holds(&mut self, name: &'t str, value: Node<'t>) {
        if let Some((_, object)) = self.present_method() {
            let what = self.carried(vec![value], object, true);
            self.holds_carried(name, what);
        }
    }

    /// Notes that a name of the present method is that of a function or a class which stands in it.
    pub(super) fn holds_code(&mut self, name: &'t str, code: usize) {
        self.holds_carried(name, vec![Carried::Code(code)]);
    }

    fn holds_carried(&mut self, name: &'t str, what: Vec<Carried<'t>>) {
        if let Some((method, _)) = self.present_method()
            && !what.is_empty()
        {
            self.carrying.held.push(Holding { method, name, what });
        }
    }

    /// Notes a place at which something runs, with what it is and what it is given.
    pub(super) fn hands(&mut self, at: usize, what: Vec<Carried<'t>>) {
        // It changes nothing outside a lambda, which runs at another time.
        let block = self.open.iter().rev().find(|block| {
            let own = self.outline.blocks.get(block);
            own.is_some_and(|own| own.kind != Kind::Comprehension)
        });
        if let Some(block) = block.copied()
            && let Some((method, _)) = self.present_method()
            && !what.is_empty()
        {
            self.carrying.handed.push(Handing {
                method,
                block,
                at,
                what,
            });
        }
    }

    /// What expressions hand on. With `kept`, that is what a name holds which is given one: of a
    /// call the functions that it was given, as `partial` and a timer keep them, and of a list that
    /// a comprehension made what is in it. What a call was given apart from that is its own matter.
    pub(super) fn carried(
        &self,
        nodes: Vec<Node<'t>>,
        object: &str,
        kept: bool,
    ) -> Vec<Carried<'t>> {
        let mut waiting: Vec<(Node<'t>, bool)> =
            nodes.into_iter().map(|node| (node, false)).collect();
        let mut found = Vec::new();
        let mut seen = 0;
        while let Some((node, is_given_to_call)) = waiting.pop() {
            seen += 1;
            if seen > MOST_PARTS {
                return vec![Carried::Object];
            }
            let mut inside = Vec::new();
            match node.kind() {
                "identifier" => {
                    let name = self.text(node);
                    if name != object {
                        found.push(Carried::Name(name));
                    } else if !is_given_to_call {
                        found.push(Carried::Object);
                    }
                }
                "attribute" => {
                    let of = node.child_by_field_name("object");
                    if let Some(name) = node.child_by_field_name("attribute")
                        && of.is_some_and(|of| self.text(of) == object)
                    {
                        found.push(Carried::Attribute(self.text(name)));
                    }
                }
                "list_comprehension" | "set_comprehension" | "dictionary_comprehension" if kept => {
                    inside.extend(node.child_by_field_name("body"));
                }
                "lambda"
                | "generator_expression"
                | "list_comprehension"
                | "set_comprehension"
                | "dictionary_comprehension" => found.push(Carried::Code(node.id())),
                "call" if kept => {
                    let given = given_to(node).into_iter().map(|one| (one, true));
                    waiting.extend(given);
                }
                "keyword_argument" | "named_expression" | "subscript" => {
                    inside.extend(node.child_by_field_name("value"));
                }
                "conditional_expression" => {
                    // The condition stands in the middle and is no part of the result.
                    let sides = parts(node).into_iter().enumerate();
                    inside.extend(sides.filter(|(at, _)| *at != 1).map(|(_, side)| side));
                }
                "parenthesized_expression"
                | "expression_list"
                | "tuple"
                | "list"
                | "set"
                | "dictionary"
                | "pair"
                | "list_splat"
                | "dictionary_splat"
                | "boolean_operator"
                | "binary_operator" => inside = parts(node),
                _ => {}
            }
            waiting.extend(inside.into_iter().map(|one| (one, is_given_to_call)));
        }
        found
    }

    /// Settles, now that the whole file was read, which calls may change the object of the method
    /// that they stand in.
    pub(super) fn settle_handed(&mut self) {
        let carrying = mem::take(&mut self.carrying);
        let classes: HashSet<usize> = carrying.classes.values().copied().collect();
        let code = classes
            .into_iter()
            .map(|class| (class, self.code_in_attributes(class)))
            .collect();
        let mut reaching = Reaching {
            outline: &self.outline,
            carrying: &carrying,
            code,
            names: HashSet::new(),
        };
        reaching.follow();
        let handed = carrying.handed.iter().filter(|own| {
            let mut what = own.what.iter();
            what.any(|what| reaching.leads_there(*what, own.method))
        });
        let handed: Vec<(usize, usize)> = handed.map(|own| (own.block, own.at)).collect();
        for (block, at) in handed {
            if let Some(block) = self.outline.blocks.get_mut(&block) {
                block.handed.push(at);
            }
        }
    }

    /// The attributes of a class that are given a method of it or a lambda.
    fn code_in_attributes(&self, class: usize) -> HashSet<&'t str> {
        let Some(shape) = self.outline.classes.get(&class) else {
            return HashSet::new();
        };
        let is_code = |value: &Node<'t>| match value.kind() {
            "lambda" => true,
            "identifier" => shape.methods.contains(self.text(*value)),
            "attribute" => value
                .child_by_field_name("attribute")
                .is_some_and(|name| shape.methods.contains(self.text(name))),
            _ => false,
        };
        let sites = shape.fields.iter().chain(&shape.by_methods);
        let code = sites.filter(|site| {
            let value = site.statement.child_by_field_name("right");
            value.is_some_and(|value| {
                let given = given_to(value);
                is_code(&value) || given.iter().any(is_code)
            })
        });
        code.map(|site| site.name).collect()
    }
}

/// The arguments of a call, without the names that they are given by; none of anything else.
pub(super) fn given_to<'t>(call: Node<'t>) -> Vec<Node<'t>> {
    let given = call.child_by_field_name("arguments");
    let given = given.map(|given| match given.kind() {
        // `call(one for one in all)` has no brackets of its own around what it is given.
        "generator_expression" => vec![given],
        _ => parts(given),
    });
    let given = given.unwrap_or_default().into_iter();
    let given = given.map(|one| match one.kind() {
        "keyword_argument" => one.child_by_field_name("value").unwrap_or(one),
        _ => one,
    });
    given.collect()
}
