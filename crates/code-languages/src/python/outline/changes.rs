//! Where which name is given a value.

use std::borrow::Cow;

use tree_sitter::Node;

use super::super::written::{literal, only, parts, removed};
use super::Reading;
use super::classes::FieldSite;
use super::names::{Given, Kind, What};

/// The words by which an annotation says that a value is itself a type.
const TYPES: [&str; 3] = ["type", "Type", "TypeAlias"];

/// How many targets in a row, and how many brackets around a value, are gone through to it.
const MOST_AROUND: usize = 32;

/// The value that an assignment gives each of its targets: `value` in `a = b = value`.
fn value_of(statement: Node<'_>) -> Option<Node<'_>> {
    let mut value = statement;
    for _ in 0..MOST_AROUND {
        value = value.child_by_field_name("right")?;
        if value.kind() != "assignment" {
            return Some(value);
        }
    }
    None
}

fn without_brackets(mut value: Node<'_>) -> Node<'_> {
    for _ in 0..MOST_AROUND {
        match only(value).filter(|_| value.kind() == "parenthesized_expression") {
            Some(inner) => value = inner,
            None => break,
        }
    }
    value
}

/// The parts of a value that is written out, one for each of so many targets; none when the text
/// does not tell which part goes where.
fn one_for_each<'t>(value: Node<'t>, targets: &[Node<'t>]) -> Option<Vec<Node<'t>>> {
    let value = without_brackets(value);
    if !matches!(value.kind(), "expression_list" | "tuple" | "list") {
        return None;
    }
    let values = parts(value);
    let is_star = |node: &Node<'_>| matches!(node.kind(), "list_splat" | "list_splat_pattern");
    let is_told = values.len() == targets.len() && !values.iter().chain(targets).any(is_star);
    is_told.then_some(values)
}

/// Whether what an expression gives cannot be a type, whatever its names stand for.
fn is_no_type(value: Node<'_>) -> bool {
    matches!(
        value.kind(),
        "true"
            | "false"
            | "integer"
            | "float"
            | "string"
            | "concatenated_string"
            | "ellipsis"
            | "list"
            | "tuple"
            | "expression_list"
            | "dictionary"
            | "set"
            | "list_comprehension"
            | "dictionary_comprehension"
            | "set_comprehension"
            | "generator_expression"
            | "lambda"
            | "comparison_operator"
            | "not_operator"
            | "unary_operator"
    )
}

impl<'t> Reading<'_, 't> {
    /// The names that a statement gives values.
    pub(super) fn targets(&mut self, node: Node<'t>, statement: Node<'t>) {
        let value = match statement.kind() {
            "assignment" => value_of(statement),
            _ => None,
        };
        // Each round of a loop gives one of what it goes over.
        let over = match statement.kind() {
            "for_statement" | "for_in_clause" => statement.child_by_field_name("right"),
            _ => None,
        };
        // Beside the value of each target stands what that value is one of.
        let mut waiting = vec![(node, value, value.or(over))];
        while let Some((node, value, of)) = waiting.pop() {
            match node.kind() {
                "identifier" => {
                    let name = self.text(node);
                    let given = self.what_is_given(name, value, statement);
                    self.give(name, node.start_byte(), given, statement);
                    self.field(name, node, statement, None);
                    if let Some(of) = of {
                        self.holds(name, of);
                    }
                }
                "attribute" => self.attribute_target(node, statement),
                "pattern_list" | "tuple_pattern" | "list_pattern" | "tuple" | "list"
                | "list_splat_pattern" | "as_pattern_target" => {
                    let targets = parts(node);
                    let values = value.and_then(|value| one_for_each(value, &targets));
                    let mut values = values.unwrap_or_default().into_iter();
                    // Where the parts are not told apart, any of them may be in any target.
                    let inner = targets.into_iter().map(|one| {
                        let value = values.next();
                        (one, value, value.or(of))
                    });
                    let inner: Vec<_> = inner.collect();
                    waiting.extend(inner.into_iter().rev());
                }
                _ => {}
            }
        }
    }

    /// What a statement gives a name, as far as it shows that. An annotation in which the name itself
    /// stands says what the value is an object of, unless it says that it is a type.
    fn what_is_given(&self, name: &str, value: Option<Node<'t>>, statement: Node<'t>) -> Given {
        if statement.kind() != "assignment" {
            return Given::Anything;
        }
        if statement.child_by_field_name("right").is_none() {
            return Given::Nothing;
        }
        let value = value.map(without_brackets);
        if value.is_some_and(|value| value.kind() == "none") {
            return Given::Null;
        }
        let stated = statement.child_by_field_name("type");
        let stated = stated.map_or("", |stated| self.text(stated));
        let has = |wanted: &[&str]| {
            let mut words = stated.split(|one: char| !one.is_alphanumeric() && one != '_');
            words.any(|word| wanted.contains(&word))
        };
        if !has(&TYPES) && (has(&[name]) || value.is_some_and(is_no_type)) {
            Given::NoType
        } else {
            Given::Anything
        }
    }

    /// Gives a name of the present block a value.
    pub(super) fn give(&mut self, name: &'t str, at: usize, given: Given, statement: Node<'t>) {
        if let Some(block) = self.binder(name) {
            self.give_at(block, name, at, given, statement);
        }
    }

    pub(super) fn give_at(
        &mut self,
        block: usize,
        name: &'t str,
        at: usize,
        given: Given,
        statement: Node<'t>,
    ) {
        self.bind_at(block, name, What::Value(given), at);
        self.gives_anew(block, (name, at), given, statement);
    }

    /// An attribute that is given a value, of the object of a method or of anything else.
    pub(super) fn attribute_target(&mut self, node: Node<'t>, statement: Node<'t>) {
        let object = node.child_by_field_name("object");
        let attribute = node.child_by_field_name("attribute");
        let (Some(object), Some(attribute)) = (object, attribute) else {
            return;
        };
        if object.kind() != "identifier" {
            return;
        }
        let (owner, name) = (self.text(object), self.text(attribute));
        self.outline.patched.entry(owner).or_default().insert(name);
        let is_own = self.current().and_then(|block| block.receiver) == Some(owner);
        let method = self.current().map_or("", |block| block.name);
        if is_own {
            let place = self.text(node);
            if let Some(block) = self.open.last().copied()
                && let Some(block) = self.outline.blocks.get_mut(&block)
            {
                block
                    .changes
                    .push((node.start_byte(), Cow::Borrowed(place)));
            }
        }
        if is_own && method == "__init__" {
            let class = self.open.iter().rev().nth(1).copied();
            self.field(name, attribute, statement, class);
            if statement.child_by_field_name("right").is_some() {
                let site = FieldSite {
                    name,
                    at: attribute,
                    statement,
                };
                self.given_to_object(site, class);
            }
        } else if let Some(class) = self.class_of_object(owner) {
            let giving = match statement.kind() {
                "assignment" => statement.child_by_field_name("right").map(|_| statement),
                // These give the object nothing that it did not have the name of.
                "augmented_assignment" | "delete_statement" => None,
                // A loop or a `with` gives the attribute that it names.
                _ => Some(node),
            };
            if let Some(statement) = giving {
                let site = FieldSite {
                    name,
                    at: attribute,
                    statement,
                };
                self.given_by_a_method(site, class);
            }
        }
    }

    /// The class of the object that a name stands for here: that of the method around this place
    /// which calls its object so.
    fn class_of_object(&self, name: &str) -> Option<usize> {
        let mut around = self.open.iter().rev().peekable();
        while let Some(block) = around.next() {
            let own = self.outline.blocks.get(block)?;
            if own.receiver == Some(name) {
                return around.peek().map(|class| **class);
            }
            if own.kind == Kind::Class || own.bindings.contains_key(name) {
                return None;
            }
        }
        None
    }

    pub(super) fn assignment(&mut self, node: Node<'t>) {
        let (Some(left), right) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        if left.kind() == "identifier" {
            let name = self.text(left);
            if name == "__all__" && self.is_at_module() {
                self.list_names(right, false);
            }
            if let Some(bound) = right.and_then(|right| self.type_variable(right)) {
                self.outline.type_variables.insert(name, bound);
            }
        }
        self.targets(left, node);
    }

    /// `type Row = models.Row`, whose name is that of a type as the name of a class is.
    pub(super) fn type_alias(&mut self, statement: Node<'t>) {
        let left = statement.child_by_field_name("left").and_then(only);
        let name = left.and_then(|left| match left.kind() {
            "identifier" => Some(left),
            "generic_type" => only(left),
            // The grammar takes `type(self).name = value` for an alias too.
            _ => None,
        });
        if let Some(name) = name {
            let name = self.text(name);
            self.bind(name, What::Class, statement.start_byte());
            *self.outline.definitions.entry(name).or_default() += 1;
        }
    }

    /// The bound of a type variable that a call makes; none for any other value.
    pub(super) fn type_variable(&self, value: Node<'t>) -> Option<Option<Node<'t>>> {
        let function = value.child_by_field_name("function")?;
        if value.kind() != "call" || self.text(function).rsplit('.').next() != Some("TypeVar") {
            return None;
        }
        let arguments = value.child_by_field_name("arguments")?;
        let bound = parts(arguments).into_iter().find(|argument| {
            argument.kind() == "keyword_argument"
                && argument
                    .child_by_field_name("name")
                    .is_some_and(|name| self.text(name) == "bound")
        });
        Some(bound.and_then(|bound| bound.child_by_field_name("value")))
    }

    /// The names and attributes that a `del` statement takes away.
    pub(super) fn removals(&mut self, statement: Node<'t>) {
        for target in removed(statement) {
            if target.kind() == "attribute" {
                self.attribute_target(target, statement);
            } else {
                let (name, at) = (self.text(target), target.start_byte());
                self.bind(name, What::Deleted, at);
                if let Some(block) = self.binder(name) {
                    self.gives_anew(block, (name, at), Given::Anything, statement);
                }
            }
        }
    }

    /// `setattr` and `delattr` change an attribute of the object of a method as an assignment does.
    pub(super) fn written_by_name(&mut self, call: Node<'t>) {
        let arguments = call.child_by_field_name("arguments");
        let arguments = arguments.map(parts).unwrap_or_default();
        let [object, name, ..] = arguments.as_slice() else {
            return;
        };
        let Some((name, at)) = literal(*name, self.source) else {
            return;
        };
        let object = self.text(*object);
        let function = call.child_by_field_name("function");
        let is_given = function.is_some_and(|function| self.text(function) == "setattr");
        // Only a name that could be written out is one of an attribute that is declared.
        let is_a_name =
            !name.is_empty() && name.chars().all(|one| one.is_alphanumeric() || one == '_');
        if is_given
            && is_a_name
            && let Some(class) = self.class_of_object(object)
        {
            let site = FieldSite {
                name,
                at,
                statement: call,
            };
            self.given_by_a_method(site, class);
        }
        if self.current().and_then(|block| block.receiver) != Some(object) {
            return;
        }
        let place = Cow::Owned(format!("{object}.{name}"));
        if let Some(block) = self.open.last()
            && let Some(block) = self.outline.blocks.get_mut(block)
        {
            block.changes.push((call.start_byte(), place));
        }
    }
}
