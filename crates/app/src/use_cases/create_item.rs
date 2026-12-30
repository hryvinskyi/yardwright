//! Creating a work item, or finding the one its reference or import key already names; a member's
//! new work first answers how it relates to each open item similar to it.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_domain::event::{EventKind, ItemCreated};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::ItemId;
use yw_domain::item::{
    ChangeReason, ExternalRef, ItemRepository, ItemStatus, LinkKind, Listed, NameList, Priority,
    SendingKey, Severity, SimilarAnswer, Stage, Summary, Title, decide_create_item,
};
use yw_domain::label::LabelName;
use yw_domain::member::ExternalLogin;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::settings::{ItemLists, ProjectSettings};
use yw_domain::tracker::{Publication, PublishCase, PublishDecision, decide_publish};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::named::{NamedItem, Names};
use crate::outbox;
use crate::ports::{
    Clock, EventNotifier, IdGen, ItemScope, ItemSimilarity, SimilarTo, Store, UsableToken,
};
use crate::publishing::{Held, Hold, IssueState, OnTokenRefused, Plan, Publisher};
use crate::records::{FollowedBy, ItemRecord, SourceKey};
use crate::use_cases::labels::{Labelling, labelled};
use crate::use_cases::link_items::record_link;
use crate::use_cases::lookups::existing_item;
use crate::use_cases::open_queue::OpenQueue;
use crate::work::Work;

/// The most open items a creation asks about.
pub const MOST_ASKED: usize = 5;

/// A member's answer about one open item found similar to the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answered {
    /// The open item.
    pub item: ItemId,
    /// How the new item relates to it.
    pub answer: SimilarAnswer,
}

/// Whether a creation asks about the open items similar to the new one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SimilarityCheck {
    /// It asks, when the creation is one that asks at all.
    #[default]
    Ask,
    /// It does not, for this reason: a scripted creation that removes duplicates by a pass of its
    /// own. Only an admin skips the question.
    Skip(ChangeReason),
}

/// The item to create, the names of its listed fields as a person gives them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateItemInput {
    /// Its reference in an outside tracker; an item without one is local.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// How soon it should be done; the default priority when `None`. It decides where the item
    /// is placed in the queue.
    pub priority: Option<Priority>,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// Its module, one of those the project's settings list.
    pub module: Option<String>,
    /// Where its symptom was reported, one of the environments the project's settings list.
    pub environment: Option<String>,
    /// The kind of work it is, one of those the project's settings list.
    pub work_type: Option<String>,
    /// What it is about; empty for none.
    pub summary: Summary,
    /// The item it is part of.
    pub parent: Option<ItemId>,
    /// Its labels, each one of the project's.
    pub labels: BTreeSet<LabelName>,
    /// The key of the write that creates it: the item a key was given to is answered as it is, so a
    /// script run twice creates each item once. A script's key only an admin gives.
    pub import_key: Option<SourceKey>,
    /// The repository it belongs to, by its id (`api`) or its remote's path (`acme/api`): one the
    /// project lists, and the one its reference names when that names one.
    pub repo: Option<String>,
    /// Whether its creator asks for it to be published in the tracker at once, whatever the
    /// project's rule for publishing says.
    pub publish: bool,
    /// The answers about the open items similar to it.
    pub answers: Vec<Answered>,
    /// Whether the open items similar to it are asked about.
    pub similarity: SimilarityCheck,
}

impl CreateItemInput {
    /// An item with this reference and title and nothing else set.
    pub fn new(external_ref: Option<ExternalRef>, title: Title) -> Self {
        Self {
            external_ref,
            title,
            priority: None,
            severity: None,
            module: None,
            environment: None,
            work_type: None,
            summary: Summary::default(),
            parent: None,
            labels: BTreeSet::new(),
            import_key: None,
            repo: None,
            publish: false,
            answers: Vec::new(),
            similarity: SimilarityCheck::Ask,
        }
    }

    /// Whether a script creates it, and no member by hand.
    fn is_scripted(&self) -> bool {
        let key = self.import_key.as_ref();
        key.is_some_and(|key| !key.is_of_sending())
    }

    /// The answer given about `item`, when one was.
    fn answer_about(&self, item: ItemId) -> Option<SimilarAnswer> {
        self.answers
            .iter()
            .find(|answered| answered.item == item)
            .map(|answered| answered.answer)
    }
}

/// What a creation did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateOutcome {
    /// It created the item.
    Created,
    /// The item its import key or reference names existed; it is answered as it is.
    Existing,
    /// Its creator answered that an open item is the same work; that item is answered, and
    /// nothing is created.
    Same,
}

/// The item a creation created or answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedItem {
    /// The item, with its local id and its creator's handle.
    pub item: NamedItem,
    /// What the creation did.
    pub outcome: CreateOutcome,
    /// The item it is part of: for one found rather than created, what it was part of before.
    pub parent: Option<ItemId>,
    /// Its labels: for one found rather than created, those it had before.
    pub labels: BTreeSet<LabelName>,
    /// The new item's issue, when the creation published it or filed its opening; `None` when
    /// the creation does not publish it, and for an item answered as it is.
    pub issue: Option<IssueState>,
}

/// A member's token, read before the creation's transaction opens, for an item whose issue is
/// opened while they wait.
struct Ready {
    token: UsableToken,
    login: Option<ExternalLogin>,
}

/// What the creation's transaction did about the new item's issue.
enum Opening {
    /// Nothing.
    Nothing,
    /// It filed the opening for the worker.
    Filed,
    /// It filed the opening as held, for the call that follows.
    Held(Held),
}

impl CreatedItem {
    /// Whether this call created the item.
    pub fn created(&self) -> bool {
        self.outcome == CreateOutcome::Created
    }
}

/// An open item similar to a new one, which its creator is asked about.
#[derive(Debug, Clone, PartialEq)]
pub struct SimilarCandidate {
    /// Its id.
    pub item: ItemId,
    /// Its reference in an outside tracker.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// What it is about.
    pub summary: Summary,
    /// Its claim state.
    pub status: ItemStatus,
    /// How far its work got.
    pub stage: Stage,
    /// How alike it is: higher is more alike, comparable only within one answer.
    pub score: f64,
}

/// Creates a work item. Idempotent on the import key and the reference: an item that exists with
/// the same import key, or else the same reference, is returned as it is, before anything else is
/// asked, so a client resolves a reference to its local id by creating it and a retried creation
/// finds what the first one made. A person's item in a repository the project does not list is
/// refused; the importer's is accepted. A new item is placed in the queue after the last open item
/// of the same or a higher priority, and before the next.
///
/// A member's new local work is compared with the project's open items first, before any
/// transaction opens, since finding them may embed the title: up to [`MOST_ASKED`] similar ones
/// must each be answered (`same`, `follow_up`, `sibling`, `twin` or `differs`) or nothing is
/// created and the refusal lists those still unanswered. An answer about an item no longer found
/// similar is ignored. `same` creates nothing and answers that item, the most similar one when
/// several are answered so; every other answer is stored as a link of the new item in the
/// transaction that creates it. An item that names a reference is not compared: it mirrors a
/// record that exists elsewhere already, whose duplicates were that tracker's to find. Nor is the
/// importer's, nor an admin's that skips the question with a reason, which the creation's event
/// keeps.
///
/// In a project that writes to a tracker, a member's new local work that the project's rule
/// publishes at once, or that its creator asks to publish, gets its issue while they wait: their
/// token is read first, and a member with no usable token, or whose token is paused, creates
/// nothing; the item is created with its opening filed as held, the issue is opened outside any
/// transaction, and a second transaction stores its reference. When that call fails the item
/// stays, unpublished, and its opening is left to the worker. Every other creation the rule
/// publishes — the importer's, an admin's scripted one — files its opening for the worker in the
/// transaction that creates the item.
///
/// A person follows the item they create, unless they name a reference or a script creates it: such
/// an item mirrors work that somebody else described.
pub struct CreateItem {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
    similarity: Arc<dyn ItemSimilarity>,
    publisher: Publisher,
}

impl CreateItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
            similarity: deps.similarity.clone(),
            publisher: Publisher::new(deps),
        }
    }

    /// Creates the item, or finds it.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an import key, or a skipped similarity check, from anyone but an
    /// admin, and for an import key kept for what members send; [`AppError::SimilarItems`] naming the similar open items still unanswered;
    /// [`AppError::UnlistedRepository`] for a repository the project does not list;
    /// [`AppError::Create`] for a person naming an unlisted repository by reference, or a
    /// reference naming another repository than the one asked for; [`AppError::Item`] for a
    /// listed field naming what the project's list does not hold; [`AppError::Label`] for a label the
    /// project does not have, and for more than an item may have; [`crate::TrackerRefused`] when
    /// a member's item is published at once and they have no usable token or theirs is paused;
    /// [`AppError::NotFound`] for a parent the project has no item of; [`AppError::Store`] when the
    /// store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: CreateItemInput,
    ) -> Result<CreatedItem, AppError> {
        if let Some(key) = &input.import_key {
            actor.require_admin()?;
            if key.is_of_sending() {
                return Err(AppError::Forbidden);
            }
        }
        self.find_or_create(actor, input).await
    }

    /// Creates the item under a key of the sending, which a member gives to each item they send: the
    /// same key sent again, after an answer that was lost, answers the item it made.
    ///
    /// # Errors
    /// As [`CreateItem::execute`]; [`AppError::Forbidden`] for an integration, and for an item that
    /// has an import key too.
    pub async fn execute_sent(
        &self,
        actor: &Actor,
        mut input: CreateItemInput,
        key: &SendingKey,
    ) -> Result<CreatedItem, AppError> {
        actor.require_person()?;
        if input.import_key.is_some() {
            return Err(AppError::Forbidden);
        }
        input.import_key = Some(SourceKey::of_new_item(actor.member, key));
        self.find_or_create(actor, input).await
    }

    async fn find_or_create(
        &self,
        actor: &Actor,
        input: CreateItemInput,
    ) -> Result<CreatedItem, AppError> {
        if matches!(input.similarity, SimilarityCheck::Skip(_)) {
            actor.require_admin()?;
        }
        if !input.labels.is_empty() {
            actor.require_person()?;
        }
        if let Some(found) = self.found(actor, &input).await? {
            return Ok(found);
        }
        let similar = if asks(actor, &input) {
            self.similar(actor, &input.title).await?
        } else {
            Vec::new()
        };
        if let Some(same) = similar
            .iter()
            .find(|candidate| input.answer_about(candidate.item) == Some(SimilarAnswer::Same))
        {
            return self.same(actor, same.item).await;
        }
        let unanswered: Vec<SimilarCandidate> = similar
            .iter()
            .filter(|candidate| input.answer_about(candidate.item).is_none())
            .cloned()
            .collect();
        if !unanswered.is_empty() {
            return Err(AppError::SimilarItems {
                similar: unanswered,
            });
        }
        let links: Vec<(ItemId, LinkKind)> = similar
            .iter()
            .filter_map(|candidate| {
                let answer = input.answer_about(candidate.item)?;
                answer.link().map(|kind| (candidate.item, kind))
            })
            .collect();
        self.create(actor, input, &links).await
    }

    /// The item the input's import key or reference names, read before anything is asked.
    async fn found(
        &self,
        actor: &Actor,
        input: &CreateItemInput,
    ) -> Result<Option<CreatedItem>, AppError> {
        if input.import_key.is_none() && input.external_ref.is_none() {
            return Ok(None);
        }
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let Some(found) = existing(&mut work, input).await? else {
            return Ok(None);
        };
        let found = as_it_is(&mut work, actor, found, CreateOutcome::Existing).await?;
        Ok(Some(found))
    }

    /// The open items similar to `title`, most similar first, as the creator is asked about them.
    async fn similar(
        &self,
        actor: &Actor,
        title: &Title,
    ) -> Result<Vec<SimilarCandidate>, AppError> {
        let project = actor.project;
        let found = self
            .similarity
            .similar(
                project,
                &SimilarTo::Text(title.as_str().to_owned()),
                ItemScope::Open,
                MOST_ASKED,
            )
            .await?;
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let mut candidates = Vec::with_capacity(found.len());
        for similar in found {
            if let Some(state) = work.item_state(project, similar.item).await? {
                candidates.push(SimilarCandidate {
                    item: similar.item,
                    external_ref: state.external_ref,
                    title: state.title,
                    summary: state.summary,
                    status: state.status,
                    stage: state.stage,
                    score: similar.score,
                });
            }
        }
        Ok(candidates)
    }

    /// The open item answered the same work as the new one.
    async fn same(&self, actor: &Actor, item: ItemId) -> Result<CreatedItem, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let record = work
            .item(actor.project, item)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(item)))?;
        as_it_is(&mut work, actor, record, CreateOutcome::Same).await
    }

    /// The member's token, read before anything is created, when the new item is a member's local
    /// work whose issue the project's rule opens at once or its creator asks for.
    ///
    /// # Errors
    /// [`crate::TrackerRefused::NoToken`] when the member has no usable token; the creation's
    /// refusal of the repository it names; [`AppError::Store`] when the store fails.
    async fn ready(
        &self,
        actor: &Actor,
        input: &CreateItemInput,
    ) -> Result<Option<Ready>, AppError> {
        if !asks(actor, input) || input.is_scripted() || !self.publisher.connected() {
            return Ok(None);
        }
        let mut read = Work::begin_reading_for(&*self.store, actor).await?;
        let settings = self.publisher.settings(&mut read).await?;
        let Some(tracker) = settings.tracker() else {
            return Ok(None);
        };
        let repository = self.repository(actor, &settings, input)?;
        let case = PublishCase {
            publication: &Publication::Unpublished,
            stage: Stage::Open,
            claiming: false,
            severity: input.severity,
            asked: input.publish,
            repository: &repository,
        };
        if !matches!(decide_publish(&case, tracker), PublishDecision::Now(_)) {
            return Ok(None);
        }
        let handle = Names::load(&mut read).await?.handle(actor.member)?;
        drop(read);
        let token = self.publisher.usable_token(actor, &handle).await?;
        let login = self.publisher.login(actor).await?;
        Ok(Some(Ready { token, login }))
    }

    /// The repository the new item belongs to, as the settings and its reference say.
    ///
    /// # Errors
    /// [`AppError::UnlistedRepository`] for a repository the project does not list;
    /// [`AppError::Create`] for a person naming an unlisted repository by reference, or a
    /// reference naming another repository than the one asked for.
    fn repository(
        &self,
        actor: &Actor,
        settings: &ProjectSettings,
        input: &CreateItemInput,
    ) -> Result<ItemRepository, AppError> {
        let asked = input
            .repo
            .as_deref()
            .map(|text| {
                settings
                    .repo_named(text)
                    .map(|repo| repo.id.clone())
                    .ok_or_else(|| AppError::UnlistedRepository {
                        repo: text.to_owned(),
                    })
            })
            .transpose()?;
        Ok(decide_create_item(
            input.external_ref.as_ref(),
            actor.role,
            settings,
            &self.ref_schemes,
        )?
        .asked(asked)?)
    }

    /// Creates the item, linked to each item in `links`, in one transaction, then opens its issue
    /// when the transaction filed its opening as held; an item a concurrent creation made with
    /// the same import key or reference is answered instead.
    async fn create(
        &self,
        actor: &Actor,
        input: CreateItemInput,
        links: &[(ItemId, LinkKind)],
    ) -> Result<CreatedItem, AppError> {
        let ready = self.ready(actor, &input).await?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        if let Some(found) = existing(&mut work, &input).await? {
            return as_it_is(&mut work, actor, found, CreateOutcome::Existing).await;
        }
        if let Some(parent) = input.parent {
            existing_item(&mut work, parent).await?;
        }
        let settings = work.project_settings(&self.hot_rules).await?;
        let repository = self.repository(actor, &settings, &input)?;
        let lists = settings.lists();
        let module = listed(input.module.as_deref(), lists)?;
        let environment = listed(input.environment.as_deref(), lists)?;
        let work_type = listed(input.work_type.as_deref(), lists)?;
        let made_by_hand = input.external_ref.is_none() && !input.is_scripted();
        let labelling = Labelling {
            add: input.labels,
            remove: BTreeSet::new(),
        };
        let labels = labelled(&mut work, None, &labelling).await?;
        let mut item = ItemRecord::new(
            ItemId(self.ids.next()),
            input.external_ref,
            input.title,
            repository,
            actor.member,
            now,
        );
        if let Some(priority) = input.priority {
            item.priority = priority;
        }
        let rank = OpenQueue::load(&mut work).await?.place(item.priority)?;
        work.insert_item(actor.project, &item).await?;
        let mut state = work
            .item_state(actor.project, item.id)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(item.id)))?;
        state.rank = rank;
        state.severity = input.severity;
        state.module = module;
        state.environment = environment;
        state.work_type = work_type;
        state.summary = input.summary;
        state.parent = input.parent;
        state.labels = labels;
        work.save_item_state(actor.project, &state).await?;
        if let Some(key) = &input.import_key {
            work.set_item_import_key(actor.project, item.id, key)
                .await?;
        }
        work.record(
            now,
            EventKind::ItemCreated(ItemCreated {
                item: item.id,
                external_ref: item.external_ref.clone(),
                title: item.title.clone(),
                by: actor.member,
                similar_unchecked: match input.similarity {
                    SimilarityCheck::Skip(reason) => Some(reason),
                    SimilarityCheck::Ask => None,
                },
                parent: input.parent,
            }),
        )
        .await?;
        for (to, kind) in links {
            record_link(&mut work, item.id, *to, *kind, actor.member, now).await?;
        }
        if made_by_hand && actor.role.is_person() {
            work.follow(actor.project, item.id, actor.member, FollowedBy::Deed)
                .await?;
        }
        let plan = self
            .publisher
            .plan(&mut work, actor, &settings, &state, false, input.publish)
            .await?;
        let opening = match (plan, ready) {
            (Plan::Nothing, _) => Opening::Nothing,
            (Plan::Pending, _) => Opening::Filed,
            (Plan::Due(due), Some(ready)) => {
                match self
                    .publisher
                    .file_in(&mut work, due, ready.token, ready.login)
                    .await?
                {
                    Hold::Held(held) => Opening::Held(held),
                    Hold::Pending => Opening::Filed,
                    Hold::Published(_) => Opening::Nothing,
                }
            }
            (Plan::Due(due), None) => {
                let author = actor.role.is_person().then_some(actor.member);
                outbox::open_later(
                    &mut *work,
                    actor.project,
                    item.id,
                    due.into_issue(),
                    author,
                    now,
                )
                .await?;
                Opening::Filed
            }
        };
        let named = Names::load(&mut work).await?.item(item.clone())?;
        work.commit(&*self.notifier).await?;
        let (item, issue) = match opening {
            Opening::Nothing => (named, None),
            Opening::Filed => (named, Some(IssueState::Pending)),
            Opening::Held(held) => self.open(actor, &held, item.id, named).await?,
        };
        Ok(CreatedItem {
            item,
            outcome: CreateOutcome::Created,
            parent: input.parent,
            labels: state.labels,
            issue,
        })
    }

    /// Opens the held issue of the new item `id`, named `named` until then, and answers the item
    /// as it is after: with its reference when the issue was opened, unpublished and its issue
    /// pending when the call failed.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    async fn open(
        &self,
        actor: &Actor,
        held: &Held,
        id: ItemId,
        named: NamedItem,
    ) -> Result<(NamedItem, Option<IssueState>), AppError> {
        let opened = match self.publisher.call(held).await {
            Ok(opened) => opened,
            Err(error) => {
                let refusal = self
                    .publisher
                    .record_failed(actor, held, &error, OnTokenRefused::Wait)
                    .await?;
                tracing::info!(
                    code = refusal.code(),
                    "a new item's issue is left to the worker"
                );
                return Ok((named, Some(IssueState::Pending)));
            }
        };
        let mut work = Work::begin_for(&*self.store, actor).await?;
        self.publisher
            .record_opened(&mut work, held, &opened)
            .await?;
        let record = work
            .item(actor.project, id)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(id)))?;
        let named = Names::load(&mut work).await?.item(record)?;
        work.commit(&*self.notifier).await?;
        self.publisher.mark_used(actor).await;
        Ok((named, Some(IssueState::Opened(opened.into_reference()))))
    }
}

/// Whether the creation asks about similar open items: a person's new local work, unless an admin
/// skips the question.
fn asks(actor: &Actor, input: &CreateItemInput) -> bool {
    actor.role.is_person()
        && input.external_ref.is_none()
        && input.similarity == SimilarityCheck::Ask
}

/// The stored item the input's import key was given to, or else the one of its reference.
async fn existing(
    work: &mut Work,
    input: &CreateItemInput,
) -> Result<Option<ItemRecord>, AppError> {
    let project = work.project_id();
    if let Some(key) = &input.import_key
        && let Some(id) = work.item_by_import_key(project, key).await?
    {
        return Ok(work.item(project, id).await?);
    }
    match &input.external_ref {
        Some(reference) => Ok(work.item_by_ref(project, reference).await?),
        None => Ok(None),
    }
}

/// The item a creation found and did not make, with what it is part of and its labels as they are.
async fn as_it_is(
    work: &mut Work,
    actor: &Actor,
    found: ItemRecord,
    outcome: CreateOutcome,
) -> Result<CreatedItem, AppError> {
    let state = work
        .item_state(actor.project, found.id)
        .await?
        .ok_or(AppError::NotFound(Missing::Item(found.id)))?;
    Ok(CreatedItem {
        item: Names::load(work).await?.item(found)?,
        outcome,
        parent: state.parent,
        labels: state.labels,
        issue: None,
    })
}

/// A name given for a listed field, as a name of its list.
fn listed<L: NameList>(
    name: Option<&str>,
    lists: &ItemLists,
) -> Result<Option<Listed<L>>, AppError> {
    name.map(|name| Listed::parse(name, lists))
        .transpose()
        .map_err(AppError::from)
}

#[cfg(test)]
mod similar_tests;

#[cfg(test)]
mod tests {
    use yw_domain::item::{ItemRepository, ItemStatus};
    use yw_domain::repo::{RemoteUrl, RepoId};

    use super::*;
    use crate::use_cases::testing::Env;

    const TWO_REPOS: &str = r#"{"repos":[
        {"id":"api","remote":"https://github.com/acme/api.git",
         "areas":[{"name":"billing","paths":["src/billing/**"]}]},
        {"id":"web","remote":"git@github.com:acme/web.git"}
    ]}"#;

    fn input(reference: Option<&str>, title: &str) -> CreateItemInput {
        CreateItemInput::new(
            reference.map(|r| ExternalRef::parse(r).unwrap()),
            Title::parse(title).unwrap(),
        )
    }

    #[tokio::test]
    async fn an_item_is_created_open_and_announced() {
        let env = Env::new().await;
        let before = env.events().await.len();
        let created = CreateItem::new(&env.deps)
            .execute(
                &env.bob.actor,
                input(Some("gh:acme/widgets#42"), "Fix the invoice total"),
            )
            .await
            .unwrap();
        assert!(created.created());
        assert_eq!(created.item.item.status, ItemStatus::Open);
        assert_eq!(created.item.item.created_by, env.bob.actor.member);
        assert_eq!(created.item.created_by.as_str(), "bob");
        assert_eq!(
            env.kinds_after(before).await,
            [EventKind::ItemCreated(ItemCreated {
                item: created.item.item.id,
                external_ref: created.item.item.external_ref.clone(),
                title: created.item.item.title.clone(),
                by: env.bob.actor.member,
                similar_unchecked: None,
                parent: None,
            })]
        );
        let last = env.events().await.last().unwrap().id;
        assert_eq!(
            env.fakes.notifier.calls().last(),
            Some(&(env.project, last))
        );
    }

    #[tokio::test]
    async fn the_same_reference_finds_the_same_item_and_appends_nothing() {
        let env = Env::new().await;
        let create = CreateItem::new(&env.deps);
        let first = create
            .execute(&env.bob.actor, input(Some("gh:acme/widgets#42"), "One"))
            .await
            .unwrap();
        let events = env.events().await.len();
        let again = create
            .execute(&env.alice.actor, input(Some("gh:acme/widgets#42"), "Two"))
            .await
            .unwrap();
        assert!(!again.created());
        assert_eq!(again.item, first.item);
        assert_eq!(env.events().await.len(), events);
    }

    #[tokio::test]
    async fn local_items_are_always_new() {
        let env = Env::new().await;
        let create = CreateItem::new(&env.deps);
        let a = create
            .execute(&env.bob.actor, input(None, "A"))
            .await
            .unwrap();
        let b = create
            .execute(&env.bob.actor, input(None, "A"))
            .await
            .unwrap();
        assert_ne!(a.item.item.id, b.item.item.id);
        assert_eq!(a.item.item.repository, ItemRepository::Unnamed);
    }

    #[tokio::test]
    async fn a_reference_names_its_listed_repository() {
        let env = Env::with_settings(TWO_REPOS).await;
        let created = CreateItem::new(&env.deps)
            .execute(&env.bob.actor, input(Some("gh:acme/web#12"), "Checkout"))
            .await
            .unwrap();
        assert_eq!(
            created.item.item.repository,
            ItemRepository::Listed(RepoId::parse("web").unwrap())
        );
    }

    #[tokio::test]
    async fn a_person_is_refused_an_unlisted_repository_and_the_importer_is_not() {
        let env = Env::with_settings(TWO_REPOS).await;
        let create = CreateItem::new(&env.deps);
        let before = env.events().await.len();
        let refused = create
            .execute(&env.bob.actor, input(Some("gh:acme/serch#3"), "Typo"))
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "unlisted_repository");
        assert_eq!(env.events().await.len(), before);
        let imported = create
            .execute(&env.importer, input(Some("gh:acme/search#3"), "Blocker"))
            .await
            .unwrap();
        assert_eq!(
            imported.item.item.repository,
            ItemRepository::Unlisted(RemoteUrl::parse("github.com/acme/search").unwrap())
        );
    }
}
