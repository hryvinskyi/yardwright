//! File-local facts. Targets stay symbolic so a new declaration can change an old answer
//! without rewriting every caller, or expanding a popular name into a quadratic edge table.
mod bindings;
use crate::{Error, Result, hash};
use bindings::{Bindings, last_name, receiver};
use std::collections::BTreeMap;
use std::path::Path;
use tree_sitter::{Node, Parser, Tree};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Language {
    Rust,
    Php,
    Python,
    Typescript,
    Tsx,
    Javascript,
}

impl Language {
    pub fn of(path: &str) -> Option<Self> {
        match Path::new(path).extension()?.to_str()? {
            "rs" => Some(Self::Rust),
            "php" | "phtml" => Some(Self::Php),
            "py" | "pyi" => Some(Self::Python),
            "ts" | "mts" | "cts" => Some(Self::Typescript),
            "tsx" => Some(Self::Tsx),
            "js" | "jsx" | "mjs" | "cjs" => Some(Self::Javascript),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Php => "php",
            Self::Python => "python",
            Self::Typescript | Self::Tsx => "typescript",
            Self::Javascript => "javascript",
        }
    }
    fn grammar(self) -> tree_sitter::Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::Php => tree_sitter_php::LANGUAGE_PHP.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Typescript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::Javascript => tree_sitter_javascript::LANGUAGE.into(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Parsers(BTreeMap<Language, Parser>);
#[derive(Default)]
pub(crate) struct Facts {
    pub defs: Vec<Definition>,
    pub links: Vec<Reference>,
    pub issue: Option<&'static str>,
}

pub(crate) struct Definition {
    pub name: String,
    pub owner: String,
    pub kind: &'static str,
    pub site: Site,
    pub span: (usize, usize),
    pub signature: [u8; 16],
    pub body: [u8; 16],
    pub test: bool,
}
pub(crate) struct Reference {
    pub source: usize,
    pub name: String,
    pub owner: String,
    pub kind: &'static str,
    pub site: Site,
}

pub(crate) struct Site {
    pub line: usize,
    pub column: usize,
    pub start: usize,
    pub end: usize,
}
impl Site {
    fn at(node: Node<'_>) -> Self {
        let p = node.start_position();
        Self {
            line: p.row + 1,
            column: p.column + 1,
            start: node.start_byte(),
            end: node.end_byte(),
        }
    }
}
fn text<'a>(node: Node<'_>, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or_default()
}

fn is_test(path: &str) -> bool {
    path.split('/').any(|p| {
        matches!(
            p,
            "tests" | "test" | "__tests__" | "spec" | "tests.rs" | "tests.py"
        ) || p.starts_with("test_")
            || p.ends_with("_tests.rs")
            || p.ends_with("_test.py")
            || p.ends_with("Test.php")
            || p.contains(".test.")
            || p.contains(".spec.")
    })
}

fn test_attribute(node: Node<'_>, src: &str) -> bool {
    let mut prev = node.prev_named_sibling();
    while let Some(p) = prev {
        if p.kind() != "attribute_item" {
            break;
        }
        let attr = text(p, src).replace(' ', "");
        if attr == "#[cfg(test)]" || attr == "#[test]" || attr.ends_with("::test]") {
            return true;
        }
        prev = p.prev_named_sibling();
    }
    false
}

impl Parsers {
    pub fn parse(&mut self, lang: Language, path: &str, data: &[u8]) -> Result<Facts> {
        self.analyze(lang, path, data).map(|(facts, _)| facts)
    }

    pub(crate) fn analyze(
        &mut self,
        lang: Language,
        path: &str,
        data: &[u8],
    ) -> Result<(Facts, Option<Tree>)> {
        let Ok(src) = std::str::from_utf8(data) else {
            return Ok((
                Facts {
                    issue: Some("invalid_utf8"),
                    ..Facts::default()
                },
                None,
            ));
        };
        if src.contains('\0') {
            return Ok((
                Facts {
                    issue: Some("binary"),
                    ..Facts::default()
                },
                None,
            ));
        }
        let parser = match self.0.entry(lang) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let mut parser = Parser::new();
                parser
                    .set_language(&lang.grammar())
                    .map_err(|_| Error::Parser)?;
                e.insert(parser)
            }
        };
        let tree = parser.parse(data, None).ok_or(Error::Parser)?;
        let root = tree.root_node();
        let mut facts = Facts {
            issue: root.has_error().then_some("syntax_error"),
            ..Facts::default()
        };
        let test = is_test(path);
        facts.defs.push(Definition {
            name: "<file>".into(),
            owner: String::new(),
            kind: "file",
            test,
            site: Site {
                line: 1,
                column: 1,
                start: 0,
                end: 0,
            },
            span: (0, src.len()),
            signature: [0; 16],
            body: hash(data),
        });
        let mut visitor = Visitor {
            src,
            lang,
            facts,
            bindings: Bindings::collect(root, src),
        };
        visitor.walk(
            root,
            Scope {
                source: 0,
                owner: "",
                contract: "",
                test,
            },
        );
        Ok((visitor.facts, Some(tree)))
    }
}

#[derive(Clone, Copy)]
struct Scope<'a> {
    source: usize,
    owner: &'a str,
    contract: &'a str,
    test: bool,
}
struct Visitor<'a> {
    src: &'a str,
    lang: Language,
    facts: Facts,
    bindings: Bindings<'a>,
}

fn declaration(node: Node<'_>) -> Option<(&'static str, Node<'_>)> {
    let kind = match node.kind() {
        "trait_item" | "trait_declaration" => "trait",
        "interface_declaration" => "interface",
        "struct_item"
        | "union_item"
        | "class_declaration"
        | "class_definition"
        | "abstract_class_declaration" => "class",
        "enum_declaration" | "enum_item" => "enum",
        "type_item" | "type_alias_declaration" => "type",
        "function_item"
        | "function_signature_item"
        | "function_definition"
        | "function_declaration"
        | "method_declaration"
        | "method_definition"
        | "method_signature"
        | "function_signature"
        | "generator_function_declaration" => "function",
        "variable_declarator"
            if node
                .child_by_field_name("value")
                .is_some_and(|v| matches!(v.kind(), "arrow_function" | "function_expression")) =>
        {
            "function"
        }
        "const_item" | "static_item" | "const_element" => "constant",
        "field_declaration"
        | "property_element"
        | "property_promotion_parameter"
        | "public_field_definition" => "field",
        "impl_item" => return Some(("impl", node.child_by_field_name("type")?)),
        _ => return None,
    };
    Some((
        kind,
        node.child_by_field_name("name")
            .or_else(|| node.named_child(0))?,
    ))
}

fn name_node(mut node: Node<'_>) -> Node<'_> {
    for _ in 0..12 {
        let field = match node.kind() {
            "scoped_identifier"
            | "scoped_type_identifier"
            | "member_call_expression"
            | "nullsafe_member_call_expression"
            | "scoped_call_expression"
            | "member_access_expression"
            | "nullsafe_member_access_expression" => "name",
            "field_expression" => "field",
            "member_expression" => "property",
            "attribute" => "attribute",
            "generic_function" => "function",
            "generic_type" => "type",
            "qualified_name" | "namespace_name" | "variable_name" => {
                let Some(inner) = u32::try_from(node.named_child_count().saturating_sub(1))
                    .ok()
                    .and_then(|last| node.named_child(last))
                else {
                    break;
                };
                node = inner;
                continue;
            }
            _ => break,
        };
        let Some(next) = node.child_by_field_name(field) else {
            break;
        };
        node = next;
    }
    node
}

fn is_value(node: Node<'_>) -> bool {
    node.parent().is_some_and(|p| {
        matches!(
            p.kind(),
            "arguments"
                | "argument_list"
                | "argument"
                | "return_statement"
                | "return_expression"
                | "expression_statement"
                | "list"
                | "array"
                | "tuple"
        ) || p.child_by_field_name("value") == Some(node)
            || p.child_by_field_name("right") == Some(node)
    })
}

fn has_placeholder(call: Node<'_>) -> bool {
    call.child_by_field_name("arguments").is_some_and(|args| {
        args.named_child(0)
            .is_some_and(|n| n.kind() == "variadic_placeholder")
    })
}

impl<'a> Visitor<'a> {
    // Long chains of builder calls can be hundreds of nodes deep.
    fn walk(&mut self, root: Node<'_>, initial: Scope<'a>) {
        let mut cursor = root.walk();
        let mut path = Vec::new();
        let mut scope = initial;
        loop {
            let node = cursor.node();
            if self.facts.links.len() + self.facts.defs.len() > 60_000 {
                self.facts.issue = Some("syntax_limit");
                return;
            }
            let (next, pop) = if node.is_named() {
                self.enter(node, scope)
            } else {
                (scope, false)
            };
            path.push((scope, pop));
            if node.is_named() && cursor.goto_first_child() {
                scope = next;
                continue;
            }
            loop {
                let Some((previous, pop)) = path.pop() else {
                    return;
                };
                if pop {
                    self.bindings.pop()
                }
                scope = previous;
                if cursor.goto_next_sibling() {
                    break;
                }
                if !cursor.goto_parent() {
                    return;
                }
            }
        }
    }

    fn enter(&mut self, node: Node<'_>, mut scope: Scope<'a>) -> (Scope<'a>, bool) {
        if node.kind() == "mod_item" && test_attribute(node, self.src) {
            scope.test = true;
        }
        let mut pop = false;
        if let Some((mut kind, declared)) = declaration(node) {
            let named = name_node(declared);
            let name = text(named, self.src);
            if name.is_empty() || name.len() > 256 {
                self.facts.issue = Some("unsupported_name");
                return (scope, false);
            }
            let owner = scope.owner;
            let is_container = matches!(kind, "class" | "enum" | "impl" | "trait" | "interface");
            if kind == "function" && !owner.is_empty() {
                kind = "method"
            }
            scope.test |= test_attribute(node, self.src)
                || name.starts_with("test_")
                || (self.lang == Language::Php
                    && name.starts_with("test")
                    && owner.ends_with("Test"));
            let body = node
                .child_by_field_name("body")
                .or_else(|| node.child_by_field_name("value"));
            let head = self
                .src
                .get(node.start_byte()..body.map_or(node.end_byte(), |v| v.start_byte()))
                .unwrap_or_default()
                .trim_end();
            let signature = hash(head.as_bytes());
            let signature_only = is_container && body.is_some();
            let id = self.facts.defs.len();
            self.facts.defs.push(Definition {
                name: name.into(),
                owner: owner.into(),
                kind,
                test: scope.test,
                site: Site::at(named),
                span: (node.start_byte(), node.end_byte()),
                signature,
                body: if signature_only {
                    signature
                } else {
                    hash(text(node, self.src).as_bytes())
                },
            });
            scope.source = id;
            if is_container {
                scope.owner = name;
                scope.contract = "";
                if let Some(base) = node.child_by_field_name("trait") {
                    let target = name_node(base);
                    scope.contract = self.bindings.alias(text(target, self.src));
                    self.link(scope, target, "", "implements");
                }
            } else if matches!(kind, "function" | "method") {
                if !scope.contract.is_empty() {
                    self.link(scope, named, scope.contract, "implements")
                }
                for interface in self.bindings.interfaces(owner) {
                    self.link(scope, named, self.bindings.alias(interface), "implements")
                }
                self.bindings.push();
                pop = true;
            }
        }
        self.bindings.observe(node, self.src, scope.owner);
        match node.kind() {
            "call"
            | "call_expression"
            | "function_call_expression"
            | "member_call_expression"
            | "nullsafe_member_call_expression"
            | "scoped_call_expression" => {
                let callee = node.child_by_field_name("function").unwrap_or(node);
                if !matches!(
                    callee.kind(),
                    "call"
                        | "call_expression"
                        | "parenthesized_expression"
                        | "variable_name"
                        | "subscript_expression"
                        | "function_call_expression"
                ) {
                    let callee = callee.child_by_field_name("function").unwrap_or(callee);
                    let target = name_node(callee);
                    let owner = self.bindings.qualifier(callee, self.src, scope.owner);
                    let kind = if has_placeholder(node) {
                        "references"
                    } else {
                        "calls"
                    };
                    if target != node || node.child_by_field_name("name").is_some() {
                        self.link(scope, target, owner, kind)
                    }
                }
            }
            "object_creation_expression" | "new_expression" => {
                if let Some(target) = node
                    .child_by_field_name("constructor")
                    .or_else(|| node.named_child(0))
                {
                    self.link(scope, name_node(target), "", "constructs")
                }
            }
            "attribute"
            | "member_expression"
            | "field_expression"
            | "member_access_expression"
            | "nullsafe_member_access_expression" => {
                if !node
                    .parent()
                    .is_some_and(|p| p.child_by_field_name("function") == Some(node))
                {
                    let owner = self.bindings.qualifier(node, self.src, scope.owner);
                    if receiver(node).is_some() {
                        self.link(
                            scope,
                            name_node(node),
                            owner,
                            if self.lang == Language::Php {
                                "field"
                            } else {
                                "references"
                            },
                        )
                    }
                }
            }
            "base_clause"
            | "class_interface_clause"
            | "implements_clause"
            | "extends_clause"
            | "extends_type_clause" => {
                let mut cursor = node.walk();
                for base in node.named_children(&mut cursor) {
                    self.link(scope, name_node(base), "", "implements")
                }
            }
            "type_identifier" | "named_type" => {
                if !node.parent().is_some_and(|n| {
                    n.child_by_field_name("name") == Some(node)
                        || matches!(
                            n.kind(),
                            "impl_item" | "implements_clause" | "extends_clause"
                        )
                }) {
                    self.link(scope, name_node(node), "", "type")
                }
            }
            "identifier" | "name" | "scoped_identifier" if is_value(node) => {
                self.link(scope, name_node(node), "", "references")
            }
            _ => {}
        }
        (scope, pop)
    }
    fn link(&mut self, scope: Scope<'a>, target: Node<'_>, owner: &str, kind: &'static str) {
        let Some(raw) = last_name(text(target, self.src)) else {
            return;
        };
        let name = if owner.is_empty() {
            self.bindings.alias(raw)
        } else {
            raw
        };
        if name.len() > 256
            || owner.len() > 256
            || matches!(
                name,
                "self" | "Self" | "this" | "super" | "true" | "false" | "null"
            )
        {
            return;
        }
        self.facts.links.push(Reference {
            source: scope.source,
            name: name.to_owned(),
            owner: owner.into(),
            kind,
            site: Site::at(target),
        });
    }
}
