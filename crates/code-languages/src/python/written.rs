//! What single nodes of the tree say, wherever they stand.

use std::collections::HashSet;

use tree_sitter::Node;
use yw_code_model::names::RelativePath;

use crate::parts::source::Source;

/// The module that a file is.
#[derive(Debug)]
pub(super) struct File {
    /// The path of the file without what only its name tells.
    pub(super) module: Vec<String>,
    /// The package that a relative import starts at.
    package: Vec<String>,
    /// Whether it holds tests.
    pub(super) is_test: bool,
}

impl File {
    pub(super) fn of(path: &RelativePath, is_test: bool) -> Self {
        let mut module: Vec<String> = path.parts().map(str::to_owned).collect();
        let stem = module.pop().map(|name| {
            let stem = name.strip_suffix(".py");
            stem.or_else(|| name.strip_suffix(".pyw"))
                .map_or_else(|| name.clone(), str::to_owned)
        });
        let package = module.clone();
        // A package is the module of its directory.
        if let Some(stem) = stem.filter(|stem| stem != "__init__") {
            module.push(stem);
        }
        Self {
            module,
            package,
            is_test,
        }
    }

    /// The package that so many dots lead to from here: the own one for one dot; none above the
    /// root of the repository.
    pub(super) fn above(&self, dots: usize) -> Option<&[String]> {
        let kept = self.package.len().checked_sub(dots.checked_sub(1)?)?;
        self.package.get(..kept)
    }
}

/// The children of a node that say something.
pub(super) fn parts(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let named = node.named_children(&mut cursor);
    named.filter(|child| child.kind() != "comment").collect()
}

/// The first child that says something.
pub(super) fn only(node: Node<'_>) -> Option<Node<'_>> {
    parts(node).into_iter().next()
}

/// The child that says something, when no other one does.
pub(super) fn single(node: Node<'_>) -> Option<Node<'_>> {
    match parts(node).as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

/// The names of a dotted name, each with its node.
pub(super) fn dotted<'n, 's>(node: Node<'n>, source: &Source<'s>) -> Vec<(&'s str, Node<'n>)> {
    let names = parts(node).into_iter();
    let names = names.filter(|child| child.kind() == "identifier");
    names.map(|child| (source.text(child), child)).collect()
}

/// The text of a string that holds nothing that is put in while the program runs.
pub(super) fn literal<'n, 's>(node: Node<'n>, source: &Source<'s>) -> Option<(&'s str, Node<'n>)> {
    if node.kind() != "string" {
        return None;
    }
    match parts(node).as_slice() {
        [start, content, end]
            if start.kind() == "string_start"
                && content.kind() == "string_content"
                && end.kind() == "string_end"
                && parts(*content).is_empty() =>
        {
            Some((source.text(*content), *content))
        }
        _ => None,
    }
}

/// Whether a statement is a text and nothing else, as the one by which a class or a function is
/// described. Nothing runs at it; a program that asks for `__doc__` reads it all the same.
pub(super) fn is_text_alone(statement: Node<'_>) -> bool {
    let is_text = |node: Node<'_>| {
        node.kind() == "string"
            && !parts(node)
                .into_iter()
                .any(|part| part.kind() == "interpolation")
    };
    statement.kind() == "expression_statement"
        && single(statement).is_some_and(|value| match value.kind() {
            "concatenated_string" => parts(value).into_iter().all(is_text),
            _ => is_text(value),
        })
}

/// Whether a statement is `pass` or `...`, which stand where a statement has to be.
pub(super) fn does_nothing(statement: Node<'_>) -> bool {
    statement.kind() == "pass_statement"
        || statement.kind() == "expression_statement"
            && single(statement).is_some_and(|value| value.kind() == "ellipsis")
}

/// The names that are read to find the attributes and the items which a target gives a value.
pub(super) fn read_by_target<'t>(target: Node<'t>, source: &Source<'t>) -> HashSet<&'t str> {
    let mut read = HashSet::new();
    let mut waiting = vec![(target, false)];
    while let Some((node, is_read)) = waiting.pop() {
        match node.kind() {
            "identifier" if is_read => {
                read.insert(source.text(node));
            }
            "identifier" => {}
            "attribute" => {
                let object = node.child_by_field_name("object");
                waiting.extend(object.map(|object| (object, true)));
            }
            kind => {
                let is_read = is_read || kind == "subscript";
                waiting.extend(parts(node).into_iter().map(|part| (part, is_read)));
            }
        }
    }
    read
}

/// Whether a name is one that the language gives to what it calls by itself.
pub(super) fn is_dunder(name: &str) -> bool {
    name.starts_with("__") && name.ends_with("__")
}

/// The decorators of the language and of its library that give back what they stand on, each with
/// the module that brings it.
const KEEPING: [(Option<&str>, &str); 13] = [
    (None, "staticmethod"),
    (None, "classmethod"),
    (None, "property"),
    (Some("functools"), "wraps"),
    (Some("functools"), "cached_property"),
    (Some("functools"), "cache"),
    (Some("functools"), "lru_cache"),
    (Some("abc"), "abstractmethod"),
    (Some("dataclasses"), "dataclass"),
    (Some("typing"), "final"),
    (Some("typing"), "overload"),
    (Some("typing"), "override"),
    (Some("typing"), "runtime_checkable"),
];

/// Whether what a module brings under a name keeps the function that it stands on.
pub(super) fn keeps(module: Option<&str>, name: &str) -> bool {
    KEEPING.contains(&(module.map(standard), name))
}

/// The module of the library that stands for one which brings the same to older programs.
pub(super) fn standard(module: &str) -> &str {
    if module == "typing_extensions" {
        "typing"
    } else {
        module
    }
}

/// The names of the language that a file need not import.
const BUILTINS: &str = " abs aiter all anext any ascii bin bool breakpoint bytearray bytes callable \
    chr classmethod compile complex delattr dict dir divmod enumerate eval exec filter float format \
    frozenset getattr globals hasattr hash help hex id input int isinstance issubclass iter len list \
    locals map max memoryview min next object oct open ord pow print property range repr reversed \
    round set setattr slice sorted staticmethod str sum super tuple type vars zip BaseException \
    Exception ArithmeticError AssertionError AttributeError BlockingIOError BrokenPipeError \
    BufferError BytesWarning ChildProcessError ConnectionAbortedError ConnectionError \
    ConnectionRefusedError ConnectionResetError DeprecationWarning EOFError Ellipsis \
    EncodingWarning EnvironmentError FileExistsError FileNotFoundError FloatingPointError \
    FutureWarning GeneratorExit IOError ImportError ImportWarning IndentationError IndexError \
    InterruptedError IsADirectoryError KeyError KeyboardInterrupt LookupError MemoryError \
    ModuleNotFoundError NameError NotADirectoryError NotImplemented NotImplementedError OSError \
    OverflowError PendingDeprecationWarning PermissionError ProcessLookupError RecursionError \
    ReferenceError ResourceWarning RuntimeError RuntimeWarning StopAsyncIteration StopIteration \
    SyntaxError SyntaxWarning SystemError SystemExit TabError TimeoutError TypeError \
    UnboundLocalError UnicodeDecodeError UnicodeEncodeError UnicodeError UnicodeTranslateError \
    UnicodeWarning UserWarning ValueError Warning ZeroDivisionError ExceptionGroup \
    BaseExceptionGroup __build_class__ __debug__ __doc__ __file__ __import__ __loader__ __name__ \
    __package__ __spec__ __builtins__ __cached__ __path__ __dict__ __class__ __module__ \
    __qualname__ __annotations__ ";

/// Whether a name is one that the language brings.
pub(super) fn is_builtin(name: &str) -> bool {
    !name.contains(' ') && BUILTINS.split(' ').any(|own| own == name)
}

/// The names and the attributes that a `del` statement takes away.
pub(super) fn removed<'t>(statement: Node<'t>) -> Vec<Node<'t>> {
    let mut found = Vec::new();
    let mut waiting = parts(statement);
    while let Some(node) = waiting.pop() {
        match node.kind() {
            "identifier" | "attribute" => found.push(node),
            "expression_list" | "tuple" | "list" | "parenthesized_expression" => {
                waiting.extend(parts(node));
            }
            _ => {}
        }
    }
    found.reverse();
    found
}
