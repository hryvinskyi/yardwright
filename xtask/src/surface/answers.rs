//! The keys of what the API answers.
//!
//! An answer is a type that a route declares, or one of another crate that a handler gives back in
//! `Json`.

use std::collections::BTreeSet;

use syn::ext::IdentExt as _;
use syn::visit::{self, Visit};
use syn::{Field, Fields, Item, ItemEnum, Macro, ReturnType, Type, TypePath};

use super::SurfaceError;
use super::keys::{last_argument, peeled, words_of};
use super::said::{Said, Way};
use super::source::{Declared, Kind, Place, Source, name_of};

/// A line for each key of the types that the modules `within` write as JSON or give back in `Json`, and of
/// those they hold. Such a type is called by its module and its name.
///
/// # Errors
/// [`SurfaceError`] when a type is not found or is written in a way that is not read here, or a module
/// writes JSON that no type describes.
pub fn answers(source: &Source, within: &[&[&str]]) -> Result<BTreeSet<String>, SurfaceError> {
    let mut told = Told {
        source,
        lines: BTreeSet::new(),
        read: BTreeSet::new(),
        unread: Vec::new(),
    };
    for module in within {
        let mut loose = Loose(false);
        for item in source.items_within(module) {
            loose.visit_item(item);
        }
        if loose.0 {
            let module = module.join("::");
            return Err(SurfaceError::Unread(format!("a json! answer of {module}")));
        }
        for found in source.types_within(module) {
            told.table_of(found)?;
        }
        for (place, item) in source.placed_within(module) {
            if let Item::Fn(handler) = item
                && let ReturnType::Type(_, given) = &handler.sig.output
            {
                let mut answered = Answered::default();
                answered.visit_type(given);
                told.answered(&answered, place)?;
            }
        }
    }
    while let Some(next) = told.unread.pop() {
        if told.read.insert((next.place, next.name())) {
            told.table(next)?;
        }
    }
    Ok(told.lines)
}

/// Whether JSON is written out by hand.
struct Loose(bool);

impl<'ast> Visit<'ast> for Loose {
    fn visit_macro(&mut self, found: &'ast Macro) {
        let name = found.path.segments.last();
        self.0 |= name.is_some_and(|name| name.ident == "json");
        visit::visit_macro(self, found);
    }
}

/// The types that a handler gives back in `Json`.
#[derive(Default)]
struct Answered {
    /// The names of the types themselves.
    whole: Vec<String>,
    /// The names of the types they are written with.
    within: Vec<String>,
    is_json: bool,
}

impl Answered {
    /// The names of the types that `ty`, a part of an answer, is written with.
    fn within(ty: &Type) -> Vec<String> {
        let mut answered = Self {
            is_json: true,
            ..Self::default()
        };
        answered.visit_type(ty);
        answered.within
    }
}

impl<'ast> Visit<'ast> for Answered {
    fn visit_type_path(&mut self, path: &'ast TypePath) {
        let ty = Type::Path(path.clone());
        let name = name_of(&ty).unwrap_or_default();
        if self.is_json {
            self.within.push(name);
            visit::visit_type_path(self, path);
        } else if name == "Json" {
            let (whole, _) =
                last_argument(&ty).map_or((&ty, false), |ty| peeled(ty, &mut String::new()));
            self.whole.extend(name_of(whole));
            self.is_json = true;
            visit::visit_type_path(self, path);
            self.is_json = false;
        } else {
            visit::visit_type_path(self, path);
        }
    }
}

struct Told<'a> {
    source: &'a Source,
    lines: BTreeSet<String>,
    read: BTreeSet<(Place, String)>,
    unread: Vec<Declared<'a>>,
}

impl<'a> Told<'a> {
    /// Reads what a handler in the file `place` gives back.
    fn answered(&mut self, answered: &Answered, place: Place) -> Result<(), SurfaceError> {
        for name in &answered.whole {
            let missing = || SurfaceError::Missing(format!("type {name}"));
            self.source
                .declared(name, Some(place))?
                .ok_or_else(missing)?;
        }
        self.written_with(&answered.within, place)
    }

    /// Reads the types that the file `place` calls by these `names`, those that a generic type is given
    /// to hold among them: its own declaration does not name them.
    fn written_with(&mut self, names: &[String], place: Place) -> Result<(), SurfaceError> {
        for name in names {
            if let Some(found) = self.source.declared(name, Some(place))? {
                self.table_of(found)?;
            }
        }
        Ok(())
    }

    fn table(&mut self, of: Declared<'a>) -> Result<(), SurfaceError> {
        let at = self.name(of);
        match of.kind {
            Kind::Struct(table) => {
                if Said::by(&table.attrs)?.all_names.is_some() {
                    return Err(SurfaceError::Unread(format!("struct {at}")));
                }
                for field in &table.fields {
                    self.key(&at, field, of.place)?;
                }
                Ok(())
            }
            Kind::Enum(table) => self.variants(&at, table, of.place),
        }
    }

    /// The keys of each variant. Where a key tells the variants apart, the word it has for one stands in
    /// brackets.
    fn variants(&mut self, at: &str, table: &ItemEnum, place: Place) -> Result<(), SurfaceError> {
        let of_all = Said::by(&table.attrs)?;
        for variant in &table.variants {
            let name = of_all.variant(&variant.ident.to_string(), &Said::by(&variant.attrs)?)?;
            let within = if let Some(tag) = &of_all.tag {
                self.lines.insert(format!("{at}.{tag} = {name}"));
                format!("{at}({name})")
            } else if of_all.is_untagged {
                at.to_owned()
            } else {
                format!("{at}.{name}")
            };
            let within = match &of_all.content {
                Some(content) if !matches!(variant.fields, Fields::Unit) => {
                    format!("{within}.{content}")
                }
                Some(_) | None => within,
            };
            match &variant.fields {
                Fields::Unit => {
                    self.lines.insert(within);
                }
                Fields::Named(fields) => {
                    for field in &fields.named {
                        self.key(&within, field, place)?;
                    }
                }
                Fields::Unnamed(fields) => {
                    for field in &fields.unnamed {
                        let mut key = within.clone();
                        let (held, _) = peeled(&field.ty, &mut key);
                        let holds = self.held(held, place)?;
                        self.lines.insert(format!("{key}{holds}"));
                    }
                }
            }
        }
        Ok(())
    }

    fn key(&mut self, at: &str, field: &Field, place: Place) -> Result<(), SurfaceError> {
        let said = Said::by(&field.attrs)?;
        let declared = field.ident.as_ref().map(|name| name.unraw().to_string());
        let Some(name) = said.name.or(declared) else {
            return Ok(());
        };
        let mut key = if said.is_flat {
            at.to_owned()
        } else {
            format!("{at}.{name}")
        };
        let (held, is_option) = peeled(&field.ty, &mut key);
        let holds = self.held(held, place)?;
        let line = if said.is_flat {
            let named = name_of(held).unwrap_or_default();
            let of = holds.strip_prefix(": ").unwrap_or(&named);
            format!("{key} has the keys of {of}")
        } else {
            let absence = match (said.is_left_out, is_option) {
                (true, _) => " (may be absent)",
                (false, true) => " (may be null)",
                (false, false) => "",
            };
            format!("{key}{holds}{absence}")
        };
        self.lines.insert(line);
        Ok(())
    }

    /// What a key says of the type it holds: the words such a value is, or the name of a table, whose keys
    /// are read too.
    fn held(&mut self, held: &Type, from: Place) -> Result<String, SurfaceError> {
        self.written_with(&Answered::within(held), from)?;
        let name = name_of(held).unwrap_or_default();
        let Some(found) = self.source.declared(&name, Some(from))? else {
            return Ok(String::new());
        };
        let words = words_of(Some(found), Way::Written)?;
        if !words.is_empty() {
            return Ok(format!(" = {}", words.join(" | ")));
        }
        Ok(if self.table_of(found)? {
            format!(": {}", self.name(found))
        } else {
            String::new()
        })
    }

    /// Whether a value of the type is a table, whose keys are then read too.
    fn table_of(&mut self, of: Declared<'a>) -> Result<bool, SurfaceError> {
        let is_table = of.has_keys()
            && Way::Written.is_derived(of.attrs())
            && Said::by(of.attrs())?.written_as.is_none();
        if is_table {
            self.unread.push(of);
        }
        Ok(is_table)
    }

    fn name(&self, of: Declared<'_>) -> String {
        let module = self.source.module(of.place).last();
        format!(
            "{}::{}",
            module.map(String::as_str).unwrap_or_default(),
            of.name()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTES: &str = "crates/server/src/routes/slots.rs";
    const WITHIN: &[&[&str]] = &[&["server", "routes"]];

    #[test]
    fn an_answer_has_the_keys_of_its_type_and_names_the_tables_it_holds() {
        let source = Source::of_files(&[
            (
                ROUTES,
                r#"
                use yw_domain::hold::{Hold, Mode};
                #[derive(Serialize)] struct Taken<'a> {
                    #[serde(rename = "ref")] reference: &'a str,
                    held: Vec<&'a Hold>,
                    mode: Option<Mode>,
                    #[serde(skip_serializing_if = "Option::is_none")] note: Option<String>,
                    #[serde(flatten)] work: Work,
                }
                #[derive(Serialize)] #[serde(tag = "kind", rename_all = "snake_case")]
                enum Work { GivenUp, Start { item: u64 }, Stop(Hold) }
                #[derive(Serialize)] #[serde(tag = "kind", content = "payload")]
                enum Event { Held(Hold) }
                #[derive(Deserialize)] struct Body { never: u8 }
                "#,
            ),
            (
                "crates/domain/src/hold.rs",
                r#"
                #[derive(Serialize)] struct Hold { id: HoldId }
                #[derive(Serialize)] struct HoldId(u64);
                #[derive(Serialize)] #[serde(rename_all = "snake_case")] enum Mode { InPool, Own }
                #[derive(Serialize)] struct NotAnswered { never: u8 }
                "#,
            ),
        ]);
        let found: Vec<String> = answers(&source, WITHIN).unwrap().into_iter().collect();
        assert_eq!(
            found,
            [
                "hold::Hold.id",
                "slots::Event(Held).payload: hold::Hold",
                "slots::Event.kind = Held",
                "slots::Taken has the keys of slots::Work",
                "slots::Taken.held[]: hold::Hold",
                "slots::Taken.mode = in_pool | own (may be null)",
                "slots::Taken.note (may be absent)",
                "slots::Taken.ref",
                "slots::Work(given_up)",
                "slots::Work(start).item",
                "slots::Work(stop): hold::Hold",
                "slots::Work.kind = given_up",
                "slots::Work.kind = start",
                "slots::Work.kind = stop",
            ]
        );
    }

    #[test]
    fn an_answer_that_a_handler_gives_back_is_read_where_the_handler_imports_it_from() {
        let source = Source::of_files(&[
            (
                ROUTES,
                "use yw_code_model::publication::{Board, Page, Target};
                fn list() -> Result<(StatusCode, Json<Page<Target>>), ApiError> {}
                fn board() -> Json<Board> {}
                fn take(body: Json<Never>) -> StatusCode {}",
            ),
            (
                "crates/code-model/src/publication/target.rs",
                r#"#[derive(Serialize)] struct Target { branch: String }
                #[derive(Serialize)] #[serde(bound(deserialize = "T: Deserialize<'de>"))]
                struct Page<T> { rows: Vec<T>, more: bool }
                #[derive(Serialize)] #[serde(bound = "")] struct Board { own: Option<Page<Slot>> }
                #[derive(Serialize)] struct Slot { name: String }"#,
            ),
            (
                "crates/code-model/src/facts/reference.rs",
                "#[derive(Serialize)] struct Target { never: u8 }",
            ),
        ]);
        let found: Vec<String> = answers(&source, WITHIN).unwrap().into_iter().collect();
        assert_eq!(
            found,
            [
                "target::Board.own: target::Page (may be null)",
                "target::Page.more",
                "target::Page.rows[]",
                "target::Slot.name",
                "target::Target.branch",
            ]
        );

        let nowhere = "use yw_code_model::Lost; fn find() -> Json<Lost> {}";
        let refused = answers(&Source::of_files(&[(ROUTES, nowhere)]), WITHIN);
        assert!(matches!(refused, Err(SurfaceError::Missing(_))));
    }

    #[test]
    fn an_answer_that_no_type_describes_is_refused_rather_than_left_out() {
        let text = r#"fn health() -> Response { reply(OK, &serde_json::json!({ "ok": true })) }"#;
        let refused = answers(&Source::of_files(&[(ROUTES, text)]), WITHIN);
        assert!(matches!(refused, Err(SurfaceError::Unread(_))));
    }
}
