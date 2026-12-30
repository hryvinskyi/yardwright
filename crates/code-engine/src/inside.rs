//! What stands around a place inside its file.

use yw_code_model::facts::{Declaration, DeclarationKind, FileFacts, LocalId};
use yw_code_model::place::Span;

/// Where a module stands inside its file, down to its own name.
pub(crate) fn with_own_name(module: &Declaration) -> Vec<String> {
    let names = module.module.iter().chain([&module.name]);
    names.cloned().collect()
}

/// The modules inside a file that hold some bytes of it, the outermost first.
pub(crate) fn modules_around(facts: &FileFacts, span: Span) -> Vec<String> {
    module_holding(facts, span)
        .map(with_own_name)
        .unwrap_or_default()
}

fn module_holding(facts: &FileFacts, span: Span) -> Option<&Declaration> {
    let modules = facts.declarations.iter().filter(|declaration| {
        declaration.kind == DeclarationKind::Module && declaration.extent.holds(span)
    });
    modules.min_by_key(|module| module.extent.len())
}

/// The innermost module inside a file that holds some bytes of it; none for the file itself.
pub(crate) fn innermost_module(facts: &FileFacts, span: Span) -> Option<LocalId> {
    module_holding(facts, span).map(|module| module.id)
}

/// The innermost declaration around some bytes of a file.
pub(crate) fn innermost(facts: &FileFacts, span: Span) -> Option<LocalId> {
    facts
        .declarations
        .iter()
        .filter(|declaration| declaration.extent.holds(span))
        .min_by_key(|declaration| declaration.extent.len())
        .map(|declaration| declaration.id)
}
