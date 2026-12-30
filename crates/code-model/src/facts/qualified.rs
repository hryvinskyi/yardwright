//! The name of a declaration with everything that holds it in its file.

use super::{Declaration, DeclarationKind, FileFacts, LocalId, NamePath};

impl FileFacts {
    /// The declaration of this id.
    pub fn declaration(&self, id: LocalId) -> Option<&Declaration> {
        self.declarations.get(usize::try_from(id.0).ok()?)
    }

    /// The modules inside the file, the containers and the name of a declaration, joined by `::`.
    ///
    /// An implementation of a trait is `<Type as Trait>`, so its method is `<Type as Trait>::name`,
    /// and one of a type's own implementation is `Type::name`. The module of the file is no part of
    /// it. None when there is no such declaration.
    pub fn qualified(&self, id: LocalId) -> Option<String> {
        let declaration = self.declaration(id)?;
        let mut names = vec![label(declaration)];
        let mut held = declaration;
        // What holds a declaration stands before it, so that this ends for facts nobody checked.
        while let Some(container) = held.container.filter(|above| *above < held.id) {
            held = self.declaration(container)?;
            names.push(label(held));
        }
        names.extend(declaration.module.iter().rev().cloned());
        names.reverse();
        Some(names.join("::"))
    }
}

/// How a declaration is called where it holds others.
fn label(declaration: &Declaration) -> String {
    if declaration.kind != DeclarationKind::Implementation {
        return declaration.name.clone();
    }
    let target = declaration
        .target
        .as_ref()
        .map_or(declaration.name.as_str(), NamePath::name);
    match &declaration.contract {
        Some(contract) => format!("<{target} as {}>", contract.name()),
        None => target.to_owned(),
    }
}
