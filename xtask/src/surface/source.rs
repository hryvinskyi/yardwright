//! The parsed files that a part of the surface is read out of.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use syn::{
    Attribute, Block, Expr, ImplItem, Item, ItemEnum, ItemImpl, ItemStruct, Lit, Meta, Type,
};

use super::SurfaceError;

/// The items of some files, those of their inline modules among them and those of their tests left out.
pub struct Source {
    items: Vec<Item>,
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
        let mut items = Vec::new();
        for path in files {
            let text = fs::read_to_string(&path).map_err(|error| unreadable(&path, error))?;
            let file =
                syn::parse_file(&text).map_err(|error| SurfaceError::NotRust { path, error })?;
            keep(file.items, &mut items);
        }
        Ok(Self { items })
    }

    /// Every item.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The struct of that name, if there is one.
    ///
    /// # Errors
    /// [`SurfaceError::Twice`] when there are two.
    pub fn structure(&self, name: &str) -> Result<Option<&ItemStruct>, SurfaceError> {
        one(
            name,
            self.items.iter().filter_map(|item| {
                if let Item::Struct(found) = item
                    && found.ident == name
                {
                    Some(found)
                } else {
                    None
                }
            }),
        )
    }

    /// The enum of that name, if there is one.
    ///
    /// # Errors
    /// [`SurfaceError::Twice`] when there are two.
    pub fn enumeration(&self, name: &str) -> Result<Option<&ItemEnum>, SurfaceError> {
        one(
            name,
            self.items.iter().filter_map(|item| {
                if let Item::Enum(found) = item
                    && found.ident == name
                {
                    Some(found)
                } else {
                    None
                }
            }),
        )
    }

    /// The body of the method `method` of the type `of`, if it has one.
    ///
    /// # Errors
    /// [`SurfaceError::Twice`] when there are two.
    pub fn method(&self, of: &str, method: &str) -> Result<Option<&Block>, SurfaceError> {
        let found = self.own_of(of).filter_map(|item| {
            if let ImplItem::Fn(found) = item
                && found.sig.ident == method
            {
                Some(&found.block)
            } else {
                None
            }
        });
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
        self.items.iter().find_map(|item| {
            if let Item::Const(found) = item
                && found.ident == name
            {
                text(&found.expr)
            } else {
                None
            }
        })
    }

    fn constants_of(&self, of: &str) -> impl Iterator<Item = (String, &Expr)> {
        self.own_of(of).filter_map(|item| {
            if let ImplItem::Const(found) = item {
                Some((found.ident.to_string(), &found.expr))
            } else {
                None
            }
        })
    }

    /// What the type `of` declares itself, outside of every trait.
    fn own_of(&self, of: &str) -> impl Iterator<Item = &ImplItem> {
        self.items
            .iter()
            .filter_map(move |item| {
                if let Item::Impl(block) = item
                    && block.trait_.is_none()
                    && is_for(block, of)
                {
                    Some(&block.items)
                } else {
                    None
                }
            })
            .flatten()
    }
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

fn number(expr: &Expr) -> Option<String> {
    if let Expr::Lit(literal) = expr
        && let Lit::Int(number) = &literal.lit
    {
        Some(number.base10_digits().to_owned())
    } else {
        None
    }
}

fn one<'a, T>(
    name: &str,
    mut found: impl Iterator<Item = &'a T>,
) -> Result<Option<&'a T>, SurfaceError> {
    let first = found.next();
    if found.next().is_some() {
        return Err(SurfaceError::Twice(name.to_owned()));
    }
    Ok(first)
}

/// Adds the Rust files at `place` to `files`, in the order of their names and without those that hold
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
        .is_some_and(|name| name == "tests" || name.ends_with("_tests"))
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
        let mut items = Vec::new();
        keep(syn::parse_file(text).unwrap().items, &mut items);
        Self { items }
    }
}
