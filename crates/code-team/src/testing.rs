//! A team for the tests of the use cases: an admin, members, an importer, their claims, and an
//! archive of made-up graphs.

pub mod archive;
pub mod graphs;
pub mod programs;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_app::Actor;
use yw_app::fakes::{Fakes, KeywordEmbedder};
use yw_app::ports::{Embedder, Meaning, ModelId};
use yw_app::use_cases::{
    Authenticate, ClaimItem, ClaimItemInput, CreateItem, CreateItemInput, CreateMember,
    CreateMemberInput, InitProject, InitProjectInput, NewMember, RegisterSession,
    RegisterSessionInput, Release, RemoveMember,
};
use yw_code_model::digest::Digest;
use yw_code_model::facts::FactsVersion;
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{
    Manifest, NewPublication, Pack, PackKind, PackRows, Requirements, Target,
};
use yw_code_model::snapshot::{ResolverVersion, Revision, SelectionVersion, Shelf, SnapshotInputs};
use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, ProjectId, SessionId};
use yw_domain::item::Title;
use yw_domain::member::{DisplayName, Role};
use yw_domain::message::SessionLabel;
use yw_domain::paths::RelPath;
use yw_domain::project::ProjectSlug;
use yw_domain::radar::{BranchName, Footprint, FootprintBase, FootprintDigest};
use yw_domain::repo::RepoId;
use yw_domain::session::{AgentLabel, HostName};
use yw_domain::settings::{ProjectSettings, SettingsDocument};

use self::archive::FakeArchive;
use self::graphs::Files;
use crate::blocking::{Blocking, BlockingError, Job, Lane};
use crate::{Dependencies, DescribeDefinitions};

/// The instant every test starts at.
pub const START: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

/// Two repositories that every member reads.
pub const OPEN: &str = r#"{"repos":[
    {"id":"gadgets","remote":"example.com/acme/gadgets"},
    {"id":"widgets","remote":"example.com/acme/widgets"}]}"#;

/// Two repositories that every member reads. The default branch of `gadgets` is `trunk`.
pub const TRUNK: &str = r#"{"repos":[
    {"id":"gadgets","remote":"example.com/acme/gadgets","code":{"branch":"trunk"}},
    {"id":"widgets","remote":"example.com/acme/widgets"}]}"#;

/// Two repositories, one of which only alice reads.
pub const CLOSED: &str = r#"{"repos":[
    {"id":"gadgets","remote":"example.com/acme/gadgets","code":{"readers":["alice"]}},
    {"id":"widgets","remote":"example.com/acme/widgets"}]}"#;

pub fn repo(id: &str) -> RepoId {
    RepoId::parse(id).unwrap()
}

pub fn branch(name: &str) -> Target {
    Target::Branch(name.to_owned())
}

pub fn base_of(name: &str) -> Target {
    Target::BaseOf(name.to_owned())
}

pub fn named(name: &str) -> BranchName {
    BranchName::parse(name).unwrap()
}

/// The commit whose name is this digit over and over.
pub fn commit(digit: char) -> Revision {
    Revision::parse(&digit.to_string().repeat(40)).unwrap()
}

pub fn document(json: &str) -> SettingsDocument {
    serde_json::from_str(json).unwrap()
}

/// The manifest of a snapshot with nothing in it.
pub fn manifest(repository: &str, revision: &Revision, texts: bool) -> Manifest {
    let nothing = Digest::of(b"");
    Manifest {
        inputs: SnapshotInputs {
            repository: RepositoryId::parse(repository).unwrap(),
            revision: revision.clone(),
            build: None,
            selection: SelectionVersion(1),
            facts: FactsVersion::CURRENT,
            grammars: BTreeMap::new(),
            artifacts: BTreeMap::new(),
            adapters: BTreeMap::new(),
            resolver: ResolverVersion::CURRENT,
            files: nothing,
            packages: nothing,
            interfaces: nothing,
            evidence: nothing,
        },
        packs: BTreeMap::new(),
        unread: 0,
        built_at: None,
        texts,
    }
}

/// An announcement of a snapshot of `widgets`.
pub fn announced(target: Target) -> NewPublication {
    NewPublication {
        target,
        base: None,
        replaces: None,
        out_of_order: false,
        requirements: Requirements::default(),
        manifest: manifest("widgets", &commit('a'), false),
    }
}

/// A pack of this kind with nothing in it.
pub fn pack(kind: PackKind) -> Pack {
    let rows = match kind {
        PackKind::Files => PackRows::Files(Vec::new()),
        PackKind::Facts => PackRows::Facts(Vec::new()),
        PackKind::Packages => PackRows::Packages(Vec::new()),
        PackKind::Interfaces => PackRows::Interfaces(Vec::new()),
        PackKind::Witnesses => PackRows::Witnesses(Vec::new()),
        PackKind::Bindings => PackRows::Bindings(Vec::new()),
        PackKind::Observations => PackRows::Observations(Vec::new()),
        PackKind::Gaps => PackRows::Gaps(Vec::new()),
        PackKind::Texts => PackRows::Texts(Vec::new()),
    };
    Pack { place: 0, rows }
}

/// Runs every job at once, on the thread that asks.
pub struct AtOnce;

#[async_trait]
impl Blocking for AtOnce {
    async fn run(&self, _: Lane, job: Job) -> Result<(), BlockingError> {
        job();
        Ok(())
    }
}

/// A member with a session.
pub struct Person {
    pub actor: Actor,
    pub session: SessionId,
}

/// A model of this version for which these words mean the same.
pub fn model(version: &str, alike: &[&str]) -> Arc<dyn Embedder> {
    let id = ModelId::new("tiny-model", version).unwrap();
    Arc::new(KeywordEmbedder::new(id, &[alike]))
}

/// Gives every definition of the default branches its vector.
pub async fn describe(mut describing: DescribeDefinitions) {
    assert!(describing.look().await.unwrap().is_empty());
    while describing.step().await.unwrap() {}
}

/// The project `acme` and its archive.
pub struct Team {
    pub fakes: Fakes,
    pub app: yw_app::Dependencies,
    pub deps: Dependencies,
    pub archive: Arc<FakeArchive>,
    pub project: ProjectId,
    /// An admin.
    pub alice: Person,
    /// A member.
    pub bob: Person,
    /// Another member.
    pub carol: Person,
    /// An importer.
    pub robot: Actor,
}

impl Team {
    pub async fn with(settings: &str) -> Self {
        let fakes = Fakes::new(START);
        let app = fakes.dependencies();
        let created = InitProject::new(&app)
            .execute(InitProjectInput {
                slug: ProjectSlug::parse("acme").unwrap(),
                admin: new_member("alice"),
            })
            .await
            .unwrap();
        let authenticate = Authenticate::new(&app);
        let admin = authenticate.execute(created.token.expose()).await.unwrap();
        let mut others = Vec::new();
        for (name, role) in [
            ("bob", Role::Member),
            ("carol", Role::Member),
            ("robot", Role::Importer),
        ] {
            let member = new_member(name);
            let created = CreateMember::new(&app)
                .execute(&admin, CreateMemberInput { member, role })
                .await
                .unwrap();
            let token = created.token;
            others.push(authenticate.execute(token.expose()).await.unwrap());
        }
        let [bob, carol, robot] = <[Actor; 3]>::try_from(others).unwrap();
        let archive = Arc::new(FakeArchive::default());
        let blocking = Arc::new(AtOnce);
        let (reads, vectors) = (archive.clone(), archive.clone());
        let deps = Dependencies::new(
            &app,
            archive.clone(),
            reads,
            vectors,
            blocking,
            Meaning::Off,
        );
        let team = Self {
            deps,
            archive,
            project: created.project.id,
            alice: person(&app, admin, "alice").await,
            bob: person(&app, bob, "bob").await,
            carol: person(&app, carol, "carol").await,
            robot,
            fakes,
            app,
        };
        team.store_settings(settings).await;
        team
    }

    /// The ports of a server with this model, over the same records and archive.
    pub fn with_model(&self, model: Arc<dyn Embedder>) -> Dependencies {
        Dependencies {
            meaning: Meaning::On(model),
            ..self.deps.clone()
        }
    }

    pub async fn store_settings(&self, json: &str) {
        let mut tx = self.app.store.begin().await.unwrap();
        tx.put_settings(self.project, &document(json))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// The shelf of a repository of the project.
    pub fn shelf(&self, repository: &str) -> Shelf {
        Shelf {
            project: format!("{}-{}", self.project.get(), START.unix_timestamp()),
            repository: RepositoryId::parse(repository).unwrap(),
        }
    }

    /// Publishes files on a branch.
    pub fn put(&self, repository: &str, name: &str, digit: char, files: Files) -> Digest {
        let shelf = self.shelf(repository);
        self.archive
            .put(&shelf, &branch(name), &commit(digit), None, files)
    }

    /// Publishes files on a branch that came off the commit `base`.
    pub fn put_over(&self, name: &str, digit: char, base: char, files: Files) -> Digest {
        let (shelf, base) = (self.shelf("widgets"), commit(base));
        self.archive
            .put(&shelf, &branch(name), &commit(digit), Some(&base), files)
    }

    /// A new item, claimed with its branch in each repository.
    pub async fn claim(&self, who: &Person, branches: &[(&str, &str)]) -> ItemId {
        let item = CreateItem::new(&self.app)
            .execute(
                &who.actor,
                CreateItemInput::new(None, Title::parse("Work on the totals").unwrap()),
            )
            .await
            .unwrap()
            .item
            .item
            .id;
        let branches = branches.iter();
        let input = ClaimItemInput {
            item,
            session: who.session,
            areas: Vec::new(),
            wide: None,
            kind: None,
            branches: branches
                .map(|(repo, branch)| ((*repo).to_owned(), named(branch)))
                .collect(),
        };
        ClaimItem::new(&self.app)
            .execute(&who.actor, input)
            .await
            .unwrap();
        item
    }

    pub async fn release(&self, who: &Person, item: ItemId) {
        let release = Release::new(&self.app);
        release.execute(&who.actor, item).await.unwrap();
    }

    pub async fn remove(&self, handle: &str) {
        RemoveMember::new(&self.app)
            .execute(&self.alice.actor, &Handle::parse(handle).unwrap())
            .await
            .unwrap();
    }

    /// Stores what the branch of a claim changes in a repository, and whether that is all.
    pub async fn footprint(
        &self,
        item: ItemId,
        (repository, name): (&str, &str),
        paths: &[&str],
        is_whole: bool,
    ) {
        let paths: BTreeSet<RelPath> = paths
            .iter()
            .map(|path| RelPath::parse(path).unwrap())
            .collect();
        let mut tx = self.app.store.begin().await.unwrap();
        let settings = tx.settings(self.project).await.unwrap().unwrap();
        let settings = ProjectSettings::parse(&settings, &self.app.hot_rules).unwrap();
        let footprint = Footprint {
            item,
            repo: repo(repository),
            branch: named(name),
            base: FootprintBase {
                branch: named("main"),
                sha: CommitSha::parse(&"a".repeat(40)).unwrap(),
                at: START,
            },
            distance: None,
            truncated: !is_whole,
            path_count: paths.len(),
            digest: FootprintDigest::of(&repo(repository), &paths, &settings),
        };
        tx.save_footprint(self.project, &footprint, &paths)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// Moves the clock.
    pub fn advance(&self, by: Duration) {
        self.fakes.clock.advance(by);
    }
}

fn new_member(handle: &str) -> NewMember {
    NewMember {
        handle: Handle::parse(handle).unwrap(),
        display_name: DisplayName::parse(handle).unwrap(),
        external_login: None,
    }
}

async fn person(app: &yw_app::Dependencies, actor: Actor, name: &str) -> Person {
    let session = RegisterSession::new(app)
        .execute(
            &actor,
            RegisterSessionInput {
                host: HostName::parse(name).unwrap(),
                label: SessionLabel::parse(&format!("{name}/4f2a91c0")).unwrap(),
                agent: AgentLabel::parse("agent").unwrap(),
                push: false,
            },
        )
        .await
        .unwrap()
        .id;
    Person { actor, session }
}
