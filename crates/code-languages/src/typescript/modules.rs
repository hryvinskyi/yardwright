//! Modules: which one a file is, and which one the text of an import names.

use yw_code_model::facts::ModuleRef;
use yw_code_model::names::{Directory, RelativePath};

/// The endings of files that hold code of one of the two languages.
const ENDINGS: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// The file that a directory is imported by.
const ENTRY: &str = "index";

/// The modules that Node.js brings along. They are named with `node:` before them or without.
const OF_NODE: [&str; 40] = [
    "assert",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "domain",
    "events",
    "fs",
    "http",
    "http2",
    "https",
    "inspector",
    "module",
    "net",
    "os",
    "path",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "repl",
    "stream",
    "string_decoder",
    "timers",
    "tls",
    "tty",
    "url",
    "util",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
    "zlib",
];

/// The modules inside those of Node.js. A longer name that is none of them is one of a directory,
/// which only begins like a module of Node.js.
const INSIDE_NODE: [&str; 12] = [
    "assert/strict",
    "dns/promises",
    "fs/promises",
    "inspector/promises",
    "path/posix",
    "path/win32",
    "readline/promises",
    "stream/consumers",
    "stream/promises",
    "stream/web",
    "timers/promises",
    "util/types",
];

/// The module that a file is, counted from the root of the repository.
pub(crate) fn module_of(path: &RelativePath) -> Vec<String> {
    let parts = path.parts().collect();
    without_ending(parts)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// Whether the name of a file ends as code of TypeScript or of JavaScript does.
pub(crate) fn is_source(file_name: &str) -> bool {
    stem(file_name).is_some()
}

/// The module that the text of an import names. None when it leads out of the repository, or to
/// nothing that a repository or a package could hold.
pub(super) fn module_named(directory: &Directory, written: &str) -> Option<ModuleRef> {
    let parts: Vec<&str> = written.split('/').filter(|part| !part.is_empty()).collect();
    if matches!(parts.first(), Some(&("." | ".."))) {
        return from_here(directory, &parts).map(ModuleRef::Tree);
    }
    if written.starts_with('/') || written.contains("://") {
        return None;
    }
    let first = *parts.first()?;
    let of_node = first.strip_prefix("node:");
    let is_known = OF_NODE.contains(&written) || INSIDE_NODE.contains(&written);
    if let Some(own) = of_node.or_else(|| is_known.then_some(first)) {
        let path = [&[own], parts.get(1..).unwrap_or_default()].concat();
        return Some(ModuleRef::Package {
            name: "node".to_owned(),
            path: path.into_iter().map(str::to_owned).collect(),
        });
    }
    // `@` alone is no scope of packages. Projects give the name to a directory of their own.
    let is_scope = first.starts_with('@') && first.len() > 1;
    let name = if is_scope { 2 } else { 1 };
    let may_be_package = is_scope || first.starts_with(|own: char| own.is_ascii_alphanumeric());
    let parts = match parts.as_slice() {
        // Behind the name of a directory alone the entry stays: such a name may mean nothing itself.
        [own, entry] if !may_be_package => vec![*own, stem(entry).unwrap_or(entry)],
        own if own.len() > name => without_ending(parts),
        // The name of a package may end like that of a file.
        _ => parts,
    };
    let parts = parts.into_iter().map(str::to_owned);
    Some(ModuleRef::Absolute(parts.collect()))
}

/// A module as a thing with a name of its own: the module that holds it, and that name.
pub(super) fn whole(module: &ModuleRef) -> Option<(ModuleRef, String)> {
    let mut above = module.clone();
    let name = match &mut above {
        ModuleRef::Tree(parts)
        | ModuleRef::Root(parts)
        | ModuleRef::Absolute(parts)
        | ModuleRef::Named(parts)
        | ModuleRef::Package { path: parts, .. } => parts.pop()?,
    };
    Some((above, name))
}

fn from_here(directory: &Directory, parts: &[&str]) -> Option<Vec<String>> {
    let own = directory.path().into_iter().flat_map(RelativePath::parts);
    let mut found: Vec<&str> = own.collect();
    for part in parts {
        match *part {
            "." => {}
            ".." => {
                found.pop()?;
            }
            part => found.push(part),
        }
    }
    // A path that ends with dots names a directory, whatever that is called.
    let is_file = parts
        .last()
        .is_some_and(|last| !matches!(*last, "." | ".."));
    let found = if is_file {
        without_ending(found)
    } else {
        found
    };
    Some(found.into_iter().map(str::to_owned).collect())
}

/// The path of a file without its ending, and without the name that stands for the directory.
fn without_ending(mut parts: Vec<&str>) -> Vec<&str> {
    if let Some(last) = parts.pop() {
        let own = stem(last).unwrap_or(last);
        if own != ENTRY {
            parts.push(own);
        }
    }
    parts
}

fn stem(file_name: &str) -> Option<&str> {
    let (stem, ending) = file_name.rsplit_once('.')?;
    let stem = ENDINGS.contains(&ending).then_some(stem)?;
    Some(stem.strip_suffix(".d").unwrap_or(stem)).filter(|stem| !stem.is_empty())
}
