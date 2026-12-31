//! The questions to a checkout. Each is asked of the files as they are at that moment.

use std::collections::BTreeSet;

use yw_code_engine::{
    Delta, Engine, EngineError, Likely, Limits as EngineLimits, Question, impact,
};
use yw_code_model::answer::{
    Address, Answer, Continuation, Exploration, Found, Impact, Node, Requested, TypeAnswer,
    ViewSide,
};
use yw_code_model::gaps::Gap;
use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;
use yw_code_model::reader::{Budget, GraphReader};
use yw_code_store::Reader;

use crate::asking::Asking;
use crate::base::{Base, have_same_text, over};
use crate::error::{Error, Result};
use crate::graph::Graph;
use crate::selection::Selection;
use crate::source::Files;
use crate::verify::Open;
use crate::view::{Fixed, View};
use crate::{choosing, fragments};

impl Graph {
    /// What stands around the definitions that a question names: by a name, by `path:line:column`, by
    /// `path#name`, or in a sentence.
    ///
    /// # Errors
    /// [`Error`] when the graph cannot be brought up to date, or the question has no answer.
    pub fn explore(
        &self,
        view: &View,
        question: &str,
        asking: &Asking<'_>,
    ) -> Result<Answer<Exploration>> {
        let parsed = Question::parse(question)?;
        let limits = asking.limits()?;
        let fixed = self.fix(view)?;
        let (files, _) = self.brought(&fixed)?;
        let explored =
            |budget| self.explored(&fixed, &files, &parsed, &limits, asking.more, budget);
        let mut answer = explored(asking.budget)?;
        if let Some(budget) = asking.verifying() {
            let open = Open::of_exploration(&answer.result, question);
            let heard = self.verify(&fixed, &files, &open, &[], asking)?;
            if heard.is_new {
                answer = explored(budget)?;
            }
            answer.add_gaps(heard.gaps);
            answer.said = heard.said;
        }
        if asking.texts && answer.found() != Found::Ambiguous {
            let Exploration { roots, nodes, .. } = &answer.result;
            let roots = roots.iter().map(|root| &root.address);
            answer.result.fragments = fragments::of(described(roots, nodes), &files);
        }
        Ok(self.with_words(answer, view))
    }

    fn explored(
        &self,
        view: &Fixed,
        files: &Files<'_>,
        question: &Question,
        limits: &EngineLimits,
        more: Option<&Continuation>,
        budget: &dyn Budget,
    ) -> Result<Answer<Exploration>> {
        let (reader, base) = (self.reader(view)?, self.base_of(view, files)?);
        let known = over(&reader, base.as_ref());
        let engine = Engine::new(&known, budget);
        let mut answer = engine.explore(question, Likely::Own, limits, more)?;
        let Exploration {
            nodes,
            links,
            implementations,
            ..
        } = &mut answer.result;
        choosing::tell(&engine, &known, nodes, links.iter(), implementations)?;
        end(reader);
        Ok(answer)
    }

    /// The types of what stands at a place.
    ///
    /// # Errors
    /// [`Error`] when the graph cannot be brought up to date, the view has no such place, or the
    /// question has no answer.
    pub fn type_at(
        &self,
        view: &View,
        path: &RelativePath,
        place: Place,
        budget: &dyn Budget,
    ) -> Result<Answer<TypeAnswer>> {
        let fixed = self.fix(view)?;
        let (files, _) = self.brought(&fixed)?;
        let (reader, base) = (self.reader(&fixed)?, self.base_of(&fixed, &files)?);
        let file = reader.file(path).map_err(EngineError::from)?;
        let file = file.ok_or_else(|| EngineError::NoSuchFile(path.clone()))?;
        let offset = file.lines.offset(place).ok_or_else(|| Error::Place {
            path: path.clone(),
            place,
        })?;
        let known = over(&reader, base.as_ref());
        let answer = Engine::new(&known, budget).type_at(path, offset)?;
        end(reader);
        Ok(self.with_words(answer, view))
    }

    /// What changed between a commit and a view, and who depends on it.
    ///
    /// # Errors
    /// [`Error`] when the graph cannot be brought up to date, or the question has no answer.
    pub fn impact(&self, base: &str, view: &View, asking: &Asking<'_>) -> Result<Answer<Impact>> {
        let limits = asking.limits()?;
        let base = self.repo.revision(base)?;
        let (old, new) = (Fixed::Revision(base.clone()), self.fix(view)?);
        // Both are written before one is read: a store in memory cannot be written while it is.
        let (files_before, _) = self.brought_for(&old, &[&new])?;
        let (files, _) = self.brought_for(&new, &[&old])?;
        let renamed = self.repo.renamed(&base, &new)?;
        let compared = |budget| {
            let more = asking.more;
            let files = (&files_before, &files);
            self.compared((&old, &new), files, &renamed, &limits, more, budget)
        };
        let mut answer = compared(asking.budget)?;
        if let Some(budget) = asking.verifying() {
            let (open_before, open) = Open::of_impact(&answer.result);
            let heard_before =
                self.verify(&old, &files_before, &open_before, &[(&new, &files)], asking)?;
            let heard = self.verify(&new, &files, &open, &[(&old, &files_before)], asking)?;
            if heard_before.is_new || heard.is_new {
                answer = compared(budget)?;
            }
            let gaps: BTreeSet<_> = heard_before.gaps.into_iter().chain(heard.gaps).collect();
            answer.add_gaps(gaps);
            answer.said = heard.said;
        }
        if asking.texts {
            let Impact { changes, nodes, .. } = &answer.result;
            let changed = changes.iter().filter_map(|change| change.after.as_ref());
            answer.result.fragments = fragments::of(described(changed, nodes), &files);
        }
        Ok(self.with_words(answer, view))
    }

    /// The answer with the view as it was named, and with the programs that gave out over reading files.
    fn with_words<T>(&self, mut answer: Answer<T>, view: &View) -> Answer<T> {
        answer.requested = Requested::Text(view.words().to_owned());
        answer.add_gaps(self.programs.gaps());
        answer
    }

    fn compared(
        &self,
        (old, new): (&Fixed, &Fixed),
        (files_before, files): (&Files<'_>, &Files<'_>),
        renamed: &[(RelativePath, RelativePath)],
        limits: &EngineLimits,
        more: Option<&Continuation>,
        budget: &dyn Budget,
    ) -> Result<Answer<Impact>> {
        let [before, after] = self.readers([old, new])?;
        let mut delta = Delta::between(&before, &after)?;
        let unread = set_unread_apart(&mut delta, (files_before, files), renamed);
        delta.unread = with_another_text(delta.unread, (files_before, files))?;
        delta.closed = closed_directories(files.selection());
        for (old, new) in renamed {
            delta = delta.with_renamed(old, new);
        }
        let base = self.base_of(new, files)?;
        let known = (over(&before, None), over(&after, base.as_ref()));
        // What builds say of local files they said of the commit under them.
        let commit = base.as_ref().filter(|base| !base.is_restored());
        let spoken_of = commit.map_or(&after, Base::reader);
        for path in spoken_of
            .bound_otherwise(&before)
            .map_err(EngineError::from)?
        {
            if base.is_none() || known.1.holds(&path).map_err(EngineError::from)? {
                delta.evidence.push(path);
            }
        }
        let engine = Engine::new(&known.1, budget);
        let before_it = Engine::new(&known.0, budget);
        let mut answer = impact(&before_it, &engine, &delta, limits, more)?;
        let Impact {
            nodes,
            consumers,
            implementations,
            ..
        } = &mut answer.result;
        let uses = consumers.iter().filter(|one| one.side == ViewSide::After);
        let uses = uses.map(|one| &one.link);
        choosing::tell(&engine, &known.1, nodes, uses, implementations)?;
        let untold = unread.into_iter();
        let untold: Vec<_> = untold.filter(|gap| !answer.gaps().contains(gap)).collect();
        answer.add_gaps(untold);
        end(before);
        end(after);
        Ok(answer)
    }
}

/// Takes out of what changed all that comes from a file which both states have and only one of them could
/// read, as one that grew over the limit. What such a file says is neither gone nor new. The two may have
/// it under two paths, which are a pair of `renamed`. Gives the gap of each.
fn set_unread_apart(
    delta: &mut Delta,
    (before, after): (&Files<'_>, &Files<'_>),
    renamed: &[(RelativePath, RelativePath)],
) -> BTreeSet<Gap> {
    let (before, after) = (before.selection(), after.selection());
    let gap_after = |old: &RelativePath| {
        let mut new = renamed.iter().filter(|(from, _)| from == old);
        let own = after.gap_of(old);
        own.or_else(|| new.find_map(|(_, new)| after.gap_of(new)))
    };
    let gap_before = |new: &RelativePath| {
        let mut old = renamed.iter().filter(|(_, to)| to == new);
        let own = before.gap_of(new);
        own.or_else(|| old.find_map(|(old, _)| before.gap_of(old)))
    };
    let mut gaps = BTreeSet::new();
    let mut is_known = |gap: Option<Gap>| {
        let is_known = gap.is_none();
        gaps.extend(gap);
        is_known
    };
    delta.files.retain(|file| {
        is_known(match (&file.before, &file.after) {
            (Some(gone), None) => gap_after(gone),
            (None, Some(new)) => gap_before(new),
            (Some(_), Some(_)) | (None, None) => None,
        })
    });
    let of_manifest = |path: &RelativePath| {
        let is_in = |selection: &Selection| selection.files.contains_key(path);
        let now = (!is_in(after)).then(|| gap_after(path)).flatten();
        now.or_else(|| (!is_in(before)).then(|| gap_before(path)).flatten())
    };
    delta
        .dependencies
        .retain(|(manifest, _)| is_known(of_manifest(manifest)));
    delta
        .configuration
        .retain(|manifest| is_known(of_manifest(manifest)));
    gaps
}

/// Those of some files that do not have the same text in both views, as far as it can be read.
fn with_another_text(
    paths: Vec<RelativePath>,
    views: (&Files<'_>, &Files<'_>),
) -> Result<Vec<RelativePath>> {
    let mut others = Vec::new();
    for path in paths {
        if !have_same_text(views, &path)? {
            others.push(path);
        }
    }
    Ok(others)
}

/// The directories of a view that may not be opened.
fn closed_directories(selection: &Selection) -> Vec<RelativePath> {
    let paths = selection.gaps().filter_map(|gap| gap.path);
    let is_closed = |path: &RelativePath| selection.closed_around(path) == Some(path);
    paths.filter(is_closed).collect()
}

/// The definitions at these addresses, as the answer describes them.
fn described<'a>(
    addresses: impl Iterator<Item = &'a Address>,
    nodes: &'a [Node],
) -> impl Iterator<Item = &'a Node> {
    addresses.filter_map(|address| nodes.iter().find(|node| node.address == *address))
}

/// Ends reading and keeps what was resolved. It only makes the next question faster, and the answer to
/// this one is there: that it could not be kept is no failure of the question.
fn end(reader: Reader) {
    let _ = reader.finish();
}
