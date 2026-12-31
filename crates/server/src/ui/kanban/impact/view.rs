//! What the page is sent of the impact of a branch: words where the graph has them, places with the
//! address of the forge's page of them, and each definition by its number, which is short.

use std::collections::BTreeMap;

use serde::Serialize;

use yw_code_model::answer::{
    Address, Answer, Change, Consumer, DependencyChange, Fragment, Impact, Node, NodeKey,
    RelatedTest, ViewSide,
};
use yw_code_model::evidence::{Confidence, Evidence, Relation, Step};
use yw_code_model::facts::DeclarationKind;
use yw_code_model::gaps::Gap;
use yw_code_model::names::RepositoryId;
use yw_code_model::snapshot::{Revision, Version};
use yw_code_model::terms::Origin;
use yw_code_team::{Ground, RelatedItem, RelatedWork, Shared};
use yw_domain::commit::CommitSha;
use yw_domain::repo::RepoId;

use crate::ui::language::{
    change_words, gap_words, origin_words, result_words, step_words, stop_words,
};
use crate::ui::links::{BranchView, Link, LinkContext, TicketView};

/// How many of the things that are not known are told. The others are counted.
const MOST_GAPS: usize = 40;

/// The answer about an item.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImpactView {
    /// There is no code to look into.
    None,
    /// There is.
    Told {
        /// The revisions that were asked for and are published on none of the branches.
        gone: Vec<Revision>,
        /// The branches, by their repositories.
        branches: Vec<BranchPart>,
    },
}

/// What is known of one branch.
#[derive(Serialize)]
pub struct BranchPart {
    pub repository: RepoId,
    pub branch: BranchView,
    /// The revisions that are published on it, the newest first.
    pub revisions: Vec<RevisionView>,
    pub told: Told,
}

/// A revision to choose.
#[derive(Serialize)]
pub struct RevisionView {
    pub revision: Revision,
    /// The one that it is compared with.
    pub base: Option<Revision>,
    /// Whether the branch names it now.
    pub current: bool,
}

/// How far a branch could be compared.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// Nothing is published on it.
    Unpublished { command: String },
    /// The state that it is to be compared with is not published.
    NoBase {
        revision: Revision,
        base: Option<Revision>,
        command: Option<String>,
    },
    /// A limit ended the question before there was an answer.
    Stopped {
        revision: Revision,
        limit: &'static str,
    },
    /// It was compared.
    Compared(Box<Compared>),
}

/// What a branch changes and whom that reaches.
#[derive(Serialize)]
pub struct Compared {
    revision: Revision,
    base: Revision,
    /// Where was looked, the repository of the branch first.
    repositories: Vec<RepositoryId>,
    changes: Vec<ChangeView>,
    /// The definitions that the rest names by their places in this list.
    definitions: Vec<DefinitionView>,
    uses: Vec<UseView>,
    tests: Vec<TestView>,
    gaps: Vec<GapView>,
    gaps_left_out: usize,
    /// The limit that ended the answer.
    stopped: Option<&'static str>,
    /// Whether there is more than one part of an answer holds.
    goes_on: bool,
    /// Whether some of the code is closed to the member. It says nothing else of that.
    restricted: bool,
    others: OthersView,
}

#[derive(Serialize)]
struct DefinitionView {
    name: String,
    test: bool,
    /// Whether it is a type, whose users do not use all that it holds.
    #[serde(rename = "type")]
    is_type: bool,
}

/// A place, with the forge's page of it where there is one.
#[derive(Serialize)]
struct Spot {
    /// The repository, when it is another one than that of the branch.
    repository: Option<String>,
    path: String,
    line: Option<u32>,
    link: Option<Link>,
}

#[derive(Serialize)]
struct ChangeView {
    words: &'static str,
    /// The definition; none for a change of something else.
    name: Option<String>,
    /// The name that it had, when that was another one.
    before: Option<String>,
    spot: Option<Spot>,
    detail: Option<String>,
    /// The definitions that its users lead to, before the change and after it.
    definitions: Vec<usize>,
}

#[derive(Serialize)]
struct UseView {
    from: usize,
    to: usize,
    side: ViewSide,
    broken: bool,
    relation: Relation,
    confidence: Confidence,
    distance: u32,
    spot: Spot,
    grounds: Vec<GroundView>,
}

/// One thing that a use rests on.
#[derive(Serialize)]
struct GroundView {
    kind: &'static str,
    /// The program, the document or the test that says it.
    by: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    steps: Vec<StepView>,
}

#[derive(Serialize)]
struct StepView {
    words: &'static str,
    name: Option<String>,
    spot: Spot,
    /// How the type is known, when no text states it.
    weak: Option<&'static str>,
}

#[derive(Serialize)]
struct TestView {
    of: usize,
    name: Option<String>,
    /// Whether a report saw it run the definition.
    seen: bool,
    results: Vec<&'static str>,
    spot: Option<Spot>,
}

#[derive(Serialize)]
struct GapView {
    words: &'static str,
    detail: Option<String>,
    spot: Option<Spot>,
}

/// The other live items at the same places.
#[derive(Serialize)]
struct OthersView {
    items: Vec<OtherView>,
    left_out: usize,
    not_compared: usize,
}

#[derive(Serialize)]
struct OtherView {
    item: TicketView,
    branch: String,
    /// None when the member does not read its graph.
    repository: Option<RepoId>,
    shared: Vec<SharedView>,
    more: usize,
}

#[derive(Serialize)]
struct SharedView {
    ground: Ground,
    path: String,
}

impl Compared {
    /// The view of an answer about a branch in `home`.
    pub fn of(
        home: &RepoId,
        answer: Answer<Impact>,
        related: RelatedWork,
        links: &LinkContext,
    ) -> Self {
        let gaps = answer.gaps();
        let result = &answer.result;
        let places = Places {
            home,
            before: CommitSha::parse(result.before.revision.as_str()).ok(),
            after: CommitSha::parse(result.after.revision.as_str()).ok(),
            others: answer.also.iter().filter_map(other_state).collect(),
            links,
        };
        let mut definitions = Definitions::of(&result.nodes);
        let sides = sides(result);
        let changes = result.changes.iter();
        let changes = changes
            .map(|change| changed(change, result, &mut definitions, &places))
            .collect();
        let uses = result.consumers.iter();
        let uses = uses
            .map(|one| used(one, &mut definitions, &places))
            .collect();
        let tests = result.tests.iter();
        let tests = tests
            .map(|test| tested(test, &mut definitions, &sides, &places))
            .collect();
        Self {
            revision: result.after.revision.clone(),
            base: result.before.revision.clone(),
            repositories: [&answer.actual]
                .into_iter()
                .chain(&answer.also)
                .map(|version| version.repository.clone())
                .collect(),
            changes,
            uses,
            tests,
            gaps: gaps
                .iter()
                .take(MOST_GAPS)
                .map(|gap| places.gap(gap))
                .collect(),
            gaps_left_out: gaps.len().saturating_sub(MOST_GAPS),
            stopped: answer.stopped().map(stop_words),
            goes_on: answer.more.is_some(),
            restricted: answer.restricted,
            others: OthersView {
                items: related
                    .items
                    .into_iter()
                    .map(|one| other(one, home, links))
                    .collect(),
                left_out: related.left_out,
                not_compared: related.not_compared,
            },
            definitions: definitions.list,
        }
    }
}

/// The definitions of an answer, by their numbers.
struct Definitions<'a> {
    list: Vec<DefinitionView>,
    numbers: BTreeMap<&'a NodeKey, usize>,
    nodes: &'a [Node],
}

impl<'a> Definitions<'a> {
    fn of(nodes: &'a [Node]) -> Self {
        let numbers = nodes.iter().enumerate();
        Self {
            list: nodes.iter().map(definition).collect(),
            numbers: numbers.map(|(number, node)| (&node.key, number)).collect(),
            nodes,
        }
    }

    /// The number of a definition. One that the answer names and does not describe goes by its key.
    fn number(&mut self, key: &'a NodeKey) -> usize {
        let next = self.list.len();
        let number = *self.numbers.entry(key).or_insert(next);
        if number == next {
            self.list.push(DefinitionView {
                name: key.to_string(),
                test: false,
                is_type: false,
            });
        }
        number
    }

    /// What stands for a package that a manifest names.
    fn of_package(&self, change: &Change) -> Vec<usize> {
        let (Some(path), Some(needed)) = (&change.path, &change.dependency) else {
            return Vec::new();
        };
        let nodes = self.nodes.iter().enumerate();
        nodes
            .filter(|(_, node)| {
                node.address.path == *path && node.address.qualified == needed.package
            })
            .map(|(number, _)| number)
            .collect()
    }
}

fn definition(node: &Node) -> DefinitionView {
    use DeclarationKind::{Enum, Interface, Trait, Type};
    DefinitionView {
        name: node.address.qualified.clone(),
        test: node.test,
        is_type: matches!(node.kind, Type | Interface | Trait | Enum),
    }
}

/// The state that each user is told of. A test is told without one.
fn sides(result: &Impact) -> BTreeMap<&NodeKey, ViewSide> {
    let consumers = result.consumers.iter();
    consumers.map(|one| (one.link.from(), one.side)).collect()
}

/// The commit at which another repository was read; none when it cannot be asked for at the forge.
fn other_state(version: &Version) -> Option<(&RepositoryId, (RepoId, CommitSha))> {
    let repo = RepoId::parse(version.repository.as_str()).ok()?;
    let commit = CommitSha::parse(version.revision.as_str()).ok()?;
    Some((&version.repository, (repo, commit)))
}

/// Makes places of what an answer names.
struct Places<'a> {
    /// The repository of the branch.
    home: &'a RepoId,
    before: Option<CommitSha>,
    after: Option<CommitSha>,
    /// The other repositories, each at the one commit that was read.
    others: BTreeMap<&'a RepositoryId, (RepoId, CommitSha)>,
    links: &'a LinkContext,
}

impl Places<'_> {
    /// A place of the branch in one of the two states that are compared, or one in another repository,
    /// which has one state only.
    fn spot(
        &self,
        repository: Option<&RepositoryId>,
        path: &str,
        lines: Option<(u32, u32)>,
        side: Option<ViewSide>,
    ) -> Spot {
        let elsewhere = repository.filter(|name| name.as_str() != self.home.as_str());
        let state = match (elsewhere, side) {
            (Some(name), _) => self.others.get(name).map(|(repo, commit)| (repo, commit)),
            (None, Some(ViewSide::Before)) => self.before.as_ref().map(|at| (self.home, at)),
            (None, Some(ViewSide::After)) => self.after.as_ref().map(|at| (self.home, at)),
            (None, None) => None,
        };
        Spot {
            repository: elsewhere.map(ToString::to_string),
            path: path.to_owned(),
            line: lines.map(|(first, _)| first),
            link: state.and_then(|(repo, commit)| self.links.at_commit(repo, commit, path, lines)),
        }
    }

    fn address(&self, address: &Address, lines: (u32, u32), side: Option<ViewSide>) -> Spot {
        let path = address.path.as_str();
        self.spot(Some(&address.repository), path, Some(lines), side)
    }

    /// A step of a use, which stands in the repository of the use.
    fn step(
        &self,
        step: &Step,
        repository: Option<&RepositoryId>,
        side: Option<ViewSide>,
    ) -> StepView {
        let line = step.site.place.line;
        StepView {
            words: step_words(step.what),
            name: step.address.as_ref().map(|to| to.qualified.clone()),
            spot: self.spot(repository, step.path.as_str(), Some((line, line)), side),
            weak: match step.origin {
                Origin::Declared => None,
                Origin::Inferred | Origin::Assumed => Some(origin_words(step.origin)),
            },
        }
    }

    fn ground(
        &self,
        evidence: &Evidence,
        repository: Option<&RepositoryId>,
        side: Option<ViewSide>,
    ) -> GroundView {
        let steps = match evidence {
            Evidence::Declared { steps } => {
                let steps = steps.iter();
                steps
                    .map(|step| self.step(step, repository, side))
                    .collect()
            }
            Evidence::Build { .. }
            | Evidence::Adapter { .. }
            | Evidence::Manifest { .. }
            | Evidence::Interface { .. }
            | Evidence::Coverage { .. }
            | Evidence::Name
            | Evidence::Other => Vec::new(),
        };
        let (kind, by) = said_by(evidence);
        GroundView { kind, by, steps }
    }

    /// What is not known. Of the repository of the branch it does not say in which of the two states, so
    /// a place there is no link.
    fn gap(&self, gap: &Gap) -> GapView {
        let lines = gap.site.map(|site| (site.place.line, site.place.line));
        GapView {
            words: gap_words(gap.reason),
            detail: gap.detail.clone().or_else(|| {
                let whole = gap.repository.as_ref().filter(|_| gap.path.is_none());
                whole.map(|repository| tr!("in {repository}", repository = repository))
            }),
            spot: gap
                .path
                .as_ref()
                .map(|path| self.spot(gap.repository.as_ref(), path.as_str(), lines, None)),
        }
    }
}

/// The kind of an evidence, and who says it.
fn said_by(evidence: &Evidence) -> (&'static str, Option<String>) {
    match evidence {
        Evidence::Declared { .. } => ("declared", None),
        Evidence::Build {
            indexer, version, ..
        } => ("build", Some(format!("{indexer} {version}"))),
        Evidence::Adapter {
            id, version, local, ..
        } => {
            let program = format!("{id} {version}");
            let program = if *local {
                tr!(
                    "{program}, from files that are not the revision's",
                    program = program
                )
            } else {
                program
            };
            ("adapter", Some(program))
        }
        Evidence::Manifest { path, .. } => ("manifest", Some(path.to_string())),
        Evidence::Interface { used, .. } => ("interface", Some(used.document.to_string())),
        Evidence::Coverage { test, .. } => ("coverage", test.clone()),
        Evidence::Name => ("name", None),
        Evidence::Other => ("other", None),
    }
}

fn changed<'a>(
    change: &'a Change,
    result: &'a Impact,
    definitions: &mut Definitions<'a>,
    places: &Places<'_>,
) -> ChangeView {
    let address = match (&change.after, &change.before) {
        (Some(after), _) => Some((after, ViewSide::After)),
        (None, Some(before)) => Some((before, ViewSide::Before)),
        (None, None) => None,
    };
    let nodes = result.nodes.iter();
    let ends = [&change.before, &change.after];
    let keys: Vec<NodeKey> = ends.into_iter().flatten().map(Address::key).collect();
    let mut numbers: Vec<usize> = nodes
        .filter(|node| keys.contains(&node.key))
        .map(|node| definitions.number(&node.key))
        .collect();
    numbers.extend(definitions.of_package(change));
    let spot = match (address, &change.path) {
        (Some((address, side)), _) => {
            let lines = lines(address, &result.fragments);
            Some(places.address(address, lines, Some(side)))
        }
        (None, Some(path)) => Some(places.spot(None, path.as_str(), None, Some(ViewSide::After))),
        (None, None) => None,
    };
    let name = address.map(|(address, _)| address.qualified.clone());
    let had = change
        .before
        .as_ref()
        .map(|before| before.qualified.clone());
    ChangeView {
        words: change_words(change.kind),
        before: had.filter(|had| name.as_ref().is_some_and(|name| name != had)),
        name,
        spot,
        detail: detail(change),
        definitions: numbers,
    }
}

/// What else is said of a change: the package, the file it came from, and what is not sure of it.
fn detail(change: &Change) -> Option<String> {
    let from = match (&change.before, &change.after) {
        (Some(before), Some(after)) if before.path != after.path => {
            Some(tr!("from {path}", path = before.path))
        }
        (Some(_) | None, Some(_) | None) => None,
    };
    let partners = change.partners.iter();
    let partners = partners.map(|one| {
        tr!(
            "may be the same as {name} in {path}",
            name = one.qualified,
            path = one.path
        )
    });
    let said: Vec<String> = (change.dependency.as_ref().map(dependency).into_iter())
        .chain(from)
        .chain(change.detail.clone())
        .chain(partners)
        .collect();
    (!said.is_empty()).then(|| said.join("; "))
}

fn dependency(change: &DependencyChange) -> String {
    let versions = |versions: &Option<Vec<String>>| match versions.as_deref() {
        None => tr!("not needed").to_owned(),
        Some([]) => tr!("no version stated").to_owned(),
        Some(versions) => versions.join(", "),
    };
    format!(
        "{} {}: {} → {}",
        change.ecosystem,
        change.package,
        versions(&change.before),
        versions(&change.after)
    )
}

/// The lines of a definition from its name to its end, or the line of its name where its text is not
/// kept whole.
fn lines(address: &Address, fragments: &[Fragment]) -> (u32, u32) {
    let first = address.site.place.line;
    let below = || {
        let fragment = fragments.iter().find(|one| one.address == *address)?;
        let text = fragment.text.as_deref()?;
        if u32::try_from(text.len()).ok()? != address.extent.len() {
            return None;
        }
        let name = address.site.span.start.checked_sub(address.extent.start)?;
        let after_name = text.get(usize::try_from(name).ok()?..)?;
        u32::try_from(after_name.trim_end().matches('\n').count()).ok()
    };
    (first, first.saturating_add(below().unwrap_or(0)))
}

fn used<'a>(
    consumer: &'a Consumer,
    definitions: &mut Definitions<'a>,
    places: &Places<'_>,
) -> UseView {
    let (link, side) = (&consumer.link, consumer.side);
    let line = link.at().place.line;
    let from = definitions.number(link.from());
    let nodes = definitions.nodes;
    let repository = nodes.get(from).map(|node| &node.address.repository);
    // Of a user that the answer does not describe the repository is not known, so no page is.
    let state = repository.and(Some(side));
    let evidence = link.evidence().iter();
    UseView {
        from,
        to: definitions.number(link.to()),
        side,
        broken: consumer.broken,
        relation: link.relation(),
        confidence: link.confidence(),
        distance: link.distance(),
        spot: places.spot(repository, link.path().as_str(), Some((line, line)), state),
        grounds: evidence
            .map(|one| places.ground(one, repository, state))
            .collect(),
    }
}

fn tested<'a>(
    test: &'a RelatedTest,
    definitions: &mut Definitions<'a>,
    sides: &BTreeMap<&NodeKey, ViewSide>,
    places: &Places<'_>,
) -> TestView {
    let nodes = definitions.nodes;
    let node = (test.test.as_ref()).and_then(|key| nodes.iter().find(|node| node.key == *key));
    let named = node.map(|node| node.address.qualified.clone());
    TestView {
        of: definitions.number(&test.of),
        name: test.name.clone().or(named),
        seen: test.observed,
        results: test.evidence.iter().filter_map(result).collect(),
        spot: node.map(|node| {
            let line = node.address.site.place.line;
            places.address(&node.address, (line, line), sides.get(&node.key).copied())
        }),
    }
}

/// How a test ended, when the evidence is a report of it.
fn result(evidence: &Evidence) -> Option<&'static str> {
    match evidence {
        Evidence::Coverage { result, .. } => Some(result_words(*result)),
        Evidence::Declared { .. }
        | Evidence::Build { .. }
        | Evidence::Adapter { .. }
        | Evidence::Manifest { .. }
        | Evidence::Interface { .. }
        | Evidence::Name
        | Evidence::Other => None,
    }
}

fn other(related: RelatedItem, home: &RepoId, links: &LinkContext) -> OtherView {
    let shared = related.shared.into_iter();
    OtherView {
        item: TicketView::of_item(related.item, links),
        branch: related.branch.to_string(),
        repository: related.repository,
        shared: shared
            .map(|Shared { ground, path }| SharedView {
                ground,
                path: if path.repo == *home {
                    path.path.to_string()
                } else {
                    path.to_string()
                },
            })
            .collect(),
        more: related.more_shared,
    }
}
