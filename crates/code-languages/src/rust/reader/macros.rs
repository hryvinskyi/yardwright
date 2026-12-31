//! Calls of macros, and the words that they hide.

use std::collections::HashSet;

use tree_sitter::Node;
use yw_code_model::facts::{ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Term, TermKind};

use super::names::of_path;
use super::{Gives, Reader, terms};
use crate::parts::walk::Way;
use crate::rust::fragments::{Fragment, known, tokens};
use crate::rust::library::{MacroGives, ambient};
use crate::rust::outline::Space;
use crate::rust::written::{Written, plain, written};

impl<'t> Reader<'t, '_> {
    /// Enters the arguments of a macro when they could be read as expressions.
    pub(super) fn enter_macro(&mut self, node: Node<'t>) -> Way<'t> {
        let Some(own) = self.fragments.of(node) else {
            self.hidden_macro(node);
            // It is left like others, and says then what it gives.
            return Way::Into;
        };
        self.refer_to_macro(node);
        self.named_arguments.insert(own.arguments.id());
        self.captures(own);
        Way::Through(own.arguments)
    }

    /// States the call of a macro whose arguments are loose tokens.
    pub(super) fn hidden_macro(&mut self, node: Node<'t>) {
        self.refer_to_macro(node);
        let Some(tokens) = tokens(node) else { return };
        self.words(tokens);
        if self.calls_something(tokens)
            && let Some(name) = node.child_by_field_name("macro")
        {
            let name = name.child_by_field_name("name").unwrap_or(name);
            self.gap(GapReason::MacroCall, name, None);
        }
    }

    pub(super) fn leave_macro(&mut self, node: Node<'t>) -> Gives<'t> {
        let at = self.source.span(node);
        let gives = known(node, self.place(), &self.lookup, self.source).map(|own| own.gives);
        Gives::Term(match gives {
            Some(MacroGives::Never) => {
                self.scopes.leave();
                return Gives::Never;
            }
            Some(MacroGives::Nothing) => terms::builtin("()", at),
            Some(MacroGives::Text) => terms::stated(of_path(ambient("String"), Vec::new()), at),
            Some(MacroGives::Unknown) | None => Term {
                kind: TermKind::Unknown(GapReason::MacroCall),
                ..terms::unknown(at)
            },
        })
    }

    fn refer_to_macro(&mut self, node: Node<'t>) {
        let path = node
            .child_by_field_name("macro")
            .and_then(|own| Written::of(own, self.source));
        let Some(path) = path else { return };
        let Some(last) = path.segments.last().copied() else {
            return;
        };
        let leads = self.leads(&path, Space::Macro);
        let own = self
            .lookup
            .path(&leads, &written(&path), self.standing.conditions());
        self.refer(ReferenceRole::Macro, last, Target::Path(own));
    }

    /// Reads the variables that the text of a formatting macro names between braces.
    fn captures(&mut self, own: Fragment<'t>) {
        let Some(position) = own.known.format else {
            return;
        };
        let mut cursor = own.arguments.walk();
        let arguments: Vec<Node<'t>> = own
            .arguments
            .named_children(&mut cursor)
            .filter(|child| !child.is_extra())
            .collect();
        let text = arguments
            .get(position)
            .filter(|own| matches!(own.kind(), "string_literal" | "raw_string_literal"));
        let Some(text) = text else { return };
        let given: HashSet<&str> = arguments
            .iter()
            .filter(|own| own.kind() == "assignment_expression")
            .filter_map(|own| own.child_by_field_name("left"))
            .map(|name| self.source.text(name))
            .collect();
        let is_raw = text.kind() == "raw_string_literal";
        for (start, name) in named_between_braces(self.source.text(*text), is_raw) {
            if given.contains(name) {
                continue;
            }
            let start = text.start_byte() + start;
            let span = self.source.between(start, start + name.len());
            if let Some(site) = self.source.site(span) {
                self.value_in_text(plain(name), *text, site);
            }
        }
    }

    /// Takes the identifiers of a part of the text as words, and the literals that hold nothing but
    /// one.
    pub(super) fn words(&mut self, node: Node<'t>) {
        if self.is_quiet {
            return;
        }
        let source = self.source;
        let facts = &mut self.facts;
        each_leaf(node, |leaf| match leaf.kind() {
            "identifier"
            | "type_identifier"
            | "field_identifier"
            | "shorthand_field_identifier" => facts.word(plain(source.text(leaf))),
            "string_content" if is_identifier(source.text(leaf)) => {
                facts.word(source.text(leaf));
            }
            _ => {}
        });
    }

    /// Whether loose tokens hold a name with brackets behind it, as a call is written.
    fn calls_something(&self, tokens: Node<'t>) -> bool {
        let mut waiting = vec![tokens];
        while let Some(tree) = waiting.pop() {
            let mut cursor = tree.walk();
            let mut is_name = false;
            for child in tree.children(&mut cursor) {
                if child.kind() == "token_tree" {
                    if is_name && self.source.text(child).starts_with('(') {
                        return true;
                    }
                    waiting.push(child);
                } else if child.kind() == "token_repetition" {
                    waiting.push(child);
                }
                is_name = child.kind() == "identifier";
            }
        }
        false
    }
}

/// Goes through the leaves of a tree in the order of the text.
fn each_leaf<'t>(node: Node<'t>, mut seen: impl FnMut(Node<'t>)) {
    let mut cursor = node.walk();
    let mut depth = 0_usize;
    loop {
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        seen(cursor.node());
        while !cursor.goto_next_sibling() {
            if depth == 0 || !cursor.goto_parent() {
                return;
            }
            depth -= 1;
        }
    }
}

fn is_identifier(text: &str) -> bool {
    let mut letters = text.chars();
    letters
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_')
        && letters.all(|letter| letter.is_alphanumeric() || letter == '_')
}

/// The names at the start of each `{…}` in a literal, with where they stand. The number of a letter
/// also stands between braces, except in a raw literal, which knows no such letters.
fn named_between_braces(text: &str, is_raw: bool) -> Vec<(usize, &str)> {
    let mut names = Vec::new();
    let mut rest = text.char_indices().peekable();
    while let Some((at, letter)) = rest.next() {
        if letter == '\\' && !is_raw {
            if rest.next().is_some_and(|(_, escaped)| escaped == 'u') {
                rest.next_if(|(_, next)| *next == '{');
            }
            continue;
        }
        if letter != '{' || rest.next_if(|(_, next)| *next == '{').is_some() {
            continue;
        }
        let inner = text.get(at + 1..).unwrap_or_default();
        let end = inner.find([':', '}']).unwrap_or(0);
        let name = inner.get(..end).unwrap_or_default().trim_end();
        if is_identifier(name) {
            names.push((at + 1, name));
        }
    }
    names
}
