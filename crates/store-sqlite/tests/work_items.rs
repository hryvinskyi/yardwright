//! The writes members make to work items, over the SQLite store on a real file: each change is
//! stored and read back through the store, recorded as one event in the same transaction, and the
//! stage and the holds follow every event the project's use cases record.

#[cfg(test)]
mod work_items {
    #[path = "news.rs"]
    mod news;
    #[path = "notes.rs"]
    mod notes;
    #[path = "subtasks.rs"]
    mod subtasks;
    #[path = "unlinking.rs"]
    mod unlinking;

    use std::collections::BTreeSet;
    use std::sync::Arc;

    use tempfile::TempDir;
    use time::{Duration, OffsetDateTime};

    use yw_app::fakes::Fakes;
    use yw_app::ports::{Clock, Store};
    use yw_app::records::SourceKey;
    use yw_app::use_cases::{
        AddNoteInput, ClaimItemInput, CreateItemInput, CreateMemberInput, DependencyInput,
        DeploymentFact, DropItemInput, EditItemInput, EventCursor, HoldAsk, HoldItemInput,
        HoldMade, InitProjectInput, LinkItemsInput, MoveItemInput, MoveTo, NewMember, PrReport,
        RegisterSessionInput, ReportedEnd, SetStageInput, StartReviewInput, TakeOverInput,
        UseCases,
    };
    use yw_app::{Actor, AppError, Dependencies};
    use yw_domain::commit::CommitSha;
    use yw_domain::event::{
        DependencyAdded, DependencyRemoved, EventKind, HoldLifted, HoldSet, ItemChanged,
        ItemDropped, Linked, StageChanged,
    };
    use yw_domain::handle::Handle;
    use yw_domain::ids::{EventId, ItemId, ProjectId, SessionId};
    use yw_domain::import::{ImportBatch, Listing, ReportedItem};
    use yw_domain::item::{
        ChangeReason, DropReason, Environment, ExternalRef, FieldChange, FieldEdit, HoldKind,
        HoldText, ItemError, ItemField, ItemMilestone, ItemState, ItemStatus, LiftReason, LinkKind,
        NoteFiles, NoteText, Priority, Reaches, Severity, SourceId, SourceStatus, Stage, Summary,
        Title, UntilCommit, UntilItem,
    };
    use yw_domain::member::{DisplayName, Role};
    use yw_domain::message::SessionLabel;
    use yw_domain::project::ProjectSlug;
    use yw_domain::repo::RepoId;
    use yw_domain::review::{ClaimState, PrRef};
    use yw_domain::session::{AgentLabel, HostName};
    use yw_domain::settings::SettingsDocument;
    use yw_store_sqlite::SqliteStore;

    /// A project on a fresh database file: alice its admin, bob a member, a bot that imports and
    /// reports pull requests, and settings that list two modules, two environments, an area and
    /// a tracker state at which a claim's areas are handed on.
    struct World {
        fakes: Fakes,
        store: Arc<SqliteStore>,
        app: UseCases,
        alice: Actor,
        bob: Actor,
        bot: Actor,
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

    impl World {
        async fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Arc::new(SqliteStore::open(&dir.path().join("yw.db")).await.unwrap());
            let fakes = Fakes::new(OffsetDateTime::UNIX_EPOCH);
            let deps = Dependencies {
                store: store.clone(),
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
            let document: SettingsDocument = serde_json::from_str(
                r#"{"areas":[{"name":"billing","paths":["billing/**"]}],
                    "free_areas_at":["Ready for QA"],
                    "lists":{"modules":["billing","search"],
                             "environments":["production","staging"]}}"#,
            )
            .unwrap();
            app.apply_settings.execute(&alice, document).await.unwrap();
            let mut signed_in = Vec::new();
            for (handle, role) in [("bob", Role::Member), ("bot", Role::Importer)] {
                let token = app
                    .create_member
                    .execute(
                        &alice,
                        CreateMemberInput {
                            member: member(handle),
                            role,
                        },
                    )
                    .await
                    .unwrap()
                    .token;
                signed_in.push(app.authenticate.execute(token.expose()).await.unwrap());
            }
            let bot = signed_in.pop().unwrap();
            let bob = signed_in.pop().unwrap();
            Self {
                fakes,
                store,
                app,
                alice,
                bob,
                bot,
                _dir: dir,
            }
        }

        fn project(&self) -> ProjectId {
            self.alice.project
        }

        async fn item(&self, n: u32) -> ItemId {
            self.app
                .create_item
                .execute(
                    &self.alice,
                    CreateItemInput::new(
                        Some(ExternalRef::parse(&format!("gh:acme/widgets#{n}")).unwrap()),
                        Title::parse(&format!("Work {n}")).unwrap(),
                    ),
                )
                .await
                .unwrap()
                .item
                .item
                .id
        }

        async fn session(&self, actor: &Actor, host: &str) -> SessionId {
            self.app
                .register_session
                .execute(
                    actor,
                    RegisterSessionInput {
                        host: HostName::parse(host).unwrap(),
                        label: SessionLabel::parse(&format!("{host}/mcp")).unwrap(),
                        agent: AgentLabel::parse("agent").unwrap(),
                        push: false,
                    },
                )
                .await
                .unwrap()
                .id
        }

        async fn claim(&self, actor: &Actor, session: SessionId, item: ItemId, areas: &[&str]) {
            self.app
                .claim_item
                .execute(
                    actor,
                    ClaimItemInput {
                        branches: Default::default(),
                        wide: None,
                        item,
                        session,
                        areas: areas.iter().map(|area| (*area).to_owned()).collect(),
                        kind: None,
                    },
                )
                .await
                .unwrap();
        }

        async fn review(&self, actor: &Actor, item: ItemId, pr: &PrRef) {
            self.app
                .start_review
                .execute(
                    actor,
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

        async fn report(&self, pr: &PrRef, end: ReportedEnd) {
            self.app
                .report_pr
                .execute(
                    &self.bot,
                    PrReport {
                        pr: pr.clone(),
                        end,
                    },
                )
                .await
                .unwrap();
        }

        async fn state(&self, item: ItemId) -> ItemState {
            let mut tx = self.store.begin().await.unwrap();
            tx.item_state(self.project(), item).await.unwrap().unwrap()
        }

        async fn stage(&self, item: ItemId) -> Stage {
            self.state(item).await.stage
        }

        async fn claim_state(&self, item: ItemId) -> ClaimState {
            let mut tx = self.store.begin().await.unwrap();
            tx.claim(self.project(), item).await.unwrap().unwrap().state
        }

        /// Every event of the project, oldest first.
        async fn events(&self) -> Vec<yw_domain::event::Event> {
            let mut tx = self.store.begin().await.unwrap();
            tx.events_after(self.project(), None, 10_000).await.unwrap()
        }

        async fn kinds_after(&self, before: usize) -> Vec<EventKind> {
            self.events()
                .await
                .into_iter()
                .skip(before)
                .map(|event| event.kind)
                .collect()
        }
    }

    fn merged() -> ReportedEnd {
        ReportedEnd::Merged {
            base: "main".to_owned(),
            merged_at: OffsetDateTime::UNIX_EPOCH,
            files: None,
            head: None,
        }
    }

    fn hold_text(text: &str) -> HoldText {
        HoldText::parse(text).unwrap()
    }

    fn commit(text: &str) -> CommitSha {
        CommitSha::parse(text).unwrap()
    }

    #[tokio::test]
    async fn a_members_edit_is_stored_and_recorded_with_author_time_reason_and_both_values() {
        let world = World::new().await;
        let item = world.item(1).await;
        world.fakes.clock.advance(Duration::minutes(5));
        let before = world.events().await.len();

        world
            .app
            .edit_item
            .execute(
                &world.bob,
                EditItemInput {
                    severity: Some(FieldEdit::Set(Severity::parse("S2").unwrap())),
                    module: Some(FieldEdit::Set("billing".to_owned())),
                    summary: Some(Summary::parse("Invoice totals round down.").unwrap()),
                    ..EditItemInput::new(item, reason("found while triaging"))
                },
            )
            .await
            .unwrap();

        let state = world.state(item).await;
        assert_eq!(state.severity, Some(Severity::parse("S2").unwrap()));
        assert_eq!(
            state.module.as_ref().map(ToString::to_string).as_deref(),
            Some("billing")
        );
        assert_eq!(state.summary.to_string(), "Invoice totals round down.");
        let recorded = world.events().await.split_off(before);
        assert_eq!(recorded.len(), 1, "{recorded:?}");
        assert_eq!(recorded[0].at, world.fakes.clock.now());
        let change = |field, after: &str| FieldChange {
            field,
            before: None,
            after: Some(after.to_owned()),
        };
        assert_eq!(
            recorded[0].kind,
            EventKind::ItemChanged(ItemChanged {
                item,
                by: world.bob.member,
                reason: reason("found while triaging"),
                changes: vec![
                    change(ItemField::Severity, "S2"),
                    change(ItemField::Module, "billing"),
                    change(ItemField::Summary, "Invoice totals round down."),
                ],
            })
        );
    }

    #[tokio::test]
    async fn a_module_the_settings_do_not_list_is_refused_naming_the_allowed_ones_and_nothing_changes()
     {
        let world = World::new().await;
        let item = world.item(1).await;
        let before = world.events().await.len();

        let refused = world
            .app
            .edit_item
            .execute(
                &world.bob,
                EditItemInput {
                    severity: Some(FieldEdit::Set(Severity::parse("S2").unwrap())),
                    module: Some(FieldEdit::Set("payments".to_owned())),
                    ..EditItemInput::new(item, reason("triage"))
                },
            )
            .await
            .unwrap_err();

        assert_eq!(refused.code(), "unknown_module");
        assert!(
            matches!(
                &refused,
                AppError::Item(ItemError::NotInList { allowed, .. })
                    if allowed == &["billing".to_owned(), "search".to_owned()]
            ),
            "{refused:?}"
        );
        let state = world.state(item).await;
        assert_eq!((state.severity, state.module), (None, None));
        assert_eq!(world.events().await.len(), before);
    }

    #[tokio::test]
    async fn the_merge_of_the_awaited_items_pull_request_lifts_the_hold_in_the_same_report() {
        let world = World::new().await;
        let held = world.item(1).await;
        let awaited = world.item(2).await;
        let session = world.session(&world.bob, "laptop").await;
        world.claim(&world.bob, session, awaited, &[]).await;
        let pr = PrRef::parse("acme/widgets#7").unwrap();
        world.review(&world.bob, awaited, &pr).await;
        let made = world
            .app
            .hold_item
            .execute(
                &world.alice,
                HoldItemInput {
                    item: held,
                    wait: HoldAsk::UntilItem {
                        item: awaited,
                        reaches: Reaches::parse("merged").unwrap(),
                    },
                    text: hold_text("waits for the rates fix"),
                    source_key: None,
                },
            )
            .await
            .unwrap();
        let HoldMade::Held { hold, .. } = made else {
            panic!("a merge is waited for by a hold: {made:?}");
        };
        assert_eq!(world.state(held).await.holds, std::slice::from_ref(&hold));
        let before = world.events().await.len();

        world.report(&pr, merged()).await;

        assert!(world.state(held).await.holds.is_empty());
        let ready = world.app.ready.execute(&world.alice).await.unwrap();
        assert!(
            ready.ready.iter().any(|entry| entry.item.item.id == held),
            "the item the hold no longer holds back is ready"
        );
        let lifted: Vec<EventKind> = world
            .kinds_after(before)
            .await
            .into_iter()
            .filter(|kind| matches!(kind, EventKind::HoldLifted(_)))
            .collect();
        assert_eq!(
            lifted,
            [EventKind::HoldLifted(HoldLifted {
                item: held,
                hold: hold.id,
                by: None,
                reason: LiftReason::PrMerged { item: awaited, pr },
            })]
        );
    }

    #[tokio::test]
    async fn dropping_the_awaited_item_lifts_the_hold_that_waits_for_it() {
        let world = World::new().await;
        let held = world.item(1).await;
        let awaited = world.item(2).await;
        let made = world
            .app
            .hold_item
            .execute(
                &world.alice,
                HoldItemInput {
                    item: held,
                    wait: HoldAsk::UntilItem {
                        item: awaited,
                        reaches: Reaches::parse("merged").unwrap(),
                    },
                    text: hold_text("waits for the rates fix"),
                    source_key: None,
                },
            )
            .await
            .unwrap();
        let HoldMade::Held { hold, .. } = made else {
            panic!("a merge is waited for by a hold: {made:?}");
        };
        let before = world.events().await.len();

        world
            .app
            .drop_item
            .execute(
                &world.bob,
                DropItemInput {
                    item: awaited,
                    reason: DropReason::parse("the feature was cut").unwrap(),
                },
            )
            .await
            .unwrap();

        assert!(world.state(held).await.holds.is_empty());
        let lifted: Vec<EventKind> = world
            .kinds_after(before)
            .await
            .into_iter()
            .filter(|kind| matches!(kind, EventKind::HoldLifted(_)))
            .collect();
        assert_eq!(
            lifted,
            [EventKind::HoldLifted(HoldLifted {
                item: held,
                hold: hold.id,
                by: None,
                reason: LiftReason::ItemDropped { item: awaited },
            })]
        );
    }

    #[tokio::test]
    async fn a_hold_until_an_item_that_already_got_there_is_refused_and_nothing_is_stored() {
        let world = World::new().await;
        let held = world.item(1).await;
        let awaited = world.item(2).await;
        let session = world.session(&world.bob, "laptop").await;
        world.claim(&world.bob, session, awaited, &[]).await;
        world
            .app
            .complete
            .execute(&world.bob, awaited)
            .await
            .unwrap();
        let before = world.events().await.len();

        let refused = world
            .app
            .hold_item
            .execute(
                &world.alice,
                HoldItemInput {
                    item: held,
                    wait: HoldAsk::UntilItem {
                        item: awaited,
                        reaches: Reaches::parse("merged").unwrap(),
                    },
                    text: hold_text("waits for the rates fix"),
                    source_key: None,
                },
            )
            .await
            .unwrap_err();

        assert_eq!(refused.code(), "hold_already_met", "{refused:?}");
        assert!(world.state(held).await.holds.is_empty());
        assert_eq!(world.events().await.len(), before);
    }

    #[tokio::test]
    async fn asking_to_hold_until_another_item_is_done_records_a_dependency_instead() {
        let world = World::new().await;
        let held = world.item(1).await;
        let awaited = world.item(2).await;

        let made = world
            .app
            .hold_item
            .execute(
                &world.alice,
                HoldItemInput {
                    item: held,
                    wait: HoldAsk::UntilItem {
                        item: awaited,
                        reaches: Reaches::parse("done").unwrap(),
                    },
                    text: hold_text("after the rates fix"),
                    source_key: None,
                },
            )
            .await
            .unwrap();

        assert!(matches!(made, HoldMade::Dependency(_)), "{made:?}");
        assert!(world.state(held).await.holds.is_empty());
        let mut tx = world.store.begin().await.unwrap();
        let edges: Vec<(ItemId, ItemId)> = tx
            .dependencies(world.project())
            .await
            .unwrap()
            .iter()
            .map(|edge| (edge.item, edge.blocked_by))
            .collect();
        assert_eq!(edges, [(held, awaited)]);
    }

    #[tokio::test]
    async fn a_hold_that_needs_a_person_outlives_every_fact_and_goes_when_a_member_lifts_it() {
        let world = World::new().await;
        let held = world.item(1).await;
        let other = world.item(2).await;
        let made = world
            .app
            .hold_item
            .execute(
                &world.alice,
                HoldItemInput {
                    item: held,
                    wait: HoldAsk::NeedsPerson,
                    text: hold_text("the customer decides the rounding"),
                    source_key: None,
                },
            )
            .await
            .unwrap();
        let HoldMade::Held { hold, .. } = made else {
            panic!("a person is waited for by a hold: {made:?}");
        };
        let session = world.session(&world.bob, "laptop").await;
        world.claim(&world.bob, session, other, &[]).await;
        world.app.complete.execute(&world.bob, other).await.unwrap();
        world
            .app
            .apply_fact
            .execute(
                world.project(),
                DeploymentFact {
                    repo: RepoId::implicit(),
                    environment: Environment::parse("production").unwrap(),
                    commit: commit("abc1234"),
                    contains: BTreeSet::from([commit("abc1234")]),
                    reached: BTreeSet::from([held, other]),
                },
            )
            .await
            .unwrap();
        assert_eq!(world.state(held).await.holds, std::slice::from_ref(&hold));
        let before = world.events().await.len();

        world
            .app
            .lift_hold
            .execute(
                &world.bob,
                yw_app::use_cases::LiftHoldInput {
                    item: held,
                    hold: hold.id,
                    reason: reason("the customer chose half up"),
                },
            )
            .await
            .unwrap();

        assert!(world.state(held).await.holds.is_empty());
        assert_eq!(
            world.kinds_after(before).await,
            [EventKind::HoldLifted(HoldLifted {
                item: held,
                hold: hold.id,
                by: Some(world.bob.member),
                reason: LiftReason::Member {
                    reason: reason("the customer chose half up"),
                },
            })]
        );
    }

    #[tokio::test]
    async fn a_deployment_whose_commit_contains_the_held_commit_lifts_the_hold() {
        let world = World::new().await;
        let held = world.item(1).await;
        let made = world
            .app
            .hold_item
            .execute(
                &world.alice,
                HoldItemInput {
                    item: held,
                    wait: HoldAsk::UntilCommit(UntilCommit {
                        repo: RepoId::implicit(),
                        commit: commit("abc1234"),
                        environment: Environment::parse("production").unwrap(),
                    }),
                    text: hold_text("needs the migration live"),
                    source_key: None,
                },
            )
            .await
            .unwrap();
        let HoldMade::Held { hold, .. } = made else {
            panic!("a commit is waited for by a hold: {made:?}");
        };
        let before = world.events().await.len();

        let applied = world
            .app
            .apply_fact
            .execute(
                world.project(),
                DeploymentFact {
                    repo: RepoId::implicit(),
                    environment: Environment::parse("production").unwrap(),
                    commit: commit("def4567"),
                    contains: BTreeSet::from([commit("abc1234")]),
                    reached: BTreeSet::new(),
                },
            )
            .await
            .unwrap();

        assert_eq!(applied.lifted, [(held, hold.id)]);
        assert!(world.state(held).await.holds.is_empty());
        assert_eq!(
            world.kinds_after(before).await,
            [EventKind::HoldLifted(HoldLifted {
                item: held,
                hold: hold.id,
                by: None,
                reason: LiftReason::Deployed {
                    repo: RepoId::implicit(),
                    environment: Environment::parse("production").unwrap(),
                    commit: commit("def4567"),
                },
            })]
        );
    }

    #[tokio::test]
    async fn a_same_link_drops_the_newer_item_into_the_older_which_takes_over_what_waited_for_it() {
        let world = World::new().await;
        let older = world.item(1).await;
        world.fakes.clock.advance(Duration::minutes(1));
        let newer = world.item(2).await;
        let waiting = world.item(3).await;
        let held = world.item(4).await;
        world
            .app
            .add_dependency
            .execute(
                &world.alice,
                DependencyInput {
                    item: waiting,
                    blocked_by: newer,
                },
            )
            .await
            .unwrap();
        let made = world
            .app
            .hold_item
            .execute(
                &world.alice,
                HoldItemInput {
                    item: held,
                    wait: HoldAsk::UntilItem {
                        item: newer,
                        reaches: Reaches::parse("merged").unwrap(),
                    },
                    text: hold_text("waits for the rates fix"),
                    source_key: None,
                },
            )
            .await
            .unwrap();
        let HoldMade::Held { hold, .. } = made else {
            panic!("a merge is waited for by a hold: {made:?}");
        };
        let note = world
            .app
            .add_note
            .execute(
                &world.bob,
                AddNoteInput {
                    item: newer,
                    text: NoteText::parse("Seen on the March invoices too.").unwrap(),
                    publish: false,
                    source_key: None,
                    files: NoteFiles::default(),
                },
            )
            .await
            .unwrap()
            .note;

        let before = world.events().await.len();

        let made = world
            .app
            .link_items
            .execute(
                &world.alice,
                LinkItemsInput {
                    from: newer,
                    to: older,
                    kind: LinkKind::Same,
                },
            )
            .await
            .unwrap();

        assert_eq!(made.dropped, Some(newer));
        let by = world.alice.member;
        let until_older_merged = HoldKind::UntilItem(UntilItem {
            item: older,
            reaches: ItemMilestone::Merged,
        });
        assert_eq!(
            world.kinds_after(before).await,
            [
                EventKind::Linked(Linked {
                    from: newer,
                    to: older,
                    kind: LinkKind::Same,
                    by,
                }),
                EventKind::ItemDropped(ItemDropped {
                    item: newer,
                    by,
                    into: Some(older),
                    reason: None,
                }),
                EventKind::DependencyRemoved(DependencyRemoved {
                    item: waiting,
                    blocked_by: newer,
                    by,
                }),
                EventKind::DependencyAdded(DependencyAdded {
                    item: waiting,
                    blocked_by: older,
                    by,
                }),
                EventKind::HoldSet(HoldSet {
                    item: held,
                    hold: hold.id,
                    kind: until_older_merged.clone(),
                    text: hold_text("waits for the rates fix"),
                    by,
                }),
            ]
        );
        let holds: Vec<_> = world
            .state(held)
            .await
            .holds
            .into_iter()
            .map(|kept| (kept.id, kept.kind))
            .collect();
        assert_eq!(holds, [(hold.id, until_older_merged)]);
        let dropped = world.state(newer).await;
        assert_eq!(
            (dropped.status, dropped.stage),
            (ItemStatus::Dropped, Stage::Closed)
        );
        let mut tx = world.store.begin().await.unwrap();
        let links: Vec<(ItemId, ItemId, LinkKind)> = tx
            .links_of(world.project(), newer)
            .await
            .unwrap()
            .iter()
            .map(|link| (link.from, link.to, link.kind))
            .collect();
        assert_eq!(links, [(newer, older, LinkKind::Same)]);
        let kept = tx.notes_of(world.project(), newer).await.unwrap();
        assert_eq!(
            kept.iter().map(|kept| &kept.note).collect::<Vec<_>>(),
            [&note]
        );
        let edges: Vec<(ItemId, ItemId)> = tx
            .dependencies(world.project())
            .await
            .unwrap()
            .iter()
            .map(|edge| (edge.item, edge.blocked_by))
            .collect();
        assert_eq!(edges, [(waiting, older)]);
        drop(tx);
        let ready = world.app.ready.execute(&world.alice).await.unwrap();
        let listed: Vec<ItemId> = ready.ready.iter().map(|entry| entry.item.item.id).collect();
        assert_eq!(listed, [older], "the older item's waiters wait for it");

        let session = world.session(&world.bob, "laptop").await;
        world.claim(&world.bob, session, older, &[]).await;
        world.app.complete.execute(&world.bob, older).await.unwrap();

        let ready = world.app.ready.execute(&world.alice).await.unwrap();
        let listed: Vec<ItemId> = ready.ready.iter().map(|entry| entry.item.item.id).collect();
        assert_eq!(
            listed,
            [waiting, held],
            "finishing the older item frees both"
        );
    }

    #[tokio::test]
    async fn a_hold_a_same_link_hands_to_an_older_item_that_already_got_there_is_lifted_instead() {
        for done in [true, false] {
            let world = World::new().await;
            let older = world.item(1).await;
            world.fakes.clock.advance(Duration::minutes(1));
            let newer = world.item(2).await;
            let held = world.item(3).await;
            let made = world
                .app
                .hold_item
                .execute(
                    &world.alice,
                    HoldItemInput {
                        item: held,
                        wait: HoldAsk::UntilItem {
                            item: newer,
                            reaches: Reaches::parse("merged").unwrap(),
                        },
                        text: hold_text("waits for the rates fix"),
                        source_key: None,
                    },
                )
                .await
                .unwrap();
            let HoldMade::Held { hold, .. } = made else {
                panic!("a merge is waited for by a hold: {made:?}");
            };
            let session = world.session(&world.bob, "laptop").await;
            world.claim(&world.bob, session, older, &[]).await;
            if done {
                world.app.complete.execute(&world.bob, older).await.unwrap();
            } else {
                let pr = PrRef::parse("acme/widgets#7").unwrap();
                world
                    .app
                    .start_review
                    .execute(
                        &world.bob,
                        StartReviewInput {
                            item: older,
                            pr: pr.clone(),
                            more: true,
                            head: None,
                        },
                    )
                    .await
                    .unwrap();
                world.report(&pr, merged()).await;
                assert_eq!(world.state(older).await.status, ItemStatus::Claimed);
            }
            let before = world.events().await.len();

            world
                .app
                .link_items
                .execute(
                    &world.alice,
                    LinkItemsInput {
                        from: newer,
                        to: older,
                        kind: LinkKind::Same,
                    },
                )
                .await
                .unwrap();

            let on_holds: Vec<EventKind> = world
                .kinds_after(before)
                .await
                .into_iter()
                .filter(|kind| matches!(kind, EventKind::HoldSet(_) | EventKind::HoldLifted(_)))
                .collect();
            assert_eq!(
                on_holds,
                [EventKind::HoldLifted(HoldLifted {
                    item: held,
                    hold: hold.id,
                    by: None,
                    reason: LiftReason::ItemDropped { item: newer },
                })],
                "older item done: {done}"
            );
            assert!(
                world.state(held).await.holds.is_empty(),
                "older item done: {done}"
            );
        }
    }

    #[tokio::test]
    async fn a_member_moves_a_claim_in_review_to_ready_for_qa_handing_its_areas_on_and_back() {
        let world = World::new().await;
        let item = world.item(1).await;
        let session = world.session(&world.bob, "laptop").await;
        world.claim(&world.bob, session, item, &["billing"]).await;
        world
            .review(&world.bob, item, &PrRef::parse("acme/widgets#7").unwrap())
            .await;
        assert_eq!(world.stage(item).await, Stage::InReview);
        let in_review = world.claim_state(item).await;
        assert!(in_review.is_in_review(), "{in_review:?}");
        let before = world.events().await.len();

        world
            .app
            .set_stage
            .execute(
                &world.alice,
                SetStageInput {
                    item,
                    stage: Stage::ReadyForQa,
                    only_from: None,
                    reason: reason("merged, waits for a check"),
                },
            )
            .await
            .unwrap();

        let state = world.state(item).await;
        assert_eq!(
            (state.stage, state.status),
            (Stage::ReadyForQa, ItemStatus::Claimed)
        );
        let recorded = world.kinds_after(before).await;
        assert!(
            recorded.contains(&EventKind::StageChanged(StageChanged {
                item,
                by: world.alice.member,
                reason: reason("merged, waits for a check"),
                from: Stage::InReview,
                to: Stage::ReadyForQa,
                from_tracker: false,
            })),
            "{recorded:?}"
        );
        assert!(
            recorded
                .iter()
                .any(|kind| matches!(kind, EventKind::AreasHandedOn(_))),
            "{recorded:?}"
        );
        let mut tx = world.store.begin().await.unwrap();
        let claim = tx.claim(world.project(), item).await.unwrap().unwrap();
        assert!(claim.areas.is_empty(), "the claim's areas are free");
        assert_eq!(claim.state, in_review, "the claim stays in review");
        drop(tx);

        world
            .app
            .set_stage
            .execute(
                &world.alice,
                SetStageInput {
                    item,
                    stage: Stage::Claimed,
                    only_from: None,
                    reason: reason("the check found a gap"),
                },
            )
            .await
            .unwrap();
        assert_eq!(world.stage(item).await, Stage::Claimed);
        assert_eq!(
            world.claim_state(item).await,
            in_review,
            "the claim stays in review"
        );

        let refused = world
            .app
            .set_stage
            .execute(
                &world.alice,
                SetStageInput {
                    item,
                    stage: Stage::Open,
                    only_from: None,
                    reason: reason("start over"),
                },
            )
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "invalid_stage_move");
        assert_eq!(world.stage(item).await, Stage::Claimed);
    }

    #[tokio::test]
    async fn every_claim_use_case_moves_the_stage_of_its_item() {
        let world = World::new().await;
        let bob_session = world.session(&world.bob, "laptop").await;
        let alice_session = world.session(&world.alice, "desktop").await;
        let pr = PrRef::parse("acme/widgets#7").unwrap();
        let item = world.item(1).await;
        assert_eq!(world.stage(item).await, Stage::Open);

        world.claim(&world.bob, bob_session, item, &[]).await;
        assert_eq!(world.stage(item).await, Stage::Claimed, "claimed");
        world.review(&world.bob, item, &pr).await;
        assert_eq!(world.stage(item).await, Stage::InReview, "in review");
        world.report(&pr, ReportedEnd::Closed).await;
        assert_eq!(world.stage(item).await, Stage::Claimed, "pr closed");
        world.app.release.execute(&world.bob, item).await.unwrap();
        assert_eq!(world.stage(item).await, Stage::Open, "released");

        world.claim(&world.bob, bob_session, item, &[]).await;
        world
            .app
            .force_release
            .execute(&world.alice, item)
            .await
            .unwrap();
        assert_eq!(world.stage(item).await, Stage::Open, "force released");

        world.claim(&world.bob, bob_session, item, &[]).await;
        world.fakes.clock.advance(Duration::days(8));
        world.app.tick_claims.execute().await.unwrap();
        assert_eq!(world.stage(item).await, Stage::Open, "released stale");

        world.claim(&world.bob, bob_session, item, &[]).await;
        world.fakes.clock.advance(Duration::hours(25));
        world
            .app
            .take_over
            .execute(
                &world.alice,
                TakeOverInput {
                    item,
                    session: alice_session,
                    areas: Vec::new(),
                    reason: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(world.stage(item).await, Stage::Claimed, "taken over");
        world.review(&world.alice, item, &pr).await;
        world.report(&pr, merged()).await;
        assert_eq!(world.stage(item).await, Stage::Closed, "completed by merge");

        let imported = |state: Option<&str>, closed: bool| {
            ImportBatch::new(
                Some(SourceId::parse("board").unwrap()),
                false,
                vec![ReportedItem {
                    reference: ExternalRef::parse("gh:acme/widgets#9").unwrap(),
                    title: Title::parse("Imported work").unwrap(),
                    closed,
                    listing: Some(Listing {
                        areas_hint: Vec::new(),
                        priority: Priority::default(),
                        source_status: state.map(|state| SourceStatus::parse(state).unwrap()),
                        blocked_by: Vec::new(),
                    }),
                }],
            )
            .unwrap()
        };
        world
            .app
            .upsert_items
            .execute(&world.bot, imported(Some("In progress"), false))
            .await
            .unwrap();
        let mut tx = world.store.begin().await.unwrap();
        let other = tx
            .item_by_ref(
                world.project(),
                &ExternalRef::parse("gh:acme/widgets#9").unwrap(),
            )
            .await
            .unwrap()
            .unwrap()
            .id;
        drop(tx);
        world
            .claim(&world.alice, alice_session, other, &["billing"])
            .await;
        world
            .app
            .upsert_items
            .execute(&world.bot, imported(Some("Ready for QA"), false))
            .await
            .unwrap();
        assert_eq!(world.stage(other).await, Stage::ReadyForQa, "handed on");
        world
            .app
            .complete
            .execute(&world.alice, other)
            .await
            .unwrap();
        assert_eq!(world.stage(other).await, Stage::Closed, "completed");
        world.claim(&world.alice, alice_session, other, &[]).await;
        assert_eq!(world.stage(other).await, Stage::Claimed, "reopened");
        world
            .app
            .upsert_items
            .execute(&world.bot, imported(Some("Done"), true))
            .await
            .unwrap();
        assert_eq!(world.stage(other).await, Stage::Closed, "closed by tracker");
    }

    #[tokio::test]
    async fn a_move_before_another_item_rewrites_the_moved_items_rank_only() {
        let world = World::new().await;
        let first = world.item(1).await;
        let second = world.item(2).await;
        let third = world.item(3).await;
        let ranks = || async {
            let mut tx = world.store.begin().await.unwrap();
            tx.queue(world.project())
                .await
                .unwrap()
                .into_iter()
                .map(|queued| (queued.id, queued.rank))
                .collect::<Vec<_>>()
        };
        let before = ranks().await;
        assert_eq!(
            before.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [first, second, third]
        );

        world
            .app
            .move_item
            .execute(
                &world.bob,
                MoveItemInput {
                    item: third,
                    to: MoveTo::Before(first),
                    reason: reason("the outage first"),
                },
            )
            .await
            .unwrap();

        let after = ranks().await;
        assert_eq!(
            after.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [third, first, second]
        );
        assert_eq!(after[1..], before[..2], "the others keep their ranks");
    }

    #[tokio::test]
    async fn a_member_drops_an_open_item_with_a_reason_and_it_is_stored_closed() {
        let world = World::new().await;
        let item = world.item(1).await;
        let before = world.events().await.len();

        world
            .app
            .drop_item
            .execute(
                &world.bob,
                DropItemInput {
                    item,
                    reason: DropReason::parse("the feature was cut").unwrap(),
                },
            )
            .await
            .unwrap();

        let state = world.state(item).await;
        assert_eq!(
            (state.status, state.stage),
            (ItemStatus::Dropped, Stage::Closed)
        );
        assert_eq!(
            world.kinds_after(before).await,
            [EventKind::ItemDropped(ItemDropped {
                item,
                by: world.bob.member,
                into: None,
                reason: Some(DropReason::parse("the feature was cut").unwrap()),
            })]
        );
    }

    #[tokio::test]
    async fn a_scripted_note_or_hold_sent_again_with_its_key_answers_the_one_stored() {
        let world = World::new().await;
        let item = world.item(1).await;
        let key = |text: &str| Some(SourceKey::parse(text).unwrap());
        let note = |source_key| AddNoteInput {
            item,
            text: NoteText::parse("Migrated from the old list.").unwrap(),
            publish: false,
            source_key,
            files: NoteFiles::default(),
        };
        let hold = |source_key| HoldItemInput {
            item,
            wait: HoldAsk::NeedsPerson,
            text: hold_text("waits for the vendor"),
            source_key,
        };
        let first_note = world
            .app
            .add_note
            .execute(&world.alice, note(key("row-17")))
            .await
            .unwrap();
        let first_hold = world
            .app
            .hold_item
            .execute(&world.alice, hold(key("row-17-hold")))
            .await
            .unwrap();
        let before = world.events().await.len();

        let again_note = world
            .app
            .add_note
            .execute(&world.alice, note(key("row-17")))
            .await
            .unwrap();
        let again_hold = world
            .app
            .hold_item
            .execute(&world.alice, hold(key("row-17-hold")))
            .await
            .unwrap();

        assert!(!first_note.existing && again_note.existing);
        assert_eq!(again_note.note, first_note.note);
        let (
            HoldMade::Held { hold: one, .. },
            HoldMade::Held {
                hold: two,
                existing,
            },
        ) = (first_hold, again_hold)
        else {
            panic!("a person is waited for by a hold");
        };
        assert!(existing);
        assert_eq!(one, two);
        assert_eq!(world.state(item).await.holds, [one]);
        let mut tx = world.store.begin().await.unwrap();
        assert_eq!(tx.notes_of(world.project(), item).await.unwrap().len(), 1);
        drop(tx);
        assert_eq!(world.events().await.len(), before);

        let refused = world
            .app
            .add_note
            .execute(&world.bob, note(key("row-18")))
            .await
            .unwrap_err();
        assert!(matches!(refused, AppError::Forbidden), "{refused:?}");
    }

    /// The id of the first event of the project named `name`.
    async fn first_named(world: &World, name: &str) -> EventId {
        world
            .events()
            .await
            .iter()
            .find(|event| event.kind.name() == name)
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn the_retention_prunes_other_events_and_keeps_every_item_event() {
        let world = World::new().await;
        let item = world.item(1).await;
        world
            .app
            .add_note
            .execute(
                &world.bob,
                AddNoteInput {
                    item,
                    text: NoteText::parse("A note to keep.").unwrap(),
                    publish: false,
                    source_key: None,
                    files: NoteFiles::default(),
                },
            )
            .await
            .unwrap();
        let session = world.session(&world.bob, "laptop").await;
        world.claim(&world.bob, session, item, &[]).await;
        world.claim(&world.bob, session, item, &[]).await;
        let before: Vec<&'static str> = world
            .events()
            .await
            .iter()
            .map(|event| event.kind.name())
            .collect();
        assert!(before.contains(&"settings_changed"), "{before:?}");
        assert!(before.contains(&"renewed"), "{before:?}");
        world.fakes.clock.advance(Duration::days(91));

        world.app.prune.execute().await.unwrap();

        let after: Vec<&'static str> = world
            .events()
            .await
            .iter()
            .map(|event| event.kind.name())
            .filter(|name| *name != "pruned")
            .collect();
        let kept: Vec<&'static str> = before
            .into_iter()
            .filter(|name| ["item_created", "note_added", "claimed"].contains(name))
            .collect();
        assert_eq!(after, kept);
    }

    #[tokio::test]
    async fn a_reader_past_every_pruned_event_reads_on_and_one_behind_a_pruned_event_is_refused() {
        let world = World::new().await;
        world.item(1).await;
        let settings_changed = first_named(&world, "settings_changed").await;
        let created = first_named(&world, "item_created").await;
        assert!(settings_changed < created);
        world.item(2).await;
        let last_kept = world.events().await.last().unwrap().id;
        let reader_behind = EventId(settings_changed.get() - 1);
        world.fakes.clock.advance(Duration::days(91));
        world.app.prune.execute().await.unwrap();
        world.item(3).await;

        let page = world
            .app
            .list_events
            .execute(&world.alice, EventCursor::After(created), 100)
            .await
            .unwrap();
        let names: Vec<&str> = page
            .events
            .iter()
            .map(|named| named.event.kind.name())
            .collect();
        assert!(
            names.contains(&"item_created"),
            "the reader past the pruned events reads on: {names:?}"
        );
        assert!(
            page.events.iter().any(|named| named.event.id == last_kept),
            "{names:?}"
        );

        let refused = world
            .app
            .list_events
            .execute(&world.alice, EventCursor::After(reader_behind), 100)
            .await
            .unwrap_err();
        assert!(
            matches!(refused, AppError::CursorExpired { .. }),
            "{refused:?}"
        );
    }

    mod reads;
}
