use std::future::{Future, poll_fn};
use std::path::PathBuf;
use std::pin::pin;
use std::task::Poll;

use time::Duration;

use yw_domain::colour::Colour;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::{ExternalLogin, Role};
use yw_domain::project::{ProjectLook, ProjectName};

use super::*;
use crate::fakes::{ArchiveCall, FakeArchives, FakeSealer, MemoryStore, SequentialIds};
use crate::ports::{
    KeyId, RefusedReason, SealedToken, Store, StoredTrackerToken, TokenOwner, TokenRefusal,
};
use crate::tracker_token::TrackerToken;
use crate::use_cases::testing::{Env, START, move_away, new_member};
use crate::use_cases::{CreateMember, CreateMemberInput};

/// The keys of the two servers, and one neither of them has.
const THEIRS: u8 = 1;
const OURS: u8 = 2;
const ANOTHER: u8 = 9;

fn key(digit: u8) -> Arc<dyn TokenSealer> {
    Arc::new(FakeSealer::new(KeyId::from_bytes([digit; 8])))
}

fn slug(text: &str) -> ProjectSlug {
    ProjectSlug::parse(text).unwrap()
}

fn file() -> PathBuf {
    PathBuf::from("/imports/widgets.yw")
}

/// A cipher that fails at every token.
struct SealsNothing;

impl TokenSealer for SealsNothing {
    fn key(&self) -> KeyId {
        KeyId::from_bytes([OURS; 8])
    }

    fn seal(&self, _: &TrackerToken, _: TokenOwner) -> Result<SealedToken, SealError> {
        Err(SealError("this cipher seals nothing".into()))
    }

    fn open(&self, _: &SealedToken, _: TokenOwner) -> Option<TrackerToken> {
        None
    }
}

/// What `work` answers without waiting for anything: every stand-in answers at once unless one
/// waits for something the work itself still holds.
async fn at_once<T>(work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    match poll_fn(|cx| Poll::Ready(work.as_mut().poll(cx))).await {
        Poll::Ready(answer) => answer,
        Poll::Pending => panic!("the import waits for a transaction of its own"),
    }
}

/// A project exported by one server, and another server, with no project yet, that has its file.
struct Arriving {
    there: Env,
    here: Arc<MemoryStore>,
    archives: Arc<FakeArchives>,
    ids: Arc<SequentialIds>,
}

impl Arriving {
    async fn new() -> Self {
        let there = Env::new().await;
        let here = Arc::new(MemoryStore::default());
        let archives = Arc::new(FakeArchives::new(here.clone()));
        archives.arrives(&file(), there.fakes.store.clone(), there.project);
        let ids = Arc::new(SequentialIds::default());
        // The project gets an id here that it did not have there.
        while ids.next() <= there.project.get() {}
        Self {
            there,
            here,
            archives,
            ids,
        }
    }

    /// A project whose members alice, bob and adam, in the order they joined, each store a token
    /// sealed under the source server's key.
    async fn with_tokens() -> Self {
        let arriving = Self::new().await;
        let adam = CreateMember::new(&arriving.there.deps)
            .execute(
                &arriving.there.alice.actor,
                CreateMemberInput {
                    member: new_member("adam"),
                    role: Role::Member,
                },
            )
            .await
            .unwrap()
            .member
            .id;
        for (member, name) in [
            (arriving.there.alice.actor.member, "alice"),
            (arriving.there.bob.actor.member, "bob"),
            (adam, "adam"),
        ] {
            arriving.stores_a_token(member, name, THEIRS).await;
        }
        arriving
    }

    /// The member stores the token `<name>-token` for the login `<name>-gh` on the source server,
    /// sealed under the key of this digit.
    async fn stores_a_token(&self, member: MemberId, name: &str, digit: u8) {
        let owner = TokenOwner {
            project: self.there.project,
            member,
        };
        let token = TrackerToken::parse(&format!("{name}-token")).unwrap();
        self.keeps_there(&StoredTrackerToken {
            member,
            sealed: key(digit).seal(&token, owner).unwrap(),
            login: ExternalLogin::parse(&format!("{name}-gh")).unwrap(),
            scopes: None,
            set_at: START,
            last_used_at: None,
            refused: None,
        })
        .await;
    }

    async fn keeps_there(&self, token: &StoredTrackerToken) {
        let mut tx = self.there.deps.store.begin().await.unwrap();
        tx.put_tracker_token(self.there.project, token)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn member_there(&self, handle: &str) -> MemberId {
        let handle = Handle::parse(handle).unwrap();
        let mut tx = self.there.deps.store.read().await.unwrap();
        let member = tx.member_by_handle(self.there.project, &handle).await;
        member.unwrap().unwrap().id
    }

    /// The GitHub tokens of the project as the source server stores them.
    async fn tokens_there(&self) -> Vec<StoredTrackerToken> {
        let mut tx = self.there.deps.store.read().await.unwrap();
        tx.tracker_tokens(self.there.project).await.unwrap()
    }

    /// The GitHub tokens of a project as this server stores them.
    async fn tokens_here(&self, project: ProjectId) -> Vec<StoredTrackerToken> {
        let mut tx = self.here.read().await.unwrap();
        tx.tracker_tokens(project).await.unwrap()
    }

    /// Imports the file, and sees that it was let go of however that ended.
    async fn import(
        &self,
        named: Option<&str>,
        source: Option<Arc<dyn TokenSealer>>,
        ours: Option<Arc<dyn TokenSealer>>,
    ) -> Result<Imported, ImportError> {
        let import = ImportProject::new(self.archives.clone(), self.ids.clone(), ours);
        let outcome = at_once(import.execute(&file(), named.map(slug), source)).await;
        assert_eq!(
            self.archives.calls().last(),
            Some(&ArchiveCall::Close(file())),
            "{outcome:?}"
        );
        outcome
    }

    /// The sentence an import is refused with, which stores nothing here.
    async fn refused(
        &self,
        named: Option<&str>,
        source: Option<Arc<dyn TokenSealer>>,
        ours: Option<Arc<dyn TokenSealer>>,
    ) -> String {
        self.here.fail_next_commit();
        let refused = self.import(named, source, ours).await.unwrap_err();
        let next = self.here.begin().await.unwrap().commit().await;
        assert!(next.is_err(), "the import committed nothing: {refused}");
        refused.to_string()
    }
}

#[tokio::test]
async fn a_project_whose_slug_is_taken_is_imported_only_under_another_one() {
    let arriving = Arriving::new().await;
    arriving.there.item("gh:acme/widgets#42").await;
    // The id the arriving project had there is another project's here.
    let namesake = ProjectRecord::new(arriving.there.project, slug("widgets"), START);
    let mut tx = arriving.here.begin().await.unwrap();
    tx.insert_project(&namesake).await.unwrap();
    tx.commit().await.unwrap();

    let taken = "this server has a project 'widgets' already";
    assert_eq!(arriving.refused(None, None, None).await, taken);
    move_away(&*arriving.here, namesake.id, None).await;
    assert_eq!(
        arriving.refused(None, None, None).await,
        taken,
        "a project that moved away keeps its slug"
    );

    let imported = arriving
        .import(Some("widgets-2"), None, None)
        .await
        .unwrap();

    assert_eq!(imported.project.slug, slug("widgets-2"));
    assert_eq!((imported.members, imported.items), (3, 1));
    let mut tx = arriving.here.read().await.unwrap();
    assert_eq!(
        tx.project_by_slug(&slug("widgets-2")).await.unwrap(),
        Some(imported.project)
    );
}

#[tokio::test]
async fn a_project_looks_here_as_it_did_there() {
    let arriving = Arriving::new().await;
    let look = ProjectLook {
        name: Some(ProjectName::parse("The widgets shop").unwrap()),
        colour: Colour::Teal,
    };
    let mut tx = arriving.there.deps.store.begin().await.unwrap();
    tx.set_project_look(arriving.there.project, &look)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let imported = arriving.import(None, None, None).await.unwrap();
    assert_eq!(imported.project.look, look);
}

#[tokio::test]
async fn a_project_that_is_here_is_not_imported_again_under_any_slug() {
    let arriving = Arriving::new().await;
    arriving.import(Some("gadgets"), None, None).await.unwrap();

    for named in [None, Some("gadgets")] {
        assert_eq!(
            arriving.refused(named, None, None).await,
            "this project is already on this server as 'gadgets'; a project is imported once",
            "{named:?}"
        );
    }
}

#[tokio::test]
async fn github_tokens_open_here_for_their_members_and_keep_what_is_known_of_them() {
    let arriving = Arriving::with_tokens().await;
    let bob = arriving.there.bob.actor.member;
    let mut tokens = arriving.tokens_there().await;
    let refused = tokens.iter_mut().find(|token| token.member == bob).unwrap();
    refused.scopes = Some(vec!["repo".to_owned()]);
    refused.last_used_at = Some(START + Duration::hours(1));
    refused.refused = Some(TokenRefusal {
        at: START + Duration::hours(2),
        reason: RefusedReason::MissingPermission,
    });
    arriving.keeps_there(refused).await;

    let imported = arriving
        .import(None, Some(key(THEIRS)), Some(key(OURS)))
        .await
        .unwrap();

    let here = arriving.tokens_here(imported.project.id).await;
    let opened: Vec<String> = here
        .iter()
        .map(|token| {
            let owner = TokenOwner {
                project: imported.project.id,
                member: token.member,
            };
            let opened = key(OURS).open(&token.sealed, owner);
            opened.map_or_else(String::new, |token| token.expose().to_owned())
        })
        .collect();
    assert_eq!(opened, ["alice-token", "bob-token", "adam-token"]);
    for (token, arrived) in tokens.iter_mut().zip(&here) {
        token.sealed = arrived.sealed.clone();
    }
    assert_eq!(here, tokens);
    assert_eq!(
        (
            imported.resealed,
            imported.ask_again,
            imported.dropped_because
        ),
        (3, Vec::new(), None)
    );
}

#[tokio::test]
async fn without_a_key_on_either_side_no_github_token_is_kept_and_their_members_are_named() {
    let no_source_key = "the key of the server they were stored on was not given";
    for (source, ours, because) in [
        (None, Some(OURS), no_source_key.to_owned()),
        (
            Some(THEIRS),
            None,
            "this server has no key to encrypt them with".to_owned(),
        ),
        (
            None,
            None,
            format!("{no_source_key}, and this server has none to encrypt them with"),
        ),
    ] {
        let arriving = Arriving::with_tokens().await;

        let imported = arriving
            .import(None, source.map(key), ours.map(key))
            .await
            .unwrap();

        let kept = arriving.tokens_here(imported.project.id).await;
        assert_eq!(kept, [], "{because}");
        assert_eq!(imported.resealed, 0, "{because}");
        let named: Vec<&str> = imported.ask_again.iter().map(Handle::as_str).collect();
        assert_eq!(named, ["adam", "alice", "bob"], "{because}");
        assert_eq!(imported.dropped_because.unwrap().to_string(), because);
    }
}

#[tokio::test]
async fn only_the_member_whose_token_is_under_an_older_key_is_asked_for_it_again() {
    let arriving = Arriving::with_tokens().await;
    let bob = arriving.there.bob.actor.member;
    arriving.stores_a_token(bob, "bob", ANOTHER).await;

    let imported = arriving
        .import(None, Some(key(THEIRS)), Some(key(OURS)))
        .await
        .unwrap();

    let kept = arriving.tokens_here(imported.project.id).await;
    assert_eq!((kept.len(), imported.resealed), (2, 2));
    assert!(kept.iter().all(|token| token.member != bob), "{kept:?}");
    assert_eq!(imported.ask_again, [Handle::parse("bob").unwrap()]);
    assert_eq!(
        imported.dropped_because.unwrap().to_string(),
        "they do not open under the key given for the server they were stored on"
    );
}

#[tokio::test]
async fn a_removed_member_is_neither_counted_nor_asked_for_a_token() {
    let arriving = Arriving::with_tokens().await;
    let adam = arriving.member_there("adam").await;
    let mut tx = arriving.there.deps.store.begin().await.unwrap();
    tx.remove_member(arriving.there.project, adam, START)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let imported = arriving.import(None, None, Some(key(OURS))).await.unwrap();

    assert_eq!(imported.members, 3, "alice, bob and the importer");
    let named: Vec<&str> = imported.ask_again.iter().map(Handle::as_str).collect();
    assert_eq!(named, ["alice", "bob"]);
}

#[tokio::test]
async fn a_source_key_that_opens_none_of_the_tokens_refuses_the_import() {
    let arriving = Arriving::with_tokens().await;

    let refused = arriving
        .refused(None, Some(key(ANOTHER)), Some(key(OURS)))
        .await;

    assert_eq!(
        refused,
        "the key given for the server the project comes from opens none of the GitHub tokens in \
         the file, so the project was not imported"
    );
}

#[tokio::test]
async fn a_source_key_is_no_obstacle_to_a_project_without_github_tokens() {
    let arriving = Arriving::new().await;

    let imported = arriving
        .import(None, Some(key(THEIRS)), Some(key(OURS)))
        .await
        .unwrap();

    assert_eq!((imported.resealed, imported.dropped_because), (0, None));
}

#[tokio::test]
async fn a_token_that_cannot_be_encrypted_here_refuses_the_import_and_is_not_dropped() {
    let arriving = Arriving::with_tokens().await;

    let refused = arriving
        .refused(None, Some(key(THEIRS)), Some(Arc::new(SealsNothing)))
        .await;

    assert_eq!(
        refused,
        "a GitHub token could not be encrypted, so the project was not imported; try again"
    );
}
