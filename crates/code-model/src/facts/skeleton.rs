//! What stands where in a file, without what it says.

use super::{ChildModule, DeclarationKind, FileFacts, LocalId, ReferenceRole};
use crate::place::{Site, Span};

/// The part of a file's facts that is asked for of far more files than all of them: which
/// declaration holds which, and where others may stand that nobody sees.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Skeleton {
    /// The declarations, each at the position that is its id.
    pub declarations: Vec<Standing>,
    /// The macros that are called outside every function.
    pub macros: Vec<Expansion>,
    /// The modules inside this one that other files hold.
    pub children: Vec<ChildModule>,
}

/// A declaration without what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    /// Its id.
    pub id: LocalId,
    /// The declaration that holds it.
    pub container: Option<LocalId>,
    /// What it is.
    pub kind: DeclarationKind,
    /// Its name.
    pub name: String,
    /// The modules inside the file that hold it.
    pub module: Vec<String>,
    /// All of its text.
    pub extent: Span,
}

/// A macro where it is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expansion {
    /// The declaration that it stands in; none for the file itself.
    pub source: Option<LocalId>,
    /// Where its name stands.
    pub site: Site,
}

impl Skeleton {
    /// That of a file with these facts.
    pub fn of(facts: &FileFacts) -> Self {
        let declarations = facts.declarations.iter().map(|declaration| Standing {
            id: declaration.id,
            container: declaration.container,
            kind: declaration.kind,
            name: declaration.name.clone(),
            module: declaration.module.clone(),
            extent: declaration.extent,
        });
        let stands_in_function = |source: Option<LocalId>| {
            let holder = source.and_then(|id| facts.declaration(id));
            holder.is_some_and(|holder| holder.kind.is_function())
        };
        let macros = facts
            .references
            .iter()
            .filter(|one| one.role == ReferenceRole::Macro && !stands_in_function(one.source));
        Self {
            declarations: declarations.collect(),
            macros: macros
                .map(|one| Expansion {
                    source: one.source,
                    site: one.site,
                })
                .collect(),
            children: facts.children.clone(),
        }
    }

    /// The declaration of an id.
    pub fn declaration(&self, id: LocalId) -> Option<&Standing> {
        self.declarations.get(usize::try_from(id.0).ok()?)
    }
}
