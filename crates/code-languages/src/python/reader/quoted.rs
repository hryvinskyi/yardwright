//! Expressions that stand in a string, as in the metadata of an annotation which is one. The walk
//! goes through the tree of the file only, so they are read here by themselves.

use tree_sitter::Node;
use yw_code_model::facts::ReferenceRole;
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::DEEPEST_TERM;

use super::super::outline::parameter_name;
use super::super::terms;
use super::super::written::{only, parts};
use super::Reader;
use super::names::Meaning;
use super::values::Value;

/// The functions of the language that take a name which is given as a value.
const BY_NAME: [&str; 8] = [
    "delattr", "eval", "exec", "getattr", "globals", "locals", "setattr", "vars",
];

/// Where in such an expression something stands.
#[derive(Debug, Clone, Default)]
struct Place<'t> {
    levels: usize,
    /// The names that the lambdas and comprehensions around it give values.
    own: Vec<&'t str>,
}

impl Place<'_> {
    fn deeper(&self) -> Self {
        Self {
            levels: self.levels + 1,
            own: self.own.clone(),
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// Tells the uses in an expression.
    pub(super) fn value_in_a_string(&mut self, node: Node<'_>) {
        self.value_at(node, ReferenceRole::Value, &Place::default());
    }

    fn value_at(&mut self, node: Node<'_>, role: ReferenceRole, place: &Place<'t>) -> Value {
        let at = self.source.span(node);
        if place.levels >= DEEPEST_TERM {
            self.unread(GapReason::TermTooLarge, node);
            return Value::unknown(at);
        }
        let deeper = place.deeper();
        match node.kind() {
            "identifier" => {
                let name = self.source.text(node);
                if place.own.contains(&name) {
                    return Value::unknown(at);
                }
                return self.read_name(name, at, node.start_byte(), role);
            }
            "attribute" => {
                if let Some(object) = node.child_by_field_name("object") {
                    let owner = self.value_at(object, ReferenceRole::Value, &deeper);
                    return self.attribute_of(node, owner, role);
                }
            }
            "call" => return self.call_at(node, &deeper),
            "parenthesized_expression" => {
                if let Some(inner) = only(node) {
                    return self.value_at(inner, role, &deeper);
                }
            }
            "keyword_argument" => {
                if let Some(value) = node.child_by_field_name("value") {
                    return self.value_at(value, ReferenceRole::Value, &deeper);
                }
            }
            "lambda" => self.lambda_at(node, deeper),
            "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression" => self.comprehension_at(node, deeper),
            "string" | "concatenated_string" => {
                self.parts_at(node, &deeper);
                return Value::of(terms::builtin("str", at));
            }
            "integer"
            | "float"
            | "true"
            | "false"
            | "none"
            | "ellipsis"
            | "string_start"
            | "string_end"
            | "escape_sequence"
            | "escape_interpolation"
            | "type_conversion" => {}
            "argument_list"
            | "await"
            | "binary_operator"
            | "boolean_operator"
            | "comparison_operator"
            | "conditional_expression"
            | "dictionary"
            | "dictionary_splat"
            | "expression_list"
            | "format_expression"
            | "format_specifier"
            | "if_clause"
            | "interpolation"
            | "list"
            | "list_splat"
            | "not_operator"
            | "pair"
            | "set"
            | "slice"
            | "string_content"
            | "subscript"
            | "tuple"
            | "unary_operator" => self.parts_at(node, &deeper),
            _ => self.unread(GapReason::GrammarError, node),
        }
        Value::unknown(at)
    }

    fn parts_at(&mut self, node: Node<'_>, place: &Place<'t>) {
        for part in parts(node) {
            self.value_at(part, ReferenceRole::Value, place);
        }
    }

    fn call_at(&mut self, node: Node<'_>, place: &Place<'t>) -> Value {
        let at = self.source.span(node);
        let Some(named) = node.child_by_field_name("function") else {
            return Value::unknown(at);
        };
        let function = self.value_at(named, ReferenceRole::Call, place);
        if let Some(given) = node.child_by_field_name("arguments") {
            self.value_at(given, ReferenceRole::Value, place);
        }
        let name = self.source.text(named);
        if named.kind() == "identifier" {
            if place.own.contains(&name) {
                return Value::of(self.call_of_object(node, named, &function, at));
            }
            if matches!(self.meaning(name, named.start_byte()), Meaning::Builtin) {
                if BY_NAME.contains(&name) {
                    self.unread(GapReason::DynamicName, node);
                }
                return Value::unknown(at);
            }
        }
        Value::of(self.call_of_named(node, named, &function, at))
    }

    fn lambda_at(&mut self, node: Node<'_>, mut place: Place<'t>) {
        let parameters = node.child_by_field_name("parameters").map(parts);
        let parameters = parameters.unwrap_or_default();
        // The values that they have when nothing is given are read around it.
        for parameter in &parameters {
            if let Some(value) = parameter.child_by_field_name("value") {
                self.value_at(value, ReferenceRole::Value, &place);
            }
        }
        let names = parameters.into_iter().filter_map(parameter_name);
        place.own.extend(names.map(|name| self.source.text(name)));
        if let Some(body) = node.child_by_field_name("body") {
            self.value_at(body, ReferenceRole::Value, &place);
        }
    }

    fn comprehension_at(&mut self, node: Node<'_>, mut place: Place<'t>) {
        let body = node.child_by_field_name("body");
        for part in parts(node) {
            if Some(part) == body {
                continue;
            }
            if part.kind() != "for_in_clause" {
                self.value_at(part, ReferenceRole::Value, &place);
                continue;
            }
            // `for a in one, two` goes over several.
            let mut cursor = part.walk();
            let over = part.children_by_field_name("right", &mut cursor);
            for over in over.filter(|over| over.is_named()) {
                self.value_at(over, ReferenceRole::Value, &place);
            }
            let mut waiting: Vec<Node<'_>> = part.child_by_field_name("left").into_iter().collect();
            while let Some(target) = waiting.pop() {
                match target.kind() {
                    "identifier" => place.own.push(self.source.text(target)),
                    "attribute" | "subscript" => {
                        self.value_at(target, ReferenceRole::Value, &place);
                    }
                    _ => waiting.extend(parts(target)),
                }
            }
        }
        if let Some(body) = body {
            self.value_at(body, ReferenceRole::Value, &place);
        }
    }
}
