//! What a change of a file takes the ground from.
//!
//! A resolution says what it asked for ([`Used`]), and is dropped when one of these could be answered
//! otherwise now. What a file answered before counts as much as what it answers after: a name that was
//! not there yet and one that is there no longer are both among them.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::facts::{
    Condition, Declaration, DeclarationKind, FileFacts, FileModule, LocalId, ModuleRef, NamePath,
    ReferenceRole,
};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::{ModuleDigest, SymbolAddressDigest, Used};

/// A file in one state of the view.
pub(crate) struct Side<'a> {
    /// What it says by itself.
    pub(crate) facts: &'a FileFacts,
    /// Under which conditions the files above put it.
    pub(crate) conditions: &'a [Condition],
}

/// The names of the declarations that a name may lead to.
pub(crate) fn names_of(path: &NamePath) -> BTreeSet<&str> {
    if path.candidates.is_empty() {
        return BTreeSet::from([path.written.as_str()]);
    }
    path.candidates
        .iter()
        .map(|candidate| candidate.name.as_str())
        .collect()
}

/// Everything that could be answered otherwise when the file at `path` turns from one state into the
/// other. A side is none where the view does not hold the file.
pub(crate) fn touched(
    path: &RelativePath,
    before: Option<&Side<'_>>,
    after: Option<&Side<'_>>,
) -> BTreeSet<Used> {
    let mut used = BTreeSet::from([Used::File(path.clone())]);
    for side in [before, after].into_iter().flatten() {
        used.extend(names(side.facts).into_iter().map(Used::Name));
        used.extend(supertypes(side.facts).into_iter().map(Used::Subtypes));
    }
    // A condition from above stands on every row of the file.
    let all = match (before, after) {
        (Some(before), Some(after)) => before.conditions != after.conditions,
        _ => true,
    };
    if all || !is_same_from_outside(before, after) {
        for side in [before, after].into_iter().flatten() {
            used.insert(Used::Module(ModuleDigest::of(&side.facts.module)));
        }
    }
    // Which files declare a module is asked of that module.
    let [old, new] = [before, after].map(|side| side.map(children).unwrap_or_default());
    used.extend(old.symmetric_difference(&new).copied().map(Used::Module));
    let [before, after] = [before, after].map(|side| side.map(held).unwrap_or_default());
    for (container, members) in before.iter().chain(&after) {
        if all || before.get(container) != Some(members) || after.get(container) != Some(members) {
            used.insert(Used::Members(SymbolAddressDigest::of(path, container)));
        }
    }
    used
}

/// The modules that the file declares and other files hold.
fn children(side: &Side<'_>) -> BTreeSet<ModuleDigest> {
    let children = side.facts.children.iter();
    let modules = children.filter_map(|child| match &child.module {
        ModuleRef::Tree(path) => Some(FileModule::Tree(path.clone())),
        ModuleRef::Named(path) => Some(FileModule::Named(path.clone())),
        ModuleRef::Root(_) | ModuleRef::Absolute(_) | ModuleRef::Package { .. } => None,
    });
    modules.map(|module| ModuleDigest::of(&module)).collect()
}

/// The names by which something of the file is found: what it declares, what its supertypes and
/// implementations may lead to, what it imports, the names it gives to that, and the classes that its
/// variables may hold.
fn names(facts: &FileFacts) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for declaration in &facts.declarations {
        names.insert(declaration.name.as_str());
        names.extend(
            declaration
                .supertypes
                .iter()
                .flat_map(|above| names_of(&above.path)),
        );
        let given = declaration.target.iter().chain(&declaration.contract);
        names.extend(given.flat_map(names_of));
    }
    for import in &facts.imports {
        names.extend(import.name.as_deref());
        names.extend(names_of(&import.path));
    }
    names.extend(held_classes(facts));
    names.into_iter().map(str::to_owned).collect()
}

/// The names in what a variable of Python is given and those that a function names without calling them.
/// A class may name the variable as its base, or one that has what the function gives, and is found below
/// the class that is meant by such a name.
fn held_classes(facts: &FileFacts) -> impl Iterator<Item = &str> {
    let is_of_python = facts.language == Language::python();
    let references = facts.references.iter().filter(move |_| is_of_python);
    let holds = |kind: DeclarationKind, role: ReferenceRole| match kind {
        DeclarationKind::Constant | DeclarationKind::Field | DeclarationKind::Alias => true,
        DeclarationKind::Function | DeclarationKind::Method => {
            matches!(role, ReferenceRole::Type | ReferenceRole::Value)
        }
        DeclarationKind::Type
        | DeclarationKind::Interface
        | DeclarationKind::Trait
        | DeclarationKind::Enum
        | DeclarationKind::Variant
        | DeclarationKind::Module
        | DeclarationKind::Implementation
        | DeclarationKind::Other => false,
    };
    references
        .filter(move |reference| {
            let source = reference.source.and_then(|id| facts.declaration(id));
            source.is_some_and(|source| holds(source.kind, reference.role))
        })
        .map(|reference| reference.name.as_str())
}

/// The names of what something of the file stands under.
fn supertypes(facts: &FileFacts) -> BTreeSet<String> {
    facts
        .declarations
        .iter()
        .flat_map(|declaration| {
            let above = declaration.supertypes.iter().map(|above| &above.path);
            above.chain(&declaration.contract)
        })
        .flat_map(names_of)
        .map(str::to_owned)
        .collect()
}

/// Whether both files are one module that holds and passes on the same, with the same gaps in it. An
/// import counts whether or not it is exported: in some languages a module below sees it all the same.
fn is_same_from_outside(before: Option<&Side<'_>>, after: Option<&Side<'_>>) -> bool {
    let (Some(before), Some(after)) = (before, after) else {
        return false;
    };
    let (before, after) = (before.facts, after.facts);
    before.module == after.module
        && before.language == after.language
        && before.children == after.children
        && before.declarations == after.declarations
        && before.imports == after.imports
        && before.gaps == after.gaps
}

/// The members of each declaration that has any, by its qualified name. Two of one name share their
/// address, so their members stand together.
fn held<'a>(side: &Side<'a>) -> BTreeMap<String, Vec<&'a Declaration>> {
    let mut by_id: BTreeMap<LocalId, Vec<&Declaration>> = BTreeMap::new();
    for declaration in &side.facts.declarations {
        if let Some(container) = declaration.container {
            by_id.entry(container).or_default().push(declaration);
        }
    }
    let mut held: BTreeMap<String, Vec<&Declaration>> = BTreeMap::new();
    for (container, members) in by_id {
        if let Some(qualified) = side.facts.qualified(container) {
            held.entry(qualified).or_default().extend(members);
        }
    }
    held
}
