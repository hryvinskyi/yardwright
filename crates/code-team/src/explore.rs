//! Questions about one state of the code.

use time::Duration;

use yw_app::Actor;
use yw_code_engine::{Engine, EngineError, Federation, Likely, Question};
use yw_code_model::answer::{Exploration, Found, Requested, TypeAnswer};
use yw_code_model::reader::GraphReader as _;

use crate::asking::{Asking, limits};
use crate::asks::{At, ExploreAsk, TeamAnswer, TypeAsk};
use crate::blocking::{Lane, done};
use crate::branches::DefaultBranch;
use crate::continuing::{Begun, Bond, place};
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::fragments;
use crate::meaning::{Compares, Probe};
use crate::shelf::is_branch;

/// How much of the time of a question stays for the answer when definitions are compared by
/// meaning.
const ANSWER_TIME: Duration = Duration::seconds(1);

/// Tells what stands around the definitions that a question names, in one repository or going on into
/// the others that the member reads.
pub struct ExploreTeam {
    deps: Dependencies,
}

impl ExploreTeam {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Answers a question.
    ///
    /// # Errors
    /// [`CodeError::NoRepository`] for a repository that the member may not read as for one that is not
    /// there; [`CodeError::NoBranch`] and [`CodeError::NoRevision`] when nothing is published of the
    /// place; [`CodeError::ViewExpired`], [`CodeError::ScopeChanged`] and [`CodeError::Continuation`]
    /// when the answer cannot be gone on with; others when the question cannot be answered.
    pub async fn execute(
        &self,
        actor: &Actor,
        ask: ExploreAsk,
    ) -> Result<TeamAnswer<Exploration>, CodeError> {
        let asking = Asking::begin(&self.deps, actor, &ask.repository).await?;
        let begin = self.deps.clock.now();
        let begun = Begun::of(ask.more.as_ref())?;
        let probe = Probe::of(&self.deps, &ask.question, begun).await;
        // The model's time is the question's, and the wait for a turn is not.
        let spent = self.deps.clock.now() - begin;
        let answer = move || explore(&asking, &ask, &probe, spent);
        done(&*self.deps.blocking, Lane::Read, answer).await
    }
}

fn explore(
    asking: &Asking,
    ask: &ExploreAsk,
    probe: &Probe,
    spent: Duration,
) -> Result<TeamAnswer<Exploration>, CodeError> {
    let branch = asking.default_of(&ask.at)?;
    let words = words(&ask.at, branch.as_ref());
    let across = ask.across.as_ref();
    let bond = Bond {
        scope: asking.scope.digest(),
        asked: place(&asking.repo, &["explore", &words], across),
    };
    let resumed = ask.more.as_ref().map(|more| bond.open(more)).transpose()?;
    let (home, others) = match &resumed {
        Some(resumed) => {
            let home = asking.found_again(resumed.snapshots.first(), is_branch)?;
            let others = resumed.snapshots.get(1..).unwrap_or_default();
            let others = asking.others_again(across, others)?;
            asking.lend(others.refs().chain([&home]))?;
            (home, others)
        }
        None => (asking.choose(&ask.at)?, asking.others(across)?),
    };

    let question = Question::parse(&ask.question)?;
    let limits = limits(ask.depth, ask.limit, ask.bytes)?;
    let budget = asking.deadline_without(spent);
    let comparing = asking.deadline_without(spent + ANSWER_TIME);
    let graph = asking.open(&home)?;
    let graphs = others.open(asking)?;
    let seen = asking.seen(&*graph)?;
    let beside = graphs.iter().map(|graph| asking.seen(&**graph));
    let beside = beside.collect::<Result<Vec<_>, _>>()?;
    let engine = Engine::new(&seen, &budget).within(&asking.scope);
    let begun = resumed
        .as_ref()
        .map_or(Begun::Here, |resumed| resumed.begun);
    let compares = Compares {
        vectors: &*asking.deps.vectors,
        snapshot: &home,
        scope: &asking.scope,
        budget: &comparing,
    };
    let (likeness, is_cut) = match engine.by_words(&question) {
        Ok(None) => (None, false),
        Ok(Some(found)) => {
            let likeness = compares.likeness(&found.definitions, probe, begun)?;
            (Some(likeness), found.is_cut)
        }
        // The time is over for the answer too, which tells what it has.
        Err(EngineError::Stopped(_)) if !matches!(begun, Begun::ByMeaning(_)) => (None, false),
        Err(error) => return Err(error.into()),
    };
    let joined = likeness.as_ref().and_then(|found| found.joined.as_deref());
    let likely = joined.map_or(Likely::Own, |definitions| Likely::Given {
        definitions,
        is_cut,
    });
    let federation = others.without(Federation::new(engine, beside.iter().collect())?);
    let more = resumed.as_ref().map(|resumed| &resumed.inner);
    let mut answer = federation.explore(&question, likely, &limits, more)?;

    answer.requested = Requested::Text(words);
    if let Some(inner) = answer.more.take() {
        asking.lend_if_there(others.refs().chain([&home]))?;
        let mark = likeness.as_ref().and_then(|found| found.mark);
        answer.more = Some(bond.seal(&inner, mark));
    }
    if let Some(found) = likeness {
        answer.result.meaning = Some(found.state);
        answer.result.meaning_left_out = found.left_out;
    }
    // Of definitions that only may be meant, no text is shown before one of them is chosen.
    if answer.found() != Found::Ambiguous {
        let snapshots = others.snapshots.iter().map(|(repo, at)| (repo, at));
        let shown = asking.shown(snapshots.chain([(&asking.repo, &home)]));
        let roots = answer.result.roots.iter().map(|root| &root.address);
        answer.result.fragments = fragments::of(roots, &shown, &*asking.deps.reads)?;
    }
    Ok(TeamAnswer { branch, answer })
}

/// Tells which type stands at a place.
pub struct TypeInTeam {
    deps: Dependencies,
}

impl TypeInTeam {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Answers a question.
    ///
    /// # Errors
    /// [`CodeError::NoRepository`], [`CodeError::NoBranch`] and [`CodeError::NoRevision`] as
    /// [`ExploreTeam::execute`]; [`CodeError::NoSuchPlace`] when the file has no such line or column;
    /// others when the question cannot be answered.
    pub async fn execute(
        &self,
        actor: &Actor,
        ask: TypeAsk,
    ) -> Result<TeamAnswer<TypeAnswer>, CodeError> {
        let asking = Asking::begin(&self.deps, actor, &ask.repository).await?;
        let blocking = &*self.deps.blocking;
        done(blocking, Lane::Read, move || type_there(&asking, &ask)).await
    }
}

fn type_there(asking: &Asking, ask: &TypeAsk) -> Result<TeamAnswer<TypeAnswer>, CodeError> {
    let branch = asking.default_of(&ask.at)?;
    let graph = asking.open(&asking.choose(&ask.at)?)?;
    let seen = asking.seen(&*graph)?;
    let file = seen.file(&ask.path)?;
    let file = file.ok_or_else(|| EngineError::NoSuchFile(ask.path.clone()))?;
    let offset = file.lines.offset(ask.place);
    let offset = offset.ok_or_else(|| CodeError::NoSuchPlace {
        path: ask.path.clone(),
        place: ask.place,
    })?;
    let budget = asking.deadline();
    let engine = Engine::new(&seen, &budget).within(&asking.scope);
    let mut answer = engine.type_at(&ask.path, offset)?;
    answer.requested = Requested::Text(words(&ask.at, branch.as_ref()));
    Ok(TeamAnswer { branch, answer })
}

/// The words for a place.
fn words(at: &At, default: Option<&DefaultBranch>) -> String {
    match at {
        At::Default => default.map_or_else(String::new, |branch| branch.name.to_string()),
        At::Branch(branch) => branch.to_string(),
        At::Revision(revision) => revision.to_string(),
    }
}
