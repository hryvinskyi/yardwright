//! The work of others on the places that a branch changes or reaches.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use yw_app::{Actor, AppError};
use yw_code_model::answer::{Impact, NodeKey};
use yw_code_model::names::{RelativePath, RepositoryId};
use yw_domain::area::QualifiedArea;
use yw_domain::ids::ItemId;
use yw_domain::paths::{RelPath, RepoPath};
use yw_domain::radar::{BranchName, Contract, Footprint};
use yw_domain::repo::RepoId;
use yw_domain::settings::ProjectSettings;

use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::project::ProjectView;

/// The most items of one answer.
const MOST_ITEMS: usize = 50;

/// The most places that are told of one item.
const MOST_PLACES: usize = 20;

/// Who else works on the places that this part of an answer names. It is no promise that nobody else
/// does: of some live claims it is not known what they change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedWork {
    /// The items, by their numbers.
    pub items: Vec<RelatedItem>,
    /// How many more there are.
    pub left_out: usize,
    /// How many live claims have a branch of which it is not known, or not whole, what it changes.
    pub not_compared: usize,
}

/// A live claim whose branch meets the one that was asked about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedItem {
    /// The item.
    pub item: ItemId,
    /// The branch of its claim.
    pub branch: BranchName,
    /// The repository of the branch; none when the caller does not read its graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepoId>,
    /// Where the two meet.
    pub shared: Vec<Shared>,
    /// In how many more places they do.
    pub more_shared: usize,
}

/// A place where two branches meet.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Shared {
    /// Why it counts.
    pub ground: Ground,
    /// The file of the branch that was asked about, or of a user of what it changes.
    pub path: RepoPath,
}

/// Why two branches have to do with each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ground {
    /// The other branch changes a file that this one changes.
    Declaration,
    /// The other branch changes a file that uses what this one changes.
    Consumer,
    /// This branch changes a path of a declared contract, and the other one changes the contract too
    /// or work that relies on it.
    Contract,
    /// A ground this version does not know.
    #[serde(other)]
    Other,
}

/// The places that a part of an answer names.
pub(crate) struct Places {
    home: RepoId,
    /// The files of the changes, in the repository that was asked.
    changed: BTreeSet<RelPath>,
    /// The files that use what changed.
    using: BTreeMap<RepoId, BTreeSet<RelPath>>,
}

impl Places {
    /// The places of an answer about a repository.
    pub fn of(home: &RepoId, impact: &Impact) -> Self {
        let changed = impact.changes.iter().flat_map(|change| {
            let addresses = [&change.before, &change.after].into_iter().flatten();
            addresses.map(|address| &address.path).chain(&change.path)
        });
        let nodes = impact.nodes.iter();
        let repositories: BTreeMap<&NodeKey, &RepositoryId> = nodes
            .map(|node| (&node.key, &node.address.repository))
            .collect();
        let mut using: BTreeMap<RepoId, BTreeSet<RelPath>> = BTreeMap::new();
        for consumer in &impact.consumers {
            let repository = repositories.get(consumer.link.from());
            let repo = repository.and_then(|name| RepoId::parse(name.as_str()).ok());
            if let Some((repo, path)) = repo.zip(on_the_board(consumer.link.path())) {
                using.entry(repo).or_default().insert(path);
            }
        }
        Self {
            home: home.clone(),
            changed: changed.filter_map(on_the_board).collect(),
            using,
        }
    }

    /// The paths that are looked for among those of others, by their repositories.
    fn asked(&self) -> BTreeMap<RepoId, BTreeSet<RelPath>> {
        let mut asked = self.using.clone();
        let of_home = asked.entry(self.home.clone()).or_default();
        of_home.extend(self.changed.iter().cloned());
        asked
    }

    /// Why a path that somebody else changes counts.
    fn grounds(&self, place: &RepoPath) -> impl Iterator<Item = Ground> {
        let is_changed = place.repo == self.home && self.changed.contains(&place.path);
        let using = self.using.get(&place.repo);
        let is_using = using.is_some_and(|paths| paths.contains(&place.path));
        let changed = is_changed.then_some(Ground::Declaration);
        changed
            .into_iter()
            .chain(is_using.then_some(Ground::Consumer))
    }
}

/// A path as the board's records have it. One that they cannot hold is in none of them.
fn on_the_board(path: &RelativePath) -> Option<RelPath> {
    RelPath::parse(path.as_str()).ok()
}

/// Looks for live claims of others whose branches meet these places. A repository whose graph the
/// caller does not read is not named, and none of its paths is told.
pub(crate) async fn related(
    deps: &Dependencies,
    actor: &Actor,
    branch: &BranchName,
    places: &Places,
) -> Result<RelatedWork, CodeError> {
    let at = deps.clock.now();
    let mut tx = deps.store.read().await?;
    let view = ProjectView::read(&mut *tx, &deps.hot_rules, actor.project, at).await?;
    let view = view.ok_or(AppError::Unauthorized)?;
    let access = view.access(actor.member)?;
    access.require_read(&places.home)?;
    let footprints = tx.footprints(actor.project).await?;
    let mut met: BTreeMap<(ItemId, RepoId), BTreeSet<Shared>> = BTreeMap::new();
    for (repo, paths) in places.asked() {
        for entry in tx.footprint_entries(actor.project, &repo, &paths).await? {
            let of_item = met.entry((entry.item, repo.clone())).or_default();
            of_item.extend(places.grounds(&entry.path).map(|ground| Shared {
                ground,
                path: entry.path.clone(),
            }));
        }
    }
    drop(tx);

    let agreed = Agreed::of(&view.settings, places);
    let looked_at = agreed.repositories(places);
    let footprints: BTreeMap<(ItemId, &RepoId), &Footprint> = footprints
        .iter()
        .map(|footprint| ((footprint.item, &footprint.repo), footprint))
        .collect();
    let mut work = RelatedWork::default();
    for claim in view.live_claims() {
        if claim.branch(&places.home) == Some(branch) {
            continue;
        }
        let mut is_unknown = false;
        for (repo, recorded) in &claim.branches {
            let Some(footprint) = footprints.get(&(claim.item, repo)) else {
                is_unknown |= looked_at.contains(repo);
                continue;
            };
            let mut shared = met.remove(&(claim.item, repo.clone())).unwrap_or_default();
            shared.extend(agreed.shared_with(footprint));
            if shared.is_empty() {
                is_unknown |= footprint.truncated && looked_at.contains(repo);
                continue;
            }
            let more_shared = shared.len().saturating_sub(MOST_PLACES);
            work.items.push(RelatedItem {
                item: claim.item,
                branch: recorded.branch.clone(),
                repository: access.require_read(repo).is_ok().then(|| repo.clone()),
                shared: shared.into_iter().take(MOST_PLACES).collect(),
                more_shared,
            });
        }
        work.not_compared += usize::from(is_unknown);
    }
    work.left_out = work.items.len().saturating_sub(MOST_ITEMS);
    work.items.truncate(MOST_ITEMS);
    Ok(work)
}

/// The declared contracts that a branch changes.
struct Agreed<'s> {
    settings: &'s ProjectSettings,
    /// The repository of the branch.
    home: &'s RepoId,
    /// The paths of contracts that it changes.
    changed: Vec<AgreedPath<'s>>,
}

/// A changed path of contracts.
struct AgreedPath<'s> {
    path: &'s RelPath,
    /// The area that it lies in.
    area: Option<QualifiedArea>,
    /// The contracts that cover it.
    contracts: Vec<&'s Contract>,
}

impl<'s> Agreed<'s> {
    fn of(settings: &'s ProjectSettings, places: &'s Places) -> Self {
        let spec = settings.repo(&places.home);
        let changed = places.changed.iter().filter_map(|path| {
            let spec = spec?;
            let contracts: Vec<&Contract> = spec.contracts_for(path).collect();
            (!contracts.is_empty()).then(|| AgreedPath {
                path,
                area: spec.area_for(path).map(|area| spec.qualify(&area.name)),
                contracts,
            })
        });
        Self {
            settings,
            home: &places.home,
            changed: changed.collect(),
        }
    }

    /// The repositories where work can meet these places or rely on these contracts.
    fn repositories(&self, places: &Places) -> BTreeSet<RepoId> {
        let contracts = self.changed.iter().flat_map(|changed| &changed.contracts);
        let consumers = contracts.flat_map(|contract| &contract.consumers);
        let named = consumers.map(|consumer| consumer.repo().clone());
        places.asked().into_keys().chain(named).collect()
    }

    /// The changed paths of contracts that the branch of a footprint changes too or relies on.
    fn shared_with(&self, footprint: &Footprint) -> Vec<Shared> {
        let met = self.changed.iter().filter(|changed| {
            let is_changed_too = footprint.repo == *self.home
                && footprint.digest.contracts.iter().any(|path| {
                    let mut contracts = changed.contracts.iter();
                    contracts.any(|contract| contract.covers(path))
                });
            is_changed_too || self.is_relied_on(changed, footprint)
        });
        met.map(|changed| Shared {
            ground: Ground::Contract,
            path: RepoPath {
                repo: self.home.clone(),
                path: changed.path.clone(),
            },
        })
        .collect()
    }

    /// Whether the branch of a footprint changes work of another area that relies on the contracts of
    /// a path: an area that depends on the path's own, or a consumer that a contract names.
    fn is_relied_on(&self, changed: &AgreedPath<'_>, footprint: &Footprint) -> bool {
        let own = changed.area.as_ref();
        let consumers = || {
            let contracts = changed.contracts.iter();
            contracts.flat_map(|contract| &contract.consumers)
        };
        let mut areas = footprint.digest.areas.iter();
        let by_area = areas.any(|area| {
            own != Some(area)
                && (own.is_some_and(|own| self.settings.depends(area, own))
                    || consumers().any(|consumer| consumer.covers_area(area)))
        });
        let is_unzoned = footprint.digest.unzoned;
        by_area || (is_unzoned && consumers().any(|one| one.covers_unzoned(&footprint.repo)))
    }
}
