//! What the standard library is known to bring and to do.

use yw_code_model::facts::{Candidate, ModuleRef, NameGround, NamePath};
use yw_code_model::terms::{Term, TermKind};

use super::outline::Space;

/// The name under which the parts of the standard library are told.
pub(super) const PACKAGE: &str = "std";

/// The packages that the compiler brings, told as one.
pub(super) fn is_package(name: &str) -> bool {
    matches!(name, "std" | "core" | "alloc" | "proc_macro" | "test")
}

/// Whether the library has a macro of this name that derives the trait of the same name and nothing else.
pub(super) fn is_derived(name: &str) -> bool {
    matches!(
        name,
        "Clone" | "Copy" | "Debug" | "Default" | "Eq" | "Hash" | "Ord" | "PartialEq" | "PartialOrd"
    )
}

/// Whether the prelude brings a name into every module.
pub(super) fn is_in_prelude(name: &str, space: Space) -> bool {
    let is_type = matches!(
        name,
        "Option"
            | "Result"
            | "Vec"
            | "String"
            | "Box"
            | "ToString"
            | "ToOwned"
            | "Clone"
            | "Copy"
            | "Send"
            | "Sync"
            | "Sized"
            | "Unpin"
            | "Drop"
            | "Fn"
            | "FnMut"
            | "FnOnce"
            | "AsyncFn"
            | "AsyncFnMut"
            | "AsyncFnOnce"
            | "Iterator"
            | "IntoIterator"
            | "FromIterator"
            | "DoubleEndedIterator"
            | "ExactSizeIterator"
            | "Extend"
            | "Default"
            | "PartialEq"
            | "PartialOrd"
            | "Eq"
            | "Ord"
            | "AsRef"
            | "AsMut"
            | "Into"
            | "From"
            | "TryFrom"
            | "TryInto"
            | "Future"
            | "IntoFuture"
    );
    let is_value = matches!(
        name,
        "Some"
            | "None"
            | "Ok"
            | "Err"
            | "drop"
            | "size_of"
            | "size_of_val"
            | "align_of"
            | "align_of_val"
    );
    match space {
        Space::Type => is_type,
        Space::Value => is_value,
        Space::Macro => false,
        Space::Any => is_type || is_value,
    }
}

/// What is known of a macro that the library brings into every module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct KnownMacro {
    /// Its arguments are expressions, and nothing is hidden in it.
    pub(super) takes_expressions: bool,
    /// The position of the argument that is the text to be filled in.
    pub(super) format: Option<usize>,
    pub(super) gives: MacroGives,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MacroGives {
    /// The program does not go on behind it.
    Never,
    Nothing,
    Text,
    Unknown,
}

pub(super) fn macro_named(name: &str) -> Option<KnownMacro> {
    use MacroGives::{Never, Nothing, Text, Unknown};
    let (format, gives) = match name {
        "format" => (Some(0), Text),
        "format_args" => (Some(0), Unknown),
        "print" | "println" | "eprint" | "eprintln" => (Some(0), Nothing),
        "write" | "writeln" => (Some(1), Unknown),
        "panic" | "todo" | "unimplemented" | "unreachable" => (Some(0), Never),
        "assert" | "debug_assert" => (Some(1), Nothing),
        "assert_eq" | "assert_ne" | "debug_assert_eq" | "debug_assert_ne" => (Some(2), Nothing),
        "vec" | "dbg" | "matches" | "cfg" | "env" | "option_env" | "concat" | "stringify"
        | "include" | "include_str" | "include_bytes" | "file" | "line" | "column"
        | "module_path" | "compile_error" | "thread_local" => {
            return Some(KnownMacro {
                takes_expressions: false,
                format: None,
                gives: Unknown,
            });
        }
        _ => return None,
    };
    Some(KnownMacro {
        takes_expressions: true,
        format,
        gives,
    })
}

/// A name of the library as the file means it when it names it by itself.
pub(super) fn ambient(name: &str) -> NamePath {
    in_module(&["prelude", "v1"], name, NameGround::Ambient)
}

/// The library's type for a value that is there later.
pub(super) fn future_of(result: Term) -> TermKind {
    TermKind::Named {
        path: in_module(&["future"], "Future", NameGround::Import),
        arguments: vec![result],
    }
}

fn in_module(module: &[&str], name: &str, ground: NameGround) -> NamePath {
    NamePath {
        candidates: vec![Candidate {
            module: ModuleRef::Package {
                name: PACKAGE.to_owned(),
                path: module.iter().map(|&part| part.to_owned()).collect(),
            },
            name: name.to_owned(),
            ground,
            rank: 0,
            conditions: Vec::new(),
        }],
        written: name.to_owned(),
    }
}

/// The name of what a path leads to in the library; none when it leads elsewhere.
pub(super) fn name_in(path: &NamePath) -> Option<&str> {
    path.candidates
        .iter()
        .find(|candidate| {
            matches!(&candidate.module, ModuleRef::Package { name, .. } if name == PACKAGE)
        })
        .map(|candidate| candidate.name.as_str())
}

/// A type that stands for what it holds: every member of it can be called on the type itself.
pub(super) fn is_pointer(name: &str) -> bool {
    matches!(name, "Box" | "Arc" | "Rc")
}

/// A type that gives its first argument when it is gone through or unwrapped.
pub(super) fn holds_its_argument(name: &str) -> bool {
    matches!(
        name,
        "Option"
            | "Result"
            | "Vec"
            | "VecDeque"
            | "LinkedList"
            | "BinaryHeap"
            | "HashSet"
            | "BTreeSet"
            | "Iterator"
            | "IntoIterator"
            | "DoubleEndedIterator"
            | "ExactSizeIterator"
    )
}

pub(super) fn is_map(name: &str) -> bool {
    matches!(name, "HashMap" | "BTreeMap")
}

/// A trait that has no member to call, or none that a reader would look for.
pub(super) fn is_marker(name: &str) -> bool {
    matches!(name, "Send" | "Sync" | "Sized" | "Unpin" | "Copy")
}
