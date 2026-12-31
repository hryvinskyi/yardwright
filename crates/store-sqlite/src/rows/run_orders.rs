//! The checkouts that listen for their member, and the orders placed for them.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{RunOrderRows, StoreResult};
use yw_domain::area::QualifiedArea;
use yw_domain::commit::CommitSha;
use yw_domain::ids::{ItemId, MemberId, ProjectId, RunOrderId};
use yw_domain::program::ProgramVersion;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::report::MachineId;
use yw_domain::retention::RunOrdersPast;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::listener::{RunListener, RunMachine};
use yw_domain::run::order::{ItemDigest, OrderState, RunOrder, Wanted};
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::start_point::{NewBranchName, OpensAs, StartsFrom};
use yw_domain::run::{RunKey, RunReason};
use yw_domain::session::{CheckoutToken, HostName};

use crate::SqliteTx;
use crate::codec::{Fields, from_name, int, json, name, nanos, opt_nanos};

const LISTENERS: &str = "run_listeners";
const ORDERS: &str = "run_orders";

/// The names of what an order asks, as they are stored.
const START: &str = "start";
const STOP: &str = "stop";
const RESUME: &str = "resume";
const BRING_IN_BASE: &str = "bring_in_base";
const PUBLISH: &str = "publish";
const RETARGET: &str = "retarget";
const GO_ON_FROM: &str = "go_on_from";

/// The columns of an order, in every statement that reads one.
macro_rules! order_columns {
    () => {
        "id, member_id, listener, host, kind, item_id, run, areas, seen, placed_at, taken_at, \
         made_run, refused_at, why, base, profile, pipeline, starts_from, branch, opens, moved, \
         head"
    };
}

fn listener(row: &SqliteRow) -> StoreResult<RunListener> {
    let f = Fields::of(row, LISTENERS);
    let room = f.number("room")?;
    Ok(RunListener {
        member: MemberId(f.number("member_id")?),
        checkout: f.parse("checkout", CheckoutToken::parse)?,
        machine: RunMachine {
            id: f.parse("machine", MachineId::parse)?,
            host: f.parse("host", HostName::parse)?,
        },
        repository: f.parse("repository", RepoId::parse)?,
        room: u32::try_from(room).map_err(|error| f.bad("room", error))?,
        resting: f.json("resting")?,
        lacks: f.json("lacks")?,
        agents: f.opt_json("agents")?,
        pipelines: f.opt_json("pipelines")?,
        answer_only: f.json("answer_only")?,
        shows_setup: f.flag("shows_setup")?,
        takes_commands: f.flag("takes_commands")?,
        names_files: f.flag("names_files")?,
        begins_from: f.flag("begins_from")?,
        ends_and_checks: f.flag("ends_and_checks")?,
        keeps_candidates: f.flag("keeps_candidates")?,
        version: f.opt_parse("version", ProgramVersion::parse)?,
        seen_at: f.time("seen_at")?,
    })
}

fn wanted(f: &Fields<'_>) -> StoreResult<Wanted> {
    match f.text("kind")?.as_str() {
        START => Ok(Wanted::Start {
            item: ItemId(f.number("item_id")?),
            areas: f.json("areas")?,
            seen: f.parse("seen", ItemDigest::parse)?,
            base: f.opt_parse("base", BranchName::parse)?,
            profile: f.opt_parse("profile", ProfileName::parse)?,
            pipeline: f.opt_parse("pipeline", PipelineName::parse)?,
            from: f.opt_json("starts_from")?,
            branch: f.opt_parse("branch", NewBranchName::parse)?,
            opens: f.opt_parse("opens", from_name::<OpensAs>)?,
        }),
        STOP => Ok(Wanted::Stop {
            run: f.parse("run", RunKey::parse)?,
        }),
        RESUME => Ok(Wanted::Resume {
            run: f.parse("run", RunKey::parse)?,
        }),
        BRING_IN_BASE => Ok(Wanted::BringInBase {
            run: f.parse("run", RunKey::parse)?,
        }),
        PUBLISH => Ok(Wanted::Publish {
            run: f.parse("run", RunKey::parse)?,
        }),
        RETARGET => Ok(Wanted::Retarget {
            run: f.parse("run", RunKey::parse)?,
            base: f.parse("base", BranchName::parse)?,
            moved: f.flag("moved")?,
        }),
        GO_ON_FROM => Ok(Wanted::GoOnFrom {
            run: f.parse("run", RunKey::parse)?,
            head: f.parse("head", CommitSha::parse_full)?,
        }),
        other => Err(f.bad("kind", format!("'{other}' is nothing a machine is asked"))),
    }
}

/// What an order asks, as its columns hold it: `None` is NULL.
#[derive(Default)]
struct Asked<'a> {
    kind: &'static str,
    item: Option<i64>,
    run: Option<&'a RunKey>,
    areas: Option<&'a BTreeSet<QualifiedArea>>,
    seen: Option<&'a ItemDigest>,
    base: Option<&'a BranchName>,
    profile: Option<&'a ProfileName>,
    pipeline: Option<&'a PipelineName>,
    from: Option<&'a StartsFrom>,
    branch: Option<&'a NewBranchName>,
    opens: Option<OpensAs>,
    moved: Option<bool>,
    head: Option<&'a CommitSha>,
}

fn asked(wanted: &Wanted) -> StoreResult<Asked<'_>> {
    let about = |kind, run| Asked {
        kind,
        run: Some(run),
        ..Asked::default()
    };
    Ok(match wanted {
        Wanted::Start {
            item,
            areas,
            seen,
            base,
            profile,
            pipeline,
            from,
            branch,
            opens,
        } => Asked {
            kind: START,
            item: Some(int(item.get())?),
            areas: Some(areas),
            seen: Some(seen),
            base: base.as_ref(),
            profile: profile.as_ref(),
            pipeline: pipeline.as_ref(),
            from: from.as_ref(),
            branch: branch.as_ref(),
            opens: *opens,
            ..Asked::default()
        },
        Wanted::Stop { run } => about(STOP, run),
        Wanted::Resume { run } => about(RESUME, run),
        Wanted::BringInBase { run } => about(BRING_IN_BASE, run),
        Wanted::Publish { run } => about(PUBLISH, run),
        Wanted::Retarget { run, base, moved } => Asked {
            base: Some(base),
            moved: Some(*moved),
            ..about(RETARGET, run)
        },
        Wanted::GoOnFrom { run, head } => Asked {
            head: Some(head),
            ..about(GO_ON_FROM, run)
        },
    })
}

fn state(f: &Fields<'_>) -> StoreResult<OrderState> {
    match (f.opt_time("taken_at")?, f.opt_time("refused_at")?) {
        (None, None) => Ok(OrderState::Waiting),
        (Some(at), None) => Ok(OrderState::Taken {
            at,
            run: f.opt_parse("made_run", RunKey::parse)?,
        }),
        (None, Some(at)) => Ok(OrderState::Refused {
            at,
            why: f.parse("why", RunReason::parse)?,
        }),
        (Some(_), Some(_)) => Err(f.bad("refused_at", "an order is taken or refused, not both")),
    }
}

fn order(row: &SqliteRow) -> StoreResult<RunOrder> {
    let f = Fields::of(row, ORDERS);
    Ok(RunOrder {
        id: RunOrderId(f.number("id")?),
        member: MemberId(f.number("member_id")?),
        listener: f.parse("listener", CheckoutToken::parse)?,
        host: f.parse("host", HostName::parse)?,
        wanted: wanted(&f)?,
        placed_at: f.time("placed_at")?,
        state: state(&f)?,
    })
}

#[async_trait]
impl RunOrderRows for SqliteTx {
    async fn run_listeners_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<RunListener>> {
        let statement = sqlx::query(
            "SELECT member_id, checkout, machine, host, repository, room, resting, seen_at, lacks, \
             agents, pipelines, shows_setup, takes_commands, names_files, begins_from, \
             ends_and_checks, version, answer_only, keeps_candidates FROM run_listeners \
             WHERE project_id = ?1 AND member_id = ?2 ORDER BY checkout",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(listener).collect()
    }

    async fn save_run_listener(
        &mut self,
        project: ProjectId,
        listener: &RunListener,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO run_listeners (project_id, member_id, checkout, machine, host, \
             repository, room, resting, seen_at, lacks, agents, pipelines, shows_setup, \
             takes_commands, names_files, begins_from, ends_and_checks, version, answer_only, \
             keeps_candidates) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
             ?18, ?19, ?20) \
             ON CONFLICT (project_id, member_id, checkout) DO UPDATE SET \
             machine = excluded.machine, host = excluded.host, \
             repository = excluded.repository, room = excluded.room, \
             resting = excluded.resting, seen_at = excluded.seen_at, \
             lacks = excluded.lacks, agents = excluded.agents, \
             pipelines = excluded.pipelines, shows_setup = excluded.shows_setup, \
             takes_commands = excluded.takes_commands, names_files = excluded.names_files, \
             begins_from = excluded.begins_from, \
             ends_and_checks = excluded.ends_and_checks, version = excluded.version, \
             answer_only = excluded.answer_only, \
             keeps_candidates = excluded.keeps_candidates",
        )
        .bind(int(project.get())?)
        .bind(int(listener.member.get())?)
        .bind(listener.checkout.as_str())
        .bind(listener.machine.id.as_str())
        .bind(listener.machine.host.as_str())
        .bind(listener.repository.as_str())
        .bind(i64::from(listener.room))
        .bind(json(&listener.resting)?)
        .bind(nanos(listener.seen_at)?)
        .bind(json(&listener.lacks)?)
        .bind(listener.agents.as_ref().map(json).transpose()?)
        .bind(listener.pipelines.as_ref().map(json).transpose()?)
        .bind(listener.shows_setup)
        .bind(listener.takes_commands)
        .bind(listener.names_files)
        .bind(listener.begins_from)
        .bind(listener.ends_and_checks)
        .bind(listener.version.as_ref().map(ProgramVersion::as_str))
        .bind(json(&listener.answer_only)?)
        .bind(listener.keeps_candidates);
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_run_listener(
        &mut self,
        project: ProjectId,
        member: MemberId,
        checkout: &CheckoutToken,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM run_listeners \
             WHERE project_id = ?1 AND member_id = ?2 AND checkout = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(checkout.as_str());
        self.run(statement).await?;
        Ok(())
    }

    async fn run_order(
        &mut self,
        project: ProjectId,
        id: RunOrderId,
    ) -> StoreResult<Option<RunOrder>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            order_columns!(),
            " FROM run_orders WHERE project_id = ?1 AND id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(order)
            .transpose()
    }

    async fn run_orders_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<RunOrder>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            order_columns!(),
            " FROM run_orders WHERE project_id = ?1 AND member_id = ?2 ORDER BY placed_at, id"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(order).collect()
    }

    async fn save_run_order(&mut self, project: ProjectId, order: &RunOrder) -> StoreResult<()> {
        let asked = asked(&order.wanted)?;
        let (taken_at, made_run, refused_at, why) = match &order.state {
            OrderState::Waiting => (None, None, None, None),
            OrderState::Taken { at, run } => (Some(*at), run.as_ref(), None, None),
            OrderState::Refused { at, why } => (None, None, Some(*at), Some(why)),
        };
        let statement = sqlx::query(
            "INSERT INTO run_orders (id, project_id, member_id, listener, host, kind, item_id, \
             run, areas, seen, placed_at, taken_at, made_run, refused_at, why, base, profile, pipeline, \
             starts_from, branch, opens, moved, head) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
             ?18, ?19, ?20, ?21, ?22, ?23) \
             ON CONFLICT (id) DO UPDATE SET project_id = excluded.project_id, \
             member_id = excluded.member_id, listener = excluded.listener, \
             host = excluded.host, kind = excluded.kind, item_id = excluded.item_id, \
             run = excluded.run, areas = excluded.areas, seen = excluded.seen, \
             placed_at = excluded.placed_at, taken_at = excluded.taken_at, \
             made_run = excluded.made_run, refused_at = excluded.refused_at, \
             why = excluded.why, base = excluded.base, profile = excluded.profile, \
             pipeline = excluded.pipeline, starts_from = excluded.starts_from, \
             branch = excluded.branch, opens = excluded.opens, moved = excluded.moved, \
             head = excluded.head",
        )
        .bind(int(order.id.get())?)
        .bind(int(project.get())?)
        .bind(int(order.member.get())?)
        .bind(order.listener.as_str())
        .bind(order.host.as_str())
        .bind(asked.kind)
        .bind(asked.item)
        .bind(asked.run.map(RunKey::as_str))
        .bind(json(asked.areas.unwrap_or(&BTreeSet::new()))?)
        .bind(asked.seen.map(ItemDigest::as_str))
        .bind(nanos(order.placed_at)?)
        .bind(opt_nanos(taken_at)?)
        .bind(made_run.map(RunKey::as_str))
        .bind(opt_nanos(refused_at)?)
        .bind(why.map(RunReason::as_str))
        .bind(asked.base.map(BranchName::as_str))
        .bind(asked.profile.map(ProfileName::as_str))
        .bind(asked.pipeline.map(PipelineName::as_str))
        .bind(asked.from.map(json).transpose()?)
        .bind(asked.branch.map(NewBranchName::as_str))
        .bind(asked.opens.as_ref().map(name).transpose()?)
        .bind(asked.moved)
        .bind(asked.head.map(CommitSha::as_str));
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_run_order(&mut self, project: ProjectId, id: RunOrderId) -> StoreResult<()> {
        let statement = sqlx::query("DELETE FROM run_orders WHERE project_id = ?1 AND id = ?2")
            .bind(int(project.get())?)
            .bind(int(id.get())?);
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_old_run_orders(
        &mut self,
        project: ProjectId,
        past: &RunOrdersPast,
    ) -> StoreResult<()> {
        let orders = sqlx::query(
            "DELETE FROM run_orders WHERE project_id = ?1 AND (refused_at < ?2 OR taken_at < ?3 \
             OR (refused_at IS NULL AND taken_at IS NULL AND placed_at < ?4))",
        )
        .bind(int(project.get())?)
        .bind(nanos(past.refused)?)
        .bind(nanos(past.taken)?)
        .bind(nanos(past.placed)?);
        self.run(orders).await?;
        let listeners =
            sqlx::query("DELETE FROM run_listeners WHERE project_id = ?1 AND seen_at < ?2")
                .bind(int(project.get())?)
                .bind(nanos(past.heard)?);
        self.run(listeners).await?;
        Ok(())
    }

    async fn delete_run_orders_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        for statement in [
            "DELETE FROM run_orders WHERE project_id = ?1 AND member_id = ?2",
            "DELETE FROM run_listeners WHERE project_id = ?1 AND member_id = ?2",
        ] {
            let statement = sqlx::query(statement)
                .bind(int(project.get())?)
                .bind(int(member.get())?);
            self.run(statement).await?;
        }
        Ok(())
    }
}
