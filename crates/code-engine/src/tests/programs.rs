//! Small programs written in a few words, and answers told in as few.
//!
//! Each line declares one thing. `fn send { ready mail::post }` is a function that calls two others:
//! one of its own file and one of `src/mail`. `trait Transport`, `type Client : Transport` and
//! `block Client : Transport` hold the lines up to `end`; `type Client < Base` takes over the members
//! of another one. `test` before any of them says that it is there for tests.
//!
//! `pass push = queue::push` passes a name on, `pass * = queue` everything of a module, and `child queue`
//! says that the module `queue` below this one is held by another file. ` if unix` behind either puts
//! it under a condition.
//!
//! What a body holds, and what `top` puts outside every declaration:
//!
//! | Word | Meaning |
//! |---|---|
//! | `post` | a call |
//! | `mail::post` | a call of an imported name |
//! | `Client.send` | a call of a member |
//! | `~mail::post` | a call of what is there under a condition only |
//! | `@far::post` | a call of what a package `far` has |
//! | `&post` | the name as a value |
//! | `:Client` | the name as a type |
//! | `.send` | a call of a member of something unknown |
//! | `!send` | the name where no reference covers it |
//! | `9` | nothing but one token more |

use std::cell::Cell;
use std::collections::BTreeMap;

use yw_code_model::answer::{
    Address, Answer, Exploration, Impact, Link, Node, NodeKey, RelatedTest, ViewSide,
};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::Confidence;
use yw_code_model::facts::{
    Condition, Declaration, DeclarationKind, ModuleRef, NameGround, NamePath, ReferenceRole,
    SupertypeRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, MemoryGraph, leads_to};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::GraphReader;
use yw_code_model::terms::{Term, TermKind};

use super::support::{
    Ends, Graph, Repository, absolute, declared, imported, member, named, parts, path,
    stands_under, tree, under,
};
use crate::{EngineError, Likely, Limits, Question};

/// Limits that no small program reaches.
pub fn wide() -> Limits {
    Limits::new(8, 200, 10_000_000).unwrap()
}

pub fn limits(depth: u32, nodes: usize) -> Limits {
    Limits::new(depth, nodes, 10_000_000).unwrap()
}

/// How often a budget is asked before an answer has begun.
pub fn begins<T>(ask: impl Fn(&Ends) -> Answer<T>) -> u32 {
    let has_begun = |time: &u32| {
        let answer = ask(&Ends(Cell::new(*time)));
        answer.stopped() != Some(StopReason::Time) || answer.more.is_some()
    };
    (0..10_000).find(has_begun).unwrap()
}

/// The same graph with something more known of it.
pub fn with_reader(mut graph: Graph, more: impl FnOnce(MemoryGraph) -> MemoryGraph) -> Graph {
    graph.reader = more(graph.reader);
    graph
}

/// `path:line:column` of a piece of a file's text.
pub fn place(graph: &Graph, at: &str, piece: &str) -> String {
    let row = graph.reader.file(&path(at)).unwrap().unwrap();
    let place = row.lines.place(graph.offset(at, piece, piece)).unwrap();
    format!("{at}:{}:{}", place.line, place.column)
}

/// The program of these files, each with its path below `src` and without its extension.
pub fn program(files: &[(&str, &str)]) -> Graph {
    repository(files).graph()
}

pub fn repository(files: &[(&str, &str)]) -> Repository {
    files
        .iter()
        .fold(Repository::default(), |all, (name, lines)| {
            let written = Written::of(lines);
            let module = format!("src::{}", name.replace('/', "::"));
            let text = written.text.clone();
            all.file(&format!("src/{name}.rs"), &module, &text, |file| {
                for one in &written.declarations {
                    one.declare(file, &module);
                }
                for word in &written.words {
                    word.state(file, &module);
                }
                for passed in &written.passes {
                    passed.state(file);
                }
                for (child, conditions) in &written.children {
                    file.child(tree(&format!("{module}::{child}")), conditions.clone());
                }
            })
        })
}

/// A file with a text in which every word can be found.
#[derive(Default)]
struct Written {
    text: String,
    declarations: Vec<Declared>,
    words: Vec<Word>,
    passes: Vec<Passed>,
    children: Vec<(String, Vec<Condition>)>,
}

/// A name that a file passes on; none for everything of a module.
struct Passed {
    name: Option<String>,
    from: String,
    conditions: Vec<Condition>,
    piece: String,
}

struct Declared {
    kind: DeclarationKind,
    name: String,
    marked: String,
    piece: String,
    header: String,
    body: Vec<String>,
    above: Option<String>,
    base: Option<String>,
    test: bool,
}

struct Word {
    word: String,
    marked: String,
    piece: String,
}

impl Written {
    fn of(lines: &str) -> Self {
        let mut written = Self::default();
        let mut open: Vec<(usize, usize)> = Vec::new();
        for (number, line) in lines
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .enumerate()
        {
            if line == "end" {
                let (declaration, start) = open.pop().unwrap();
                written.text.push_str("end\n");
                let piece = written.text.split_at(start).1.to_owned();
                written.declarations[declaration].piece = piece;
                continue;
            }
            if written.reads_module(number, line) {
                continue;
            }
            let (test, line) = match line.strip_prefix("test ") {
                Some(rest) => (true, rest),
                None => (false, line),
            };
            let start = written.text.len();
            let (header, body) = match line.split_once('{') {
                Some((header, body)) => (header, body.trim_end_matches('}')),
                None => (line, ""),
            };
            let (word, header) = header.split_once(' ').unwrap();
            if word == "top" {
                written.write_words(number, header);
                written.text.push('\n');
                continue;
            }
            let (name, above) = match header.split_once(" : ") {
                Some((name, above)) => (name, Some(above.trim().to_owned())),
                None => (header, None),
            };
            let (name, base) = match name.split_once(" < ") {
                Some((name, base)) => (name, Some(base.trim().to_owned())),
                None => (name, None),
            };
            let (name, parameters) = match name.split_once('(') {
                Some((name, parameters)) => (name, parameters),
                None => (name, ""),
            };
            let name = name.trim();
            let marked = format!("L{number}");
            written.text.push_str(&format!("{word} {marked}; "));
            let body = written.write_words(number, body);
            let end = written.text.len();
            written.text.push('\n');
            let (kind, holds) = match word {
                "fn" if open.is_empty() => (DeclarationKind::Function, false),
                "fn" => (DeclarationKind::Method, false),
                "field" => (DeclarationKind::Field, false),
                "type" => (DeclarationKind::Type, true),
                "trait" => (DeclarationKind::Trait, true),
                "block" => (DeclarationKind::Implementation, true),
                other => panic!("no word {other}"),
            };
            if holds {
                open.push((written.declarations.len(), start));
            }
            written.declarations.push(Declared {
                kind,
                name: name.to_owned(),
                marked,
                piece: written.text[start..end].to_owned(),
                header: format!("{word} {parameters} {above:?} {base:?} {test}"),
                body,
                above,
                base,
                test,
            });
        }
        assert!(open.is_empty());
        written
    }

    /// Reads a line that is about modules and declares nothing.
    fn reads_module(&mut self, number: usize, line: &str) -> bool {
        let (line, conditions) = match line.split_once(" if ") {
            Some((line, condition)) => (line, under(&[condition])),
            None => (line, Vec::new()),
        };
        if let Some(child) = line.strip_prefix("child ") {
            self.children.push((child.to_owned(), conditions));
            return true;
        }
        let Some((name, from)) = line
            .strip_prefix("pass ")
            .and_then(|line| line.split_once(" = "))
        else {
            return false;
        };
        let piece = format!("p{number}; ");
        self.text.push_str(&piece);
        self.passes.push(Passed {
            name: Some(name.to_owned()).filter(|name| name != "*"),
            from: from.to_owned(),
            conditions,
            piece,
        });
        true
    }

    fn write_words(&mut self, line: usize, body: &str) -> Vec<String> {
        let words: Vec<String> = body.split_whitespace().map(str::to_owned).collect();
        for (place, word) in words.iter().enumerate() {
            if word.chars().all(|letter| letter.is_ascii_digit()) {
                continue;
            }
            let marked = format!("w{line}_{place}");
            let piece = format!("{marked}; ");
            self.text.push_str(&piece);
            self.words.push(Word {
                word: word.clone(),
                marked,
                piece,
            });
        }
        words
    }
}

fn digest(text: &str) -> Digest {
    Digest::of(text.as_bytes())
}

/// The path of a name of this file, or of the module that stands before it.
fn path_to(name: &str, own: &str, ground: NameGround) -> NamePath {
    match name.rsplit_once("::") {
        Some((module, name)) => leads_to(tree(&format!("src::{module}")), name, ground),
        None => leads_to(ModuleRef::Tree(parts(own)), name, NameGround::SameFile),
    }
}

impl Declared {
    fn declare(&self, file: &mut FactsBuilder, own: &str) {
        let declaration: &mut Declaration = file.declare(self.kind, &self.piece, &self.marked);
        declaration.name.clone_from(&self.name);
        declaration.signature = digest(&self.header);
        declaration.body = digest(&self.body.join(" "));
        declaration.tokens = u32::try_from(self.body.len()).unwrap();
        declaration.test = self.test;
        declaration.result = declared(TermKind::Null);
        if let Some(base) = &self.base {
            let base = path_to(base, own, NameGround::Import);
            stands_under(declaration, SupertypeRole::Extends, base);
        }
        let above = self
            .above
            .as_ref()
            .map(|above| path_to(above, own, NameGround::Import));
        if self.kind == DeclarationKind::Implementation {
            declaration.target = Some(path_to(&self.name, own, NameGround::Import));
            // The module of the type has no part in the name of the block.
            let name = self.name.rsplit("::").next().unwrap();
            name.clone_into(&mut declaration.name);
            declaration.contract = above;
        } else if let Some(above) = above {
            stands_under(declaration, SupertypeRole::Implements, above);
        }
    }
}

impl Passed {
    fn state(&self, file: &mut FactsBuilder) {
        let path = match &self.name {
            Some(_) => path_to(&self.from, "", NameGround::Import),
            None => imported(tree(&format!("src::{}", self.from)), "*"),
        };
        let import = file.import(&self.piece, self.name.as_deref(), path);
        import.exported = true;
        import.everything = self.name.is_none();
        import.conditions.clone_from(&self.conditions);
    }
}

impl Word {
    fn state(&self, file: &mut FactsBuilder, own: &str) {
        let word = self.word.as_str();
        if let Some(hidden) = word.strip_prefix('!') {
            file.word(hidden);
            return;
        }
        let (role, word) = match word.strip_prefix('&') {
            Some(word) => (ReferenceRole::Value, word),
            None => match word.strip_prefix(':') {
                Some(word) => (ReferenceRole::Type, word),
                None => (ReferenceRole::Call, word),
            },
        };
        let (conditions, word) = match word.strip_prefix('~') {
            Some(word) => (under(&["unix"]), word),
            None => (Vec::new(), word),
        };
        let ground = NameGround::Import;
        if let Some(far) = word.strip_prefix('@') {
            let (package, name) = far.split_once("::").unwrap();
            let target = Target::Path(leads_to(absolute(package), name, ground));
            file.refer(role, &self.piece, &self.marked, target).name = name.to_owned();
            return;
        }
        let (name, target) = match word.rsplit_once('.') {
            Some(("", name)) => {
                let unknown = Term::unknown(GapReason::UnknownReceiver, None);
                (name, member(unknown, name))
            }
            Some((of, name)) => (name, member(named(path_to(of, own, ground)), name)),
            None => {
                let mut path = path_to(word, own, ground);
                for candidate in &mut path.candidates {
                    candidate.conditions.clone_from(&conditions);
                }
                (word.rsplit("::").next().unwrap(), Target::Path(path))
            }
        };
        file.refer(role, &self.piece, &self.marked, target).name = name.to_owned();
    }
}

/// An answer to a question over a program.
pub fn explored(
    graph: &Graph,
    question: &str,
    limits: Limits,
) -> Result<Answer<Exploration>, EngineError> {
    let question = Question::parse(question)?;
    graph
        .engine()
        .explore(&question, Likely::Own, &limits, None)
}

/// `path#qualified` of the nodes, by their keys.
pub fn names(nodes: &[Node]) -> BTreeMap<NodeKey, String> {
    nodes
        .iter()
        .map(|node| {
            let address = &node.address;
            let path = address.path.as_str();
            let module = path.strip_prefix("src/").unwrap_or(path);
            let module = module.strip_suffix(".rs").unwrap_or(module);
            (node.key.clone(), format!("{module}#{}", address.qualified))
        })
        .collect()
}

/// `distance from relation to`.
pub fn link(names: &BTreeMap<NodeKey, String>, link: &Link) -> String {
    let relation = link.relation().words();
    let relation = if link.confidence() == Confidence::Possible && !relation.starts_with("may") {
        format!("perhaps {relation}")
    } else {
        relation.to_owned()
    };
    format!(
        "{} {} {relation} {}",
        link.distance(),
        names[link.from()],
        names[link.to()]
    )
}

pub fn links(result: &Exploration) -> Vec<String> {
    let names = names(&result.nodes);
    result.links.iter().map(|one| link(&names, one)).collect()
}

pub fn roots(result: &Exploration) -> Vec<String> {
    let names = names(&result.nodes);
    result
        .roots
        .iter()
        .map(|root| names[&root.address.key()].clone())
        .collect()
}

/// `side distance from relation to`, with `broken` before those that are.
pub fn consumers(result: &Impact) -> Vec<String> {
    let names = names(&result.nodes);
    result
        .consumers
        .iter()
        .map(|one| {
            let broken = if one.broken { "broken " } else { "" };
            let side = match one.side {
                ViewSide::Before => "before",
                ViewSide::After => "after",
            };
            format!("{broken}{side} {}", link(&names, &one.link))
        })
        .collect()
}

/// `kind before -> after`, and what else the changes say.
pub fn changes(result: &Impact) -> Vec<String> {
    let names = names(&result.nodes);
    let name = |address: &Address| names[&address.key()].clone();
    result
        .changes
        .iter()
        .map(|change| {
            let mut told = change.kind.words().to_owned();
            let sides = [&change.before, &change.after];
            let sides: Vec<String> = sides.into_iter().flatten().map(name).collect();
            if !sides.is_empty() {
                told = format!("{told} {}", sides.join(" -> "));
            }
            if let Some(path) = &change.path {
                told = format!("{told} {path}");
            }
            for ground in &change.grounds {
                told = format!("{told}, {}", ground.words());
            }
            for partner in &change.partners {
                told = format!("{told} or {}#{}", partner.path, partner.qualified);
            }
            if let Some(detail) = &change.detail {
                told = format!("{told}; {detail}");
            }
            told
        })
        .collect()
}

/// `test of definition`, with `ran` where a report saw it.
pub fn tests(nodes: &[Node], tests: &[RelatedTest]) -> Vec<String> {
    let names = names(nodes);
    tests
        .iter()
        .map(|one| {
            let test = one.test.as_ref().map(|key| names[key].clone());
            let test = test.or(one.name.clone()).unwrap();
            let how = if one.observed { "ran" } else { "leads to" };
            format!("{test} {how} {}", names[&one.of])
        })
        .collect()
}

/// `GET /widgets/{id}`, as a document describes it.
pub fn an_operation(side: Side, document: &str, handler: Option<&str>) -> InterfaceFact {
    InterfaceFact {
        side,
        protocol: Protocol::Http,
        document: path(document),
        title: "Widgets".to_owned(),
        version: Some("3".to_owned()),
        operation: "own".to_owned(),
        method: Some("GET".to_owned()),
        route: Some("/widgets/{id}".to_owned()),
        handler: handler.map(str::to_owned),
        content: Digest::of(b"as it is"),
        site: Site {
            span: Span::default(),
            place: Place { line: 7, column: 3 },
        },
    }
}

/// The graph with documents that describe these operations.
pub fn describing(graph: Graph, facts: Vec<InterfaceFact>) -> Graph {
    with_reader(graph, |reader| reader.with_interfaces(facts))
}
