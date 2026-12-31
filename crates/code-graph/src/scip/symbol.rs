//! The names by which an index tells symbols apart:
//! `scheme manager package version descriptors`, with a space inside a field written twice.

#[cfg(test)]
#[path = "symbol_tests.rs"]
mod tests;

use yw_code_model::names::Ecosystem;
use yw_code_model::reader::OutsideTarget;

/// Whether a symbol has its meaning in one document only.
pub(super) fn is_local(symbol: &str) -> bool {
    symbol.starts_with("local ")
}

/// The declaration that a symbol names in a package whose code is not here. None when it is a package
/// of the repository, when its ecosystem is not known, or when the symbol names no declaration.
pub(super) fn outside(
    symbol: &str,
    is_here: impl Fn(&Ecosystem, &str) -> bool,
) -> Option<OutsideTarget> {
    if is_local(symbol) {
        return None;
    }
    let (_, rest) = field(symbol)?;
    let (manager, rest) = field(rest)?;
    let (package, rest) = field(rest)?;
    let (version, descriptors) = field(rest)?;
    let ecosystem = ecosystem(manager.as_deref()?)?;
    let package = package?;
    if is_here(&ecosystem, &package) {
        return None;
    }
    Some(OutsideTarget {
        ecosystem,
        package,
        module: None,
        name: last_name(descriptors)?,
        versions: version.into_iter().collect(),
    })
}

/// The ecosystem that indexers call by the name of its tool.
fn ecosystem(manager: &str) -> Option<Ecosystem> {
    match manager {
        "cargo" => Some(Ecosystem::cargo()),
        "composer" => Some(Ecosystem::composer()),
        "npm" => Some(Ecosystem::npm()),
        "pip" | "python" => Some(Ecosystem::python()),
        _ => None,
    }
}

/// The first field and what follows it. A field that says nothing is written as a dot.
fn field(text: &str) -> Option<(Option<String>, &str)> {
    let mut value = String::new();
    let mut rest = text;
    loop {
        let (before, after) = rest.split_once(' ')?;
        value.push_str(before);
        match after.strip_prefix(' ') {
            Some(after) => {
                value.push(' ');
                rest = after;
            }
            None => {
                let value = Some(value).filter(|value| !value.is_empty() && value != ".");
                return Some((value, after));
            }
        }
    }
}

/// The name in the last descriptor. None when one of them is written in another way, or when the last
/// is a parameter.
fn last_name(mut descriptors: &str) -> Option<String> {
    let mut last = None;
    while !descriptors.is_empty() {
        let (name, rest) = descriptor(descriptors)?;
        last = name;
        descriptors = rest;
    }
    last
}

/// The name of the first descriptor, none for a parameter, and what follows it.
fn descriptor(text: &str) -> Option<(Option<String>, &str)> {
    for (open, close) in [('[', ']'), ('(', ')')] {
        if let Some(rest) = text.strip_prefix(open) {
            let (_, rest) = name(rest)?;
            return Some((None, rest.strip_prefix(close)?));
        }
    }
    let (name, rest) = name(text)?;
    let rest = match rest.strip_prefix('(') {
        // A method, with what tells it from others of its name.
        Some(rest) => rest.split_once(").")?.1,
        // A namespace, a type, a value, a macro and what is none of these.
        None => rest.strip_prefix(['/', '#', '.', '!', ':'])?,
    };
    Some((Some(name), rest))
}

/// A name, which stands between back quotes when it is not made of letters and digits.
fn name(text: &str) -> Option<(String, &str)> {
    let Some(quoted) = text.strip_prefix('`') else {
        let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-' | '$');
        let rest = text.trim_start_matches(is_plain);
        let name = text.strip_suffix(rest)?;
        return (!name.is_empty()).then(|| (name.to_owned(), rest));
    };
    let mut name = String::new();
    let mut rest = quoted;
    loop {
        let (before, after) = rest.split_once('`')?;
        name.push_str(before);
        match after.strip_prefix('`') {
            Some(after) => {
                name.push('`');
                rest = after;
            }
            None => return Some((name, after)),
        }
    }
}
