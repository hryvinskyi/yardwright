//! What the graph of a commit is worth, held against labelled answers, and what it costs.
//!
//! Everything that is kept for it lies in a directory of its own, which goes at the end: neither
//! the checkout nor its cache is written to. No program outside is asked, and no file of the
//! working tree is read.

mod memory;
mod report;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use yw_code_graph::measuring::{Example, Examples, Reply, Rules, Scores, Spread};
use yw_code_graph::{Error, Graph, Languages, Limits, View};
use yw_code_model::answer::Exploration;
use yw_code_model::gaps::StopReason;
use yw_secret::model::shown;

use super::based::Based;
use super::failure;
use super::local::{AWAITED, LocalAsk, Patience};
use super::telling;
use crate::cli::MeasureCode;
use crate::failure::Failure;
use crate::output::{Printer, escaped_json};
use crate::release::VERSION;
use report::{FromParent, Memory, NOTES, Times, What, milliseconds};

pub use report::{Build, Builds, Report, Sizes};

/// How long a question is worked on. It is far more than a person waits, so that a slow answer
/// shows its time and not that of the limit.
const MOST: Duration = Duration::from_secs(60);

/// The directory of the store that everything is measured of.
const FINISHED: &str = "finished";

/// The commit that is measured, and the directory for all that is kept of it.
struct Bench<'a> {
    checkout: &'a Path,
    examples: &'a Examples,
    view: View,
    below: TempDir,
}

/// One answer, as far as its cost is looked at.
struct Asked {
    is_out_of_time: bool,
    /// The answer around a definition; none for the types at a place.
    explored: Option<Based<Exploration>>,
}

/// What asking every question again and again showed.
#[derive(Default)]
struct Rounds {
    cold: Vec<Duration>,
    warm: Vec<Duration>,
    bytes: Vec<usize>,
    out_of_time: BTreeSet<String>,
}

/// Measures the commit that a file of examples names, in the checkout that holds a directory.
///
/// # Errors
/// [`Failure`] when the file is not what it has to be, the checkout does not have the commit, or a
/// question has no answer.
pub fn run(args: &MeasureCode, checkout: &Path, printer: Printer) -> Result<(), Failure> {
    let text = fs::read_to_string(&args.examples);
    let text = text.map_err(|error| refused(&format!("The examples cannot be read: {error}.")))?;
    let examples = Examples::parse(&text).map_err(|error| refused(&error.to_string()))?;
    let below = tempfile::Builder::new().prefix("yw-measure-").tempdir();
    let bench = Bench {
        checkout,
        view: View::Revision(examples.revision.to_string()),
        examples: &examples,
        below: below.map_err(unwritten)?,
    };
    let report = bench.measured(args)?;
    printer.show_foreign(&report, || telling::measured(&report));
    Ok(())
}

impl Bench<'_> {
    fn measured(&self, args: &MeasureCode) -> Result<Report, Failure> {
        let graph = self.graph(&self.place(FINISHED))?;
        let from_nothing = self.build(&graph)?;
        let after_build = memory::largest();
        let again = self.build(&graph)?;
        let index = match (&args.scip, &args.manifest) {
            (Some(artifact), Some(manifest)) => {
                Some(graph.import_scip(artifact, manifest).map_err(failure)?)
            }
            (None, _) | (_, None) => None,
        };
        let kept = graph.status(&self.view).map_err(failure)?.kept;
        let kept = kept.ok_or_else(|| failure(Error::Moved))?;
        if index.is_some() && kept.witnesses.is_empty() {
            return Err(refused(
                "The index is of another commit than the one that the examples name.",
            ));
        }
        // The last one that has the file open puts everything into it.
        drop(graph);

        let judged = self.graph(&self.copied("judged")?)?;
        let scores = self.scores(&judged)?;
        let references = judged.tally(&self.examples.revision).map_err(failure)?;
        drop(judged);

        let rounds = self.rounds(args.runs)?;
        let from_parent = self.over_the_parent()?;
        Ok(Report {
            what: What {
                yw: VERSION,
                debug_build: cfg!(debug_assertions),
                system: std::env::consts::OS,
                processor: std::env::consts::ARCH,
                processors: std::thread::available_parallelism().ok(),
                commit: self.examples.revision.clone(),
                questions: self.examples.questions.len(),
                runs: args.runs,
                index,
                rules: Rules::of(&Languages::standard()),
            },
            notes: NOTES,
            scores,
            references,
            times: Times {
                cold: Spread::of(rounds.cold).map(|times| times.map(milliseconds)),
                warm: Spread::of(rounds.warm).map(|times| times.map(milliseconds)),
                out_of_time: rounds.out_of_time,
            },
            builds: Builds {
                from_nothing,
                again,
                from_parent,
            },
            sizes: Sizes {
                store: kept.bytes,
                answers: Spread::of(rounds.bytes),
            },
            memory: Memory {
                after_build,
                whole_run: memory::largest(),
            },
        })
    }

    /// Asks every question once and holds the answers against the labels.
    fn scores(&self, graph: &Graph) -> Result<Scores, Failure> {
        let mut replies: Vec<(&Example, Reply)> = Vec::new();
        for example in &self.examples.questions {
            let patience = Patience::new(MOST, AWAITED);
            let reply = graph.reply(&self.examples.revision, example, &patience);
            replies.push((example, reply.map_err(|error| unanswered(example, error))?));
        }
        Ok(Scores::of(replies))
    }

    /// Asks every question twice in each round: a graph that was opened for it, and the same one
    /// again. Each round begins with the store as the build left it, since an answer leaves behind
    /// what it found out.
    fn rounds(&self, runs: u16) -> Result<Rounds, Failure> {
        let mut rounds = Rounds::default();
        for round in 0..runs {
            let store = self.copied("asked")?;
            for example in &self.examples.questions {
                let began = Instant::now();
                let graph = self.graph(&store)?;
                let first = self.ask(&graph, example)?;
                rounds.cold.push(began.elapsed());
                let began = Instant::now();
                let second = self.ask(&graph, example)?;
                rounds.warm.push(began.elapsed());
                if first.is_out_of_time || second.is_out_of_time {
                    rounds.out_of_time.insert(example.id.clone());
                }
                if round == 0 {
                    rounds
                        .bytes
                        .extend(first.explored.as_ref().and_then(length));
                }
            }
            fs::remove_dir_all(store).map_err(unwritten)?;
        }
        Ok(rounds)
    }

    /// Asks a question as the command line does when no option says otherwise, without the code of
    /// the definitions: that is compared with the working tree.
    fn ask(&self, graph: &Graph, example: &Example) -> Result<Asked, Failure> {
        let is_out_of_time = |stopped| stopped == Some(StopReason::Time);
        let asked = if let Some((path, place)) = example.place() {
            let patience = Patience::new(MOST, AWAITED);
            let types = graph.type_at(&self.view, path, place, &patience);
            types.map(|types| Asked {
                is_out_of_time: is_out_of_time(types.stopped()),
                explored: None,
            })
        } else {
            let asked = LocalAsk {
                view: self.view.clone(),
                limits: Limits::default(),
                more: None,
                texts: false,
                verify: false,
                most: MOST,
            };
            let explored = asked.explore(graph, &example.query, AWAITED);
            explored.map(|explored| Asked {
                is_out_of_time: is_out_of_time(explored.answer.stopped()),
                explored: Some(explored),
            })
        };
        asked.map_err(|error| unanswered(example, error))
    }

    /// Brings a graph of the commit's first parent to the commit; none when the parent is not here.
    fn over_the_parent(&self) -> Result<Option<FromParent>, Failure> {
        let store = self.place("parent");
        let graph = self.graph(&store)?;
        let parent = format!("{}^1", self.examples.revision);
        let parent = match graph.history().revision(&parent) {
            Ok(parent) => parent,
            Err(Error::Revision) => return Ok(None),
            Err(error) => return Err(failure(error)),
        };
        let view = View::Revision(parent.to_string());
        graph.synchronise(&view).map_err(failure)?;
        let build = self.build(&graph)?;
        Ok(Some(FromParent { parent, build }))
    }

    fn build(&self, graph: &Graph) -> Result<Build, Failure> {
        let began = Instant::now();
        let done = graph.synchronise(&self.view).map_err(failure)?;
        Ok(Build {
            ms: milliseconds(began.elapsed()),
            parsed: done.did.parsed,
            reused: done.did.reused,
        })
    }

    fn graph(&self, store: &Path) -> Result<Graph, Failure> {
        Graph::open(self.checkout, Some(store), Languages::standard()).map_err(failure)
    }

    fn place(&self, name: &str) -> PathBuf {
        self.below.path().join(name)
    }

    /// A copy of the finished store.
    fn copied(&self, name: &str) -> Result<PathBuf, Failure> {
        let to = self.place(name);
        let copy = || -> io::Result<()> {
            fs::create_dir(&to)?;
            for file in fs::read_dir(self.place(FINISHED))? {
                let file = file?;
                fs::copy(file.path(), to.join(file.file_name()))?;
            }
            Ok(())
        };
        copy().map_err(unwritten)?;
        Ok(to)
    }
}

/// How many bytes an answer has as `yw --json explore` prints it.
fn length(answer: &Based<Exploration>) -> Option<usize> {
    let text = serde_json::to_string_pretty(answer).ok()?;
    Some(escaped_json(&text).len() + 1)
}

fn refused(reason: &str) -> Failure {
    Failure::config("examples", shown(reason))
}

fn unanswered(example: &Example, error: Error) -> Failure {
    let mut failure = failure(error);
    failure.message = format!("The question {}: {}", shown(&example.id), failure.message);
    failure
}

fn unwritten(error: io::Error) -> Failure {
    let reason = format!("The directory for the measurement cannot be written: {error}.");
    Failure::config("no_directory", shown(&reason))
}
