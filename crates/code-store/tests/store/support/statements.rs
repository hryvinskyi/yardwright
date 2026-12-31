//! A language of one statement on each line, which says outright what the facts of a file are.
//!
//! ```text
//! module shop                  the file is the module `shop`, whatever its path
//! child src::a if unix         another file holds the module `src::a`, under a condition
//! fn send if unix              a function, under a condition
//! type Store : Base            a type that stands under another one
//! trait Sender
//! full send                    a function that states something in each of its fields
//! impl Sender for Store        an implementation; `impl Store` has no contract
//!   fn send                    a member of the type, trait or implementation above
//! pub use src::a::send as go   an import; what begins with `src` counts from the root
//! use src::a::*
//! call send                    a call by a bare name, `src::a::send` or `Store.send`
//! back send                    a call by the declaration that stands before the last one
//! ask subtypes Base            a reference whose text is a question of the test
//! let store                    a local variable
//! word hidden                  an identifier that no reference covers
//! no words                     nothing but the words was read, and they are not known here
//! macro, broken                a gap
//! ```

use yw_code_model::digest::Digest;
use yw_code_model::facts::{
    Attribute, Candidate, ChildModule, Condition, Declaration, DeclarationKind, FileFacts,
    FileModule, GrammarVersion, Import, Local, LocalId, ModuleRef, NameGround, NamePath, Parameter,
    Reference, ReferenceRole, Supertype, SupertypeRole, Target, Visibility,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::{Lines, Site, Span};
use yw_code_model::terms::{Origin, Term, TermKind};

/// The facts of a file of statements.
pub fn facts_of(path: &RelativePath, language: &Language, grammar: &str, text: &str) -> FileFacts {
    let lines = Lines::of(text.as_bytes()).unwrap();
    let mut facts = FileFacts {
        language: language.clone(),
        grammar: GrammarVersion(grammar.to_owned()),
        module: FileModule::Tree(module_of(path)),
        children: Vec::new(),
        declarations: Vec::new(),
        imports: Vec::new(),
        references: Vec::new(),
        locals: Vec::new(),
        gaps: Vec::new(),
        words: Vec::new(),
        unread: None,
        lines: lines.starts().clone(),
    };
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let statement = line.trim_end_matches('\n');
        let written = Written {
            lines: &lines,
            start: u32::try_from(start).unwrap(),
            statement,
        };
        state(&mut facts, &written);
        start += line.len();
    }
    facts.check().unwrap();
    facts
}

fn module_of(path: &RelativePath) -> Vec<String> {
    let mut parts: Vec<String> = path.parts().map(str::to_owned).collect();
    let file = parts.pop().unwrap();
    let stem = file.split('.').next().unwrap();
    if stem != "lib" {
        parts.push(stem.to_owned());
    }
    parts
}

struct Written<'a> {
    lines: &'a Lines<'a>,
    start: u32,
    statement: &'a str,
}

impl Written<'_> {
    fn whole(&self) -> Span {
        Span {
            start: self.start,
            end: self.start + u32::try_from(self.statement.len()).unwrap(),
        }
    }

    fn site(&self, piece: &str) -> Site {
        let at = self.statement.rfind(piece).unwrap();
        let start = self.start + u32::try_from(at).unwrap();
        let end = start + u32::try_from(piece.len()).unwrap();
        self.lines.site(Span { start, end }).unwrap()
    }
}

fn state(facts: &mut FileFacts, line: &Written<'_>) {
    let member = line.statement.starts_with("  ");
    let statement = line.statement.trim();
    let (statement, conditions) = match statement.split_once(" if ") {
        Some((statement, condition)) => (statement, vec![Condition::of(condition)]),
        None => (statement, Vec::new()),
    };
    let Some((word, rest)) = statement.split_once(' ') else {
        let reason = match statement {
            "macro" => GapReason::MacroCall,
            "broken" => GapReason::GrammarError,
            _ => return,
        };
        facts.gaps.push(Gap {
            site: Some(line.site(statement)),
            ..Gap::new(reason)
        });
        return;
    };
    match word {
        "module" => facts.module = FileModule::Named(segments(rest)),
        "child" => facts.children.push(ChildModule {
            module: ModuleRef::Tree(segments(rest)),
            conditions,
        }),
        "fn" | "field" | "type" | "trait" | "impl" => {
            declare(facts, line, word, rest, member, conditions);
        }
        "full" => {
            declare(facts, line, "fn", rest, member, conditions);
            let declaration = facts.declarations.last_mut().unwrap();
            declaration.module = segments("tests::inner");
            declaration.generics = vec!["Item".into(), "Key".into()];
            declaration.visibility = Visibility::Private;
            declaration.test = true;
            declaration.replaceable = false;
            declaration.tokens = 7;
            declaration.result = named("Store");
            declaration.parameters = vec![Parameter {
                name: "key".into(),
                term: named("Key"),
            }];
            declaration.attributes = vec![Attribute {
                name: "macros::Built".into(),
                only_fulfils: true,
            }];
        }
        "use" => facts.imports.push(import(line, rest, false, conditions)),
        "pub" => {
            let rest = rest.strip_prefix("use ").unwrap();
            facts.imports.push(import(line, rest, true, conditions));
        }
        "call" => refer(facts, line, ReferenceRole::Call, rest, conditions),
        "back" => {
            refer(facts, line, ReferenceRole::Call, rest, conditions);
            let reference = facts.references.last_mut().unwrap();
            reference.source = Some(LocalId(reference.source.unwrap().0 - 1));
        }
        "ask" => refer(facts, line, ReferenceRole::Value, rest, conditions),
        "let" => facts.locals.push(Local {
            name: rest.to_owned(),
            site: line.site(rest),
            term: named("Store"),
        }),
        "word" => facts.words.push(rest.to_owned()),
        "no" => {
            facts.words.clear();
            facts.unread = Some(Digest::of(rest.as_bytes()));
        }
        _ => {}
    }
}

fn declare(
    facts: &mut FileFacts,
    line: &Written<'_>,
    word: &str,
    rest: &str,
    member: bool,
    conditions: Vec<Condition>,
) {
    let (head, supertypes) = rest.split_once(" : ").unwrap_or((rest, ""));
    let (contract, name) = match head.split_once(" for ") {
        Some((contract, name)) => (Some(bare(contract)), name),
        None => (None, head),
    };
    let container = facts
        .declarations
        .iter()
        .rfind(|above| above.container.is_none())
        .filter(|_| member)
        .map(|above| above.id);
    if let Some(container) = container {
        let above = &mut facts.declarations[usize::try_from(container.0).unwrap()];
        above.extent.end = line.whole().end;
    }
    let kind = match (word, member) {
        ("fn", false) => DeclarationKind::Function,
        ("fn", true) => DeclarationKind::Method,
        ("field", _) => DeclarationKind::Field,
        ("trait", _) => DeclarationKind::Trait,
        ("impl", _) => DeclarationKind::Implementation,
        _ => DeclarationKind::Type,
    };
    facts.declarations.push(Declaration {
        id: LocalId(u32::try_from(facts.declarations.len()).unwrap()),
        container,
        module: Vec::new(),
        name: name.to_owned(),
        generics: Vec::new(),
        kind,
        visibility: Visibility::Public,
        test: false,
        replaceable: true,
        rebound: false,
        on_type: false,
        conditions,
        site: line.site(name),
        extent: line.whole(),
        signature: Digest::of(rest.as_bytes()),
        body: Digest::of(b""),
        tokens: 0,
        result: Term::unknown(GapReason::UnresolvedName, None),
        parameters: Vec::new(),
        supertypes: supertypes
            .split(", ")
            .filter(|supertype| !supertype.is_empty())
            .map(|supertype| Supertype {
                role: SupertypeRole::Extends,
                path: bare(supertype),
                site: line.site(supertype),
            })
            .collect(),
        target: (word == "impl").then(|| bare(name)),
        contract,
        attributes: Vec::new(),
    });
}

fn import(line: &Written<'_>, rest: &str, exported: bool, conditions: Vec<Condition>) -> Import {
    let (from, alias) = match rest.split_once(" as ") {
        Some((from, alias)) => (from, Some(alias)),
        None => (rest, None),
    };
    let everything = from.ends_with("::*");
    let path = qualified(from.trim_end_matches("::*"), NameGround::Import);
    let own = alias.unwrap_or(path.name()).to_owned();
    Import {
        name: (!everything).then_some(own),
        exported,
        path,
        everything,
        conditions,
        site: line.site(rest),
    }
}

fn refer(
    facts: &mut FileFacts,
    line: &Written<'_>,
    role: ReferenceRole,
    rest: &str,
    conditions: Vec<Condition>,
) {
    let (name, target) = if role == ReferenceRole::Value {
        let asked = rest.split(' ').next_back().unwrap();
        (asked, Target::Path(bare(rest)))
    } else if let Some((receiver, name)) = rest.split_once('.') {
        let receiver = named(receiver);
        let name = name.to_owned();
        (
            rest.split_once('.').unwrap().1,
            Target::Member { receiver, name },
        )
    } else if let Some((_, name)) = rest.rsplit_once("::") {
        (name, Target::Path(qualified(rest, NameGround::Import)))
    } else {
        (rest, Target::Path(bare(rest)))
    };
    let source = facts.declarations.last().map(|above| above.id);
    if let Some(above) = facts.declarations.last_mut() {
        above.extent.end = line.whole().end;
    }
    facts.references.push(Reference {
        id: LocalId(u32::try_from(facts.references.len()).unwrap()),
        source,
        name: name.to_owned(),
        role,
        target,
        conditions,
        site: line.site(name),
    });
}

fn segments(text: &str) -> Vec<String> {
    text.split("::").map(str::to_owned).collect()
}

/// A name that the file says nothing more of.
fn bare(name: &str) -> NamePath {
    NamePath {
        candidates: Vec::new(),
        written: name.to_owned(),
    }
}

fn qualified(text: &str, ground: NameGround) -> NamePath {
    let mut module = segments(text);
    let name = module.pop().unwrap();
    let module = if module.first().is_some_and(|first| first == "src") {
        ModuleRef::Tree(module)
    } else {
        ModuleRef::Absolute(module)
    };
    NamePath {
        candidates: vec![Candidate {
            module,
            name,
            ground,
            rank: 0,
            conditions: Vec::new(),
        }],
        written: text.to_owned(),
    }
}

fn named(name: &str) -> Term {
    Term {
        kind: TermKind::Named {
            path: bare(name),
            arguments: Vec::new(),
        },
        at: None,
        origin: Origin::Declared,
    }
}
