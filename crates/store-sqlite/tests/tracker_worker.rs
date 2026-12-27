//! The worker that makes yw's writes to the outside tracker, over the SQLite store on a real file
//! and a stand-in for the tracker: how fast it writes under each member's token, what a limit
//! does to that token, what it does with a write a crash left half made, and that one pass runs
//! at a time.

#[cfg(test)]
mod tracker_worker {
    use std::sync::Arc;

    use async_trait::async_trait;
    use tempfile::TempDir;
    use time::{Duration, OffsetDateTime};

    use yw_app::fakes::{Fakes, Scripted, ScriptedVerifier, TrackerCall};
    use yw_app::ports::{Clock, Pacer, Store, TokenTools, TrackerError, TrackerTokens};
    use yw_app::tracker_token::TrackerToken;
    use yw_app::use_cases::{
        AddNoteInput, CreateItemInput, CreateMemberInput, InitProjectInput, NewMember, UseCases,
    };
    use yw_app::{Actor, Dependencies};
    use yw_domain::handle::Handle;
    use yw_domain::ids::{ItemId, ProjectId};
    use yw_domain::item::{NoteFiles, NoteText, Title};
    use yw_domain::member::{DisplayName, Role};
    use yw_domain::project::ProjectSlug;
    use yw_domain::settings::SettingsDocument;
    use yw_domain::tracker::{
        Action, ActionKind, ActionState, AllowanceLeft, TokenAllowance, TrackerPass,
    };
    use yw_store_sqlite::SqliteStore;
    use yw_token_cipher::{OsNonces, TokenKey, XChaChaSealer};

    const ALICE_TOKEN: &str = "ghp_madeUpAliceToken0000000000000000006";
    const BOB_TOKEN: &str = "ghp_madeUpBobToken000000000000000000002";
    const BOB_NEW_TOKEN: &str = "ghp_madeUpBobToken000000000000000000003";

    /// A project of one tracked repository, `acme/widgets`, whose board maps every column, with
    /// alice its reader and issues opened only when a member asks.
    fn settings() -> SettingsDocument {
        serde_json::from_str(
            r#"{"repos":[{"id":"widgets","remote":"https://github.com/acme/widgets"}],
                "tracker":{"kind":"github",
                           "board":{"owner":"acme","number":3,"owner_type":"organization"},
                           "repos":["acme/widgets"],"default_repo":"acme/widgets",
                           "reader":"alice",
                           "publish":{"when":"claimed_or_severity","min_severity":"S1"},
                           "columns":{"published":"Todo","claimed":"In progress",
                                      "in_review":"Code review","ready_for_qa":"Ready for QA"}}}"#,
        )
        .unwrap()
    }

    fn member(handle: &str) -> NewMember {
        NewMember {
            handle: Handle::parse(handle).unwrap(),
            display_name: DisplayName::parse(handle).unwrap(),
            external_login: None,
        }
    }

    /// The project on a fresh database file: alice its admin and bob a member, each with a token
    /// the tracker takes.
    struct World {
        fakes: Fakes,
        store: Arc<SqliteStore>,
        deps: Dependencies,
        app: UseCases,
        alice: Actor,
        bob: Actor,
        _dir: TempDir,
    }

    impl World {
        async fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Arc::new(SqliteStore::open(&dir.path().join("yw.db")).await.unwrap());
            let fakes = Fakes::new(OffsetDateTime::from_unix_timestamp(1_772_442_000).unwrap());
            let verifier = Arc::new(ScriptedVerifier::default());
            verifier.accepts(ALICE_TOKEN, "alice-gh", Some(&["repo", "project"]));
            verifier.accepts(BOB_TOKEN, "bob-gh", Some(&["repo", "project"]));
            verifier.accepts(BOB_NEW_TOKEN, "bob-gh", Some(&["repo", "project"]));
            fakes.tracker.signs_in(ALICE_TOKEN, "alice-gh");
            fakes.tracker.signs_in(BOB_TOKEN, "bob-gh");
            fakes.tracker.signs_in(BOB_NEW_TOKEN, "bob-gh");
            let deps = Dependencies {
                store: store.clone(),
                tracker_tokens: TrackerTokens::On(TokenTools {
                    sealer: Arc::new(XChaChaSealer::new(
                        TokenKey::from_bytes(&[7; 32]).unwrap(),
                        Arc::new(OsNonces),
                    )),
                    verifier,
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
            let bob_token = app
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
            let bob = app.authenticate.execute(bob_token.expose()).await.unwrap();
            for (who, token) in [(&alice, ALICE_TOKEN), (&bob, BOB_TOKEN)] {
                app.set_tracker_token
                    .execute(who, TrackerToken::parse(token).unwrap())
                    .await
                    .unwrap();
            }
            let mut tx = store.begin().await.unwrap();
            tx.put_settings(alice.project, &settings()).await.unwrap();
            tx.commit().await.unwrap();
            Self {
                fakes,
                store,
                deps,
                app,
                alice,
                bob,
                _dir: dir,
            }
        }

        fn project(&self) -> ProjectId {
            self.alice.project
        }

        /// A new item, its issue opened at alice's request; the board update its opening asked
        /// for is made by a first pass.
        async fn published(&self) -> ItemId {
            let item = self
                .app
                .create_item
                .execute(
                    &self.alice,
                    CreateItemInput::new(None, Title::parse("Rounding in invoices").unwrap()),
                )
                .await
                .unwrap()
                .item
                .item
                .id;
            self.app
                .publish_item
                .execute(&self.alice, item)
                .await
                .unwrap();
            self.pass().await;
            item
        }

        /// `who` notes `text` on `item` for its issue too, which files a comment of theirs.
        async fn note(&self, who: &Actor, item: ItemId, text: &str) {
            self.app
                .add_note
                .execute(
                    who,
                    AddNoteInput {
                        item,
                        text: NoteText::parse(text).unwrap(),
                        publish: true,
                        source_key: None,
                        files: NoteFiles::default(),
                    },
                )
                .await
                .unwrap();
        }

        async fn pass(&self) {
            let report = self.app.tracker_worker.execute().await.unwrap();
            assert!(report.failed.is_empty(), "{:?}", report.failed);
        }

        /// The comments the tracker was asked to post, by the token each was posted under.
        fn comments(&self) -> Vec<String> {
            self.fakes
                .tracker
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    TrackerCall::Comment { token, .. } => Some(token),
                    _ => None,
                })
                .collect()
        }

        async fn actions(&self, item: ItemId) -> Vec<Action> {
            let mut tx = self.store.read().await.unwrap();
            tx.tracker_actions_of(self.project(), item).await.unwrap()
        }

        async fn comment_actions(&self, item: ItemId) -> Vec<Action> {
            self.actions(item)
                .await
                .into_iter()
                .filter(|action| action.payload.kind() == ActionKind::Comment)
                .collect()
        }

        async fn allowance(&self, who: &Actor) -> TokenAllowance {
            let mut tx = self.store.read().await.unwrap();
            tx.tracker_allowance(self.project(), who.member)
                .await
                .unwrap()
                .unwrap_or_else(|| TokenAllowance::fresh(who.member))
        }
    }

    #[tokio::test]
    async fn a_pass_makes_forty_writes_taking_each_members_token_in_turn() {
        let world = World::new().await;
        let item = world.published().await;
        for n in 0..41 {
            world
                .note(&world.alice, item, &format!("Seen again, {n}."))
                .await;
        }
        world.note(&world.bob, item, "Seen on staging too.").await;

        world.pass().await;

        let posted = world.comments();
        assert_eq!(posted.len(), 40, "no more than forty writes in a pass");
        assert_eq!(
            posted[1], BOB_TOKEN,
            "bob's one comment does not wait behind alice's"
        );
        let waiting = world
            .comment_actions(item)
            .await
            .into_iter()
            .filter(|action| action.state == ActionState::Queued)
            .count();
        assert_eq!(waiting, 2, "the rest wait for the next pass");
    }

    #[tokio::test]
    async fn a_token_writes_at_most_once_every_one_and_a_half_seconds() {
        let world = World::new().await;
        let item = world.published().await;
        let waited_before = world.fakes.pacer.waits().len();
        world.note(&world.alice, item, "First.").await;
        world.note(&world.alice, item, "Second.").await;
        world.note(&world.bob, item, "Bob's.").await;

        world.pass().await;

        assert_eq!(world.comments(), [ALICE_TOKEN, BOB_TOKEN, ALICE_TOKEN]);
        assert_eq!(
            world.fakes.pacer.waits()[waited_before..],
            [Duration::milliseconds(1500)],
            "only alice's second write waits, and only for her own"
        );
    }

    /// What bob does with his token while a pass waits before his second write.
    #[derive(Debug, Clone, Copy)]
    enum Meanwhile {
        Deletes,
        Replaces,
    }

    /// A pacer during whose wait bob does that.
    struct WhileWaiting {
        app: UseCases,
        bob: Actor,
        does: Meanwhile,
    }

    #[async_trait]
    impl Pacer for WhileWaiting {
        async fn wait(&self, _: Duration) {
            match self.does {
                Meanwhile::Deletes => {
                    let deleted = self.app.clear_tracker_token.execute(&self.bob).await;
                    assert!(deleted.unwrap());
                }
                Meanwhile::Replaces => {
                    let new = TrackerToken::parse(BOB_NEW_TOKEN).unwrap();
                    let set = self.app.set_tracker_token.execute(&self.bob, new).await;
                    set.unwrap();
                }
            }
        }
    }

    #[tokio::test]
    async fn a_running_pass_writes_no_more_under_a_token_its_member_deleted_or_replaced() {
        for (does, then_posted, then_state) in [
            (
                Meanwhile::Deletes,
                &[BOB_TOKEN][..],
                ActionState::WaitingForToken,
            ),
            (
                Meanwhile::Replaces,
                &[BOB_TOKEN, BOB_NEW_TOKEN][..],
                ActionState::Done,
            ),
        ] {
            let world = World::new().await;
            let item = world.published().await;
            world.note(&world.bob, item, "First.").await;
            world.note(&world.bob, item, "Second.").await;
            let pacer = Arc::new(WhileWaiting {
                app: UseCases::new(&world.deps),
                bob: world.bob.clone(),
                does,
            });
            let app = UseCases::new(&Dependencies {
                pacer,
                ..world.deps.clone()
            });

            let report = app.tracker_worker.execute().await.unwrap();

            assert!(report.failed.is_empty(), "{does:?}: {:?}", report.failed);
            assert_eq!(world.comments(), [BOB_TOKEN], "{does:?}");
            world.pass().await;
            assert_eq!(world.comments(), then_posted, "{does:?}");
            let second = &world.comment_actions(item).await[1];
            assert_eq!((second.state, second.attempts), (then_state, 0), "{does:?}");
        }
    }

    #[tokio::test]
    async fn a_write_left_waiting_though_its_member_has_a_usable_token_is_made_by_the_next_pass() {
        let world = World::new().await;
        let item = world.published().await;
        let mut tx = world.store.begin().await.unwrap();
        let stored = tx.tracker_token(world.project(), world.bob.member).await;
        let stored = stored.unwrap().unwrap();
        tx.delete_tracker_token(world.project(), world.bob.member)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        world.note(&world.bob, item, "Seen on staging.").await;
        world.pass().await;
        let waiting = &world.comment_actions(item).await[0];
        assert_eq!(waiting.state, ActionState::WaitingForToken);

        let mut tx = world.store.begin().await.unwrap();
        tx.put_tracker_token(world.project(), &stored)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        world.pass().await;

        assert_eq!(world.comments(), [BOB_TOKEN]);
    }

    #[tokio::test]
    async fn a_token_short_of_graph_points_or_at_four_hundred_writes_an_hour_waits_for_a_later_pass()
     {
        let world = World::new().await;
        let item = world.published().await;
        let now = world.fakes.clock.now();
        let mut tx = world.store.begin().await.unwrap();
        tx.put_tracker_allowance(
            world.project(),
            &TokenAllowance {
                graphql: AllowanceLeft {
                    remaining: Some(499),
                    reset_at: Some(now + Duration::minutes(30)),
                },
                ..TokenAllowance::fresh(world.alice.member)
            },
        )
        .await
        .unwrap();
        for _ in 0..400 {
            tx.record_tracker_write(
                world.project(),
                world.bob.member,
                now - Duration::minutes(59),
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        world.note(&world.alice, item, "Alice's.").await;
        world.note(&world.bob, item, "Bob's.").await;

        world.pass().await;
        assert_eq!(world.comments(), Vec::<String>::new());
        for action in world.comment_actions(item).await {
            assert_eq!(action.state, ActionState::Queued);
            assert_eq!(action.attempts, 0);
        }

        world.fakes.clock.advance(Duration::minutes(2));
        world.pass().await;
        assert_eq!(
            world.comments(),
            [BOB_TOKEN],
            "bob's writes of an hour ago have aged out; alice still has too few points"
        );
    }

    #[tokio::test]
    async fn a_limit_pauses_its_token_for_the_pass_spending_no_attempt_and_the_pause_is_stored() {
        let world = World::new().await;
        let item = world.published().await;
        world.note(&world.alice, item, "First.").await;
        world.note(&world.alice, item, "Second.").await;
        world.note(&world.bob, item, "Bob's.").await;
        world
            .fakes
            .tracker
            .answer_next(Scripted::Fail(TrackerError::RateLimited {
                retry_after: Some(Duration::seconds(30)),
                secondary: true,
            }));
        let now = world.fakes.clock.now();

        world.pass().await;

        assert_eq!(
            world.comments(),
            [ALICE_TOKEN, BOB_TOKEN],
            "alice's second comment is not tried while her token is paused"
        );
        let paused = world.allowance(&world.alice).await;
        assert_eq!(paused.paused_until, Some(now + Duration::minutes(2)));
        assert_eq!(paused.pause_repeats, 1);
        let alices: Vec<Action> = world
            .comment_actions(item)
            .await
            .into_iter()
            .filter(|action| action.author == Some(world.alice.member))
            .collect();
        assert_eq!(alices[0].state, ActionState::Queued);
        assert_eq!(alices[0].attempts, 0, "a limit spends no attempt");

        world.fakes.clock.advance(Duration::minutes(2));
        world.pass().await;
        assert_eq!(world.comments().len(), 4);
        assert_eq!(world.allowance(&world.alice).await.pause_repeats, 0);
    }

    #[tokio::test]
    async fn a_write_a_crash_left_running_is_looked_for_before_it_is_made_again_even_after_it_waited_for_a_token()
     {
        for waits in [false, true] {
            let world = World::new().await;
            let item = world.published().await;
            world.note(&world.bob, item, "Bob's.").await;
            let mut tx = world.store.begin().await.unwrap();
            let mut running = world.comment_actions(item).await.remove(0);
            let version = running.version;
            running.start(world.fakes.clock.now()).unwrap();
            assert!(
                tx.update_tracker_action(world.project(), &running, version)
                    .await
                    .unwrap()
            );
            tx.commit().await.unwrap();
            if waits {
                world
                    .app
                    .clear_tracker_token
                    .execute(&world.bob)
                    .await
                    .unwrap();
                world.pass().await;
                assert_eq!(
                    world.comment_actions(item).await[0].state,
                    ActionState::WaitingForToken
                );
                world
                    .app
                    .set_tracker_token
                    .execute(&world.bob, TrackerToken::parse(BOB_TOKEN).unwrap())
                    .await
                    .unwrap();
            }

            world.pass().await;

            let calls: Vec<&'static str> = world
                .fakes
                .tracker
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    TrackerCall::FindMarkedComment { .. } => Some("find"),
                    TrackerCall::Comment { .. } => Some("post"),
                    _ => None,
                })
                .collect();
            assert_eq!(calls, ["find", "post"], "waited for a token: {waits}");
            assert_eq!(
                world.comment_actions(item).await[0].state,
                ActionState::Done
            );
        }
    }

    #[tokio::test]
    async fn a_pass_runs_only_while_no_other_holds_the_project_and_a_lapsed_hold_is_taken() {
        let world = World::new().await;
        let item = world.published().await;
        world.note(&world.bob, item, "Bob's.").await;
        let now = world.fakes.clock.now();
        let mut tx = world.store.begin().await.unwrap();
        assert!(
            tx.take_tracker_lease(
                world.project(),
                TrackerPass::Worker,
                now,
                now + Duration::minutes(15)
            )
            .await
            .unwrap()
        );
        tx.commit().await.unwrap();

        world.pass().await;
        assert_eq!(
            world.comments(),
            Vec::<String>::new(),
            "another pass holds the project"
        );

        world.fakes.clock.advance(Duration::minutes(15));
        world.pass().await;
        assert_eq!(world.comments(), [BOB_TOKEN]);
        let mut tx = world.store.read().await.unwrap();
        let record = tx
            .tracker_pass(world.project(), TrackerPass::Worker)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(record.last_ended_at, Some(world.fakes.clock.now()));
        assert_eq!(record.leased_until, None);
    }
}
