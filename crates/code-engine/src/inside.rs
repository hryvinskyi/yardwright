//! What stands around a place inside its file.

use yw_code_model::facts::{DeclarationKind, LocalId, Skeleton, Standing};
use yw_code_model::place::Span;

/// Where a module stands inside its file, down to its own name.
pub(crate) fn with_own_name(module: &[String], name: &str) -> Vec<String> {
    let own = [name.to_owned()];
    module.iter().cloned().chain(own).collect()
}

/// The modules inside a file that hold some bytes of it, the outermost first.
pub(crate) fn modules_around(skeleton: &Skeleton, span: Span) -> Vec<String> {
    module_holding(skeleton, span)
        .map(|module| with_own_name(&module.module, &module.name))
        .unwrap_or_default()
}

fn module_holding(skeleton: &Skeleton, span: Span) -> Option<&Standing> {
    let modules = skeleton.declarations.iter().filter(|declaration| {
        declaration.kind == DeclarationKind::Module && declaration.extent.holds(span)
    });
    modules.min_by_key(|module| module.extent.len())
}

/// The innermost module inside a file that holds some bytes of it; none for the file itself.
pub(crate) fn innermost_module(skeleton: &Skeleton, span: Span) -> Option<LocalId> {
    module_holding(skeleton, span).map(|module| module.id)
}

/// The innermost declaration around some bytes of a file.
pub(crate) fn innermost(skeleton: &Skeleton, span: Span) -> Option<LocalId> {
    skeleton
        .declarations
        .iter()
        .filter(|declaration| declaration.extent.holds(span))
        .min_by_key(|declaration| declaration.extent.len())
        .map(|declaration| declaration.id)
}
