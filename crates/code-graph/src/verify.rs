//! Asking programs outside about what an answer leaves open, and keeping what they say as evidence.
//!
//! A program says where a name leads by a file and a position. Its word is taken only when a reference and
//! a declaration of the graph stand exactly there, in the very texts that the graph was made of.
//! Everything else that it says is dropped and counted.

mod places;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::iter;
use std::time::{Duration, Instant};

use yw_code_engine::EngineError;
use yw_code_model::adapter::{AskedPlace, Located, Operation};
use yw_code_model::answer::{Address, Exploration, Impact, Link, Said, SaidOperation, ViewSide};
use yw_code_model::evidence::Confidence;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{AdapterId, Language, RelativePath};
use yw_code_model::place::Site;
use yw_code_model::reader::{BindingSource, BindingTarget, Budget, FileRow, GraphReader};
use yw_code_model::snapshot::Revision;
use yw_code_store::{BoundPair, Reader, Report, ViewKey, Witness};

use crate::asking::Asking;
use crate::base::commit_under;
use crate::error::{Error, Result};
use crate::graph::Graph;
use crate::ports::{AskedAt, Program, Sees};
use crate::programs::{Seen, nobody};
use crate::source::Files;
use crate::view::Fixed;
use places::{Dropped, Texts};

/// How many places programs are asked about for one question, in each state that it is about.
const MOST_ASKED: usize = 200;

/// How many places one program is told to have named, for one operation.
const MOST_SAID: usize = 50;

/// How many characters of a text a program is told to have given.
const MOST_TEXT: usize = 4_000;

/// What an answer leaves open.
#[derive(Debug, Default)]
pub(crate) struct Open {
    /// The definitions that it is about.
    definitions: Vec<Address>,
    /// The places whose use is only possible.
    uses: BTreeSet<(RelativePath, Site)>,
    /// The question, when it was asked in words.
    question: Option<String>,
    /// Whether programs are asked too for what stands beside the graph.
    is_told_beside: bool,
}

/// What came of asking.
#[derive(Debug, Default)]
pub(crate) struct Heard {
    /// Whether the graph knows more now, so that the question has to be answered once more.
    pub(crate) is_new: bool,
    pub(crate) gaps: Vec<Gap>,
    pub(crate) said: Vec<Said>,
}

/// The files that the word of a program is of.
#[derive(PartialEq, Eq)]
struct Sight {
    /// The view that the word is kept with.
    kept: Fixed,
    revision: Revision,
    /// Whether it holds for local files only.
    local: bool,
    /// Whether the files of the view are those on the disk.
    on_disk: bool,
}

/// What was said of a view before a question, and still has to be known when it is answered.
#[derive(Default)]
struct Spoken {
    witnesses: Vec<Witness>,
    reports: Vec<Report>,
}

/// What each program said of where names lead.
type Words = BTreeMap<AdapterId, (BindingSource, Vec<BoundPair>)>;

/// Something to ask a program: where the name at a place leads.
struct Use {
    path: RelativePath,
    site: Site,
}

/// The programs that are asked for one question, and what they said so far.
struct Round<'a, 'g> {
    graph: &'g Graph,
    reader: &'a Reader,
    texts: Texts<'a, 'g>,
    seen: Seen,
    sight: &'a Sight,
    allowance: Allowance<'a>,
    /// How many places could not be asked about any more, and the limit that was met first.
    unasked: Option<(Spent, usize)>,
    words: Words,
    dropped: BTreeMap<AdapterId, Dropped>,
    /// How many places stay unverified because of the same thing.
    unverified: BTreeMap<Gap, usize>,
    said: Vec<Said>,
}

/// How much programs may be asked for one question.
struct Allowance<'a> {
    /// How many places they were asked about.
    asked: usize,
    /// How long all answers together may take, and how long those so far took.
    within: Duration,
    taken: Duration,
    /// What ends the asking before that.
    until: &'a dyn Budget,
}

/// What ended the asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spent {
    Places,
    Time,
    /// The caller ended it.
    Ended,
}

impl Spoken {
    /// Whether something of it is missing by now.
    fn is_missing_in(&self, now: &Self) -> bool {
        let is_there = |one: &Witness| {
            now.witnesses.iter().any(|other| {
                other.source == one.source
                    && other.revision == one.revision
                    && other.pairs >= one.pairs
                    && other.files >= one.files
            })
        };
        let is_seen = |one: &Report| {
            now.reports.iter().any(|other| {
                other.digest == one.digest
                    && other.revision == one.revision
                    && other.runs >= one.runs
            })
        };
        !(self.witnesses.iter().all(is_there) && self.reports.iter().all(is_seen))
    }
}

impl Allowance<'_> {
    /// Which limit was met, if one was. The caller comes first, and the time before the places.
    fn spent(&self) -> Option<Spent> {
        if self.until.stop().is_some() {
            Some(Spent::Ended)
        } else if self.taken >= self.within {
            Some(Spent::Time)
        } else if self.asked >= MOST_ASKED {
            Some(Spent::Places)
        } else {
            None
        }
    }

    /// Which limit it was, for a person.
    fn told(&self, spent: Spent) -> String {
        match spent {
            Spent::Places => "no more are asked about for one question".to_owned(),
            Spent::Time => format!(
                "all answers together may take {:?}, and that time was over",
                self.within
            ),
            Spent::Ended => "the question was ended".to_owned(),
        }
    }
}

impl Open {
    pub(crate) fn of_exploration(answer: &Exploration, question: &str) -> Self {
        Self {
            definitions: answer
                .roots
                .iter()
                .map(|root| root.address.clone())
                .collect(),
            uses: possible(answer.links.iter()),
            question: Some(question.to_owned()),
            is_told_beside: true,
        }
    }

    /// What is open in the state before a change, and in the one after it. A use of the state before is
    /// asked about in both, for what became of it is told by where it leads now.
    pub(crate) fn of_impact(answer: &Impact) -> (Self, Self) {
        let consumers = || answer.consumers.iter();
        let before = consumers().filter(|one| one.side == ViewSide::Before);
        let changes = || answer.changes.iter();
        (
            Self {
                definitions: changes().filter_map(|one| one.before.clone()).collect(),
                uses: possible(before.map(|one| &one.link)),
                question: None,
                is_told_beside: false,
            },
            Self {
                definitions: changes().filter_map(|one| one.after.clone()).collect(),
                uses: possible(consumers().map(|one| &one.link)),
                question: None,
                is_told_beside: true,
            },
        )
    }
}

fn possible<'a>(links: impl Iterator<Item = &'a Link>) -> BTreeSet<(RelativePath, Site)> {
    links
        .filter(|link| link.confidence() == Confidence::Possible)
        .map(|link| (link.path().clone(), link.at()))
        .collect()
}

impl Graph {
    /// Whether a program is allowed that could say where the names of a file lead. Nothing is started.
    pub fn could_verify(&self, path: &RelativePath) -> bool {
        let language = self.languages.of(path).map(|adapter| adapter.language());
        language.is_some_and(|language| {
            [Operation::Definition, Operation::References]
                .into_iter()
                .any(|operation| self.programs.that_does(operation, &language).is_some())
        })
    }

    /// Asks the programs about what an answer to these files leaves open, for as long as the question says,
    /// and keeps what they say. When a view is brought in again for it, it takes the place of none of the
    /// other views of the question. Another process may give up any of them all the same. That what was
    /// said of one went with it is a gap.
    pub(crate) fn verify(
        &self,
        view: &Fixed,
        files: &Files<'_>,
        open: &Open,
        others: &[(&Fixed, &Files<'_>)],
        asking: &Asking<'_>,
    ) -> Result<Heard> {
        let mut keys = self.keys_behind(view, files)?;
        for (other, files) in others {
            keys.extend(self.keys_behind(other, files)?);
        }
        // Before the files of a commit are read for the programs, which takes long enough for others to
        // write.
        let before = self.spoken_of(&keys)?;
        let others: Vec<&Fixed> = others.iter().map(|(other, _)| *other).collect();
        let sight = self.sight(view, files, &others)?;
        let mut heard = self.hear(view, files, open, &others, asking, &sight)?;
        let now = self.spoken_of(&keys)?;
        let mut both = before.iter().zip(&now);
        if both.any(|(before, now)| before.is_missing_in(now)) {
            heard.gaps.push(given_up());
        }
        Ok(heard)
    }

    /// The views from which the words come that count for these files: their own, that of the commit
    /// under them, and the restored snapshot.
    fn keys_behind(&self, view: &Fixed, files: &Files<'_>) -> Result<Vec<ViewKey>> {
        let commit = commit_under(view, files).map(|commit| self.key(&commit));
        let own = iter::once(self.key(view)).chain(commit);
        Ok(own.chain(self.lender_of(view)?).collect())
    }

    /// What is known of each view by the word of builds, programs and reports.
    fn spoken_of(&self, views: &[ViewKey]) -> Result<Vec<Spoken>> {
        let store = self.cache().store()?;
        let spoken = views.iter().map(|view| {
            let status = store.status(view);
            let status = status.map_err(|error| self.cache().failed(error))?;
            Ok(status.map_or_else(Spoken::default, |status| Spoken {
                witnesses: status.witnesses,
                reports: status.reports,
            }))
        });
        spoken.collect()
    }

    fn hear(
        &self,
        view: &Fixed,
        files: &Files<'_>,
        open: &Open,
        others: &[&Fixed],
        asking: &Asking<'_>,
        sight: &Sight,
    ) -> Result<Heard> {
        // Before anything is asked: what is kept when the answers come may be of other files by then.
        let seen = self.reader_for(&sight.kept, others)?.seen_files();
        let seen = seen.map_err(EngineError::from)?;
        let reader = self.reader_for(view, others)?;
        let round = Round {
            graph: self,
            reader: &reader,
            texts: Texts::of(files),
            seen: Seen::of(files),
            sight,
            allowance: Allowance {
                asked: 0,
                within: asking.answers_within,
                taken: Duration::ZERO,
                until: asking.asks_until,
            },
            unasked: None,
            words: BTreeMap::new(),
            dropped: BTreeMap::new(),
            unverified: BTreeMap::new(),
            said: Vec::new(),
        };
        let (words, mut heard) = match round.ask(open) {
            // A file that holds the next place is another one by now.
            Err(Error::Moved) => return Ok(moved()),
            asked => asked?,
        };
        // A store in memory cannot be written while it is read.
        drop(reader);
        // A file that changed while a program answered may be what it answered from, and under a snapshot
        // that was restored meanwhile the word would be kept where nobody looks for it.
        let is_on_commit = !sight.local && sight.on_disk;
        if !files.are_still()? || (is_on_commit && self.sight(view, files, others)? != *sight) {
            return Ok(moved());
        }
        let words: Vec<_> = words.into_values().collect();
        if words.is_empty() {
            return Ok(heard);
        }
        let bound = self.write_to(&sight.kept, others, |store, key| {
            store.add_bindings(key, &seen, &sight.revision, &words)
        });
        match bound {
            Ok(bound) => heard.is_new = bound.iter().any(|one| one.pairs > 0),
            Err(Error::Moved) => return Ok(moved()),
            Err(error) => return Err(error),
        }
        Ok(heard)
    }

    /// Which files a program sees when it is asked about a view.
    fn sight(&self, view: &Fixed, files: &Files<'_>, others: &[&Fixed]) -> Result<Sight> {
        let revision = files.selection().revision.clone();
        let commit = Fixed::Revision(revision.clone());
        Ok(match view {
            Fixed::Working => {
                // Kept with the commit, its word would count for no local file that lies on a restored
                // snapshot.
                let is_commit = self.is_on_disk(&revision)? && !self.is_on_restored(view, files)?;
                if is_commit {
                    self.brought_for(&commit, others)?;
                }
                Sight {
                    kept: if is_commit { commit } else { Fixed::Working },
                    revision,
                    local: !is_commit,
                    on_disk: true,
                }
            }
            Fixed::Staged => Sight {
                kept: Fixed::Staged,
                revision,
                local: true,
                on_disk: false,
            },
            Fixed::Revision(_) => Sight {
                on_disk: self.is_on_disk(&revision)?,
                kept: commit,
                revision,
                local: false,
            },
        })
    }

    /// Whether the working tree holds exactly the files of a commit.
    fn is_on_disk(&self, revision: &Revision) -> Result<bool> {
        Ok(self.repo.head()? == *revision && self.repo.is_clean()?)
    }
}

/// Does something and adds how long it took.
fn timed<T>(taken: &mut Duration, work: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let done = work();
    *taken += began.elapsed();
    done
}

/// What is told when something that was said of the code is known no longer.
fn given_up() -> Gap {
    let detail = "while programs were asked, another process gave up or replaced what builds, programs \
                  or reports had said of the code";
    Gap {
        detail: Some(detail.to_owned()),
        ..Gap::new(GapReason::AdapterFailed)
    }
}

/// What is told when files changed meanwhile.
fn moved() -> Heard {
    let detail =
        "the files or the graph changed while programs were asked, and what they said was dropped";
    Heard {
        gaps: vec![Gap {
            detail: Some(detail.to_owned()),
            ..Gap::new(GapReason::AdapterFailed)
        }],
        ..Heard::default()
    }
}

impl Round<'_, '_> {
    fn ask(mut self, open: &Open) -> Result<(Words, Heard)> {
        let mut waiting: VecDeque<Use> = open
            .uses
            .iter()
            .map(|(path, site)| Use {
                path: path.clone(),
                site: *site,
            })
            .collect();
        let mut known = open.uses.clone();
        for definition in &open.definitions {
            for one in self.references(definition)? {
                if known.insert((one.path.clone(), one.site)) {
                    waiting.push_back(one);
                }
            }
            if open.is_told_beside {
                for operation in [SaidOperation::Implementations, SaidOperation::Consumers] {
                    self.beside(definition, operation)?;
                }
            }
        }
        while let Some(one) = waiting.pop_front() {
            self.definition(&one)?;
        }
        if let Some(question) = &open.question {
            self.overview(question, open)?;
        }
        Ok(self.told())
    }

    fn told(self) -> (Words, Heard) {
        let mut gaps = Vec::new();
        for (gap, places) in self.unverified {
            let detail = gap.detail.clone().unwrap_or_default();
            gaps.push(Gap {
                detail: Some(match places {
                    0 => detail,
                    1 => format!("{detail}; 1 place stays unverified"),
                    many => format!("{detail}; {many} places stay unverified"),
                }),
                ..gap
            });
        }
        if let Some((spent, unasked)) = self.unasked {
            let asked = self.allowance.asked;
            let (all, why) = (asked + unasked, self.allowance.told(spent));
            gaps.push(Gap {
                detail: Some(format!(
                    "programs were asked about {asked} of {all} places: {why}"
                )),
                ..Gap::new(GapReason::NoSemanticIndex)
            });
        }
        for (id, dropped) in &self.dropped {
            gaps.extend(dropped.gaps(id));
        }
        let heard = Heard {
            is_new: false,
            gaps,
            said: self.said,
        };
        (self.words, heard)
    }

    fn row(&self, path: &RelativePath) -> Result<Option<FileRow>> {
        Ok(self.reader.file(path).map_err(EngineError::from)?)
    }

    /// Counts a place that nothing verifies, by the reason.
    fn stays(&mut self, gap: Gap, places: usize) {
        *self.unverified.entry(gap).or_default() += places;
    }

    /// The program for an operation when it can be asked about these files.
    fn program(&mut self, operation: Operation, language: &Language) -> Option<Program> {
        let program = self.graph.programs.that_does(operation, language)?.clone();
        let sees_it = match program.sees {
            Sees::TheView => true,
            Sees::TheDisk => self.sight.on_disk,
        };
        if sees_it {
            return Some(program);
        }
        let detail = format!(
            "{}: it sees the files on the disk, and the question is about others",
            program.program.id()
        );
        let gap = Gap {
            detail: Some(detail),
            ..Gap::new(GapReason::NoSemanticIndex)
        };
        self.stays(gap, 1);
        None
    }

    /// Asks one thing about a place. None when it was not asked or gave nothing that can be used, and the
    /// reason is written down then.
    fn locate(
        &mut self,
        program: &Program,
        operation: Operation,
        row: &FileRow,
        site: Site,
        qualified: Option<&str>,
    ) -> Result<Option<Located>> {
        if let Some(spent) = self.allowance.spent() {
            self.unasked.get_or_insert((spent, 0)).1 += 1;
            return Ok(None);
        }
        let path = &row.file.path;
        let Some(text) = self.texts.get(path, row.file.content)? else {
            return Ok(None);
        };
        self.allowance.asked += 1;
        let place = AskedPlace {
            path: path.clone(),
            digest: row.file.content,
            span: site.span,
            place: site.place,
            qualified: qualified.map(str::to_owned),
        };
        let at = AskedAt {
            place: &place,
            language: &row.file.language,
            text: &text,
        };
        let graph = self.graph;
        let programs = &graph.programs;
        let taken = &mut self.allowance.taken;
        let located = programs.ask(program, &self.seen, |one| {
            timed(taken, || one.locate(operation, at))
        });
        let id = program.program.id();
        match located {
            Ok(located) => {
                let is_other = located
                    .revision
                    .as_ref()
                    .is_some_and(|revision| *revision != self.sight.revision);
                if is_other {
                    self.dropped.entry(id.clone()).or_default().other_version += 1;
                    return Ok(None);
                }
                Ok(Some(located))
            }
            Err(fault) => {
                let path = (!fault.ends).then(|| path.clone());
                self.stays(fault.gap_in_answer(id, path), 1);
                Ok(None)
            }
        }
    }

    /// The places that name a definition, for a program that can say of each where it leads. What a
    /// program without that word says of them is taken as it is.
    fn references(&mut self, of: &Address) -> Result<Vec<Use>> {
        let Some(row) = self.row(&of.path)? else {
            return Ok(Vec::new());
        };
        let language = row.file.language.clone();
        let graph = self.graph;
        let programs = &graph.programs;
        if programs
            .that_does(Operation::References, &language)
            .is_none()
        {
            if programs
                .that_does(Operation::Definition, &language)
                .is_none()
            {
                self.stays(nobody(Operation::References, &language), 0);
            }
            return Ok(Vec::new());
        }
        let Some(program) = self.program(Operation::References, &language) else {
            return Ok(Vec::new());
        };
        let asked = Some(of.qualified.as_str());
        let located = self.locate(&program, Operation::References, &row, of.site, asked)?;
        let Some(located) = located else {
            return Ok(Vec::new());
        };
        let is_confirmed = |language: &Language| {
            programs
                .that_does(Operation::Definition, language)
                .is_some()
        };
        let target = self.texts.declared(self.reader, &of.path, of.site)?;
        let mut uses = Vec::new();
        for stated in &located.locations {
            let found = self.texts.references(self.reader, &program, stated)?;
            let (row, references) = match found {
                Ok(found) => found,
                Err(why) => {
                    self.drop(&program, why);
                    continue;
                }
            };
            if is_confirmed(&row.file.language) {
                uses.extend(references.first().map(|one| Use {
                    path: row.file.path.clone(),
                    site: one.site,
                }));
            } else if let Some(target) = &target {
                for one in &references {
                    self.bind(&program, one.end.clone(), target.clone());
                }
            }
        }
        Ok(uses)
    }

    /// Asks where the name at a place leads. The word is taken only when all of the places that the
    /// program names are declarations of the graph: of the others it is not known what they are, and a
    /// part of an answer would prove what the whole of it does not say.
    fn definition(&mut self, of: &Use) -> Result<()> {
        let Some(row) = self.row(&of.path)? else {
            return Ok(());
        };
        let references = self.texts.references_at(self.reader, &row, of.site)?;
        if references.is_empty() {
            return Ok(());
        }
        let language = row.file.language.clone();
        // The words of a plain text lead nowhere, and no program is allowed to say so.
        if language == Language::text() {
            return Ok(());
        }
        let graph = self.graph;
        let programs = &graph.programs;
        if programs
            .that_does(Operation::Definition, &language)
            .is_none()
        {
            // One that knows the references of a definition was asked for them.
            if programs
                .that_does(Operation::References, &language)
                .is_none()
            {
                self.stays(nobody(Operation::Definition, &language), 1);
            }
            return Ok(());
        }
        let Some(program) = self.program(Operation::Definition, &language) else {
            return Ok(());
        };
        let located = self.locate(&program, Operation::Definition, &row, of.site, None)?;
        let Some(located) = located else {
            return Ok(());
        };
        let mut targets = Vec::new();
        for stated in &located.locations {
            match self.texts.declaration(self.reader, &program, stated)? {
                Ok(target) => targets.push(target),
                Err(why) => {
                    self.drop(&program, why);
                    return Ok(());
                }
            }
        }
        for target in targets {
            for one in &references {
                self.bind(&program, one.end.clone(), target.clone());
            }
        }
        Ok(())
    }

    /// What stands beside the graph and is told as it is.
    fn beside(&mut self, about: &Address, what: SaidOperation) -> Result<()> {
        let (Some(operation), Some(row)) = (what.operation(), self.row(&about.path)?) else {
            return Ok(());
        };
        let Some(program) = self.program(operation, &row.file.language.clone()) else {
            return Ok(());
        };
        let asked = Some(about.qualified.as_str());
        let Some(located) = self.locate(&program, operation, &row, about.site, asked)? else {
            return Ok(());
        };
        let mut places = Vec::new();
        for stated in located.locations.iter().take(MOST_SAID) {
            match self.texts.location(self.reader, &program, stated)? {
                Ok(place) => places.push(place),
                Err(why) => self.drop(&program, why),
            }
        }
        if !places.is_empty() {
            self.said.push(Said {
                program: program.program.id().clone(),
                version: program.program.version().to_owned(),
                operation: what,
                about: Some(about.clone()),
                places,
                text: None,
            });
        }
        Ok(())
    }

    /// The text that each program has for the question, once.
    fn overview(&mut self, question: &str, open: &Open) -> Result<()> {
        let mut languages = BTreeSet::new();
        for definition in &open.definitions {
            let row = self.row(&definition.path)?;
            languages.extend(row.map(|row| row.file.language.clone()));
        }
        let mut asked = BTreeSet::new();
        for language in languages {
            let Some(program) = self.program(Operation::Overview, &language) else {
                continue;
            };
            let id = program.program.id().clone();
            if !asked.insert(id.clone()) {
                continue;
            }
            if let Some(spent @ (Spent::Time | Spent::Ended)) = self.allowance.spent() {
                let why = self.allowance.told(spent);
                let gap = Gap {
                    detail: Some(format!("{id}: it was not asked for its overview: {why}")),
                    ..Gap::new(GapReason::NoSemanticIndex)
                };
                self.stays(gap, 0);
                continue;
            }
            let graph = self.graph;
            let programs = &graph.programs;
            let taken = &mut self.allowance.taken;
            let text = programs.ask(&program, &self.seen, |one| {
                timed(taken, || one.overview(question))
            });
            match text {
                Ok(text) if text.is_empty() => {}
                Ok(text) => self.said.push(Said {
                    program: id,
                    version: program.program.version().to_owned(),
                    operation: SaidOperation::Overview,
                    about: None,
                    places: Vec::new(),
                    text: Some(text.chars().take(MOST_TEXT).collect()),
                }),
                Err(fault) => self.stays(fault.gap_in_answer(&id, None), 0),
            }
        }
        Ok(())
    }

    fn drop(&mut self, program: &Program, why: places::Why) {
        let id = program.program.id().clone();
        self.dropped.entry(id).or_default().count(why);
    }

    fn bind(&mut self, program: &Program, reference: places::End, target: places::End) {
        let of = &program.program;
        let (_, pairs) = self.words.entry(of.id().clone()).or_insert_with(|| {
            let source = BindingSource::Adapter {
                program: of.clone(),
                local: self.sight.local,
            };
            (source, Vec::new())
        });
        pairs.push(BoundPair {
            reference,
            target: BindingTarget::Here(target),
        });
    }
}
