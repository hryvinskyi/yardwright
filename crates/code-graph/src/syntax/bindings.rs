//! Small, file-local hints for qualified lookups. Missing receiver types stay unknown.
use super::{declaration, name_node, text};
use std::collections::HashMap;
use tree_sitter::Node;

pub(super) fn last_name(raw: &str) -> Option<&str> {
    let s = raw
        .trim_start_matches('$')
        .rsplit(['\\', ':', '.'])
        .next()?;
    (!s.is_empty() && s.chars().all(|c| c == '_' || c.is_alphanumeric())).then_some(s)
}
fn type_name<'a>(node: Node<'_>, src: &'a str) -> Option<&'a str> {
    let raw = text(node, src).trim_start_matches(['?', ':', '&']).trim();
    if raw.contains(['|', ',', '[', '(']) {
        return None;
    }
    let s = raw.split('<').next()?.split_whitespace().next_back()?;
    last_name(s)
}
pub(super) fn receiver(n: Node<'_>) -> Option<Node<'_>> {
    ["object", "scope", "value", "path"]
        .iter()
        .find_map(|k| n.child_by_field_name(k))
}

#[derive(Default)]
pub(super) struct Bindings<'a> {
    aliases: HashMap<&'a str, &'a str>,
    members: HashMap<(&'a str, &'a str), Option<&'a str>>,
    variables: Vec<HashMap<&'a str, &'a str>>,
    interfaces: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Bindings<'a> {
    pub fn collect(root: Node<'_>, src: &'a str) -> Self {
        let mut b = Self::default();
        b.scan(root, src, "", 0);
        b.push();
        b
    }
    fn scan(&mut self, n: Node<'_>, src: &'a str, mut owner: &'a str, depth: usize) {
        if depth > 64 {
            return;
        }
        if matches!(
            n.kind(),
            "use_as_clause" | "namespace_use_clause" | "import_specifier" | "aliased_import"
        ) {
            if let Some(alias) = n.child_by_field_name("alias")
                && let Some(name) = n
                    .child_by_field_name("name")
                    .or_else(|| n.child_by_field_name("path"))
                    .or_else(|| n.named_child(0))
                && let Some(original) = last_name(text(name, src))
            {
                self.aliases.insert(text(alias, src), original);
            }
            return;
        }
        if matches!(n.kind(), "class_interface_clause" | "implements_clause") {
            let mut cursor = n.walk();
            for contract in n.named_children(&mut cursor) {
                if let Some(name) = type_name(contract, src) {
                    self.interfaces.entry(owner).or_default().push(name);
                }
            }
        }
        if let Some((kind, decl)) = declaration(n) {
            let name = text(name_node(decl), src);
            if matches!(kind, "class" | "trait" | "impl" | "interface" | "enum") {
                owner = name;
            } else {
                let ty = n
                    .child_by_field_name("return_type")
                    .or_else(|| n.child_by_field_name("type"))
                    .or_else(|| {
                        n.parent()
                            .filter(|p| p.kind() == "property_declaration")
                            .and_then(|p| p.child_by_field_name("type"))
                    });
                if let Some(ret) = ty.and_then(|t| type_name(t, src)) {
                    self.members
                        .entry((owner, name))
                        .and_modify(|r| {
                            if *r != Some(ret) {
                                *r = None
                            }
                        })
                        .or_insert(Some(ret));
                }
                return;
            }
        }
        let mut cursor = n.walk();
        for child in n.named_children(&mut cursor) {
            self.scan(child, src, owner, depth + 1)
        }
    }
    pub fn interfaces(&self, owner: &str) -> Vec<&'a str> {
        self.interfaces.get(owner).cloned().unwrap_or_default()
    }
    pub fn push(&mut self) {
        self.variables.push(HashMap::new())
    }
    pub fn pop(&mut self) {
        self.variables.pop();
    }
    pub fn alias(&self, name: &'a str) -> &'a str {
        self.aliases.get(name).copied().unwrap_or(name)
    }

    pub fn observe(&mut self, node: Node<'_>, src: &'a str, owner: &'a str) {
        if !matches!(
            node.kind(),
            "parameter"
                | "simple_parameter"
                | "typed_parameter"
                | "required_parameter"
                | "optional_parameter"
                | "let_declaration"
                | "variable_declarator"
                | "assignment"
                | "assignment_expression"
        ) {
            return;
        }
        let Some(var) = node
            .child_by_field_name("pattern")
            .or_else(|| node.child_by_field_name("name"))
            .or_else(|| node.child_by_field_name("left"))
            .or_else(|| node.named_child(0))
        else {
            return;
        };
        let Some(name) = last_name(text(var, src)) else {
            return;
        };
        let ty = node
            .child_by_field_name("type")
            .and_then(|t| type_name(t, src))
            .or_else(|| {
                node.child_by_field_name("value")
                    .or_else(|| node.child_by_field_name("right"))
                    .and_then(|v| self.infer(v, src, owner, 0))
            });
        if let Some(variables) = self.variables.last_mut() {
            variables.insert(name, ty.unwrap_or("?"));
        }
    }

    fn infer(&self, n: Node<'_>, src: &'a str, owner: &'a str, depth: u8) -> Option<&'a str> {
        if depth > 8 {
            return None;
        }
        if matches!(n.kind(), "object_creation_expression" | "new_expression") {
            return n.named_child(0).and_then(|node| last_name(text(node, src)));
        }
        let callee = n.child_by_field_name("function").unwrap_or(n);
        if let Some(r) = receiver(callee) {
            let class = self.infer(r, src, owner, depth + 1)?;
            let prop = text(name_node(callee), src);
            return self.members.get(&(class, prop)).copied().flatten();
        }
        let name = last_name(text(callee, src))?;
        if matches!(name, "this" | "self" | "Self" | "cls" | "static") {
            return Some(owner);
        }
        if let Some(ty) = self.variables.iter().rev().find_map(|vars| vars.get(name)) {
            return Some(ty);
        }
        if name.starts_with(char::is_uppercase) {
            return Some(self.alias(name));
        }
        self.members.get(&("", name)).copied().flatten()
    }

    pub fn qualifier(&self, n: Node<'_>, src: &'a str, owner: &'a str) -> &'a str {
        match receiver(n) {
            None => "",
            Some(r) => self
                .infer(r, src, owner, 0)
                .map(|name| self.alias(name))
                .unwrap_or("?"),
        }
    }
}
