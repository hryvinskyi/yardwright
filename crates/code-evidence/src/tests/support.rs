//! A repository of a few texts, and what stands for an address in it.

use std::cell::Cell;
use std::collections::BTreeSet;

use yw_code_languages::Languages;
use yw_code_model::digest::Digest;
use yw_code_model::facts::FileFacts;
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::Package;
use yw_code_model::reader::Budget;

use crate::{Address, Doubt, Found, Gone, Level, Lines, Located, Lookup, Paths, Resolver};

/// A budget that ends after it was asked so many times; none for one that never does.
pub struct Until(pub Option<Cell<u32>>);

impl Budget for Until {
    fn stop(&self) -> Option<StopReason> {
        let left = self.0.as_ref()?;
        let now = left.get();
        left.set(now.saturating_sub(1));
        (now == 0).then_some(StopReason::Time)
    }
}

pub struct Code {
    pub graph: MemoryGraph,
}

pub fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

pub fn facts_of(at: &str, text: &str) -> FileFacts {
    let languages = Languages::standard();
    let at = path(at);
    let adapter = languages.of(&at).unwrap_or_else(|| languages.text());
    adapter.extract(&at, text.as_bytes(), &Until(None)).unwrap()
}

impl Code {
    pub fn of(files: &[(&str, &str)]) -> Self {
        let all = files
            .iter()
            .map(|(at, text)| (path(at), facts_of(at, text)))
            .collect();
        let graph = files
            .iter()
            .fold(MemoryGraph::of(all).unwrap(), |graph, (at, text)| {
                graph.with_content(&path(at), Digest::of(text.as_bytes()))
            });
        Self { graph }
    }

    pub fn with_package(mut self, name: &str, directory: &str) -> Self {
        let package = Package {
            name: name.to_owned(),
            version: None,
            ecosystem: Ecosystem::composer(),
            directory: Directory::of(path(directory)),
            manifest: path(&format!("{directory}/composer.json")),
            roots: Vec::new(),
            dependencies: Vec::new(),
            features: std::collections::BTreeMap::new(),
        };
        self.graph = self.graph.with_packages(vec![package]);
        self
    }

    /// The same with a file that was left out because it is too large.
    pub fn with_large(mut self, at: &str) -> Self {
        let gap = Gap {
            path: Some(path(at)),
            ..Gap::new(GapReason::FileTooLarge)
        };
        self.graph = self.graph.with_gaps(vec![gap]);
        self
    }

    pub fn look_up(&self, address: &Address, level: Option<Level>) -> Lookup {
        self.ask(address, None, level, &Until(None))
    }

    pub fn ask(
        &self,
        address: &Address,
        package: Option<&str>,
        level: Option<Level>,
        budget: &Until,
    ) -> Lookup {
        let paths = Paths::of(&self.graph).unwrap();
        let resolver = Resolver::new(&self.graph, &paths, budget).unwrap();
        let readings = std::slice::from_ref(address);
        resolver.look_up(readings, package, level).unwrap()
    }

    pub fn located(&self, address: &Address, level: Option<Level>) -> Located {
        match self.look_up(address, level).found {
            Found::Here(located) => located,
            found => panic!("{address:?} is {found:?}"),
        }
    }

    pub fn digest(&self, address: &Address, level: Option<Level>) -> Digest {
        self.located(address, level).proof.unwrap().digest
    }

    /// Where an address leads, in words.
    pub fn told(&self, address: &Address) -> String {
        words(&self.look_up(address, None).found)
    }
}

pub fn words(found: &Found) -> String {
    match found {
        Found::Here(located) => place(&located.place),
        Found::Gone(Gone::NoFile) => "no file".to_owned(),
        Found::Gone(Gone::NoSymbol) => "no symbol".to_owned(),
        Found::Gone(Gone::LetterCase { right }) => format!("written {right}"),
        Found::Unsure(Doubt::Several { places, .. }) => {
            let places: BTreeSet<String> = places.iter().map(place).collect();
            let places: Vec<String> = places.into_iter().collect();
            format!("one of {}", places.join(", "))
        }
        Found::Unsure(Doubt::NotInGraph) => "not in the graph".to_owned(),
        Found::Unsure(Doubt::Unread) => "not read".to_owned(),
        Found::Unsure(Doubt::Unproven(reason)) => format!("unproven {reason:?}"),
        Found::Unsure(Doubt::NotFinished) => "not finished".to_owned(),
        Found::Nothing => "nothing".to_owned(),
    }
}

fn place(place: &crate::Place) -> String {
    match &place.symbol {
        Some(symbol) => format!("{}#{symbol}", place.path),
        None => place.path.to_string(),
    }
}

/// `a/b.rs`, `a/b.rs:3-4`, `a/b.rs::A::b` or `A::b`.
pub fn address(text: &str) -> Address {
    let names = |text: &str| text.split("::").map(str::to_owned).collect::<Vec<_>>();
    let is_path = |text: &str| text.contains(['/', '.']);
    if let Some((path, symbol)) = text.split_once("::")
        && is_path(path)
    {
        return Address::InFile {
            path: path.to_owned(),
            symbol: names(symbol),
        };
    }
    if !is_path(text) {
        return Address::Symbol(names(text));
    }
    let Some((path, lines)) = text.split_once(':') else {
        return Address::File {
            path: text.to_owned(),
            lines: None,
        };
    };
    let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
    Address::File {
        path: path.to_owned(),
        lines: Some(Lines {
            first: first.parse().unwrap(),
            last: last.parse().unwrap(),
        }),
    }
}
