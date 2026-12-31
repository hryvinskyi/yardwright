//! The names in a declaration of imports, one by one.

use tree_sitter::Node;

use super::written::{Segment, Written, plain};
use crate::parts::limits::MOST_SEGMENTS;
use crate::parts::source::Source;

/// One name, or everything of a module, as an import writes it.
#[derive(Debug, Clone)]
pub(super) struct Leaf<'t> {
    /// All of it.
    pub(super) node: Node<'t>,
    /// The name that it has here; none when it has none.
    pub(super) name: Option<&'t str>,
    /// The path of what is imported, or of the module; none when it is longer than is followed.
    pub(super) path: Option<Vec<&'t str>>,
    /// Whether the path begins with a package.
    pub(super) absolute: bool,
    pub(super) everything: bool,
    /// The last segment that stands at this place and not in a group around it.
    pub(super) last: Option<Segment<'t>>,
}

/// What stands before a group: the segments of the groups around it, each with the one before it.
struct Before<'t> {
    segments: Vec<(Option<usize>, &'t str)>,
}

/// A part of the declaration that is to be read.
#[derive(Clone, Copy)]
struct Part<'t> {
    node: Node<'t>,
    before: Option<usize>,
    absolute: bool,
}

/// The names that a declaration of imports brings, in the order of the text.
pub(super) fn leaves<'t>(node: Node<'t>, source: &Source<'t>) -> Vec<Leaf<'t>> {
    if node.kind() == "extern_crate_declaration" {
        return package(node, source).into_iter().collect();
    }
    let mut before = Before {
        segments: Vec::new(),
    };
    let mut leaves = Vec::new();
    let mut waiting: Vec<Part<'t>> = node
        .child_by_field_name("argument")
        .map(|node| Part {
            node,
            before: None,
            absolute: false,
        })
        .into_iter()
        .collect();
    while let Some(part) = waiting.pop() {
        match part.node.kind() {
            "use_list" => {
                let start = waiting.len();
                let mut cursor = part.node.walk();
                let children = part.node.named_children(&mut cursor);
                waiting.extend(
                    children
                        .filter(|child| !child.is_extra())
                        .map(|node| Part { node, ..part }),
                );
                if let Some(added) = waiting.get_mut(start..) {
                    added.reverse();
                }
            }
            "scoped_use_list" => {
                let Some(list) = part.node.child_by_field_name("list") else {
                    continue;
                };
                let within = match part.node.child_by_field_name("path") {
                    Some(path) => match Written::of(path, source) {
                        Some(path) => before.with(part, &path),
                        None => continue,
                    },
                    None => Part {
                        absolute: true,
                        ..part
                    },
                };
                waiting.push(Part {
                    node: list,
                    ..within
                });
            }
            "use_wildcard" => {
                let mut cursor = part.node.walk();
                let path = part.node.named_children(&mut cursor).next();
                let within = match path.map(|path| Written::of(path, source)) {
                    Some(Some(path)) => before.with(part, &path),
                    Some(None) => continue,
                    None => part,
                };
                leaves.push(Leaf {
                    node: part.node,
                    name: None,
                    path: before.path(within.before),
                    absolute: within.absolute,
                    everything: true,
                    last: None,
                });
            }
            "use_as_clause" => {
                let alias = part.node.child_by_field_name("alias");
                let name = alias.and_then(|alias| source.name(alias)).map(plain);
                if let Some(path) = part.node.child_by_field_name("path") {
                    let named = Part { node: path, ..part };
                    leaves.extend(before.leaf(named, source).map(|leaf| Leaf {
                        node: part.node,
                        name: name.filter(|name| *name != "_"),
                        ..leaf
                    }));
                }
            }
            _ => leaves.extend(before.leaf(part, source)),
        }
    }
    leaves
}

/// The name of a package that a file takes in by itself.
fn package<'t>(node: Node<'t>, source: &Source<'t>) -> Option<Leaf<'t>> {
    let last = Segment::of(node.child_by_field_name("name")?, source)?;
    let alias = node.child_by_field_name("alias");
    let name = alias.map_or(Some(last.name), |alias| source.name(alias).map(plain));
    Some(Leaf {
        node,
        name: name.filter(|name| *name != "_"),
        path: Some(vec![last.name]),
        absolute: true,
        everything: false,
        last: Some(last),
    })
}

impl<'t> Before<'t> {
    /// The same part with a path in front of what is in it.
    fn with(&mut self, part: Part<'t>, path: &Written<'t>) -> Part<'t> {
        let mut before = part.before;
        for segment in &path.segments {
            self.segments.push((before, segment.name));
            before = self.segments.len().checked_sub(1);
        }
        Part {
            before,
            absolute: part.absolute || path.absolute,
            ..part
        }
    }

    fn path(&self, last: Option<usize>) -> Option<Vec<&'t str>> {
        let mut path = Vec::new();
        let mut next = last;
        while let Some((before, name)) = next.and_then(|at| self.segments.get(at)) {
            if path.len() == MOST_SEGMENTS {
                return None;
            }
            path.push(*name);
            next = *before;
        }
        path.reverse();
        Some(path)
    }

    fn leaf(&mut self, part: Part<'t>, source: &Source<'t>) -> Option<Leaf<'t>> {
        let written = Written::of(part.node, source)?;
        // `self` in a group is the module that the group is of.
        let is_group = part.node.kind() == "self" && part.before.is_some();
        let within = if is_group {
            part
        } else {
            self.with(part, &written)
        };
        let path = self.path(within.before);
        let name = path.as_ref().and_then(|path| path.last().copied());
        Some(Leaf {
            node: part.node,
            name: name.filter(|name| !matches!(*name, "crate" | "self" | "super")),
            path,
            absolute: within.absolute,
            everything: false,
            last: written.segments.last().copied().filter(|_| !is_group),
        })
    }
}
