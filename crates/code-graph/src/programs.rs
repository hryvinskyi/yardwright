//! The programs outside while they are used: each is started when it is first needed, answers one thing
//! at a time, and is left alone for the rest of the process once it gave out.

mod reader;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use yw_code_engine::EngineError;
use yw_code_languages::Languages;
use yw_code_model::adapter::{AdapterProgram, Operation};
use yw_code_model::digest::Digest;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{AdapterId, Language};
use yw_code_model::snapshot::{Layer, Revision};
use yw_code_store::Reader;

use crate::error::Error;
use crate::ports::{About, AdapterFault, AdapterHost, Program, RunningAdapter};
use crate::source::Files;
pub(crate) use reader::OTHER_VERSION;
use reader::ProgramReader;

/// The programs of one checkout.
pub(crate) struct Programs {
    /// None when no program is allowed, and then nothing of this does anything.
    host: Option<Box<dyn AdapterHost>>,
    root: PathBuf,
    /// Held while the files of one view are read, so that no program is asked about two at a time.
    turn: Mutex<()>,
    seen: Mutex<Option<Seen>>,
    running: Mutex<BTreeMap<AdapterId, Running>>,
    /// The programs that gave out, with the reason.
    out: Mutex<BTreeMap<AdapterId, AdapterFault>>,
}

/// The files that a program was started for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    revision: Revision,
    layer: Layer,
    files: Digest,
}

struct Running {
    seen: Seen,
    adapter: Box<dyn RunningAdapter>,
}

impl Seen {
    pub(crate) fn of(files: &Files<'_>) -> Self {
        Self {
            revision: files.selection().revision.clone(),
            layer: files.layer(),
            files: files.selection().digest(),
        }
    }
}

impl Programs {
    pub(crate) fn of(root: &Path, host: Option<Box<dyn AdapterHost>>) -> Self {
        Self {
            host,
            root: root.to_owned(),
            turn: Mutex::default(),
            seen: Mutex::default(),
            running: Mutex::default(),
            out: Mutex::default(),
        }
    }

    pub(crate) fn all(&self) -> &[Program] {
        self.host.as_ref().map_or(&[], |host| host.programs())
    }

    /// The programs whose word counts in this checkout.
    pub(crate) fn allowed(&self) -> Vec<AdapterProgram> {
        let all = self.all().iter();
        all.map(|program| program.program.clone()).collect()
    }

    /// Whether the word of every program that spoke of a view counts.
    pub(crate) fn allows_all(&self, reader: &Reader) -> Result<bool, Error> {
        let heard = reader.programs_heard().map_err(EngineError::from)?;
        let is_allowed =
            |heard: &AdapterProgram| self.all().iter().any(|one| one.program == *heard);
        Ok(heard.iter().all(is_allowed))
    }

    /// The program that does something for a language: the preferred one of several. The settings of a
    /// machine leave no choice open.
    pub(crate) fn that_does(&self, operation: Operation, language: &Language) -> Option<&Program> {
        let does = |program: &&Program| {
            program.operations.contains(&operation) && program.languages.contains(language)
        };
        let all = self.all().iter().filter(does);
        all.max_by_key(|program| program.preferred)
    }

    /// The languages with those that programs read. A language that is read here anyway is read by a
    /// program only when it is preferred.
    pub(crate) fn reading(self: &Arc<Self>, mut languages: Languages) -> Languages {
        let known: BTreeSet<Language> = languages
            .census()
            .languages
            .into_iter()
            .map(|entry| entry.language)
            .collect();
        let read = self.all().iter().filter(|program| program.reads_files());
        let read: BTreeSet<&Language> = read.flat_map(|program| &program.languages).collect();
        for language in read {
            let Some(program) = self.that_does(Operation::Facts, language) else {
                continue;
            };
            if known.contains(language) && !program.preferred {
                continue;
            }
            languages = languages.replacing(language, |known| {
                Box::new(ProgramReader::new(
                    Arc::clone(self),
                    program.clone(),
                    language.clone(),
                    known,
                ))
            });
        }
        languages
    }

    /// Says which files are read from here on, for as long as what is given lives.
    pub(crate) fn look_at(&self, files: &Files<'_>) -> Option<MutexGuard<'_, ()>> {
        if !self.all().iter().any(Program::reads_files) {
            return None;
        }
        let turn = lock(&self.turn);
        *lock(&self.seen) = Some(Seen::of(files));
        Some(turn)
    }

    pub(crate) fn seen(&self) -> Option<Seen> {
        lock(&self.seen).clone()
    }

    /// How many programs gave out.
    pub(crate) fn outages(&self) -> usize {
        lock(&self.out).len()
    }

    pub(crate) fn is_out(&self, id: &AdapterId) -> bool {
        lock(&self.out).contains_key(id)
    }

    /// What is not known because a program that was to read files gave out.
    pub(crate) fn gaps(&self) -> Vec<Gap> {
        let out = lock(&self.out);
        let read = self.all().iter().filter(|program| program.reads_files());
        let gaps = read.filter_map(|program| {
            let id = program.program.id();
            out.get(id).map(|fault| fault.gap(id, None))
        });
        gaps.collect()
    }

    /// Asks a program something about these files. It is started when it does not run, or runs for other
    /// files. A program that gave out is not asked again.
    pub(crate) fn ask<T>(
        &self,
        program: &Program,
        seen: &Seen,
        question: impl FnOnce(&mut dyn RunningAdapter) -> Result<T, AdapterFault>,
    ) -> Result<T, AdapterFault> {
        let id = program.program.id();
        let mut running = lock(&self.running);
        if let Some(fault) = lock(&self.out).get(id) {
            return Err(fault.clone());
        }
        // The old one ends before the new one starts.
        let mut one = running.remove(id).filter(|one| one.seen == *seen);
        if one.is_none() {
            let adapter = self.start(program, seen);
            let adapter = adapter.map_err(|fault| self.give_up(id, fault))?;
            one = Some(Running {
                seen: seen.clone(),
                adapter,
            });
        }
        let Some(mut one) = one else {
            return Err(AdapterFault::missing("it was not started"));
        };
        let answer = question(one.adapter.as_mut());
        match answer {
            Err(fault) if fault.ends => Err(self.give_up(id, fault)),
            answer => {
                running.insert(id.clone(), one);
                answer
            }
        }
    }

    fn start(
        &self,
        program: &Program,
        seen: &Seen,
    ) -> Result<Box<dyn RunningAdapter>, AdapterFault> {
        let host = self.host.as_ref();
        let host = host.ok_or_else(|| AdapterFault::missing("no program is allowed"))?;
        let about = About {
            root: &self.root,
            revision: &seen.revision,
            layer: seen.layer,
        };
        host.start(program, &about)
    }

    /// Writes down that a program is of no use any more.
    fn give_up(&self, id: &AdapterId, fault: AdapterFault) -> AdapterFault {
        lock(&self.out).insert(id.clone(), fault.clone());
        fault
    }
}

impl Program {
    fn reads_files(&self) -> bool {
        self.operations.contains(&Operation::Facts)
    }
}

/// The gap for something that no program does.
pub(crate) fn nobody(operation: Operation, language: &Language) -> Gap {
    Gap {
        detail: Some(format!(
            "no program is allowed that gives {operation} for {language}: see yw code adapters"
        )),
        ..Gap::new(GapReason::AdapterMissing)
    }
}

/// What a lock holds. Nothing here is left half done when a thread ends in a panic.
fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}
