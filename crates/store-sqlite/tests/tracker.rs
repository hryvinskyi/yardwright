//! What yw asks of the outside tracker as members work, over the SQLite store on a real file: the
//! actions each change of a published item causes are written in the change's own transaction,
//! an issue closes on completion or only on evidence as the project says, a member's stored token
//! puts their waiting actions back in the queue, a removed member's unfinished actions end, a
//! claim refused after it opened its item's issue keeps the issue and nothing of the claim, and a
//! refusal of a token marks only that token, never one its member stored during the call.

#[cfg(test)]
mod tracker {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::{Connection, SqliteConnection};
    use tempfile::TempDir;
    use time::OffsetDateTime;

    use async_trait::async_trait;
    use yw_app::fakes::{FakeForge, FakeTracker, Fakes, ScriptedVerifier};
    use yw_app::ports::{
        BoardCatalog, BoardRow, BoardShape, ConditionalRead, Deployment, DeploymentStatus, Etag,
        ForgePull, IssueAt, IssueListing, PullRead, Read, RefusedReason, Store, TokenTools,
        TrackedComment, TrackedIssue, TrackerError, TrackerIngest, TrackerTokens,
    };
    use yw_app::tracker_token::TrackerToken;
    use yw_app::use_cases::{
        ClaimItemInput, CompleteInput, CreateItemInput, CreateMemberInput, DropItemInput,
        GiveEvidenceInput, InitProjectInput, NewMember, RegisterSessionInput, SetStageInput,
        SetTrackerToken, StartReviewInput, UseCases,
    };
    use yw_app::{Actor, AppError, Dependencies};
    use yw_domain::commit::CommitSha;
    use yw_domain::handle::Handle;
    use yw_domain::ids::{ItemId, NoteId, ProjectId, SessionId};
    use yw_domain::item::{
        ChangeReason, DropReason, Evidence, ExternalRef, ItemStatus, Stage, Title,
    };
    use yw_domain::member::{DisplayName, ExternalLogin, Role};
    use yw_domain::message::SessionLabel;
    use yw_domain::project::ProjectSlug;
    use yw_domain::review::PrRef;
    use yw_domain::session::{AgentLabel, HostName};
    use yw_domain::settings::{Board, SettingsDocument};
    use yw_domain::tracker::{
        Action, ActionKind, ActionOn, ActionPayload, ActionState, CloseReason, Comment,
        CommentBody, CommentMarker, IssueNumber, NewAction, PullEnd, RowProjection, TrackerRepo,
        blockers,
    };
    use yw_store_sqlite::SqliteStore;
    use yw_token_cipher::{OsNonces, TokenKey, XChaChaSealer};

    /// A project of two GitHub repositories, `widgets` tracked and `gadgets` not, whose board
    /// maps every column, with alice its reader and issues closing `on` completion or evidence.
    fn settings(on: &str) -> SettingsDocument {
        serde_json::from_str(&format!(
            r#"{{"repos":[{{"id":"widgets","remote":"https://github.com/acme/widgets"}},
                         {{"id":"gadgets","remote":"https://github.com/acme/gadgets"}}],
                "tracker":{{"kind":"github",
                            "board":{{"owner":"acme","number":3,"owner_type":"organization"}},
                            "repos":["acme/widgets"],"default_repo":"acme/widgets",
                            "reader":"alice",
                            "columns":{{"published":"Todo","claimed":"In progress",
                                        "in_review":"Code review","ready_for_qa":"Ready for QA"}},
                            "close":{{"on":"{on}"}}}}}}"#
        ))
        .unwrap()
    }

    /// The project on a fresh database file: alice its admin and the tracker's reader, and bob a
    /// member with a session.
    struct World {
        store: Arc<SqliteStore>,
        path: PathBuf,
        verifier: Arc<ScriptedVerifier>,
        forge: Arc<FakeForge>,
        tracker: Arc<FakeTracker>,
        deps: Dependencies,
        app: UseCases,
        alice: Actor,
        bob: Actor,
        bob_session: SessionId,
        _dir: TempDir,
    }

    fn member(handle: &str) -> NewMember {
        NewMember {
            handle: Handle::parse(handle).unwrap(),
            display_name: DisplayName::parse(handle).unwrap(),
            external_login: None,
        }
    }

    fn reason(text: &str) -> ChangeReason {
        ChangeReason::parse(text).unwrap()
    }

    fn evidence(text: &str) -> Evidence {
        Evidence::parse(text).unwrap()
    }

    impl World {
        async fn new(on: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("yw.db");
            let store = Arc::new(SqliteStore::open(&path).await.unwrap());
            let fakes = Fakes::new(OffsetDateTime::UNIX_EPOCH);
            let verifier = Arc::new(ScriptedVerifier::default());
            let deps = Dependencies {
                store: store.clone(),
                tracker_tokens: TrackerTokens::On(TokenTools {
                    sealer: Arc::new(XChaChaSealer::new(
                        TokenKey::from_bytes(&[7; 32]).unwrap(),
                        Arc::new(OsNonces),
                    )),
                    verifier: verifier.clone(),
                }),
                ..fakes.dependencies()
            };
            let app = UseCases::new(&deps);
            let created = app
                .init_project
                .execute(InitProjectInput {
                    slug: ProjectSlug::parse("widgets").unwrap(),
                    admin: member("alice"),
                })
                .await
                .unwrap();
            let alice = app
                .authenticate
                .execute(created.token.expose())
                .await
                .unwrap();
            let mut tx = store.begin().await.unwrap();
            tx.put_settings(alice.project, &settings(on)).await.unwrap();
            tx.commit().await.unwrap();
            let token = app
                .create_member
                .execute(
                    &alice,
                    CreateMemberInput {
                        member: member("bob"),
                        role: Role::Member,
                    },
                )
                .await
                .unwrap()
                .token;
            let bob = app.authenticate.execute(token.expose()).await.unwrap();
            let bob_session = app
                .register_session
                .execute(
                    &bob,
                    RegisterSessionInput {
                        host: HostName::parse("desktop").unwrap(),
                        label: SessionLabel::parse("desktop/mcp").unwrap(),
                        agent: AgentLabel::parse("agent").unwrap(),
                        push: false,
                    },
                )
                .await
                .unwrap()
                .id;
            Self {
                store,
                path,
                verifier,
                forge: fakes.forge.clone(),
                tracker: fakes.tracker.clone(),
                deps,
                app,
                alice,
                bob,
                bob_session,
                _dir: dir,
            }
        }

        fn project(&self) -> ProjectId {
            self.alice.project
        }

        async fn item(&self, reference: Option<&str>) -> ItemId {
            self.app
                .create_item
                .execute(
                    &self.alice,
                    CreateItemInput::new(
                        reference.map(|text| ExternalRef::parse(text).unwrap()),
                        Title::parse("Rounding in invoices").unwrap(),
                    ),
                )
                .await
                .unwrap()
                .item
                .item
                .id
        }

        async fn claim(&self, item: ItemId) {
            self.claimed(item).await.unwrap();
        }

        /// Bob claims `item` in his session.
        async fn claimed(&self, item: ItemId) -> Result<(), AppError> {
            self.app
                .claim_item
                .execute(
                    &self.bob,
                    ClaimItemInput {
                        branches: Default::default(),
                        wide: None,
                        item,
                        session: self.bob_session,
                        areas: Vec::new(),
                        kind: None,
                    },
                )
                .await
                .map(|_| ())
        }

        async fn review(&self, item: ItemId, pr: &PrRef) {
            self.app
                .start_review
                .execute(
                    &self.bob,
                    StartReviewInput {
                        item,
                        pr: pr.clone(),
                        more: false,
                        head: None,
                    },
                )
                .await
                .unwrap();
        }

        /// Merges `pr` on the tracker, and lets one pass of the forge, reading under alice's
        /// token, find it.
        async fn merge(&self, pr: &PrRef) {
            let repo = TrackerRepo::parse(pr.repo_path()).unwrap();
            self.forge.put_pull(PullRead {
                pull: ForgePull {
                    repo: repo.clone(),
                    number: IssueNumber::new(pr.number()).unwrap(),
                    title: None,
                    end: Some(PullEnd::Merged),
                    draft: false,
                    merged_at: Some(OffsetDateTime::UNIX_EPOCH),
                    updated_at: OffsetDateTime::UNIX_EPOCH,
                    author: None,
                    head_ref: "bob/rounding".to_owned(),
                    head_repo: Some(repo),
                    head_sha: yw_domain::commit::CommitSha::parse("abcd1234").unwrap(),
                    base_ref: "main".to_owned(),
                },
                mergeable: None,
            });
            self.verifier
                .accepts("alice-token", "alice-gh", Some(&["repo", "project"]));
            self.app
                .set_tracker_token
                .execute(&self.alice, TrackerToken::parse("alice-token").unwrap())
                .await
                .unwrap();
            let report = self.app.tracker_forge.execute().await.unwrap();
            assert!(report.failed.is_empty(), "{:?}", report.failed);
        }

        async fn actions(&self, item: ItemId) -> Vec<Action> {
            let mut tx = self.store.read().await.unwrap();
            tx.tracker_actions_of(self.project(), item).await.unwrap()
        }

        async fn kinds(&self, item: ItemId) -> Vec<(ActionKind, ActionState)> {
            self.actions(item)
                .await
                .iter()
                .map(|action| (action.payload.kind(), action.state))
                .collect()
        }

        /// What the worker's next pass does with the item's waiting board update: it shows the
        /// row as the item is then, and the update is done.
        async fn pass(&self, item: ItemId) -> Option<String> {
            let mut tx = self.store.begin().await.unwrap();
            let state = tx.item_state(self.project(), item).await.unwrap().unwrap();
            let document = tx.settings(self.project()).await.unwrap().unwrap();
            let tracker = yw_domain::settings::TrackerSettings::from_document(&document)
                .unwrap()
                .unwrap();
            let mut shown = None;
            for mut action in tx.tracker_actions_of(self.project(), item).await.unwrap() {
                if action.payload == ActionPayload::SetFields && action.state == ActionState::Queued
                {
                    shown = RowProjection::of(&state, &tracker)
                        .column
                        .map(|column| column.as_str().to_owned());
                    let version = action.version;
                    action.state = ActionState::Done;
                    assert!(
                        tx.update_tracker_action(self.project(), &action, version)
                            .await
                            .unwrap()
                    );
                }
            }
            tx.commit().await.unwrap();
            shown
        }

        /// Files an action of `author` on the item, in `state`.
        async fn filed(
            &self,
            item: ItemId,
            author: &Actor,
            payload: ActionPayload,
            state: ActionState,
        ) {
            let mut tx = self.store.begin().await.unwrap();
            let id = tx
                .insert_tracker_action(
                    self.project(),
                    &NewAction {
                        on: ActionOn::Item(item),
                        key: None,
                        author: Some(author.member),
                        payload,
                        login: None,
                        held: false,
                        at: OffsetDateTime::UNIX_EPOCH,
                    },
                )
                .await
                .unwrap();
            let mut action = tx
                .tracker_action(self.project(), id)
                .await
                .unwrap()
                .unwrap();
            let version = action.version;
            action.state = state;
            assert!(
                tx.update_tracker_action(self.project(), &action, version)
                    .await
                    .unwrap()
            );
            tx.commit().await.unwrap();
        }
    }

    fn note() -> ActionPayload {
        ActionPayload::Comment(Comment {
            body: CommentBody::parse("Seen again in production.").unwrap(),
            marker: CommentMarker::note(ItemId(7), NoteId(1)),
        })
    }

    fn pr() -> PrRef {
        PrRef::parse("acme/widgets#70").unwrap()
    }

    #[tokio::test]
    async fn a_published_items_row_follows_its_stage_and_its_evidence_is_posted_before_it_closes() {
        let world = World::new("completion").await;
        let item = world.item(Some("gh:acme/widgets#7")).await;
        assert_eq!(world.actions(item).await, vec![]);

        world.claim(item).await;
        assert_eq!(world.pass(item).await.as_deref(), Some("In progress"));
        world.review(item, &pr()).await;
        assert_eq!(world.pass(item).await.as_deref(), Some("Code review"));
        world
            .app
            .set_stage
            .execute(
                &world.bob,
                SetStageInput {
                    item,
                    stage: Stage::ReadyForQa,
                    only_from: None,
                    reason: reason("deployed to staging"),
                },
            )
            .await
            .unwrap();
        assert_eq!(world.pass(item).await.as_deref(), Some("Ready for QA"));
        let set_fields = world.actions(item).await;
        assert!(
            set_fields
                .iter()
                .all(|action| action.author == Some(world.bob.member))
        );

        world
            .app
            .complete
            .execute(
                &world.bob,
                CompleteInput {
                    item,
                    evidence: Some(evidence("Checked the totals on staging.")),
                },
            )
            .await
            .unwrap();
        let actions = world.actions(item).await;
        let after: Vec<&Action> = actions.iter().skip(set_fields.len()).collect();
        assert_eq!(
            after
                .iter()
                .map(|action| action.payload.kind())
                .collect::<Vec<_>>(),
            [ActionKind::Comment, ActionKind::Close],
            "{after:?}"
        );
        let ActionPayload::Comment(comment) = &after[0].payload else {
            panic!("{after:?}")
        };
        let (first, rest) = comment.body.as_str().split_once('\n').unwrap();
        assert!(first.contains("bob"), "{first}");
        assert!(rest.ends_with("Checked the totals on staging."), "{rest}");
        let ActionPayload::Close(close) = &after[1].payload else {
            panic!("{after:?}")
        };
        assert_eq!(close.reason, CloseReason::Completed);
        assert_eq!(
            blockers(after[1], &actions)
                .iter()
                .map(|action| action.id)
                .collect::<Vec<_>>(),
            [after[0].id],
            "the issue closes only once its evidence is posted"
        );
    }

    #[tokio::test]
    async fn closing_on_evidence_a_merged_claim_queues_no_close_until_its_evidence_comes() {
        let world = World::new("evidence").await;
        let item = world.item(Some("gh:acme/widgets#7")).await;
        world.claim(item).await;
        world.review(item, &pr()).await;
        world.merge(&pr()).await;
        assert!(
            !world
                .kinds(item)
                .await
                .iter()
                .any(|(kind, _)| *kind == ActionKind::Close),
            "{:?}",
            world.kinds(item).await
        );

        world
            .app
            .give_evidence
            .execute(
                &world.bob,
                GiveEvidenceInput {
                    item,
                    evidence: evidence("Verified in production."),
                },
            )
            .await
            .unwrap();
        let kinds = world.kinds(item).await;
        assert_eq!(
            kinds[kinds.len() - 2..],
            [
                (ActionKind::Comment, ActionState::Queued),
                (ActionKind::Close, ActionState::Queued)
            ]
        );
    }

    #[tokio::test]
    async fn closing_on_completion_a_merged_claim_closes_its_issue() {
        let world = World::new("completion").await;
        let item = world.item(Some("gh:acme/widgets#7")).await;
        world.claim(item).await;
        world.review(item, &pr()).await;
        world.merge(&pr()).await;
        let actions = world.actions(item).await;
        let closes: Vec<&Action> = actions
            .iter()
            .filter(|action| action.payload.kind() == ActionKind::Close)
            .collect();
        assert_eq!(closes.len(), 1, "{actions:?}");
        assert_eq!(
            closes[0].author, None,
            "nobody caused the merge's completion"
        );
    }

    #[tokio::test]
    async fn a_change_of_an_unpublished_item_or_of_an_untracked_repositorys_writes_nothing() {
        let world = World::new("completion").await;
        let local = world.item(None).await;
        world
            .app
            .drop_item
            .execute(
                &world.alice,
                DropItemInput {
                    item: local,
                    reason: DropReason::parse("nobody needs it").unwrap(),
                },
            )
            .await
            .unwrap();
        assert_eq!(world.actions(local).await, vec![], "an unpublished item");
        let untracked = world.item(Some("gh:acme/gadgets#7")).await;
        world.claim(untracked).await;
        world
            .app
            .complete
            .execute(&world.bob, CompleteInput::from(untracked))
            .await
            .unwrap();
        assert_eq!(
            world.actions(untracked).await,
            vec![],
            "an untracked repository's"
        );
    }

    #[tokio::test]
    async fn a_stored_token_puts_its_members_waiting_actions_back_in_the_queue_and_no_one_elses() {
        let world = World::new("completion").await;
        let item = world.item(Some("gh:acme/widgets#7")).await;
        let waiting = ActionState::WaitingForToken;
        world
            .filed(item, &world.bob, ActionPayload::SetFields, waiting)
            .await;
        world
            .filed(item, &world.alice, ActionPayload::SetFields, waiting)
            .await;

        world
            .verifier
            .accepts("bob-token", "bob-gh", Some(&["repo", "project"]));
        world
            .app
            .set_tracker_token
            .execute(&world.bob, TrackerToken::parse("bob-token").unwrap())
            .await
            .unwrap();
        let states: Vec<(Option<u64>, ActionState)> = world
            .actions(item)
            .await
            .iter()
            .map(|action| (action.author.map(|m| m.get()), action.state))
            .collect();
        assert_eq!(
            states,
            [
                (Some(world.bob.member.get()), ActionState::Queued),
                (Some(world.alice.member.get()), ActionState::WaitingForToken),
            ]
        );
    }

    #[tokio::test]
    async fn a_removed_members_unfinished_actions_end_blocked_and_the_rest_stay_as_they_were() {
        let world = World::new("completion").await;
        let item = world.item(Some("gh:acme/widgets#7")).await;
        let (bob, alice) = (&world.bob, &world.alice);
        world.filed(item, bob, note(), ActionState::Done).await;
        world
            .filed(item, bob, note(), ActionState::WaitingForToken)
            .await;
        world.filed(item, bob, note(), ActionState::Queued).await;
        world.filed(item, alice, note(), ActionState::Queued).await;
        let before = world.actions(item).await;

        world
            .app
            .remove_member
            .execute(&world.alice, &Handle::parse("bob").unwrap())
            .await
            .unwrap();
        let after = world.actions(item).await;
        assert_eq!(after[0], before[0], "a finished action stays as it ended");
        for ended in &after[1..3] {
            assert_eq!(ended.state, ActionState::Blocked, "{ended:?}");
            assert_eq!(ended.last_error.as_deref(), Some("member_removed"));
        }
        assert_eq!(after[3], before[3], "alice's action is not bob's");
        assert_eq!(after.len(), 4);
    }

    #[tokio::test]
    async fn a_claim_that_fails_after_it_opened_its_items_issue_keeps_the_issue_and_nothing_of_the_claim()
     {
        let world = World::new("completion").await;
        let item = world.item(None).await;
        world
            .verifier
            .accepts("bob-token", "bob-gh", Some(&["repo", "project"]));
        world.tracker.signs_in("bob-token", "bob-gh");
        world
            .app
            .set_tracker_token
            .execute(&world.bob, TrackerToken::parse("bob-token").unwrap())
            .await
            .unwrap();
        world
            .app
            .create_member
            .execute(
                &world.alice,
                CreateMemberInput {
                    member: member("carol"),
                    role: Role::Member,
                },
            )
            .await
            .unwrap();
        let mut connection =
            SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&world.path))
                .await
                .unwrap();
        sqlx::query("UPDATE members SET role = 'owner' WHERE handle = 'carol'")
            .execute(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();

        let refused = world.claimed(item).await;

        let Err(AppError::PublishedThenRefused { issue, .. }) = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(issue.to_string(), "gh:acme/widgets#1");
        let mut tx = world.store.read().await.unwrap();
        let stored = tx.item(world.project(), item).await.unwrap().unwrap();
        assert_eq!(stored.external_ref, Some(issue), "the issue is kept");
        assert_eq!(stored.status, ItemStatus::Open, "the item is not claimed");
        assert_eq!(tx.claim(world.project(), item).await.unwrap(), None);
    }

    /// The stand-in for GitHub's boards and reads while a member replaces their token: the first
    /// time it is asked, `member` stores another token, and then the token it was asked with is
    /// refused, as when a call under the old token was still on its way. Under the new one it is
    /// not there to answer.
    struct ReplacedWhileAsked {
        replace: SetTrackerToken,
        member: Actor,
        replaced: AtomicBool,
    }

    impl ReplacedWhileAsked {
        fn new(deps: &Dependencies, member: &Actor) -> Self {
            Self {
                replace: SetTrackerToken::new(deps),
                member: member.clone(),
                replaced: AtomicBool::new(false),
            }
        }

        async fn refuse<T>(&self, token: &TrackerToken) -> Result<T, TrackerError> {
            if token.expose() == "alice-second-token" {
                return Err(TrackerError::TimedOut);
            }
            if !self.replaced.swap(true, Ordering::SeqCst) {
                self.replace
                    .execute(
                        &self.member,
                        TrackerToken::parse("alice-second-token").unwrap(),
                    )
                    .await
                    .unwrap();
            }
            Err(TrackerError::TokenRefused(RefusedReason::Refused))
        }
    }

    #[async_trait]
    impl BoardCatalog for ReplacedWhileAsked {
        async fn board(&self, token: &TrackerToken, _: &Board) -> Result<BoardShape, TrackerError> {
            self.refuse(token).await
        }

        async fn can_read(
            &self,
            token: &TrackerToken,
            _: &TrackerRepo,
        ) -> Result<bool, TrackerError> {
            self.refuse(token).await
        }
    }

    #[async_trait]
    impl TrackerIngest for ReplacedWhileAsked {
        async fn issues(
            &self,
            token: &TrackerToken,
            _: &TrackerRepo,
            _: &IssueListing,
            _: Option<&Etag>,
        ) -> ConditionalRead<Vec<TrackedIssue>> {
            self.refuse(token).await
        }

        async fn comments(
            &self,
            token: &TrackerToken,
            _: &TrackerRepo,
            _: OffsetDateTime,
            _: Option<&Etag>,
        ) -> ConditionalRead<Vec<TrackedComment>> {
            self.refuse(token).await
        }

        async fn board_rows(
            &self,
            token: &TrackerToken,
            _: &Board,
        ) -> Result<Read<Vec<BoardRow>>, TrackerError> {
            self.refuse(token).await
        }

        async fn status_actor(
            &self,
            token: &TrackerToken,
            _: &Board,
            _: &IssueAt,
        ) -> Result<Read<Option<ExternalLogin>>, TrackerError> {
            self.refuse(token).await
        }

        async fn deployments(
            &self,
            token: &TrackerToken,
            _: &TrackerRepo,
            _: OffsetDateTime,
            _: Option<&Etag>,
        ) -> ConditionalRead<Vec<Deployment>> {
            self.refuse(token).await
        }

        async fn deployment_statuses(
            &self,
            token: &TrackerToken,
            _: &TrackerRepo,
            _: u64,
            _: Option<&Etag>,
        ) -> ConditionalRead<Vec<DeploymentStatus>> {
            self.refuse(token).await
        }

        async fn merge_commit(
            &self,
            token: &TrackerToken,
            _: &IssueAt,
            _: Option<&Etag>,
        ) -> ConditionalRead<Option<CommitSha>> {
            self.refuse(token).await
        }

        async fn contains(
            &self,
            token: &TrackerToken,
            _: &TrackerRepo,
            _: &CommitSha,
            _: &CommitSha,
        ) -> Result<Read<bool>, TrackerError> {
            self.refuse(token).await
        }
    }

    #[tokio::test]
    async fn a_refusal_of_a_token_its_member_replaced_during_the_call_leaves_the_new_one_usable() {
        // the check of new tracker settings, under the admin's token, and a reader pass, under
        // the reader's: alice is both
        for checking in [true, false] {
            let world = World::new("completion").await;
            for token in ["alice-token", "alice-second-token"] {
                world
                    .verifier
                    .accepts(token, "alice-gh", Some(&["repo", "project"]));
            }
            world
                .app
                .set_tracker_token
                .execute(&world.alice, TrackerToken::parse("alice-token").unwrap())
                .await
                .unwrap();
            let asked = Arc::new(ReplacedWhileAsked::new(&world.deps, &world.alice));
            let app = UseCases::new(&Dependencies {
                board_catalog: Some(asked.clone()),
                tracker_ingest: Some(asked.clone()),
                ..world.deps.clone()
            });

            if checking {
                let refused = app
                    .apply_settings
                    .execute(&world.alice, settings("evidence"))
                    .await
                    .map(|_| ());
                assert_eq!(
                    refused.unwrap_err().code(),
                    "tracker_token_missing",
                    "the settings are refused for the token the check used"
                );
            } else {
                let report = app.tracker_ingest.execute().await.unwrap();
                assert_eq!(report.stopped, 0, "the pass goes on under the new token");
            }
            assert!(asked.replaced.load(Ordering::SeqCst), "asked: {checking}");
            let usable = world
                .deps
                .credentials()
                .usable_token(world.project(), world.alice.member)
                .await
                .unwrap();
            assert_eq!(
                usable
                    .map(|usable| usable.token.expose().to_owned())
                    .as_deref(),
                Some("alice-second-token"),
                "checking the settings: {checking}"
            );
        }
    }
}
