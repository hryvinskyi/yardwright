//! A team's archive as the server keeps it: published, gone back in, cleaned and read meanwhile.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_app::Actor;
use yw_app::fakes::Fakes;
use yw_app::ports::Meaning;
use yw_app::use_cases::{ApplySettings, Authenticate, InitProject, InitProjectInput, NewMember};
use yw_code_model::answer::{Continuation, Exploration};
use yw_code_model::facts::{FactsVersion, FileFacts, GrammarVersion};
use yw_code_model::names::{Language, RelativePath, RepositoryId};
use yw_code_model::publication::{
    AskedKind, NewPublication, Pack, PackCursor, PackKind, Pointer, Requirements, Target,
};
use yw_code_model::snapshot::{Layer, Revision, SelectionVersion, Shelf};
use yw_code_store::{
    ExtractError, Extractor, ListedFile, Listing, Purpose, SourceError, Store, Versions, ViewKey,
    ViewName, ViewSource,
};
use yw_code_team::{
    At, BeginPublication, Blocking, BlockingError, CodeError, Dependencies, ExploreAsk,
    ExploreTeam, GoBack, Job, Lane, MOST_BYTES, MissingFacts, Publish, PublishState, SendPack,
    SweepSnapshots, TeamAnswer,
};
use yw_domain::handle::Handle;
use yw_domain::member::DisplayName;
use yw_domain::project::ProjectSlug;
use yw_domain::repo::RepoId;

use crate::programs::{facts, path};

const FILES: [(&str, &str); 3] = [
    ("src/bill.rs", "fn bill { src/total#total }"),
    ("src/cart.rs", "fn checkout { src/total#total }"),
    ("src/total.rs", "fn total { 1 }"),
];

struct AtOnce;

#[async_trait]
impl Blocking for AtOnce {
    async fn run(&self, _: Lane, job: Job) -> Result<(), BlockingError> {
        job();
        Ok(())
    }
}

/// The files at a commit.
struct Commit(Revision);

impl ViewSource for Commit {
    fn list(&self) -> Result<Listing, SourceError> {
        let files = FILES.iter().map(|(file, _)| ListedFile {
            path: path(file),
            stamp: self.0.to_string(),
            language: Language::rust(),
        });
        Ok(Listing {
            revision: self.0.clone(),
            layer: Layer::Revision,
            at: None,
            selection: SelectionVersion(1),
            files: files.collect(),
            packages: Vec::new(),
            gaps: Vec::new(),
            unread: 0,
        })
    }

    fn read(&self, file: &ListedFile) -> Result<Vec<u8>, SourceError> {
        let mut files = FILES.iter();
        let text = files.find(|(path, _)| *path == file.path.as_str());
        Ok(text.unwrap().1.as_bytes().to_vec())
    }

    fn is_still(&self, _: &Listing) -> Result<bool, SourceError> {
        Ok(true)
    }
}

struct Lines;

impl Extractor for Lines {
    fn versions(&self) -> Versions {
        let grammar = GrammarVersion("fake".to_owned());
        Versions {
            facts: FactsVersion::CURRENT,
            grammars: BTreeMap::from([(Language::rust(), grammar)]),
        }
    }

    fn extract(
        &self,
        path: &RelativePath,
        _: &Language,
        bytes: &[u8],
    ) -> Result<FileFacts, ExtractError> {
        Ok(facts(path.as_str(), std::str::from_utf8(bytes)?))
    }
}

struct Server {
    _directory: tempfile::TempDir,
    fakes: Fakes,
    deps: Dependencies,
    alice: Actor,
}

impl Server {
    async fn start() -> Self {
        let fakes = Fakes::new(OffsetDateTime::UNIX_EPOCH);
        let app = fakes.dependencies();
        let admin = NewMember {
            handle: Handle::parse("alice").unwrap(),
            display_name: DisplayName::parse("Alice").unwrap(),
            external_login: None,
        };
        let slug = ProjectSlug::parse("acme").unwrap();
        let init = InitProject::new(&app);
        let created = init.execute(InitProjectInput { slug, admin }).await;
        let token = created.unwrap().token;
        let alice = Authenticate::new(&app).execute(token.expose()).await;
        let alice = alice.unwrap();
        let settings = serde_json::from_str(r#"{"code":{"keep":1}}"#).unwrap();
        let apply = ApplySettings::new(&app);
        apply.execute(&alice, settings).await.unwrap();

        let directory = tempfile::tempdir().unwrap();
        let archive = Store::open(&directory.path().join("code.sqlite3"), Purpose::Team);
        let archive = Arc::new(archive.unwrap());
        let deps = Dependencies::new(
            &app,
            archive.clone(),
            archive.clone(),
            archive,
            Arc::new(AtOnce),
            Meaning::Off,
        );
        Self {
            _directory: directory,
            fakes,
            deps,
            alice,
        }
    }

    /// Reads a commit on a machine and publishes it on `main`.
    async fn publish(&self, revision: &Revision, replaces: Option<Pointer>) -> Pointer {
        let machine = tempfile::tempdir().unwrap();
        let machine = Store::open(&machine.path().join("code.sqlite3"), Purpose::Machine);
        let machine = machine.unwrap();
        let key = ViewKey {
            shelf: Shelf {
                project: "local".to_owned(),
                repository: RepositoryId::parse(RepoId::IMPLICIT).unwrap(),
            },
            name: ViewName::Revision(revision.clone()),
        };
        machine
            .synchronise(&key, None, &Commit(revision.clone()), &Lines)
            .unwrap();
        let new = NewPublication {
            target: Target::Branch("main".to_owned()),
            base: None,
            replaces,
            out_of_order: false,
            requirements: Requirements::default(),
            manifest: machine.manifest(&key).unwrap(),
        };
        let (alice, repo) = (&self.alice, repo());
        let begin = BeginPublication::new(&self.deps);
        let id = begin.execute(alice, &repo, new).await.unwrap().id;
        let mut packs = Vec::new();
        for kind in PackKind::PROMISED {
            packs.extend(packs_of(&machine, &key, kind));
        }
        let send = SendPack::new(&self.deps);
        for pack in packs {
            send.execute(alice, &repo, id, pack).await.unwrap();
        }
        let missing = MissingFacts::new(&self.deps);
        let missing = missing.execute(alice, &repo, id, AskedKind::Facts, None);
        let missing = missing.await.unwrap().rows;
        for pack in machine.facts_for(&key, &missing).unwrap() {
            send.execute(alice, &repo, id, pack).await.unwrap();
        }
        let publish = Publish::new(&self.deps);
        match publish.execute(alice, &repo, id).await.unwrap() {
            PublishState::Published { pointer, .. } => pointer,
            other => panic!("{other:?}"),
        }
    }

    async fn explore(
        &self,
        more: Option<Continuation>,
    ) -> Result<TeamAnswer<Exploration>, CodeError> {
        let ask = ExploreAsk {
            repository: repo(),
            at: At::Default,
            question: "`total`".to_owned(),
            across: None,
            depth: 1,
            limit: 1,
            bytes: MOST_BYTES,
            more,
        };
        ExploreTeam::new(&self.deps).execute(&self.alice, ask).await
    }
}

fn repo() -> RepoId {
    RepoId::parse(RepoId::IMPLICIT).unwrap()
}

fn commit(digit: char) -> Revision {
    Revision::parse(&digit.to_string().repeat(40)).unwrap()
}

fn packs_of(machine: &Store, key: &ViewKey, kind: PackKind) -> Vec<Pack> {
    let mut packs = Vec::new();
    let mut after: Option<PackCursor> = None;
    loop {
        let text = after.as_ref().map(PackCursor::to_string);
        let Some(pack) = machine.packs_of(key, kind, text.as_deref()).unwrap() else {
            return packs;
        };
        after = PackCursor::behind(after.as_ref(), &pack);
        packs.push(pack);
        assert!(packs.len() < 99, "{kind:?} is sent for ever");
    }
}

#[tokio::test]
async fn a_generation_that_is_read_outlives_a_sweep_until_its_time_is_over() {
    let server = Server::start().await;
    let first = server.publish(&commit('a'), None).await;
    let second = server.publish(&commit('b'), Some(first)).await;
    let main = Target::Branch("main".to_owned());
    let go_back = GoBack::new(&server.deps);
    let back = go_back
        .execute(&server.alice, &repo(), main, second, 1)
        .await;
    let back = back.unwrap();
    let begun = server.explore(None).await.unwrap();
    assert_eq!(begun.answer.actual.revision, commit('a'));
    let more = begun.answer.more;
    assert!(more.is_some());

    server.publish(&commit('c'), Some(back)).await;
    let sweep = SweepSnapshots::new(&server.deps);
    server.fakes.clock.advance(Duration::minutes(10));
    let swept = sweep.execute().await.unwrap();
    assert_eq!(swept.generations, 1);
    let going_on = server.explore(more.clone()).await.unwrap();
    assert_eq!(going_on.answer.actual.revision, commit('a'));

    // The second part lent it for another quarter of an hour.
    server.fakes.clock.advance(Duration::minutes(14));
    assert_eq!(sweep.execute().await.unwrap().generations, 0);
    server.fakes.clock.advance(Duration::minutes(2));
    assert_eq!(sweep.execute().await.unwrap().generations, 1);
    let expired = server.explore(more).await.unwrap_err();
    assert_eq!(expired.code(), "view_expired");
    let now = server.explore(None).await.unwrap();
    assert_eq!(now.answer.actual.revision, commit('c'));
}
