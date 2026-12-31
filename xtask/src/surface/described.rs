//! The page that tells what each key of `run.toml` says, made of the documentation of the types that the
//! file is read into.

use syn::ext::IdentExt as _;
use syn::{Attribute, Expr, Field, Fields, Lit, Meta};

use super::SurfaceError;
use super::keys::{peeled, words_of};
use super::said::{Said, Way};
use super::source::{Declared, Kind, Source, name_of};

/// What stands before the tables.
const INTRODUCTION: &str = "\
# The keys of `.git/yw/run.toml`

Every key that [the settings of runs](../README.md#settings-gitywruntoml) take, table by table; the names of the programs
that agents work with stand there. A table in two pairs of brackets, such as `[[run.checks]]`, stands in the file once
for each thing it describes. A duration is made of whole numbers followed by `d`, `h`, `m` or `s`, with no spaces, like
`1h30m`. When it is not set, a key that takes `true` or `false` is `false`, and a list is empty.

yw refuses a file with a key that is not here or a value that breaks a rule. A mistake in `pipeline` or
`[[run.pipelines]]` stops only runs that have not begun. `yw run preflight` says what is wrong with the file.

More is told of [variables and tool servers](operations.md#the-rules-of-these-settings), of [the files that git does not
keep](operations.md#give-a-tree-the-files-git-does-not-keep), of [pipelines](operations.md#give-runs-an-order-of-their-own)
and of [how the settings work together](operations.md#local-runs).

This page is rendered from the code by `cargo xtask surface` and is not edited by hand.
";

/// A table that the file has at a place, and the type it is read into.
pub struct Within {
    /// Where it is, as the way to its keys.
    pub at: &'static str,
    /// The name of the type.
    pub named: &'static str,
}

/// What a key takes whose type does not say it, by the type that declares the key and its name.
pub type Taken = (&'static str, &'static str, &'static str);

/// The page of the `tables` and of those within them.
///
/// # Errors
/// [`SurfaceError`] when a key or a table is not described, or declared in a way that is not read here.
pub fn page(source: &Source, tables: &[Within], taken: &[Taken]) -> Result<String, SurfaceError> {
    let mut describing = Describing {
        source,
        taken,
        sections: Vec::new(),
    };
    for table in tables {
        let missing = || SurfaceError::Missing(format!("type {}", table.named));
        let found = source.declared(table.named, None)?.ok_or_else(missing)?;
        describing.table(table.at, found)?;
    }
    let mut page = INTRODUCTION.to_owned();
    for section in &describing.sections {
        page.push_str(&section.rendered());
    }
    Ok(page)
}

/// One type of the file with all the places that it is read at.
struct Section {
    of: String,
    places: Vec<String>,
    said: String,
    rows: Vec<Row>,
}

struct Row {
    key: String,
    takes: String,
    said: String,
}

struct Describing<'a> {
    source: &'a Source,
    taken: &'a [Taken],
    sections: Vec<Section>,
}

impl<'a> Describing<'a> {
    fn table(&mut self, at: &str, table: Declared<'a>) -> Result<(), SurfaceError> {
        let name = table.name();
        let unread = || SurfaceError::Unread(format!("the table {name}"));
        let Kind::Struct(declared) = table.kind else {
            return Err(unread());
        };
        let Fields::Named(fields) = &declared.fields else {
            return Err(unread());
        };
        let is_optional = Said::by(&declared.attrs)?.is_optional;
        let mut rows = Vec::new();
        let mut within = Vec::new();
        for field in &fields.named {
            let (row, inner) = self.row(at, table, field, is_optional)?;
            rows.push(row);
            within.extend(inner);
        }
        let place = header(at);
        match self.sections.iter_mut().find(|known| known.of == name) {
            Some(known) => known.places.push(place),
            None => self.sections.push(Section {
                said: documentation(&declared.attrs)
                    .ok_or_else(|| SurfaceError::Undescribed(name.clone()))?,
                of: name,
                places: vec![place],
                rows,
            }),
        }
        for (at, table) in within {
            self.table(&at, table)?;
        }
        Ok(())
    }

    /// What is told of the `field` of the `table` at `at`, and the table that it is itself.
    fn row(
        &self,
        at: &str,
        table: Declared<'a>,
        field: &Field,
        all_optional: bool,
    ) -> Result<(Row, Option<(String, Declared<'a>)>), SurfaceError> {
        let said = Said::by(&field.attrs)?;
        let declared = field.ident.as_ref().map(|name| name.unraw().to_string());
        let declared = declared.unwrap_or_default();
        let key = said.name.unwrap_or_else(|| declared.clone());
        let full = format!("{at}.{key}");
        let mut place = full.clone();
        let (one, is_option) = peeled(&field.ty, &mut place);
        let one = name_of(one).unwrap_or_default();
        let many = place.strip_prefix(&full).unwrap_or_default();

        let of = table.name();
        let by_hand = self
            .taken
            .iter()
            .find(|(within, field, _)| *within == of && *field == declared);
        let found = self.source.declared(&one, Some(table.place))?;
        let words = words_of(found, Way::Read)?;
        let mut inner = None;
        let mut takes = if let Some((_, _, takes)) = by_hand {
            (*takes).to_owned()
        } else if !words.is_empty() && many.is_empty() {
            let words: Vec<String> = words.iter().map(|word| format!("`\"{word}\"`")).collect();
            words.join(" or ")
        } else if let Some(table) = found.filter(Declared::has_keys) {
            let takes = if many.is_empty() {
                format!("the table `{}`", header(&place))
            } else {
                format!("tables, each `{}`", header(&place))
            };
            inner = Some((place, table));
            takes
        } else {
            let takes = match (one.as_str(), many) {
                ("bool", "") => "`true` or `false`",
                ("u32" | "u64", "") => "a whole number",
                ("f64", "") => "a number",
                (text, "") if is_text(text) => "a text",
                (text, "[]") if is_text(text) => "a list of texts",
                _ => return Err(SurfaceError::Unread(format!("what {full} takes"))),
            };
            takes.to_owned()
        };
        if !(is_option || said.is_optional || all_optional) {
            takes.push_str(", required");
        }
        let said = documentation(&field.attrs).ok_or(SurfaceError::Undescribed(full))?;
        Ok((Row { key, takes, said }, inner))
    }
}

/// Whether a value of the type is written as a text.
fn is_text(name: &str) -> bool {
    let known = [
        "String",
        "PathBuf",
        "EvidenceDigest",
        "IssueLabel",
        "PipelineName",
        "VariableName",
    ];
    known.contains(&name)
}

/// The line that begins the table at `at`.
fn header(at: &str) -> String {
    at.strip_suffix("[]")
        .map_or_else(|| format!("[{at}]"), |list| format!("[[{list}]]"))
}

/// What the documentation of a declaration says, on one line; `None` when it has none.
fn documentation(attrs: &[Attribute]) -> Option<String> {
    let mut said = Vec::new();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("doc")) {
        if let Meta::NameValue(pair) = &attr.meta
            && let Expr::Lit(value) = &pair.value
            && let Lit::Str(line) = &value.lit
        {
            said.push(line.value().trim().to_owned());
        }
    }
    let said = said.join(" ").trim().to_owned();
    (!said.is_empty()).then_some(said)
}

impl Section {
    fn rendered(&self) -> String {
        let places: Vec<String> = self.places.iter().map(|at| format!("`{at}`")).collect();
        let mut text = format!(
            "\n## {}\n\n{}\n\n| Key | Takes | What it says |\n|---|---|---|\n",
            places.join(", "),
            self.said
        );
        for Row { key, takes, said } in &self.rows {
            let said = said.replace('|', "\\|");
            text.push_str(&format!("| `{key}` | {takes} | {said} |\n"));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: Within = Within {
        at: "run",
        named: "Table",
    };

    #[test]
    fn a_table_read_at_two_places_is_told_once_with_both_and_every_key_with_what_it_takes() {
        let text = r#"
            /// How it works.
            #[derive(Deserialize)] struct Table {
                /// How long it may take,
                /// like `1h`.
                time: Option<String>,
                /// Where it works.
                #[serde(default)] mode: Mode,
                /// What makes it ready.
                #[serde(default)] prepare: Vec<Command>,
                /// What judges it.
                checks: Vec<Command>,
                /// What it is called | known as.
                #[serde(default)] names: Vec<String>,
                /// The steps.
                pipeline: Option<toml::Value>,
            }
            #[derive(Deserialize)] #[serde(rename_all = "snake_case")] enum Mode { Pool, Alone }
            /// A command.
            #[derive(Deserialize)] struct Command {
                /// What is run.
                #[serde(rename = "use")] command: String,
            }
        "#;
        let taken = [("Table", "pipeline", "a name")];
        let page = page(&Source::of(text), &[RUN], &taken).unwrap();
        assert_eq!(
            page.strip_prefix(INTRODUCTION).unwrap(),
            "
## `[run]`

How it works.

| Key | Takes | What it says |
|---|---|---|
| `time` | a text | How long it may take, like `1h`. |
| `mode` | `\"pool\"` or `\"alone\"` | Where it works. |
| `prepare` | tables, each `[[run.prepare]]` | What makes it ready. |
| `checks` | tables, each `[[run.checks]]`, required | What judges it. |
| `names` | a list of texts | What it is called \\| known as. |
| `pipeline` | a name | The steps. |

## `[[run.prepare]]`, `[[run.checks]]`

A command.

| Key | Takes | What it says |
|---|---|---|
| `use` | a text, required | What is run. |
"
        );
    }

    #[test]
    fn a_key_that_nobody_described_or_whose_type_says_nothing_is_refused() {
        let refused = |field: &str| {
            let text = format!("/// It works.\n#[derive(Deserialize)] struct Table {{ {field} }}");
            page(&Source::of(&text), &[RUN], &[]).unwrap_err()
        };
        let undescribed = refused("time: Option<String>");
        assert!(matches!(undescribed, SurfaceError::Undescribed(key) if key == "run.time"));
        let unread = refused("/// The steps.\n pipeline: Option<toml::Value>");
        assert!(matches!(unread, SurfaceError::Unread(_)));
    }
}
