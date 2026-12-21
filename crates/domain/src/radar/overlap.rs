//! Overlaps: two live claims of different members colliding on a path or a published contract, or a
//! claim whose branch a merge into its base went past.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use crate::area::QualifiedArea;
use crate::claim::Claim;
use crate::ids::ItemId;
use crate::message::Importance;
use crate::paths::{RelPath, RepoPath};
use crate::radar::{
    BranchName, BranchSource, Consumer, Footprint, FootprintEntry, Landing, OverlapOrder,
    learned_head,
};
use crate::repo::RepoId;
use crate::review::PrRef;
use crate::settings::ProjectSettings;

/// How long after yw told a claim's holder that the base moved under the claim's work another
/// moved base of that claim goes untold. Every merge into a busy base can move it again, and one
/// word a day to rebase onto the base is enough: a moved base found within this time of the last
/// one told is stored and shown with the claim, and no message is written about it.
pub const BASE_MOVED_TOLD_EVERY: Duration = Duration::hours(24);

/// What kind of collision an overlap is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlapKind {
    /// Two claims' branches change one path.
    SameFile,
    /// One claim's branch changes a published contract that the other's branch consumes.
    Contract,
    /// A merge into the base changed a path the claim's branch changes, after the branch took its
    /// base.
    MainMoved,
}

impl OverlapKind {
    /// Every kind.
    pub const ALL: [Self; 3] = [Self::SameFile, Self::Contract, Self::MainMoved];

    /// The stable name: `same_file`, `contract` or `main_moved`.
    pub const fn code(self) -> &'static str {
        match self {
            Self::SameFile => "same_file",
            Self::Contract => "contract",
            Self::MainMoved => "main_moved",
        }
    }

    /// The kind of this name.
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }

    /// Whether an overlap of the kind is a collision between two claims, which the order rule
    /// settles: a same-file or a contract overlap. A moved base has one claim and no order.
    pub const fn is_collision(self) -> bool {
        self.shape().0 == 2
    }

    /// How much its message asks for attention: a collision with another member's work is high;
    /// a moved base, which every merge brings, is normal.
    pub const fn importance(self) -> Importance {
        match self {
            Self::SameFile | Self::Contract => Importance::High,
            Self::MainMoved => Importance::Normal,
        }
    }

    /// How long after its holder was last told an overlap of the kind about a claim another one of
    /// the kind found for that claim goes untold: [`BASE_MOVED_TOLD_EVERY`] for a moved base, which
    /// every merge into a busy base brings; `None` for a collision with another member's work,
    /// told each time it is found.
    pub const fn told_at_most_every(self) -> Option<Duration> {
        match self {
            Self::SameFile | Self::Contract => None,
            Self::MainMoved => Some(BASE_MOVED_TOLD_EVERY),
        }
    }

    /// Whether an overlap of the kind found at `now` for a claim is told to its holder, when one
    /// of the kind was last told about that claim at `last_told` (`None` when never). A time
    /// ahead of `now` counts as within the wait.
    pub fn is_told(self, last_told: Option<OffsetDateTime>, now: OffsetDateTime) -> bool {
        match (self.told_at_most_every(), last_told) {
            (None, _) | (Some(_), None) => true,
            (Some(every), Some(at)) => now - at >= every,
        }
    }

    /// How many items an overlap of the kind names, and whether it names the merged pull request.
    const fn shape(self) -> (usize, bool) {
        match self {
            Self::SameFile | Self::Contract => (2, false),
            Self::MainMoved => (1, true),
        }
    }
}

/// The merge a moved base comes from: its pull request and when it was merged.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MergeMark {
    /// The pull request.
    pub pr: PrRef,
    /// When it was merged.
    pub at: OffsetDateTime,
}

/// An overlap the radar found: of a kind, between the items it names, on these paths. A collision
/// between two claims names both items, and, once it was worked out, which of them lands first; a
/// moved base names the claim's item and the merge, and has no order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Overlap {
    kind: OverlapKind,
    items: BTreeSet<ItemId>,
    merge: Option<MergeMark>,
    paths: BTreeSet<RepoPath>,
    order: Option<OverlapOrder>,
}

/// Why an overlap cannot be made.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OverlapError {
    /// It names the wrong number of items, a pull request its kind has none of (or lacks the one
    /// it has), or no path.
    #[error("an overlap names two items, or one item and a pull request, and at least one path")]
    Shape,
    /// An order given to a moved base, or one whose item landing first is not one of the
    /// overlap's two items.
    #[error("only a collision between two claims has an order, and it names one of their items")]
    Order,
}

impl Overlap {
    /// An overlap of `kind`: two items and no merge for a collision, one item and the merge for a
    /// moved base, and at least one path. It has no order; [`Overlap::with_order`] gives one.
    ///
    /// # Errors
    /// [`OverlapError::Shape`] when the parts do not fit the kind.
    pub fn new(
        kind: OverlapKind,
        items: BTreeSet<ItemId>,
        merge: Option<MergeMark>,
        paths: BTreeSet<RepoPath>,
    ) -> Result<Self, OverlapError> {
        let (count, names_merge) = kind.shape();
        if items.len() != count || merge.is_some() != names_merge || paths.is_empty() {
            return Err(OverlapError::Shape);
        }
        Ok(Self {
            kind,
            items,
            merge,
            paths,
            order: None,
        })
    }

    /// The same overlap with this order, or with none.
    ///
    /// # Errors
    /// [`OverlapError::Order`] for an order on a moved base, or one whose item landing first is
    /// not one of the overlap's items.
    pub fn with_order(self, order: Option<OverlapOrder>) -> Result<Self, OverlapError> {
        if let Some(given) = &order {
            let fits =
                self.kind.is_collision() && given.first().is_none_or(|item| self.involves(item));
            if !fits {
                return Err(OverlapError::Order);
            }
        }
        Ok(Self { order, ..self })
    }

    /// Which of its two claims lands first; `None` for a moved base and for a collision whose
    /// order was not worked out yet.
    pub fn order(&self) -> Option<&OverlapOrder> {
        self.order.as_ref()
    }

    /// Where `reader`, one of its items, stands in its order: first, second behind the other item,
    /// tied, or unknown — for a moved base, a collision with no order yet, or an item it does not
    /// name.
    pub fn landing(&self, reader: ItemId) -> Landing {
        let other = self.items.iter().copied().find(|item| *item != reader);
        match (&self.order, other) {
            (Some(order), Some(other)) if self.involves(reader) => order.landing(reader, other),
            _ => Landing::Unknown,
        }
    }

    /// Its kind.
    pub fn kind(&self) -> OverlapKind {
        self.kind
    }

    /// The items it names, in order.
    pub fn items(&self) -> &BTreeSet<ItemId> {
        &self.items
    }

    /// The merge of a moved base.
    pub fn merge(&self) -> Option<&MergeMark> {
        self.merge.as_ref()
    }

    /// The merged pull request of a moved base.
    pub fn pr(&self) -> Option<&PrRef> {
        self.merge.as_ref().map(|merge| &merge.pr)
    }

    /// Whether it is a moved base of the footprint's claim in the footprint's repository that
    /// the footprint has caught up with: the footprint's base is no older than the merge.
    pub fn caught_up_by(&self, footprint: &Footprint) -> bool {
        self.kind == OverlapKind::MainMoved
            && self.involves(footprint.item)
            && self.paths.iter().any(|path| path.repo == footprint.repo)
            && self
                .merge
                .as_ref()
                .is_some_and(|merge| merge.at <= footprint.base.at)
    }

    /// Whether it is on a path of the repository.
    pub fn in_repo(&self, repo: &RepoId) -> bool {
        self.paths.iter().any(|path| path.repo == *repo)
    }

    /// The paths it is on, in order.
    pub fn paths(&self) -> &BTreeSet<RepoPath> {
        &self.paths
    }

    /// Whether it names the item.
    pub fn involves(&self, item: ItemId) -> bool {
        self.items.contains(&item)
    }

    /// What makes it the same overlap as another, whatever its paths and its order: one is
    /// announced once, and paths it gains or an order worked out later do not make it new.
    pub fn key(&self) -> OverlapKey {
        OverlapKey {
            kind: self.kind,
            items: self.items.clone(),
            pr: self.pr().cloned(),
        }
    }

    /// The same overlap on other paths, with its order kept.
    fn with_paths(&self, paths: BTreeSet<RepoPath>) -> Self {
        Self {
            paths,
            ..self.clone()
        }
    }
}

/// What makes an overlap the one it is: its kind, its items and, for a moved base, the merge.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OverlapKey {
    /// The kind.
    pub kind: OverlapKind,
    /// The items.
    pub items: BTreeSet<ItemId>,
    /// The merged pull request of a moved base.
    pub pr: Option<PrRef>,
}

impl fmt::Display for OverlapKey {
    /// `same_file 3 7`, `main_moved 3 acme/api#12`: one text per key, which stores keep it under.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind.code())?;
        for item in &self.items {
            write!(f, " {item}")?;
        }
        if let Some(pr) = &self.pr {
            write!(f, " {pr}")?;
        }
        Ok(())
    }
}

/// A merge into a repository's base branch, as the radar reads it. The branch that was merged is
/// the one the report names, or else the one a claim that recorded the pull request learned from
/// it.
#[derive(Debug, Clone, Copy)]
pub struct Merge<'a> {
    /// The pull request.
    pub pr: &'a PrRef,
    /// Its repository.
    pub repo: &'a RepoId,
    /// The branch it was merged into.
    pub base: &'a BranchName,
    /// When it was merged.
    pub merged_at: OffsetDateTime,
    /// The paths it changed.
    pub files: &'a BTreeSet<RelPath>,
    /// The branch it was merged from, when the report names it.
    pub head: Option<&'a BranchName>,
    /// The claims that recorded it, as they stood before it left any of them; none when no claim
    /// did.
    pub authors: &'a [Claim],
    /// The items of the claims among them that end with it: no base moves under their work.
    pub ends: &'a BTreeSet<ItemId>,
}

impl<'a> Merge<'a> {
    /// The branch that was merged: the one the report names, or else the head a claim that
    /// recorded the pull request learned from it. `None` when neither is known.
    fn branch(&self) -> Option<&'a BranchName> {
        self.head
            .or_else(|| learned_head(self.authors, self.repo, self.pr))
    }

    /// Whether `footprint` is of the branch that was merged: its work is in the base now. While
    /// that branch is not known, the footprint of each claim that recorded the pull request stands
    /// for it, except one on a branch learned from another pull request that claim still records:
    /// that branch waits for a merge of its own.
    pub fn merged(&self, footprint: &Footprint) -> bool {
        footprint.repo == *self.repo
            && match self.branch() {
                Some(branch) => footprint.branch == *branch,
                None => self
                    .authors
                    .iter()
                    .any(|claim| claim.item == footprint.item && !self.awaits_another(claim)),
            }
    }

    /// Whether `claim` learned its branch in the repository from another pull request it still
    /// records.
    fn awaits_another(&self, claim: &Claim) -> bool {
        claim
            .branch_source(self.repo)
            .and_then(BranchSource::pr)
            .is_some_and(|pr| pr != self.pr && claim.state.records(pr))
    }
}

/// The claims and footprints overlaps are derived from, at one moment.
#[derive(Debug, Clone, Copy)]
pub struct RadarScene<'a> {
    /// Every claim of the project; only live ones overlap.
    pub claims: &'a [Claim],
    /// Every footprint of the project.
    pub footprints: &'a [Footprint],
    /// The settings: areas, contracts and area dependencies.
    pub settings: &'a ProjectSettings,
    /// Now, which tells live claims from stale ones.
    pub now: OffsetDateTime,
}

impl RadarScene<'_> {
    /// The claims, live or stale, by item.
    fn by_item(&self) -> BTreeMap<ItemId, &Claim> {
        self.claims
            .iter()
            .map(|claim| (claim.item, claim))
            .collect()
    }

    /// The branch of each claim's footprint, by item and repository.
    fn footprint_branches(&self) -> FootprintBranches<'_> {
        FootprintBranches(
            self.footprints
                .iter()
                .map(|footprint| ((footprint.item, &footprint.repo), &footprint.branch))
                .collect(),
        )
    }

    /// Whether every claim the overlap names is live. Only such an overlap is announced; one
    /// whose claim went stale stays as it is, so going stale ends nothing and coming back
    /// announces nothing again.
    pub fn all_live(&self, overlap: &Overlap) -> bool {
        let stale_after = self.settings.stale_after();
        overlap.items().iter().all(|item| {
            self.claims
                .iter()
                .any(|claim| claim.item == *item && claim.is_live(self.now, stale_after))
        })
    }

    /// Whether the path is merged by hand under the hot-file rules of its repository. A path of a
    /// repository the settings do not know is.
    fn merged_by_hand(&self, path: &RepoPath) -> bool {
        self.settings
            .repo(&path.repo)
            .is_none_or(|repo| repo.merged_by_hand(&path.path))
    }

    /// The same-file overlaps of the claim on `subject`: every colliding claim whose
    /// footprint shares a path with `paths`, the subject's own footprints. `others` are footprint
    /// paths of other claims; those not among `paths` are ignored, so a store may hand over only
    /// the ones that could match. A path of a repository where both claims' footprints are of one
    /// branch is left out, since one branch does not collide with itself; the pair still overlaps
    /// on a path of another repository, where their branches differ. A shared path nobody merges by
    /// hand under its repository's hot-file rules is left out too, so a pair sharing only such
    /// paths does not overlap. Stale claims count here, so that an overlap holds while a claim is
    /// stale; [`RadarScene::all_live`] decides what is announced.
    pub fn same_file(
        &self,
        subject: ItemId,
        paths: &BTreeSet<RepoPath>,
        others: &[FootprintEntry],
    ) -> BTreeSet<Overlap> {
        let claims = self.by_item();
        let Some(mine) = claims.get(&subject) else {
            return BTreeSet::new();
        };
        let branches = self.footprint_branches();
        let mut shared: BTreeMap<ItemId, BTreeSet<RepoPath>> = BTreeMap::new();
        for entry in others {
            let theirs = claims
                .get(&entry.item)
                .filter(|claim| mine.can_overlap(claim));
            if theirs.is_some()
                && paths.contains(&entry.path)
                && self.merged_by_hand(&entry.path)
                && !branches.shared(subject, entry.item, &entry.path.repo)
            {
                shared
                    .entry(entry.item)
                    .or_default()
                    .insert(entry.path.clone());
            }
        }
        shared
            .into_iter()
            .filter_map(|(other, paths)| {
                Overlap::new(OverlapKind::SameFile, [subject, other].into(), None, paths).ok()
            })
            .collect()
    }

    /// Every contract overlap of the project. A claim's footprint changes a path a contract of its
    /// repository covers; a colliding claim has a footprint that touches a path of another
    /// area that consumes it — an area declared as depending on the contract path's area, or a
    /// consumer the contract names (a whole repository, whose paths in no area count too). Each
    /// pair of claims is one overlap, on the contract paths either changes that the other consumes.
    /// The contracts of a repository where both claims' footprints are of one branch are left out
    /// for that pair: the branch that changes them is the consumer's own too. Stale claims count,
    /// as for [`RadarScene::same_file`].
    ///
    /// The contract paths of a footprint are grouped by the area they lie in and the contracts that
    /// cover them before any other footprint is looked at, so the work grows with the number of
    /// such groups times the number of footprints, never with paths times paths.
    pub fn contracts(&self) -> BTreeSet<Overlap> {
        let claims = self.by_item();
        let branches = self.footprint_branches();
        let mut pairs: BTreeMap<(ItemId, ItemId), BTreeSet<RepoPath>> = BTreeMap::new();
        for producer in self.footprints {
            let Some(made_by) = claims.get(&producer.item) else {
                continue;
            };
            for (scope, paths) in self.contract_scopes(producer) {
                for consumer in self.footprints {
                    let other = claims.get(&consumer.item).filter(|claim| {
                        made_by.can_overlap(claim)
                            && !branches.shared(producer.item, claim.item, &producer.repo)
                    });
                    if other.is_some() && self.consumes(consumer, &scope) {
                        let pair = ordered(producer.item, consumer.item);
                        pairs
                            .entry(pair)
                            .or_default()
                            .extend(paths.iter().map(|path| RepoPath {
                                repo: producer.repo.clone(),
                                path: (*path).clone(),
                            }));
                    }
                }
            }
        }
        pairs
            .into_iter()
            .filter_map(|((a, b), paths)| {
                Overlap::new(OverlapKind::Contract, [a, b].into(), None, paths).ok()
            })
            .collect()
    }

    /// The contract paths of a footprint, grouped by the area each lies in and who consumes the
    /// contracts that cover it. A path no contract of the current settings covers any more is left
    /// out.
    fn contract_scopes<'f>(&self, footprint: &'f Footprint) -> Vec<(Scope, Vec<&'f RelPath>)> {
        let Some(spec) = self.settings.repo(&footprint.repo) else {
            return Vec::new();
        };
        let mut groups: BTreeMap<(Option<QualifiedArea>, Vec<usize>), Vec<&RelPath>> =
            BTreeMap::new();
        for path in &footprint.digest.contracts {
            let covering: Vec<usize> = spec
                .contracts
                .iter()
                .enumerate()
                .filter(|(_, contract)| contract.covers(path))
                .map(|(index, _)| index)
                .collect();
            if covering.is_empty() {
                continue;
            }
            let area = spec.area_for(path).map(|area| spec.qualify(&area.name));
            groups.entry((area, covering)).or_default().push(path);
        }
        groups
            .into_iter()
            .map(|((area, covering), paths)| {
                let mut consumers: Vec<Consumer> = Vec::new();
                for index in covering {
                    if let Some(contract) = spec.contracts.get(index) {
                        consumers.extend(contract.consumers.iter().cloned());
                    }
                }
                (Scope { area, consumers }, paths)
            })
            .collect()
    }

    /// Whether `footprint` touches a path of another area than the scope's that consumes it.
    fn consumes(&self, footprint: &Footprint, scope: &Scope) -> bool {
        let digest = &footprint.digest;
        let by_area = digest
            .areas
            .iter()
            .filter(|area| scope.area.as_ref() != Some(*area))
            .any(|area| {
                scope
                    .area
                    .as_ref()
                    .is_some_and(|own| self.settings.depends(area, own))
                    || scope
                        .consumers
                        .iter()
                        .any(|consumer| consumer.covers_area(area))
            });
        by_area
            || (digest.unzoned
                && scope
                    .consumers
                    .iter()
                    .any(|consumer| consumer.covers_unzoned(&footprint.repo)))
    }

    /// The moved bases a merge brings: each live claim whose footprint in the merge's repository
    /// is measured against the branch the merge went into, from a base older than the merge, and
    /// holds a path the merge changed — whoever holds it, the merge's own author included, since
    /// their other branches are as far behind as anyone's. The footprint of the branch that was
    /// merged is left out, since its work is in the base, and so is every footprint of a claim
    /// that ends with the merge, since nobody works on it any more. `hits` are footprint paths of
    /// the project; those the merge did not change are ignored, so a store may hand over only the
    /// ones that could match. A path nobody merges by hand under the hot-file rules of the merge's
    /// repository is left out as well, so a claim whose shared paths are all such paths has no
    /// moved base.
    pub fn main_moved(&self, merge: &Merge<'_>, hits: &[FootprintEntry]) -> BTreeSet<Overlap> {
        let stale_after = self.settings.stale_after();
        let behind: BTreeSet<ItemId> = self
            .footprints
            .iter()
            .filter(|footprint| {
                footprint.repo == *merge.repo
                    && footprint.base.behind(merge.base, merge.merged_at)
                    && !merge.merged(footprint)
                    && !merge.ends.contains(&footprint.item)
            })
            .filter(|footprint| {
                self.claims.iter().any(|claim| {
                    claim.item == footprint.item && claim.is_live(self.now, stale_after)
                })
            })
            .map(|footprint| footprint.item)
            .collect();
        let mut moved: BTreeMap<ItemId, BTreeSet<RepoPath>> = BTreeMap::new();
        for hit in hits {
            let changed = hit.path.repo == *merge.repo && merge.files.contains(&hit.path.path);
            if changed && behind.contains(&hit.item) && self.merged_by_hand(&hit.path) {
                moved.entry(hit.item).or_default().insert(hit.path.clone());
            }
        }
        let mark = MergeMark {
            pr: merge.pr.clone(),
            at: merge.merged_at,
        };
        moved
            .into_iter()
            .filter_map(|(item, paths)| {
                Overlap::new(
                    OverlapKind::MainMoved,
                    [item].into(),
                    Some(mark.clone()),
                    paths,
                )
                .ok()
            })
            .collect()
    }
}

/// The branch each claim's footprint in each repository is of.
struct FootprintBranches<'a>(BTreeMap<(ItemId, &'a RepoId), &'a BranchName>);

impl FootprintBranches<'_> {
    /// Whether the claims on `a` and `b` both have a footprint in `repo`, of one branch.
    fn shared(&self, a: ItemId, b: ItemId, repo: &RepoId) -> bool {
        let of = |item| self.0.get(&(item, repo));
        of(a).is_some_and(|branch| of(b) == Some(branch))
    }
}

/// Who consumes a group of contract paths: the area they lie in, whose dependents consume it, and
/// the consumers their contracts name.
struct Scope {
    area: Option<QualifiedArea>,
    consumers: Vec<Consumer>,
}

fn ordered(a: ItemId, b: ItemId) -> (ItemId, ItemId) {
    if a <= b { (a, b) } else { (b, a) }
}

/// How the stored overlaps change for what was derived now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlapChanges {
    /// Overlaps not stored before: each is announced once.
    pub found: Vec<Overlap>,
    /// Stored overlaps that are still there on other paths: stored again, not announced.
    pub moved: Vec<Overlap>,
    /// Stored overlaps the derivation covers that are gone.
    pub ended: Vec<Overlap>,
}

impl OverlapChanges {
    /// Whether nothing changes.
    pub fn is_empty(&self) -> bool {
        self.found.is_empty() && self.moved.is_empty() && self.ended.is_empty()
    }
}

/// Compares what was derived now with what is stored. `covered` says which stored overlaps the
/// derivation speaks for: one of those that was not derived again has ended; a stored overlap it
/// does not cover stays as it is. A derived overlap already stored is not new, whatever its paths
/// became and whatever either one's order is, so each is announced once for as long as it lasts;
/// one that ends and comes back later is new again. Overlaps are matched by their key, so a
/// derived overlap, which has no order, matches the stored one that has; one stored again on other
/// paths keeps the stored order. A derived overlap that is not stored is found only when
/// `announced` lets it (its claims are all live); otherwise it is left for a later derivation.
pub fn reconcile(
    stored: &[Overlap],
    derived: &BTreeSet<Overlap>,
    covered: impl Fn(&Overlap) -> bool,
    announced: impl Fn(&Overlap) -> bool,
) -> OverlapChanges {
    let known: BTreeMap<OverlapKey, &Overlap> = stored
        .iter()
        .map(|overlap| (overlap.key(), overlap))
        .collect();
    let derived_keys: BTreeSet<OverlapKey> = derived.iter().map(Overlap::key).collect();
    let mut changes = OverlapChanges::default();
    for overlap in derived {
        match known.get(&overlap.key()) {
            None if announced(overlap) => changes.found.push(overlap.clone()),
            None => {}
            Some(before) if before.paths != overlap.paths => {
                changes.moved.push(before.with_paths(overlap.paths.clone()));
            }
            Some(_) => {}
        }
    }
    changes.ended = stored
        .iter()
        .filter(|overlap| covered(overlap) && !derived_keys.contains(&overlap.key()))
        .cloned()
        .collect();
    changes
}
