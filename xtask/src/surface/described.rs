//! A page that tells what each key of a file says, made of the documentation of the types that the file is
//! read into.

use syn::ext::IdentExt as _;
use syn::{Attribute, Expr, Field, Fields, Lit, Meta};

use super::SurfaceError;
use super::keys::{peeled, words_of};
use super::said::{Said, Way};
use super::source::{Declared, Kind, Source, name_of};

/// A page that tells what the keys of a file say.
pub struct Page {
    /// The page, relative to the repository's root.
    pub file: &'static str,
    /// What the file with the keys is called.
    pub of: &'static str,
    /// What stands before the tables.
    pub introduction: &'static str,
    /// The tables of the file that no other one leads to by its type.
    pub tables: &'static [Within],
    /// What the keys take that say it nowhere else.
    pub taken: &'static [Taken],
}

/// A table that the file has at a place, and the type it is read into.
pub struct Within {
    /// Where it is, as the way to its keys.
    pub at: &'static str,
    /// The name of the type.
    pub named: &'static str,
}

/// What a key takes whose type does not say it, by the type that declares the key and its name.
pub type Taken = (&'static str, &'static str, &'static str);

impl Page {
    /// The page of its tables and of those within them, as `source` declares them.
    ///
    /// # Errors
    /// [`SurfaceError`] when a key or a table is not described, or declared in a way that is not read here.
    pub fn rendered(&self, source: &Source) -> Result<String, SurfaceError> {
        let mut describing = Describing {
            source,
            taken: self.taken,
            sections: Vec::new(),
        };
        for table in self.tables {
            let missing = || SurfaceError::Missing(format!("type {}", table.named));
            let found = source.declared(table.named, None)?.ok_or_else(missing)?;
            describing.table(table.at, found)?;
        }
        let mut page = self.introduction.to_owned();
        for section in &describing.sections {
            page.push_str(&section.rendered());
        }
        Ok(page)
    }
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
        let full = if at.is_empty() {
            key.clone()
        } else {
            format!("{at}.{key}")
        };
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
        "ExecutorName",
        "ExtensionId",
        "IssueLabel",
        "PipelineName",
        "VariableName",
    ];
    known.contains(&name)
}

/// The line that begins the table at `at`; none for the keys above all tables.
fn header(at: &str) -> String {
    let way = at.replace("[]", "");
    if at.is_empty() {
        String::new()
    } else if at.ends_with("[]") {
        format!("[[{way}]]")
    } else {
        format!("[{way}]")
    }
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
        let place = |at: &String| match at.as_str() {
            "" => "Above all tables".to_owned(),
            at => format!("`{at}`"),
        };
        let places: Vec<String> = self.places.iter().map(place).collect();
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

    fn page(text: &str) -> Result<String, SurfaceError> {
        let page = Page {
            file: "keys.md",
            of: "run.toml",
            introduction: "The keys.\n",
            tables: &[Within {
                at: "run",
                named: "Table",
            }],
            taken: &[("Table", "pipeline", "a name")],
        };
        page.rendered(&Source::of(text))
    }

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
                /// Who works.
                #[serde(default)] agents: Vec<Agent>,
            }
            #[derive(Deserialize)] #[serde(rename_all = "snake_case")] enum Mode { Pool, Alone }
            /// A command.
            #[derive(Deserialize)] struct Command {
                /// What is run.
                #[serde(rename = "use")] command: String,
            }
            /// An agent.
            #[derive(Deserialize)] struct Agent {
                /// What it asks first.
                asks: Option<Command>,
            }
        "#;
        assert_eq!(
            page(text).unwrap(),
            "The keys.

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
| `agents` | tables, each `[[run.agents]]` | Who works. |

## `[[run.prepare]]`, `[[run.checks]]`, `[run.agents.asks]`

A command.

| Key | Takes | What it says |
|---|---|---|
| `use` | a text, required | What is run. |

## `[[run.agents]]`

An agent.

| Key | Takes | What it says |
|---|---|---|
| `asks` | the table `[run.agents.asks]` | What it asks first. |
"
        );
    }

    #[test]
    fn the_keys_above_all_tables_are_told_without_a_name_before_them() {
        let text = "
            /// A file.
            #[derive(Deserialize)] struct File {
                /// What it is about.
                title: String,
                /// What it holds.
                parts: Vec<Part>,
            }
            /// A part.
            #[derive(Deserialize)] struct Part {
                /// What it is called.
                name: String,
            }
        ";
        let page = Page {
            file: "keys.md",
            of: "file.toml",
            introduction: "",
            tables: &[Within {
                at: "",
                named: "File",
            }],
            taken: &[],
        };
        assert_eq!(
            page.rendered(&Source::of(text)).unwrap(),
            "
## Above all tables

A file.

| Key | Takes | What it says |
|---|---|---|
| `title` | a text, required | What it is about. |
| `parts` | tables, each `[[parts]]`, required | What it holds. |

## `[[parts]]`

A part.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What it is called. |
"
        );
    }

    #[test]
    fn a_key_that_nobody_described_or_whose_type_says_nothing_is_refused() {
        let refused = |field: &str| {
            let text = format!("/// It works.\n#[derive(Deserialize)] struct Table {{ {field} }}");
            page(&text).unwrap_err()
        };
        let undescribed = refused("time: Option<String>");
        assert!(matches!(undescribed, SurfaceError::Undescribed(key) if key == "run.time"));
        let unread = refused("/// The steps.\n steps: Option<toml::Value>");
        assert!(matches!(unread, SurfaceError::Unread(_)));
    }
}
