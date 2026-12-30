//! What the attributes of a declaration say about how it is read and written.

use syn::meta::ParseNestedMeta;
use syn::punctuated::Punctuated;
use syn::{Attribute, LitStr, Path, Token, token};

use super::SurfaceError;

/// Which way a value goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// It is read from a text somebody else wrote.
    Read,
    /// It is written for somebody else to read.
    Written,
}

impl Way {
    /// Whether a declaration with these attributes goes this way as it is declared, and not by code of
    /// its own.
    pub fn is_derived(self, attrs: &[Attribute]) -> bool {
        let wanted = match self {
            Self::Read => "Deserialize",
            Self::Written => "Serialize",
        };
        attrs
            .iter()
            .filter(|attr| attr.path().is_ident("derive"))
            .filter_map(|attr| {
                attr.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)
                    .ok()
            })
            .flatten()
            .any(|path| path.segments.last().is_some_and(|it| it.ident == wanted))
    }
}

/// What the `serde` attributes of a declaration say.
#[derive(Default)]
pub struct Said {
    /// The name it goes by in place of its own.
    pub name: Option<String>,
    /// The other names it is read under.
    pub others: Vec<String>,
    /// How the names within it are spelled.
    pub all_names: Option<String>,
    /// The type it is read as.
    pub read_as: Option<String>,
    /// The type it is written as.
    pub written_as: Option<String>,
    /// The key that tells the variants of an enum apart.
    pub tag: Option<String>,
    /// The key beside the tag that what a variant holds is under; `None` when it stands beside the tag
    /// itself.
    pub content: Option<String>,
    /// Whether it may be left out of what is read.
    pub is_optional: bool,
    /// Whether it may be left out of what is written.
    pub is_left_out: bool,
    /// Whether its keys stand among those of what holds it.
    pub is_flat: bool,
    /// Whether the variants of an enum are told apart by their form alone.
    pub is_untagged: bool,
}

impl Said {
    /// What `attrs` say.
    ///
    /// # Errors
    /// [`SurfaceError::Unread`] for an attribute that is not known here.
    pub fn by(attrs: &[Attribute]) -> Result<Self, SurfaceError> {
        let mut said = Self::default();
        let mut unread = None;
        for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
            let read = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("bound") {
                    return bound(&meta);
                }
                let name = meta.path.get_ident().map(ToString::to_string);
                if meta.input.peek(token::Paren) {
                    let name = name.unwrap_or_default();
                    return Err(meta.error(format!("'{name}' with a list in brackets")));
                }
                let value = match meta.value() {
                    Ok(value) => Some(value.parse::<LitStr>()?.value()),
                    Err(_) => None,
                };
                match name.as_deref().unwrap_or_default() {
                    "rename" => said.name = value,
                    "alias" => said.others.extend(value),
                    "rename_all" => said.all_names = value,
                    "try_from" | "from" => said.read_as = value,
                    "into" => said.written_as = value,
                    "tag" => said.tag = value,
                    "content" => said.content = value,
                    "default" => said.is_optional = true,
                    "skip_serializing_if" => said.is_left_out = true,
                    "flatten" => said.is_flat = true,
                    "untagged" => said.is_untagged = true,
                    "deny_unknown_fields"
                    | "with"
                    | "serialize_with"
                    | "deserialize_with"
                    | "transparent"
                    | "expecting"
                    | "other" => {}
                    other => unread = Some(format!("the serde attribute '{other}'")),
                }
                Ok(())
            });
            read.map_err(|error| SurfaceError::Unread(format!("a serde attribute ({error})")))?;
        }
        unread.map_or(Ok(said), |what| Err(SurfaceError::Unread(what)))
    }

    /// The name of a variant of an enum these attributes stand on, where `own` are the variant's.
    ///
    /// # Errors
    /// [`SurfaceError::Unread`] for a spelling that is not known here.
    pub fn variant(&self, ident: &str, own: &Self) -> Result<String, SurfaceError> {
        if let Some(name) = &own.name {
            return Ok(name.clone());
        }
        match self.all_names.as_deref() {
            None => Ok(ident.to_owned()),
            Some("snake_case") => Ok(snake(ident)),
            Some("kebab-case") => Ok(snake(ident).replace('_', "-")),
            Some("lowercase") => Ok(ident.to_lowercase()),
            Some(other) => Err(SurfaceError::Unread(format!(
                "{ident}, spelled in {other},"
            ))),
        }
    }
}

/// Passes over what a type parameter has to be able to do. It says nothing of the form of a value.
fn bound(meta: &ParseNestedMeta<'_>) -> syn::Result<()> {
    if meta.input.peek(token::Paren) {
        meta.parse_nested_meta(|way| way.value()?.parse::<LitStr>().map(drop))
    } else {
        meta.value()?.parse::<LitStr>().map(drop)
    }
}

/// A name in small letters, with `_` before each that was a capital one.
pub fn snake(name: &str) -> String {
    let mut snake = String::new();
    for letter in name.chars() {
        if letter.is_uppercase() && !snake.is_empty() {
            snake.push('_');
        }
        snake.extend(letter.to_lowercase());
    }
    snake
}
