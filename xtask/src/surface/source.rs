//! The parsed files that a part of the surface is read out of.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use syn::{
    Attribute, Block, Expr, Fields, ImplItem, ImplItemFn, Item, ItemEnum, ItemFn, ItemImpl,
    ItemStruct, Lit, Meta, Type, UseTree,
};

use super::SurfaceError;

/// The items of some files, those of their inline modules among them and those of their tests left out.
pub struct Source {
    files: Vec<SourceFile>,
}

struct SourceFile {
    /// The directory of its crate, then the modules down to its own.
    module: Vec<String>,
    items: Vec<Item>,
}

/// One of the files, which says what a name written in it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place(usize);

/// The declaration of a type.
#[derive(Clone, Copy)]
pub struct Declared<'a> {
    /// The file it is in.
    pub place: Place,
    /// What it declares.
    pub kind: Kind<'a>,
}

/// What the declaration of a type declares.
#[derive(Clone, Copy)]
pub enum Kind<'a> {
    /// A struct.
    Struct(&'a ItemStruct),
    /// An enum.
    Enum(&'a ItemEnum),
}

impl<'a> Declared<'a> {
    fn of(place: Place, item: &'a Item) -> Option<Self> {
        let kind = if let Item::Struct(found) = item {
            Kind::Struct(found)
        } else if let Item::Enum(found) = item {
            Kind::Enum(found)
        } else {
            return None;
        };
        Some(Self { place, kind })
    }

    /// Its name.
    pub fn name(&self) -> String {
        match self.kind {
            Kind::Struct(found) => found.ident.to_string(),
            Kind::Enum(found) => found.ident.to_string(),
        }
    }

    /// Its attributes.
    pub fn attrs(&self) -> &'a [Attribute] {
        match self.kind {
            Kind::Struct(found) => &found.attrs,
            Kind::Enum(found) => &found.attrs,
        }
    }

    /// Whether a value of it can hold named values.
    pub fn has_keys(&self) -> bool {
        match self.kind {
            Kind::Struct(found) => matches!(found.fields, Fields::Named(_)),
            Kind::Enum(found) => found
                .variants
                .iter()
                .any(|variant| !matches!(variant.fields, Fields::Unit)),
        }
    }
}

impl Source {
    /// Those of the `places`, relative to `root`: a file each, or a directory with everything in it.
    ///
    /// # Errors
    /// [`SurfaceError`] when a file cannot be read or is not Rust.
    pub fn read(root: &Path, places: &[&str]) -> Result<Self, SurfaceError> {
        let mut files = Vec::new();
        for place in places {
            files_in(&root.join(place), &mut files)?;
        }
        let mut read = Vec::new();
        for path in files {
            let text = fs::read_to_string(&path).map_err(|error| unreadable(&path, error))?;
            let module = module_of(path.strip_prefix(root).unwrap_or(&path));
            let file =
                syn::parse_file(&text).map_err(|error| SurfaceError::NotRust { path, error })?;
            read.push(SourceFile::new(module, file.items));
        }
        Ok(Self { files: read })
    }

    /// Every item.
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.files.iter().flat_map(|file| &file.items)
    }

    /// The items of the files whose modules are `within` this one, the directory of its crate first.
    pub fn items_within(&self, within: &[&str]) -> impl Iterator<Item = &Item> {
        self.files
            .iter()
            .filter(|file| file.is_within(within))
            .flat_map(|file| &file.items)
    }

    /// The items `within` this module as [`Source::items_within`] finds them, each with its file.
    pub fn placed_within(&self, within: &[&str]) -> impl Iterator<Item = (Place, &Item)> {
        let files = self.files.iter().enumerate();
        files
            .filter(|(_, file)| file.is_within(within))
            .flat_map(|(at, file)| file.items.iter().map(move |item| (Place(at), item)))
    }

    /// The types declared `within` this module, the directory of its crate first.
    pub fn types_within(&self, within: &[&str]) -> impl Iterator<Item = Declared<'_>> {
        self.types(|file| file.is_within(within))
    }

    /// The module of a file, the directory of its crate first.
    pub fn module(&self, Place(at): Place) -> &[String] {
        self.files.get(at).map_or(&[], |file| &file.module)
    }

    /// The type that `name` stands for in the file `from`: one declared there, else the one it imports,
    /// else the only one of that name anywhere. `None` when the files declare no such type.
    ///
    /// # Errors
    /// [`SurfaceError::Twice`] when it can be either of two.
    pub fn declared(
        &self,
        name: &str,
        from: Option<Place>,
    ) -> Result<Option<Declared<'_>>, SurfaceError> {
        let among = |is_there: &dyn Fn(Place) -> bool, name: &str| {
            let found = self
                .types(|_| true)
                .filter(|found| is_there(found.place) && found.name() == name);
            one(name, found)
        };
        let Some(place) = from else {
            return among(&|_| true, name);
        };
        if let Some(own) = among(&|at| at == place, name)? {
            return Ok(Some(own));
        }
        let is_module = |path: &[String]| self.files.iter().any(|file| file.module == path);
        let file = self.files.get(place.0);
        let imported = file.and_then(|file| file.imported(name, is_module));
        match imported {
            None => among(&|_| true, name),
            Some(Imported { path: None, .. }) => Ok(None),
            Some(Imported {
                path: Some(path),
                name,
            }) => {
                let is_there = |at| path.iter().all(|part| self.module(at).contains(part));
                match among(&is_there, &name)? {
                    Some(found) => Ok(Some(found)),
                    // It is told on from a module that does not declare it.
                    None => among(&|_| true, &name),
                }
            }
        }
    }

    fn types<'a>(
        &'a self,
        is_read: impl Fn(&SourceFile) -> bool,
    ) -> impl Iterator<Item = Declared<'a>> {
        self.files
            .iter()
            .enumerate()
            .filter(move |(_, file)| is_read(file))
            .flat_map(|(at, file)| {
                file.items
                    .iter()
                    .filter_map(move |item| Declared::of(Place(at), item))
            })
    }

    /// The free function `name` of the module `module`, or of one within it that it is told on from.
    ///
    /// # Errors
    /// [`SurfaceError::Twice`] when there are two.
    pub fn function(
        &self,
        module: &str,
        name: &str,
    ) -> Result<Option<(Place, &ItemFn)>, SurfaceError> {
        let files = self.files.iter().enumerate();
        let found = files
            .filter(|(_, file)| file.module.iter().any(|part| part == module))
            .flat_map(|(at, file)| file.items.iter().map(move |item| (Place(at), item)))
            .filter_map(|(place, item)| {
                if let Item::Fn(found) = item
                    && found.sig.ident == name
                {
                    Some((place, found))
                } else {
                    None
                }
            });
        one(&format!("{module}::{name}"), found)
    }

    /// The free function `name` of this file.
    pub fn function_beside(&self, Place(at): Place, name: &str) -> Option<&ItemFn> {
        self.files.get(at)?.items.iter().find_map(|item| {
            if let Item::Fn(found) = item
                && found.sig.ident == name
            {
                Some(found)
            } else {
                None
            }
        })
    }

    /// The methods that the type `of` has itself, outside of every trait, each with its file.
    pub fn methods(&self, of: &str) -> impl Iterator<Item = (Place, &ImplItemFn)> {
        self.own_of(of).filter_map(|(place, item)| {
            if let ImplItem::Fn(found) = item {
                Some((place, found))
            } else {
                None
            }
        })
    }

    /// The body of the method `method` of the type `of`, if it has one.
    ///
    /// # Errors
    /// [`SurfaceError::Twice`] when there are two.
    pub fn method(&self, of: &str, method: &str) -> Result<Option<&Block>, SurfaceError> {
        let found = self
            .methods(of)
            .filter(|(_, found)| found.sig.ident == method)
            .map(|(_, found)| &found.block);
        one(&format!("{of}::{method}"), found)
    }

    /// The texts among the constants of the type `of`, in the order they are declared.
    pub fn texts_of(&self, of: &str) -> Vec<String> {
        self.constants_of(of)
            .filter_map(|(_, value)| text(value))
            .collect()
    }

    /// The number that the constant `name` of the type `of` is.
    ///
    /// # Errors
    /// [`SurfaceError::Missing`] when there is none.
    pub fn number_of(&self, of: &str, name: &str) -> Result<String, SurfaceError> {
        self.constants_of(of)
            .find_map(|(known, value)| {
                let number = number(value)?;
                (known == name).then_some(number)
            })
            .ok_or_else(|| SurfaceError::Missing(format!("number {of}::{name}")))
    }

    /// The text that the free constant `name` is, if it is one.
    pub fn text_named(&self, name: &str) -> Option<String> {
        self.constant(name).and_then(text)
    }

    /// The number that the free constant `name` is.
    ///
    /// # Errors
    /// [`SurfaceError::Missing`] when there is none.
    pub fn number_named(&self, name: &str) -> Result<String, SurfaceError> {
        let missing = || SurfaceError::Missing(format!("number {name}"));
        self.constant(name).and_then(number).ok_or_else(missing)
    }

    /// What the free constant `name` is.
    fn constant(&self, name: &str) -> Option<&Expr> {
        self.items().find_map(|item| {
            if let Item::Const(found) = item
                && found.ident == name
            {
                Some(&*found.expr)
            } else {
                None
            }
        })
    }

    fn constants_of(&self, of: &str) -> impl Iterator<Item = (String, &Expr)> {
        self.own_of(of).filter_map(|(_, item)| {
            if let ImplItem::Const(found) = item {
                Some((found.ident.to_string(), &found.expr))
            } else {
                None
            }
        })
    }

    /// What the type `of` declares itself, outside of every trait.
    fn own_of(&self, of: &str) -> impl Iterator<Item = (Place, &ImplItem)> {
        self.files
            .iter()
            .enumerate()
            .flat_map(|(at, file)| file.items.iter().map(move |item| (Place(at), item)))
            .filter_map(move |(place, item)| {
                if let Item::Impl(block) = item
                    && block.trait_.is_none()
                    && is_for(block, of)
                {
                    Some(block.items.iter().map(move |item| (place, item)))
                } else {
                    None
                }
            })
            .flatten()
    }
}

/// What a file imports a name from.
struct Imported {
    /// The modules on the way to it, the directory of its crate first; `None` when it is of a crate from
    /// elsewhere.
    path: Option<Vec<String>>,
    /// The name it has there.
    name: String,
}

impl SourceFile {
    fn new(module: Vec<String>, found: Vec<Item>) -> Self {
        let mut items = Vec::new();
        keep(found, &mut items);
        Self { module, items }
    }

    fn is_within(&self, within: &[&str]) -> bool {
        self.module.len() >= within.len() && self.module.iter().zip(within).all(|(a, b)| a == b)
    }

    /// What the file imports as `name`, where `is_module` says which modules the files have.
    fn imported(&self, name: &str, is_module: impl Fn(&[String]) -> bool) -> Option<Imported> {
        self.items.iter().find_map(|item| {
            let Item::Use(found) = item else {
                return None;
            };
            let (mut path, name) = named_in(&found.tree, name)?;
            let is_up = |part: &String| part == "super";
            let up = path.iter().take_while(|part| is_up(part)).count();
            let first = path.first()?.clone();
            let mut below = self.module.clone();
            below.push(first.clone());
            let path = if first == "crate" {
                path.splice(..1, self.module.first().cloned());
                Some(path)
            } else if first == "self" || up > 0 {
                let above = self.module.len().saturating_sub(up);
                let kept = self.module.iter().take(above).cloned();
                let kept: Vec<String> = kept.collect();
                path.splice(..up.max(1), kept);
                Some(path)
            } else if is_module(&below) {
                path.splice(..1, below);
                Some(path)
            } else {
                first.strip_prefix("yw_").map(|own| {
                    path.splice(..1, [own.replace('_', "-")]);
                    path
                })
            };
            Some(Imported { path, name })
        })
    }
}

/// The way to what `tree` imports as `name`, and the name it has there.
fn named_in(tree: &UseTree, name: &str) -> Option<(Vec<String>, String)> {
    match tree {
        UseTree::Path(path) => {
            let (mut way, found) = named_in(&path.tree, name)?;
            way.insert(0, path.ident.to_string());
            Some((way, found))
        }
        UseTree::Name(own) => (own.ident == name).then(|| (Vec::new(), name.to_owned())),
        UseTree::Rename(other) => {
            (other.rename == name).then(|| (Vec::new(), other.ident.to_string()))
        }
        UseTree::Group(group) => group.items.iter().find_map(|tree| named_in(tree, name)),
        UseTree::Glob(_) => None,
    }
}

/// The module of the file at `path`: the directory of its crate, then the modules down to its own.
fn module_of(path: &Path) -> Vec<String> {
    path.with_extension("")
        .iter()
        .filter_map(OsStr::to_str)
        .filter(|part| !["crates", "src", "lib", "main", "mod"].contains(part))
        .map(str::to_owned)
        .collect()
}

/// Whether `block` is an `impl` of the type called `name`.
pub fn is_for(block: &ItemImpl, name: &str) -> bool {
    name_of(&block.self_ty).is_some_and(|known| known == name)
}

/// The last name of the path a type is written as.
pub fn name_of(ty: &Type) -> Option<String> {
    if let Type::Path(path) = ty {
        Some(path.path.segments.last()?.ident.to_string())
    } else {
        None
    }
}

/// The text an expression is, when it is a literal one.
pub fn text(expr: &Expr) -> Option<String> {
    if let Expr::Lit(literal) = expr
        && let Lit::Str(text) = &literal.lit
    {
        Some(text.value())
    } else {
        None
    }
}

/// The number an expression is, when it is a literal one.
pub fn number(expr: &Expr) -> Option<String> {
    if let Expr::Lit(literal) = expr
        && let Lit::Int(number) = &literal.lit
    {
        Some(number.base10_digits().to_owned())
    } else {
        None
    }
}

fn one<T>(name: &str, mut found: impl Iterator<Item = T>) -> Result<Option<T>, SurfaceError> {
    let first = found.next();
    if found.next().is_some() {
        return Err(SurfaceError::Twice(name.to_owned()));
    }
    Ok(first)
}

/// Adds the Rust files at `place` to `files`, in the order of their names and without those that serve
/// tests alone.
fn files_in(place: &Path, files: &mut Vec<PathBuf>) -> Result<(), SurfaceError> {
    if !place.is_dir() {
        files.push(place.to_path_buf());
        return Ok(());
    }
    let mut within = fs::read_dir(place)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|error| unreadable(place, error))?;
    within.sort();
    for path in within {
        let is_rust = path.extension() == Some(OsStr::new("rs"));
        if !holds_tests(&path) && (is_rust || path.is_dir()) {
            files_in(&path, files)?;
        }
    }
    Ok(())
}

fn holds_tests(path: &Path) -> bool {
    path.file_stem()
        .and_then(OsStr::to_str)
        .is_some_and(|name| {
            ["tests", "testing", "fakes"].contains(&name) || name.ends_with("_tests")
        })
}

fn unreadable(path: &Path, error: std::io::Error) -> SurfaceError {
    let path = path.to_path_buf();
    SurfaceError::File { path, error }
}

fn keep(found: Vec<Item>, items: &mut Vec<Item>) {
    for item in found {
        if let Item::Mod(module) = item {
            if !is_of_tests(&module.attrs)
                && let Some((_, within)) = module.content
            {
                keep(within, items);
            }
        } else {
            items.push(item);
        }
    }
}

fn is_of_tests(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && matches!(&attr.meta, Meta::List(list) if list.tokens.to_string() == "test")
    })
}

#[cfg(test)]
impl Source {
    /// The items of one file's text.
    pub fn of(text: &str) -> Self {
        Self::of_files(&[("", text)])
    }

    /// The items of the texts of some files, each with the path it is at.
    pub fn of_files(files: &[(&str, &str)]) -> Self {
        let read = |(path, text): &(&str, &str)| {
            SourceFile::new(
                module_of(Path::new(path)),
                syn::parse_file(text).unwrap().items,
            )
        };
        Self {
            files: files.iter().map(read).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_what_the_file_that_writes_it_means_by_it() {
        let source = Source::of_files(&[
            (
                "crates/server/src/routes/slots.rs",
                "use crate::views::slots::HoldView; use yw_domain::item::{Kept as Held}; \
                 use time::Date; use wait::Wait; struct TakeBody { own: u8 }",
            ),
            ("crates/server/src/routes/slots/wait.rs", "struct Wait;"),
            (
                "crates/server/src/routes/trees.rs",
                "struct TakeBody; struct Wait;",
            ),
            ("crates/server/src/views/slots.rs", "struct HoldView;"),
            ("crates/server/src/views/items.rs", "struct HoldView;"),
            ("crates/domain/src/item/hold.rs", "struct Kept;"),
            ("crates/domain/src/claim.rs", "struct Kept; struct Date;"),
        ]);
        let slots = source
            .types_within(&["server", "routes", "slots"])
            .next()
            .unwrap()
            .place;
        let module = |name| {
            let found = source.declared(name, Some(slots)).unwrap();
            found.map(|found| source.module(found.place).join("/"))
        };
        assert_eq!(module("TakeBody").unwrap(), "server/routes/slots");
        assert_eq!(module("HoldView").unwrap(), "server/views/slots");
        assert_eq!(module("Held").unwrap(), "domain/item/hold");
        assert_eq!(module("Wait").unwrap(), "server/routes/slots/wait");
        assert_eq!(module("Date"), None, "that of another crate");
        assert!(matches!(
            source.declared("HoldView", None),
            Err(SurfaceError::Twice(_))
        ));
    }
}
