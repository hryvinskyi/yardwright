//! The keys of a file that a person writes, read out of the types it is read into.

use std::collections::{BTreeMap, BTreeSet};

use syn::ext::IdentExt as _;
use syn::{Attribute, Field, Fields, GenericArgument, ItemEnum, LitStr, PathArguments, Type};

use super::SurfaceError;
use super::source::{Source, name_of};

/// A type that a table of the file is read into.
pub struct Form {
    /// What stands before the keys of the table.
    at: &'static str,
    /// The name of the type.
    named: &'static str,
}

impl Form {
    /// The type `named` for the table at `at`.
    pub const fn new(at: &'static str, named: &'static str) -> Self {
        Self { at, named }
    }
}

/// The words a key takes, for the keys whose type does not say them.
pub type Words = BTreeMap<&'static str, Vec<String>>;

/// A line for each key of the `forms` and of the tables within them.
///
/// # Errors
/// [`SurfaceError`] when a type is not there or says its keys in a way that is not read here.
pub fn keys(
    source: &Source,
    forms: &[Form],
    words: &Words,
) -> Result<BTreeSet<String>, SurfaceError> {
    let mut reading = Reading {
        source,
        words,
        lines: BTreeSet::new(),
    };
    for form in forms {
        reading.table(form.at, form.named)?;
    }
    Ok(reading.lines)
}

struct Reading<'a> {
    source: &'a Source,
    words: &'a Words,
    lines: BTreeSet<String>,
}

impl Reading<'_> {
    /// The keys of the struct `named`, each with `at` before it.
    fn table(&mut self, at: &str, named: &str) -> Result<(), SurfaceError> {
        let missing = || SurfaceError::Missing(format!("struct {named}"));
        let table = self.source.structure(named)?.ok_or_else(missing)?;
        let of_all = Said::by(&table.attrs)?;
        let Fields::Named(fields) = &table.fields else {
            return Err(SurfaceError::Unread(format!("struct {named}")));
        };
        for field in &fields.named {
            self.key(at, field, of_all.is_optional)?;
        }
        Ok(())
    }

    fn key(&mut self, at: &str, field: &Field, all_optional: bool) -> Result<(), SurfaceError> {
        let said = Said::by(&field.attrs)?;
        let declared = field.ident.as_ref().map(|name| name.unraw().to_string());
        let name = said.name.or(declared).unwrap_or_default();
        let mut key = format!("{at}{name}");
        let (within, is_option) = peeled(&field.ty, &mut key);
        let within = name_of(within).unwrap_or_default();

        let mut line = key.clone();
        let words = match self.words.get(key.as_str()) {
            Some(words) => words.clone(),
            None => self.words_of(&within)?,
        };
        if !words.is_empty() {
            line.push_str(&format!(" = {}", words.join(" | ")));
        }
        if !(is_option || said.is_optional || all_optional) {
            line.push_str(" (required)");
        }
        self.lines.insert(line);

        if let Some(table) = self.table_of(&within)? {
            self.table(&format!("{key}."), &table)?;
        }
        Ok(())
    }

    /// The words that the enum `named` is written as; none when it is no enum of words.
    fn words_of(&self, named: &str) -> Result<Vec<String>, SurfaceError> {
        let Some(found) = self.source.enumeration(named)? else {
            return Ok(Vec::new());
        };
        let is_of_words = found
            .variants
            .iter()
            .all(|variant| matches!(variant.fields, Fields::Unit));
        if is_of_words {
            written(found)
        } else {
            Ok(Vec::new())
        }
    }

    /// The struct whose fields are the keys of a value of the type `named`; `None` when such a value is
    /// no table.
    fn table_of(&self, named: &str) -> Result<Option<String>, SurfaceError> {
        let Some(found) = self.source.structure(named)? else {
            return Ok(None);
        };
        if let Some(read_as) = Said::by(&found.attrs)?.read_as {
            return self.table_of(&read_as);
        }
        Ok(matches!(found.fields, Fields::Named(_)).then(|| named.to_owned()))
    }
}

/// The type of one value of a key, whose name gets `[]` for a list and `.<name>` for a table of any
/// names, and whether the key may be left out.
fn peeled<'t>(ty: &'t Type, key: &mut String) -> (&'t Type, bool) {
    let mut ty = ty;
    let mut is_option = false;
    loop {
        let name = name_of(ty).unwrap_or_default();
        let Some(within) = last_argument(ty) else {
            return (ty, is_option);
        };
        match name.as_str() {
            "Option" => is_option = true,
            "Vec" => key.push_str("[]"),
            "BTreeMap" => key.push_str(".<name>"),
            _ => return (ty, is_option),
        }
        ty = within;
    }
}

fn last_argument(ty: &Type) -> Option<&Type> {
    let Type::Path(path) = ty else {
        return None;
    };
    let PathArguments::AngleBracketed(arguments) = &path.path.segments.last()?.arguments else {
        return None;
    };
    let Some(GenericArgument::Type(last)) = arguments.args.last() else {
        return None;
    };
    Some(last)
}

fn written(words: &ItemEnum) -> Result<Vec<String>, SurfaceError> {
    let is_snake_case = match Said::by(&words.attrs)?.all_names.as_deref() {
        None => false,
        Some("snake_case") => true,
        Some(_) => return Err(SurfaceError::Unread(format!("enum {}", words.ident))),
    };
    let mut written = Vec::new();
    for variant in &words.variants {
        let name = variant.ident.to_string();
        let renamed = Said::by(&variant.attrs)?.name;
        written.push(renamed.unwrap_or_else(|| if is_snake_case { snake(&name) } else { name }));
    }
    Ok(written)
}

fn snake(name: &str) -> String {
    let mut snake = String::new();
    for letter in name.chars() {
        if letter.is_uppercase() && !snake.is_empty() {
            snake.push('_');
        }
        snake.extend(letter.to_lowercase());
    }
    snake
}

/// What the `serde` attributes of a declaration say about how it is read.
#[derive(Default)]
struct Said {
    name: Option<String>,
    all_names: Option<String>,
    read_as: Option<String>,
    is_optional: bool,
}

impl Said {
    fn by(attrs: &[Attribute]) -> Result<Self, SurfaceError> {
        let mut said = Self::default();
        let mut unread = None;
        for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
            let read = attr.parse_nested_meta(|meta| {
                let name = meta.path.get_ident().map(ToString::to_string);
                let value = match meta.value() {
                    Ok(value) => Some(value.parse::<LitStr>()?.value()),
                    Err(_) => None,
                };
                match name.as_deref().unwrap_or_default() {
                    "rename" => said.name = value,
                    "rename_all" => said.all_names = value,
                    "try_from" | "from" => said.read_as = value,
                    "default" => said.is_optional = true,
                    "deny_unknown_fields" | "untagged" | "into" | "skip_serializing_if" => {}
                    other => unread = Some(format!("the serde attribute '{other}'")),
                }
                Ok(())
            });
            read.map_err(|error| SurfaceError::Unread(format!("a serde attribute ({error})")))?;
        }
        unread.map_or(Ok(said), |what| Err(SurfaceError::Unread(what)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, words: &Words) -> Vec<String> {
        let found = keys(&Source::of(text), &[Form::new("", "File")], words).unwrap();
        found.into_iter().collect()
    }

    #[test]
    fn every_key_is_named_by_the_way_to_it_and_one_that_must_be_there_says_so() {
        let text = r#"
            struct File { run: Option<Table> }
            struct Table {
                base: String,
                #[serde(default)] checks: Vec<Check>,
                #[serde(default)] profiles: BTreeMap<Name, Profile>,
                #[serde(rename = "use")] used: Option<Named>,
                step: Option<Step>,
            }
            struct Check { command: String }
            #[serde(default)] struct Profile { model: String }
            struct Named(String);
            #[serde(try_from = "StepFields")] struct Step { made: bool }
            struct StepFields { r#type: String }
        "#;
        assert_eq!(
            lines(text, &Words::new()),
            [
                "run",
                "run.base (required)",
                "run.checks[]",
                "run.checks[].command (required)",
                "run.profiles.<name>",
                "run.profiles.<name>.model",
                "run.step",
                "run.step.type (required)",
                "run.use",
            ]
        );
    }

    #[test]
    fn a_key_that_takes_one_of_some_words_lists_them() {
        let text = r#"
            struct File { mode: Option<Mode>, does: String, template: Option<Template> }
            #[serde(rename_all = "snake_case")]
            enum Mode { InPool, #[serde(rename = "own")] Standalone }
            #[serde(untagged)] enum Template { Fills(bool), Whose(String) }
        "#;
        let words = Words::from([("does", vec!["work".to_owned(), "review".to_owned()])]);
        assert_eq!(
            lines(text, &words),
            [
                "does = work | review (required)",
                "mode = in_pool | own",
                "template",
            ]
        );
    }

    #[test]
    fn a_key_read_in_a_way_that_is_not_known_here_is_refused_rather_than_left_out() {
        let text = "struct File { #[serde(flatten)] rest: Rest }";
        let refused = keys(&Source::of(text), &[Form::new("", "File")], &Words::new());
        assert!(matches!(refused, Err(SurfaceError::Unread(_))));
    }
}
