//! A host whose programs are functions of a test, and the words for what they say.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;

use yw_code_graph::ports::{
    About, AdapterFault, AdapterHost, AskedAt, Program, RunningAdapter, Sees,
};
use yw_code_graph::{Asking, Graph, Languages, View};
use yw_code_model::adapter::{
    AdapterProgram, FetchedFile, FileAsked, Located, Operation, StatedLocation, StatedPlace,
};
use yw_code_model::answer::{Answer, Exploration};
use yw_code_model::digest::Digest;
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::names::{AdapterId, Language};
use yw_code_model::place::Span;
use yw_code_model::reader::Budget;

use crate::support::Checkout;

/// A budget that never ends.
pub struct Forever;

impl Budget for Forever {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

type Reads = dyn Fn(&Path, &FileAsked) -> Result<FetchedFile, AdapterFault> + Send + Sync;
type Locates = dyn Fn(Operation, &AskedAt<'_>) -> Result<Located, AdapterFault> + Send + Sync;

/// What the programs of a host do.
#[derive(Clone)]
pub struct Play {
    pub starts: Result<(), AdapterFault>,
    /// How long it takes to begin.
    pub begins_in: Duration,
    pub reads: Arc<Reads>,
    pub locates: Arc<Locates>,
    pub overview: &'static str,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            starts: Ok(()),
            begins_in: Duration::ZERO,
            reads: Arc::new(|root, asked| Ok(read(root, asked))),
            locates: Arc::new(|_, _| Ok(at(Vec::new()))),
            overview: "",
        }
    }
}

/// What happened to the programs, one line each.
pub type Log = Arc<Mutex<Vec<String>>>;

struct Fake {
    programs: Vec<Program>,
    play: Play,
    log: Log,
}

struct Running {
    root: PathBuf,
    play: Play,
    log: Log,
}

impl AdapterHost for Fake {
    fn programs(&self) -> &[Program] {
        &self.programs
    }

    fn start(
        &self,
        program: &Program,
        about: &About<'_>,
    ) -> Result<Box<dyn RunningAdapter>, AdapterFault> {
        let started = format!("start {}", program.program.id());
        self.log.lock().unwrap().push(started);
        self.play.starts.clone()?;
        sleep(self.play.begins_in);
        Ok(Box::new(Running {
            root: about.root.to_owned(),
            play: self.play.clone(),
            log: Arc::clone(&self.log),
        }))
    }
}

impl RunningAdapter for Running {
    fn facts(&mut self, file: &FileAsked) -> Result<FetchedFile, AdapterFault> {
        (self.play.reads)(&self.root, file)
    }

    fn locate(&mut self, operation: Operation, at: AskedAt<'_>) -> Result<Located, AdapterFault> {
        let asked = format!("{operation} {}:{}", at.place.path, at.place.place.line);
        self.log.lock().unwrap().push(asked);
        (self.play.locates)(operation, &at)
    }

    fn overview(&mut self, _question: &str) -> Result<String, AdapterFault> {
        Ok(self.play.overview.to_owned())
    }
}

/// A program for PHP that sees what it is asked about.
pub fn program(id: &str, operations: &[Operation]) -> Program {
    let digest = Digest::of(id.as_bytes());
    Program {
        program: AdapterProgram::new(AdapterId::parse(id).unwrap(), "1.2", digest).unwrap(),
        sees: Sees::TheView,
        languages: BTreeSet::from([Language::parse("php").unwrap()]),
        operations: operations.iter().copied().collect(),
        endings: BTreeSet::new(),
        preferred: false,
    }
}

/// The graph of a checkout with these programs. It shares what is kept with that of the checkout.
pub fn hosted(checkout: &Checkout, programs: &[Program], play: &Play) -> (Graph, Log) {
    let log = Log::default();
    let host = Fake {
        programs: programs.to_vec(),
        play: play.clone(),
        log: Arc::clone(&log),
    };
    let (root, cache) = (&checkout.root, checkout.cache());
    let graph = Graph::open_with(root, Some(&cache), Languages::standard(), Box::new(host));
    (graph.unwrap(), log)
}

/// The facts of a file on the disk, as the adapter of its language here states them.
pub fn read(root: &Path, asked: &FileAsked) -> FetchedFile {
    let bytes = fs::read(root.join(asked.path.as_str())).unwrap();
    let languages = Languages::standard();
    let adapter = languages.of(&asked.path).unwrap();
    FetchedFile {
        path: asked.path.to_string(),
        digest: Digest::of(&bytes),
        facts: Some(Box::new(
            adapter.extract(&asked.path, &bytes, &Forever).unwrap(),
        )),
        error: None,
    }
}

pub const fn at(locations: Vec<StatedLocation>) -> Located {
    Located {
        revision: None,
        locations,
    }
}

/// The nth place of a word in a file on the disk.
pub fn named(root: &Path, path: &str, word: &str, nth: usize) -> StatedLocation {
    let text = fs::read_to_string(root.join(path)).unwrap();
    let (start, _) = text.match_indices(word).nth(nth).unwrap();
    let count = |number: usize| u32::try_from(number).unwrap();
    StatedLocation {
        path: path.to_owned(),
        digest: Some(Digest::of(text.as_bytes())),
        at: StatedPlace::Bytes {
            span: Span {
                start: count(start),
                end: count(start + word.len()),
            },
        },
    }
}

/// The answer after the programs were asked.
pub fn verified(graph: &Graph, view: &View, question: &str) -> Answer<Exploration> {
    let asking = Asking {
        verify: Some(&Forever),
        ..Asking::default()
    };
    graph.explore(view, question, &asking).unwrap()
}

/// What an answer says of programs: the reason and the detail.
pub fn faults<T>(answer: &Answer<T>) -> Vec<(GapReason, String)> {
    let of_programs = [
        GapReason::AdapterMissing,
        GapReason::AdapterFailed,
        GapReason::AdapterSilent,
        GapReason::NoSemanticIndex,
    ];
    let gaps = answer.gaps().iter();
    let gaps = gaps.filter(|gap| of_programs.contains(&gap.reason));
    gaps.map(|gap| (gap.reason, gap.detail.clone().unwrap_or_default()))
        .collect()
}
