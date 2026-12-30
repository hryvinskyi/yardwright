//! The keys of a file that a person writes, read out of the types it is read into.

use std::collections::{BTreeMap, BTreeSet};

use syn::ext::IdentExt as _;
use syn::{Field, Fields, GenericArgument, ItemEnum, PathArguments, Type};

use super::SurfaceError;
use super::said::{Said, Way};
use super::source::{Declared, Kind, Place, Source, name_of};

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
    let mut reading = Reading::new(source, words);
    for form in forms {
        let missing = || SurfaceError::Missing(format!("type {}", form.named));
        let table = source.declared(form.named, None)?.ok_or_else(missing)?;
        reading.table(form.at, table)?;
    }
    Ok(reading.lines)
}

/// The keys of a value of the type `of` that somebody else wrote, each with `at` before it.
///
/// # Errors
/// [`SurfaceError`] when a type or an attribute is not read here.
pub fn keys_of(
    source: &Source,
    at: &str,
    of: Declared<'_>,
) -> Result<BTreeSet<String>, SurfaceError> {
    let words = Words::new();
    let mut reading = Reading::new(source, &words);
    if let Some(table) = reading.table_of(of)? {
        reading.table(at, table)?;
    }
    Ok(reading.lines)
}

struct Reading<'a> {
    source: &'a Source,
    words: &'a Words,
    /// The types whose keys are being read, the outermost first.
    within: Vec<(Place, String)>,
    lines: BTreeSet<String>,
}

impl<'a> Reading<'a> {
    const fn new(source: &'a Source, words: &'a Words) -> Self {
        Self {
            source,
            words,
            within: Vec::new(),
            lines: BTreeSet::new(),
        }
    }

    /// The keys of the type `of`, each with `at` before it.
    fn table(&mut self, at: &str, of: Declared<'a>) -> Result<(), SurfaceError> {
        self.within.push((of.place, of.name()));
        match of.kind {
            Kind::Struct(table) => {
                let of_all = Said::by(&table.attrs)?;
                let Fields::Named(fields) = &table.fields else {
                    return Err(SurfaceError::Unread(format!("struct {}", table.ident)));
                };
                if of_all.all_names.is_some() {
                    return Err(SurfaceError::Unread(format!("struct {}", table.ident)));
                }
                for field in &fields.named {
                    self.key(at, field, of.place, of_all.is_optional)?;
                }
            }
            Kind::Enum(table) => self.variants(at, table, of.place)?,
        }
        self.within.pop();
        Ok(())
    }

    /// The keys of an enum: the one that tells its variants apart, and those of each variant, of which
    /// none is there for every one of them.
    fn variants(
        &mut self,
        at: &str,
        table: &'a ItemEnum,
        place: Place,
    ) -> Result<(), SurfaceError> {
        let of_all = Said::by(&table.attrs)?;
        if let Some(tag) = &of_all.tag {
            let words = written(table)?.join(" | ");
            self.lines.insert(format!("{at}{tag} = {words} (required)"));
        }
        let is_named = of_all.tag.is_none() && !of_all.is_untagged;
        for variant in &table.variants {
            let name = of_all.variant(&variant.ident.to_string(), &Said::by(&variant.attrs)?)?;
            let key = format!("{at}{name}");
            if is_named {
                self.lines.insert(key.clone());
            }
            let at = match &of_all.content {
                Some(content) => format!("{at}{content}."),
                None if is_named => format!("{key}."),
                None => at.to_owned(),
            };
            match &variant.fields {
                Fields::Unit => {}
                Fields::Named(fields) => {
                    for field in &fields.named {
                        self.key(&at, field, place, true)?;
                    }
                }
                Fields::Unnamed(fields) => {
                    for field in &fields.unnamed {
                        let within = name_of(&field.ty).unwrap_or_default();
                        if let Some(table) = self.table_named(&within, place)? {
                            self.table(&at, table)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn key(
        &mut self,
        at: &str,
        field: &Field,
        place: Place,
        all_optional: bool,
    ) -> Result<(), SurfaceError> {
        let said = Said::by(&field.attrs)?;
        let declared = field.ident.as_ref().map(|name| name.unraw().to_string());
        let name = said.name.or(declared).unwrap_or_default();
        let mut key = format!("{at}{name}");
        let (within, is_option) = peeled(&field.ty, &mut key);
        let within = name_of(within).unwrap_or_default();
        if said.is_flat {
            let missing =
                || SurfaceError::Unread(format!("the type {within}, whose keys are flattened,"));
            let table = self.table_named(&within, place)?.ok_or_else(missing)?;
            return self.table(at, table);
        }

        let mut line = key.clone();
        let words = match self.words.get(key.as_str()) {
            Some(words) => words.clone(),
            None => words_of(self.source.declared(&within, Some(place))?, Way::Read)?,
        };
        if !words.is_empty() {
            line.push_str(&format!(" = {}", words.join(" | ")));
        }
        if !(is_option || said.is_optional || all_optional) {
            line.push_str(" (required)");
        }
        self.lines.insert(line);
        for other in &said.others {
            self.lines.insert(format!("{at}{other} (as {name})"));
        }

        if let Some(table) = self.table_named(&within, place)?
            && !self.within.contains(&(table.place, table.name()))
        {
            self.table(&format!("{key}."), table)?;
        }
        Ok(())
    }

    /// The type whose fields are the keys of a value of what `name` stands for in the file `from`; `None`
    /// when such a value is no table.
    fn table_named(&self, name: &str, from: Place) -> Result<Option<Declared<'a>>, SurfaceError> {
        self.source
            .declared(name, Some(from))?
            .map_or(Ok(None), |found| self.table_of(found))
    }

    fn table_of(&self, of: Declared<'a>) -> Result<Option<Declared<'a>>, SurfaceError> {
        if !Way::Read.is_derived(of.attrs()) {
            return Ok(None);
        }
        if let Some(read_as) = Said::by(of.attrs())?.read_as {
            return self.table_named(&read_as, of.place);
        }
        Ok(of.has_keys().then_some(of))
    }
}

/// The words that a value of an enum of words is, going this `way`; none when the type is no such enum.
///
/// # Errors
/// [`SurfaceError::Unread`] when they are spelled in a way that is not known here.
pub fn words_of(of: Option<Declared<'_>>, way: Way) -> Result<Vec<String>, SurfaceError> {
    match of {
        Some(found) if !found.has_keys() && way.is_derived(found.attrs()) => match found.kind {
            Kind::Enum(words) => written(words),
            Kind::Struct(_) => Ok(Vec::new()),
        },
        Some(_) | None => Ok(Vec::new()),
    }
}

/// The type of one value of a key, whose name gets `[]` for a list and `.<name>` for a table of any
/// names, and whether the key may be left out or hold nothing.
pub fn peeled<'t>(ty: &'t Type, key: &mut String) -> (&'t Type, bool) {
    let mut ty = ty;
    let mut is_option = false;
    loop {
        if let Type::Reference(borrowed) = ty {
            ty = &borrowed.elem;
            continue;
        }
        if let Type::Slice(list) = ty {
            key.push_str("[]");
            ty = &list.elem;
            continue;
        }
        let name = name_of(ty).unwrap_or_default();
        let Some(within) = last_argument(ty) else {
            return (ty, is_option);
        };
        match name.as_str() {
            "Option" => is_option = true,
            "Vec" | "BTreeSet" => key.push_str("[]"),
            "BTreeMap" => key.push_str(".<name>"),
            "Box" | "Cow" => {}
            _ => return (ty, is_option),
        }
        ty = within;
    }
}

/// The last type among the arguments of a generic one.
pub fn last_argument(ty: &Type) -> Option<&Type> {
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

/// The names that the variants of an enum go by.
///
/// # Errors
/// [`SurfaceError::Unread`] when they are spelled in a way that is not known here.
pub fn written(words: &ItemEnum) -> Result<Vec<String>, SurfaceError> {
    let of_all = Said::by(&words.attrs)?;
    words
        .variants
        .iter()
        .map(|variant| of_all.variant(&variant.ident.to_string(), &Said::by(&variant.attrs)?))
        .collect()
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
            #[derive(Deserialize)] struct File { run: Option<Table> }
            #[derive(Deserialize)] struct Table {
                base: String,
                #[serde(default)] checks: Vec<Check>,
                #[serde(default)] profiles: BTreeMap<Name, Profile>,
                #[serde(rename = "use")] used: Option<Named>,
                step: Option<Step>,
            }
            #[derive(Deserialize)] struct Check { command: String }
            #[derive(Deserialize)] #[serde(default)] struct Profile { model: String }
            #[derive(Deserialize)] struct Named(String);
            #[derive(Deserialize)] #[serde(try_from = "StepFields")] struct Step { made: bool }
            #[derive(Deserialize)] struct StepFields { r#type: String }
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
            #[derive(Deserialize)] #[serde(rename_all = "snake_case")]
            enum Mode { InPool, #[serde(rename = "own")] Standalone }
            #[derive(Deserialize)] #[serde(untagged)] enum Template { Fills(bool), Whose(String) }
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
    fn the_keys_of_what_is_flattened_stand_beside_the_others_and_a_tag_lists_its_words() {
        let text = r#"
            struct File { pr: String, #[serde(flatten)] end: End }
            #[derive(Deserialize)] #[serde(tag = "state", rename_all = "snake_case")]
            enum End { Merged { base: String, under: Option<Under> }, GivenUp }
            #[derive(Deserialize)] struct Under { end: Option<Box<Under>>, area: ByHand }
            struct ByHand { repo: String }
        "#;
        assert_eq!(
            lines(text, &Words::new()),
            [
                "base",
                "pr (required)",
                "state = merged | given_up (required)",
                "under",
                "under.area (required)",
                "under.end",
            ]
        );
    }

    #[test]
    fn a_key_read_in_a_way_that_is_not_known_here_is_refused_rather_than_left_out() {
        for attribute in [r#"getter = "rest""#, r#"getter(deserialize = "rest")"#] {
            let text = format!("struct File {{ #[serde({attribute})] rest: Rest }}");
            let refused = keys(&Source::of(&text), &[Form::new("", "File")], &Words::new());
            assert!(
                matches!(&refused, Err(SurfaceError::Unread(what)) if what.contains("'getter'")),
                "{attribute}"
            );
        }
    }
}
