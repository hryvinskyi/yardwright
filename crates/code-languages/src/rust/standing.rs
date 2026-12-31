//! What the attributes around a place say of it: its conditions, and whether it is there for tests.

use tree_sitter::Node;
use yw_code_model::facts::{Condition, MOST_TEXT_BYTES};

use crate::parts::limits;
use crate::parts::source::Source;

/// How many conditions of a place are told. One under this many is as conditional as under more.
const MOST_CONDITIONS: usize = 32;

/// The conditions under which the place that was reached stands, and whether it is there for tests.
///
/// [`Self::begin`] and [`Self::end`] go around every node that is gone into.
#[derive(Debug, Default)]
pub(super) struct Standing<'t> {
    conditions: Vec<Condition>,
    test: bool,
    around: Vec<Around>,
    /// The attributes of the node that comes next, and how deep they stand.
    waiting: Option<(usize, Said<'t>)>,
}

/// What holds again when a node ends.
#[derive(Debug)]
struct Around {
    conditions: usize,
    test: bool,
}

/// What attributes say.
#[derive(Debug, Default)]
struct Said<'t> {
    conditions: Vec<Condition>,
    test: bool,
    own: Own<'t>,
}

/// What attributes say of the item alone that they stand at.
#[derive(Debug, Default)]
pub(super) struct Own<'t> {
    /// The attribute that says where the file of a module stands.
    pub(super) moved: Option<&'t str>,
    /// Whether it gives a macro to other packages.
    pub(super) exported: bool,
    /// Whether the compiler calls it as a macro.
    pub(super) is_macro: bool,
    /// The macros that are called at it.
    pub(super) macros: Vec<MacroAbove<'t>>,
}

/// A macro that is called by an attribute.
#[derive(Debug)]
pub(super) struct MacroAbove<'t> {
    /// Its path as the text has it.
    pub(super) path: &'t str,
    pub(super) is_derived: bool,
}

impl<'t> Standing<'t> {
    pub(super) fn new(test: bool) -> Self {
        Self {
            test,
            ..Self::default()
        }
    }

    pub(super) fn conditions(&self) -> &[Condition] {
        &self.conditions
    }

    pub(super) const fn is_test(&self) -> bool {
        self.test
    }

    /// Reads an attribute. It is said of the node that follows, or of everything in the present node
    /// when it stands inside it.
    pub(super) fn attribute(&mut self, node: Node<'t>, above: &str, source: &Source<'t>) {
        let inside = node.kind() == "inner_attribute_item"
            || matches!(
                above,
                "match_arm" | "field_initializer" | "shorthand_field_initializer"
            );
        let depth = self.around.len();
        let mut said = self
            .waiting
            .take_if(|(at, _)| *at == depth && !inside)
            .map(|(_, said)| said)
            .unwrap_or_default();
        said.read(node, source);
        if inside {
            self.hold(said);
        } else {
            self.waiting = Some((depth, said));
        }
    }

    /// The next node begins, and with it what its attributes say.
    pub(super) fn begin(&mut self) -> Own<'t> {
        self.around.push(Around {
            conditions: self.conditions.len(),
            test: self.test,
        });
        let depth = self.around.len();
        match self.waiting.take_if(|(at, _)| *at + 1 == depth) {
            Some((_, said)) => self.hold(said),
            None => Own::default(),
        }
    }

    pub(super) fn end(&mut self) {
        // Attributes at the end of a node belong to nothing.
        let depth = self.around.len();
        self.waiting.take_if(|(at, _)| *at >= depth);
        if let Some(around) = self.around.pop() {
            self.conditions.truncate(around.conditions);
            self.test = around.test;
        }
    }

    fn hold(&mut self, said: Said<'t>) -> Own<'t> {
        for condition in said.conditions {
            if self.conditions.len() < MOST_CONDITIONS && !self.conditions.contains(&condition) {
                self.conditions.push(condition);
            }
        }
        self.test |= said.test;
        said.own
    }
}

impl<'t> Said<'t> {
    fn read(&mut self, item: Node<'t>, source: &Source<'t>) {
        let mut cursor = item.walk();
        let Some(attribute) = item
            .named_children(&mut cursor)
            .find(|child| child.kind() == "attribute")
        else {
            return;
        };
        let written = source.text(attribute);
        let (name, rest) = split_name(written);
        match name.as_str() {
            "cfg" => {
                if let Some(condition) = inside(rest) {
                    self.conditions.push(limits::condition(condition));
                    self.test |= is_only_for_tests(condition);
                }
            }
            "cfg_attr" => self.read_conditional(rest, source.text(item)),
            "macro_export" => self.own.exported = true,
            _ => self.read_plain(written, source.text(item)),
        }
    }

    /// Reads an attribute that says the same whether or not a condition stands at it.
    fn read_plain(&mut self, written: &'t str, item: &'t str) {
        let (name, rest) = split_name(written);
        let name = name.as_str();
        if name == "derive" {
            let derived = inside(rest).map(parts).unwrap_or_default().into_iter();
            self.own.macros.extend(derived.map(|path| MacroAbove {
                path,
                is_derived: true,
            }));
        } else if !is_of_the_language(name) {
            self.own.macros.push(MacroAbove {
                path: written.strip_suffix(rest).unwrap_or(written),
                is_derived: false,
            });
        }
        if name == "path" {
            self.own.moved = Some(item);
        }
        self.own.is_macro |= matches!(
            name,
            "proc_macro" | "proc_macro_attribute" | "proc_macro_derive"
        );
        self.test |= name == "test" || name.ends_with("::test");
    }

    /// Reads the attributes that are there only under a condition.
    fn read_conditional(&mut self, arguments: &'t str, item: &'t str) {
        let Some(arguments) = inside(arguments) else {
            return;
        };
        let mut parts = parts(arguments).into_iter();
        let Some(condition) = parts.next() else {
            return;
        };
        for part in parts {
            let (name, rest) = split_name(part);
            if name != "cfg" {
                self.read_plain(part, item);
            } else if let Some(second) = inside(rest) {
                // Where the first does not hold there is no second one to fulfil.
                let either = format!("any(not({condition}),{second})");
                self.conditions.push(limits::condition(&either));
            }
        }
    }
}

/// Whether an attribute that may stand at a type or at a block of it is one of the language or speaks to
/// a tool, so that it gives the type nothing.
fn is_of_the_language(name: &str) -> bool {
    let tools = ["clippy", "diagnostic", "miri", "rust_analyzer", "rustfmt"];
    let of_a_tool = name.split_once("::");
    of_a_tool.is_some_and(|(tool, _)| tools.contains(&tool))
        || matches!(
            name,
            "allow"
                | "automatically_derived"
                | "deny"
                | "deprecated"
                | "doc"
                | "expect"
                | "forbid"
                | "must_use"
                | "non_exhaustive"
                | "repr"
                | "warn"
        )
}

/// The path that an attribute begins with, and what follows it.
fn split_name(attribute: &str) -> (String, &str) {
    let end = attribute
        .find(|letter: char| !(letter.is_alphanumeric() || "_:# \t\n\r".contains(letter)))
        .unwrap_or(attribute.len());
    let (name, rest) = attribute.split_at_checked(end).unwrap_or((attribute, ""));
    (name.split_whitespace().collect(), rest)
}

/// What stands between the brackets that a text consists of.
fn inside(text: &str) -> Option<&str> {
    let text = text.trim().strip_prefix('(')?;
    text.strip_suffix(')').map(str::trim)
}

/// The parts of a text between the commas that stand in no brackets and in no literal.
fn parts(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quoted, mut escaped, mut start) = (0_usize, false, false, 0);
    for (at, letter) in text.char_indices() {
        match letter {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(text.get(start..at).unwrap_or_default().trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(text.get(start..).unwrap_or_default().trim());
    parts.retain(|part| !part.is_empty());
    parts
}

/// Whether a condition holds in builds for tests and in no other.
fn is_only_for_tests(condition: &str) -> bool {
    if condition.len() > MOST_TEXT_BYTES {
        return false;
    }
    let mut waiting = vec![condition];
    while let Some(condition) = waiting.pop() {
        let (name, rest) = split_name(condition);
        match (name.as_str(), inside(rest)) {
            ("test", None) if rest.is_empty() => return true,
            ("all", Some(all)) => waiting.extend(parts(all)),
            _ => {}
        }
    }
    false
}
