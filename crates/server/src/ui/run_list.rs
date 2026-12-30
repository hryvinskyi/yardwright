//! `GET /ui/api/runs`: the list of the managed runs of the project's members, for the member who looks
//! through their own, or through everybody's.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::use_cases::ListedRun;
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::listing::{RunQuery, RunShow, RunSort, RunWords};
use yw_domain::run::marks::RunName;
use yw_domain::run::pipeline::PipelinePlace;
use yw_domain::run::turn::RunStands;
use yw_domain::run::{RunKey, RunStanding};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::parse;
use crate::http::AppState;
use crate::ui::links::{LinkContext, PersonView, Place, TicketView};
use crate::ui::moments::{Moment, moment};
use crate::ui::run_marks::MarksView;
use crate::views::reply;

/// How many runs are shown when the request does not say.
const USUAL: usize = 50;

/// How many are shown at most.
const MOST: usize = 500;

/// Which runs a request asks for.
#[derive(Deserialize)]
pub struct Asked {
    whose: Option<String>,
    machine: Option<String>,
    show: Option<String>,
    sort: Option<String>,
    q: Option<String>,
    limit: Option<String>,
}

impl Asked {
    fn query(self) -> Result<RunQuery, ApiError> {
        let words = self.q.as_deref().filter(|q| !q.trim().is_empty());
        Ok(RunQuery {
            everyone: one_of("whose", self.whose.as_deref(), whose)?,
            machine: self.machine.filter(|machine| !machine.is_empty()),
            show: one_of("show", self.show.as_deref(), show)?,
            sort: one_of("sort", self.sort.as_deref(), sort)?,
            words: words
                .map(|words| parse("q", words, RunWords::parse))
                .transpose()?,
            limit: match self.limit.as_deref() {
                Some(limit) => parse("limit", limit, limited)?,
                None => USUAL,
            },
        })
    }
}

/// The value `field` names, or the usual one of its kind when the request does not name it.
fn one_of<T: Default>(
    field: &str,
    named: Option<&str>,
    rule: impl FnOnce(&str) -> Result<T, &'static str>,
) -> Result<T, ApiError> {
    named.map_or_else(|| Ok(T::default()), |named| parse(field, named, rule))
}

fn whose(named: &str) -> Result<bool, &'static str> {
    match named {
        "mine" => Ok(false),
        "all" => Ok(true),
        _ => Err("it is mine or all"),
    }
}

fn show(named: &str) -> Result<RunShow, &'static str> {
    match named {
        "waits" => Ok(RunShow::Standing(RunStands::Waits)),
        "works" => Ok(RunShow::Standing(RunStands::Works)),
        "over" => Ok(RunShow::Standing(RunStands::Over)),
        "archived" => Ok(RunShow::Archived),
        _ => Err("it is waits, works, over or archived"),
    }
}

fn sort(named: &str) -> Result<RunSort, &'static str> {
    match named {
        "changed" => Ok(RunSort::Changed),
        "started" => Ok(RunSort::Started),
        "name" => Ok(RunSort::Name),
        _ => Err("it is changed, started or name"),
    }
}

fn limited(named: &str) -> Result<usize, &'static str> {
    let limit = named.parse().ok();
    limit
        .filter(|limit| (1..=MOST).contains(limit))
        .ok_or("it is a whole number from 1 to 500")
}

/// The answer of `GET /ui/api/runs`.
#[derive(Serialize)]
struct RunsView {
    /// Whether anything can be changed: not in a project that moved to another server or is to be
    /// deleted.
    writable: bool,
    /// The runs, in their order.
    runs: Vec<RunRow>,
    /// Whether there are more of them.
    more: bool,
    /// How many of the viewer's own runs are new to them, whatever was asked for.
    new: usize,
    /// The machine asked for, while the viewer has a run there.
    machine: Option<RunMachine>,
}

/// The item a run was started for.
#[derive(Serialize)]
struct FirstItem {
    id: ItemId,
    ticket: TicketView,
    title: String,
}

/// A run in the list.
#[derive(Serialize)]
struct RunRow {
    /// Its key.
    run: RunKey,
    /// Who runs it.
    holder: PersonView,
    /// Whether that is the viewer.
    mine: bool,
    /// The name its member gave it.
    name: Option<RunName>,
    /// Where it stands.
    #[serde(flatten)]
    standing: RunStanding,
    /// The step of its pipeline it stands on; `None` when it follows the usual order.
    pipeline: Option<PipelinePlace>,
    /// The item it was started for.
    item: Option<FirstItem>,
    /// How many more items it works on.
    more_items: usize,
    /// When it was first reported.
    started_at: Moment,
    /// When its latest report came.
    reported_at: Moment,
    /// What its member keeps of it; only they are told.
    marks: Option<MarksView>,
}

impl RunRow {
    fn of(listed: ListedRun, viewer: &Handle, links: &LinkContext, now: OffsetDateTime) -> Self {
        let ListedRun {
            line,
            holder,
            brief,
        } = listed;
        let mine = holder == *viewer;
        Self {
            holder: PersonView::of(&holder),
            mine,
            marks: mine.then(|| MarksView::of(&line.marks, line.turn)),
            run: line.run,
            name: line.marks.name,
            standing: brief.standing,
            pipeline: brief.pipeline,
            more_items: brief.items.len().saturating_sub(1),
            item: brief.items.into_iter().next().map(|item| FirstItem {
                id: item.id,
                ticket: TicketView::of(item.id, item.reference.as_ref(), links),
                title: item.title,
            }),
            started_at: moment(line.started_at, now),
            reported_at: moment(line.reported_at, now),
        }
    }
}

/// Lists the runs of the caller, or of every member.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a field that breaks its rule.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(asked) = asked?;
    let query = asked.query()?;
    let listed = state.app.list_runs.execute(&actor, &query).await?;
    let me = state.app.me.execute(&actor).await?;
    let links = LinkContext::new(
        me.settings.clone(),
        state.ref_schemes.clone(),
        state.forges.clone(),
        listed.runs.iter().filter_map(|run| {
            let item = run.brief.items.first()?;
            Some((item.id, item.reference.clone(), Place::Kanban))
        }),
    );
    let now = state.clock.now();
    let viewer = &me.member.handle;
    let view = RunsView {
        writable: me.closed.is_none(),
        runs: (listed.runs.into_iter())
            .map(|run| RunRow::of(run, viewer, &links, now))
            .collect(),
        more: listed.more,
        new: listed.new,
        machine: listed.machine,
    };
    Ok(reply(StatusCode::OK, &view))
}
