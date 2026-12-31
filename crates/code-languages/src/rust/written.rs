//! Names as the text writes them, segment by segment.

use tree_sitter::Node;

use crate::parts::source::Source;

/// A path such as `crate::post::Client`, without the arguments of its types.
#[derive(Debug, Clone)]
pub(super) struct Written<'t> {
    /// Whether it begins with `::`, and so with the name of a package.
    pub(super) absolute: bool,
    pub(super) segments: Vec<Segment<'t>>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Segment<'t> {
    pub(super) name: &'t str,
    /// Where it stands.
    pub(super) node: Node<'t>,
}

impl<'t> Written<'t> {
    /// The path that a node is; none when it is no path, begins with a type in brackets or has a name
    /// that is too long to be kept.
    pub(super) fn of(node: Node<'t>, source: &Source<'t>) -> Option<Self> {
        let mut segments = Vec::new();
        let mut absolute = false;
        let mut next = Some(node);
        while let Some(node) = next {
            match node.kind() {
                "generic_type" | "generic_type_with_turbofish" => {
                    next = Some(node.child_by_field_name("type")?);
                }
                "higher_ranked_trait_bound" => next = Some(node.child_by_field_name("type")?),
                "scoped_identifier" | "scoped_type_identifier" => {
                    segments.push(Segment::of(node.child_by_field_name("name")?, source)?);
                    next = node.child_by_field_name("path");
                    absolute = next.is_none();
                }
                "identifier" | "type_identifier" | "crate" | "self" | "super" => {
                    segments.push(Segment::of(node, source)?);
                    next = None;
                }
                _ => return None,
            }
        }
        segments.reverse();
        Some(Self { absolute, segments })
    }

    pub(super) fn single(segment: Segment<'t>) -> Self {
        Self {
            absolute: false,
            segments: vec![segment],
        }
    }

    pub(super) fn names(&self) -> Vec<&'t str> {
        self.segments.iter().map(|segment| segment.name).collect()
    }
}

impl<'t> Segment<'t> {
    pub(super) fn of(node: Node<'t>, source: &Source<'t>) -> Option<Self> {
        let name = plain(source.name(node)?);
        Some(Self { name, node })
    }
}

/// A name without the mark that lets it be a word of the language.
pub(super) fn plain(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

/// The text of a path.
pub(super) fn written(path: &Written<'_>) -> String {
    let start = if path.absolute { "::" } else { "" };
    format!("{start}{}", path.names().join("::"))
}

/// Whether a name before `::` is that of a type and not of a module, by how Rust writes them. It is
/// asked only of what another file declares.
pub(super) fn is_type_name(name: &str) -> bool {
    let mut letters = name.trim_start_matches('_').chars();
    letters.next().is_some_and(char::is_uppercase)
}
