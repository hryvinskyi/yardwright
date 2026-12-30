//! The questions to a checkout. Each is asked of the files as they are at that moment.

use yw_code_engine::{Delta, Engine, EngineError, Question, impact};
use yw_code_model::answer::{
    Address, Answer, Exploration, Found, Impact, Node, Requested, TypeAnswer, ViewSide,
};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;
use yw_code_model::reader::{Budget, GraphReader};
use yw_code_store::Reader;

use crate::asking::Asking;
use crate::base::{Base, over};
use crate::error::{Error, Result};
use crate::graph::Graph;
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
        let question = Question::parse(question)?;
        let limits = asking.limits()?;
        let fixed = self.fix(view)?;
        let files = self.files(&fixed)?;
        self.take_in(&fixed, &files)?;
        let (reader, base) = (self.reader(&fixed)?, self.base_of(&fixed, &files)?);
        let known = over(&reader, base.as_ref());
        let engine = Engine::new(&known, asking.budget);
        let mut answer = engine.explore(&question, &[], &limits, asking.more)?;
        let Exploration {
            nodes,
            links,
            implementations,
            ..
        } = &mut answer.result;
        choosing::tell(&engine, &known, nodes, links.iter(), implementations)?;
        end(reader);
        if asking.texts && answer.found() != Found::Ambiguous {
            let Exploration { roots, nodes, .. } = &answer.result;
            let roots = roots.iter().map(|root| &root.address);
            answer.result.fragments = fragments::of(described(roots, nodes), &files);
        }
        Ok(told(answer, view))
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
        let files = self.files(&fixed)?;
        self.take_in(&fixed, &files)?;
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
        Ok(told(answer, view))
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
        self.bring_up_to_date(&old)?;
        let files = self.files(&new)?;
        self.take_in(&new, &files)?;
        let renamed = self.repo.renamed(&base, &new)?;
        let (before, after) = (self.reader(&old)?, self.reader(&new)?);
        let mut delta = Delta::between(&before, &after)?;
        for (old, new) in &renamed {
            delta = delta.with_renamed(old, new);
        }
        let base = self.base_of(&new, &files)?;
        let known = (over(&before, None), over(&after, base.as_ref()));
        // What builds say of local files they said of the commit under them.
        let spoken_of = base.as_ref().map_or(&after, Base::reader);
        for path in spoken_of
            .bound_otherwise(&before)
            .map_err(EngineError::from)?
        {
            if base.is_none() || known.1.holds(&path).map_err(EngineError::from)? {
                delta.evidence.push(path);
            }
        }
        let engine = Engine::new(&known.1, asking.budget);
        let mut answer = impact(
            &Engine::new(&known.0, asking.budget),
            &engine,
            &delta,
            &limits,
            asking.more,
        )?;
        let Impact {
            nodes,
            consumers,
            implementations,
            ..
        } = &mut answer.result;
        let uses = consumers.iter().filter(|one| one.side == ViewSide::After);
        let uses = uses.map(|one| &one.link);
        choosing::tell(&engine, &known.1, nodes, uses, implementations)?;
        end(before);
        end(after);
        if asking.texts {
            let Impact { changes, nodes, .. } = &answer.result;
            let changed = changes.iter().filter_map(|change| change.after.as_ref());
            answer.result.fragments = fragments::of(described(changed, nodes), &files);
        }
        Ok(told(answer, view))
    }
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

fn told<T>(mut answer: Answer<T>, view: &View) -> Answer<T> {
    answer.requested = Requested::Text(view.words().to_owned());
    answer
}
