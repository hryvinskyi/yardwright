//! The use cases over the SQLite store on a real file: races between many sessions on a
//! multi-threaded runtime, each with exactly one winner, and two projects in one file that never see
//! each other's records.

#[cfg(test)]
mod use_cases {
    use std::sync::Arc;

    use tempfile::TempDir;
    use time::{Duration, OffsetDateTime};

    use yw_app::fakes::Fakes;
    use yw_app::named::Refusal;
    use yw_app::ports::Store;
    use yw_app::token::SecretToken;
    use yw_app::use_cases::{
        Addressees, ChangeRoleInput, ClaimItemInput, ClaimMade, CreateItemInput, CreateMemberInput,
        DeliveryAsk, EventCursor, HoldMode, InitProjectInput, InviteInput, ItemContextInput,
        ItemQuery, JoinInput, ListenInput, NarrowClaimInput, NewMember, RegisterSessionInput,
        ReleaseSlotInput, RunOrderAsk, StartThreadInput, TakeOverInput, TakeSlotInput, TookKind,
        TookSlot, UseCases,
    };
    use yw_app::{Actor, AppError, Dependencies};
    use yw_domain::claim::{ClaimOutcome, ClaimRefused, TakeoverRefused};
    use yw_domain::handle::Handle;
    use yw_domain::handover::ClaimKind;
    use yw_domain::ids::{ItemId, MemberId, ProjectId, SessionId};
    use yw_domain::item::{ExternalRef, Title};
    use yw_domain::member::{DisplayName, PersonRole, Role};
    use yw_domain::message::{Body, SessionLabel, Subject};
    use yw_domain::project::ProjectSlug;
    use yw_domain::repo::RepoId;
    use yw_domain::report::MachineId;
    use yw_domain::run::RunKey;
    use yw_domain::run::listener::{RestingRuns, RunMachine};
    use yw_domain::run::order::ItemDigest;
    use yw_domain::run::pipeline::AnswerOnly;
    use yw_domain::session::{AgentLabel, HostName};
    use yw_domain::settings::SettingsDocument;
    use yw_domain::slot::{Purpose, SlotName};
    use yw_store_sqlite::SqliteStore;

    fn unread_only(unread_only: bool) -> yw_app::use_cases::InboxQuery {
        yw_app::use_cases::InboxQuery {
            unread_only,
            unacked: false,
            deliverable: false,
        }
    }

    const RACERS: usize = 32;

    /// The use cases over a fresh database file, with the fakes for every other port.
    struct World {
        fakes: Fakes,
        store: Arc<SqliteStore>,
        app: UseCases,
        _dir: TempDir,
    }

    impl World {
        async fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Arc::new(SqliteStore::open(&dir.path().join("yw.db")).await.unwrap());
            let fakes = Fakes::new(OffsetDateTime::UNIX_EPOCH);
            let deps = Dependencies {
                store: store.clone(),
                packing: store.clone(),
                ..fakes.dependencies()
            };
            Self {
                app: UseCases::new(&deps),
                fakes,
                store,
                _dir: dir,
            }
        }

        /// The names of every event of the project, oldest first.
        async fn event_names(&self, project: ProjectId) -> Vec<&'static str> {
            let mut tx = self.store.begin().await.unwrap();
            tx.events_after(project, None, 10_000)
                .await
                .unwrap()
                .iter()
                .map(|event| event.kind.name())
                .collect()
        }
    }

    fn member(handle: &str) -> NewMember {
        NewMember {
            handle: Handle::parse(handle).unwrap(),
            display_name: DisplayName::parse(handle).unwrap(),
            external_login: None,
        }
    }

    /// A new project with its admin, signed in.
    async fn project(app: &UseCases, slug: &str, admin: &str) -> Actor {
        let created = app
            .init_project
            .execute(InitProjectInput {
                slug: ProjectSlug::parse(slug).unwrap(),
                admin: member(admin),
            })
            .await
            .unwrap();
        app.authenticate
            .execute(created.token.expose())
            .await
            .unwrap()
    }

    /// The checkout a test names by `digit`: its token is the digit 32 times.
    fn checkout(digit: char) -> yw_domain::session::CheckoutToken {
        yw_domain::session::CheckoutToken::parse(&digit.to_string().repeat(32)).unwrap()
    }

    async fn register(app: &UseCases, actor: &Actor, n: usize) -> SessionId {
        app.register_session
            .execute(
                actor,
                RegisterSessionInput {
                    host: HostName::parse(&format!("host-{n}")).unwrap(),
                    label: SessionLabel::parse(&format!("host-{n}/mcp")).unwrap(),
                    agent: AgentLabel::parse("agent").unwrap(),
                    push: false,
                },
            )
            .await
            .unwrap()
            .id
    }

    async fn create_item(app: &UseCases, actor: &Actor, n: usize) -> ItemId {
        app.create_item
            .execute(
                actor,
                CreateItemInput::new(
                    Some(ExternalRef::parse(&format!("gh:acme/widgets#{n}")).unwrap()),
                    Title::parse("Contested").unwrap(),
                ),
            )
            .await
            .unwrap()
            .item
            .item
            .id
    }

    /// What the item says to do now, as a member who asks for a run of it names it.
    async fn said_by(app: &UseCases, actor: &Actor, item: ItemId) -> ItemDigest {
        let asked = ItemContextInput {
            item,
            notes_budget: 0,
        };
        let read = app.item_context.execute(actor, asked).await.unwrap();
        read.digest().unwrap()
    }

    struct Racer {
        actor: Actor,
        session: SessionId,
    }

    /// A project with one area and many members, each with a session of their own.
    struct Race {
        world: World,
        admin: Actor,
        racers: Vec<Racer>,
    }

    impl Race {
        async fn new() -> Arc<Self> {
            let world = World::new().await;
            let app = &world.app;
            let admin = project(app, "widgets", "admin").await;
            let document: SettingsDocument = serde_json::from_str(
                r#"{"areas":[{"name":"billing","paths":["billing/**"]}],
                        "slots":[{"name":"deploy:prod","max_hold":"30m"}]}"#,
            )
            .unwrap();
            app.apply_settings.execute(&admin, document).await.unwrap();
            let mut racers = Vec::new();
            for n in 0..RACERS {
                let token = app
                    .create_member
                    .execute(
                        &admin,
                        CreateMemberInput {
                            member: member(&format!("racer-{n}")),
                            role: Role::Member,
                        },
                    )
                    .await
                    .unwrap()
                    .token;
                let actor = app.authenticate.execute(token.expose()).await.unwrap();
                let session = register(app, &actor, n).await;
                racers.push(Racer { actor, session });
            }
            Arc::new(Self {
                world,
                admin,
                racers,
            })
        }

        /// Every racer claims at once: racer `n` claims `items[n]` declaring `areas`.
        async fn claim_all(
            self: &Arc<Self>,
            items: &[ItemId],
            areas: &[&str],
        ) -> Vec<(MemberId, Result<ClaimMade, AppError>)> {
            let mut tasks = Vec::new();
            for (n, item) in items.iter().copied().enumerate() {
                let race = self.clone();
                let input = ClaimItemInput {
                    branches: Default::default(),
                    wide: None,
                    item,
                    session: race.racers[n].session,
                    areas: areas.iter().map(|a| (*a).to_owned()).collect(),
                    kind: None,
                };
                tasks.push(tokio::spawn(async move {
                    let racer = &race.racers[n];
                    (
                        racer.actor.member,
                        race.world.app.claim_item.execute(&racer.actor, input).await,
                    )
                }));
            }
            let mut results = Vec::new();
            for task in tasks {
                results.push(task.await.unwrap());
            }
            results
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn one_item_has_one_winner_and_every_loser_learns_who() {
        let race = Race::new().await;
        let item = create_item(&race.world.app, &race.admin, 1).await;
        let results = race.claim_all(&[item; RACERS], &[]).await;
        let winners: Vec<MemberId> = results
            .iter()
            .filter(|(_, r)| {
                matches!(
                    r,
                    Ok(ClaimMade {
                        outcome: ClaimOutcome::New { .. },
                        ..
                    })
                )
            })
            .map(|(member, _)| *member)
            .collect();
        assert_eq!(winners.len(), 1, "{results:?}");
        let winner = winners[0];
        for (member, result) in &results {
            if *member != winner {
                assert!(
                    matches!(
                        result,
                        Err(AppError::Claim(Refusal {
                            reason: ClaimRefused::HeldBy { member: holder, .. },
                            member: Some(_),
                            ..
                        })) if *holder == winner
                    ),
                    "{result:?}"
                );
            }
        }
        let view = race
            .world
            .app
            .get_item
            .execute(&race.admin, item)
            .await
            .unwrap();
        assert_eq!(view.claim.map(|c| c.claim.member), Some(winner));
        let names = race.world.event_names(race.admin.project).await;
        assert_eq!(names.iter().filter(|n| **n == "claimed").count(), 1);
    }

    /// Racers `0..count` take the slot at once.
    async fn take_all(
        race: &Arc<Race>,
        count: usize,
    ) -> Vec<(MemberId, Result<TookSlot, AppError>)> {
        let mut tasks = Vec::new();
        for n in 0..count {
            let race = race.clone();
            tasks.push(tokio::spawn(async move {
                let racer = &race.racers[n];
                let input = TakeSlotInput {
                    slot: SlotName::parse("deploy:prod").unwrap(),
                    session: racer.session,
                    purpose: Purpose::parse("ship it").unwrap(),
                    item: None,
                    mode: HoldMode::Session,
                };
                (
                    racer.actor.member,
                    race.world.app.take_slot.execute(&racer.actor, input).await,
                )
            }));
        }
        let mut results = Vec::new();
        for task in tasks {
            results.push(task.await.unwrap());
        }
        results
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn many_takers_of_one_slot_make_one_holder_and_a_queue_in_order() {
        let race = Race::new().await;
        let results = take_all(&race, RACERS).await;
        let holders: Vec<MemberId> = results
            .iter()
            .filter(|(_, r)| {
                matches!(
                    r,
                    Ok(TookSlot {
                        kind: TookKind::Taken,
                        ..
                    })
                )
            })
            .map(|(member, _)| *member)
            .collect();
        assert_eq!(holders.len(), 1, "{results:?}");
        let mut places: Vec<(usize, MemberId)> = results
            .iter()
            .filter_map(|(member, r)| match r {
                Ok(TookSlot {
                    kind: TookKind::Queued { position },
                    ..
                }) => Some((*position, *member)),
                _ => None,
            })
            .collect();
        places.sort();
        let positions: Vec<usize> = places.iter().map(|(p, _)| *p).collect();
        assert_eq!(
            positions,
            (1..RACERS).collect::<Vec<_>>(),
            "each place once"
        );
        let line = race
            .world
            .app
            .slots
            .one(&race.admin, &SlotName::parse("deploy:prod").unwrap())
            .await
            .unwrap();
        assert_eq!(line.hold.map(|h| h.hold.member), Some(holders[0]));
        let queue: Vec<MemberId> = line.queue.iter().map(|w| w.waiter.member).collect();
        let answered: Vec<MemberId> = places.iter().map(|(_, m)| *m).collect();
        assert_eq!(
            queue, answered,
            "the queue is in the order the places were answered"
        );
        let names = race.world.event_names(race.admin.project).await;
        assert_eq!(names.iter().filter(|n| **n == "slot_taken").count(), 1);
        assert_eq!(
            names.iter().filter(|n| **n == "slot_queued").count(),
            RACERS - 1
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn two_takers_race_a_hundred_rounds_and_each_round_has_one_holder_and_one_waiter() {
        let race = Race::new().await;
        let slot = SlotName::parse("deploy:prod").unwrap();
        for round in 0..100 {
            let results = take_all(&race, 2).await;
            let taken = results
                .iter()
                .filter(|(_, r)| {
                    matches!(
                        r,
                        Ok(TookSlot {
                            kind: TookKind::Taken,
                            ..
                        })
                    )
                })
                .count();
            let queued = results
                .iter()
                .filter(|(_, r)| {
                    matches!(
                        r,
                        Ok(TookSlot {
                            kind: TookKind::Queued { position: 1 },
                            ..
                        })
                    )
                })
                .count();
            assert_eq!((taken, queued), (1, 1), "round {round}: {results:?}");
            for (n, (_, result)) in results.iter().enumerate() {
                let racer = &race.racers[n];
                let release = ReleaseSlotInput {
                    slot: slot.clone(),
                    run: None,
                    exit: None,
                };
                match result {
                    Ok(TookSlot {
                        kind: TookKind::Taken,
                        ..
                    }) => {
                        race.world
                            .app
                            .release_slot
                            .execute(&racer.actor, release)
                            .await
                            .unwrap();
                    }
                    _ => {
                        race.world
                            .app
                            .leave_slot_queue
                            .execute(&racer.actor, &slot)
                            .await
                            .unwrap();
                    }
                }
            }
            let line = race.world.app.slots.one(&race.admin, &slot).await.unwrap();
            assert!(
                line.hold.is_none() && line.queue.is_empty() && line.offer.is_none(),
                "round {round}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn one_area_has_one_holder_across_items() {
        let race = Race::new().await;
        let mut items = Vec::new();
        for n in 0..RACERS {
            items.push(create_item(&race.world.app, &race.admin, n).await);
        }
        let results = race.claim_all(&items, &["billing"]).await;
        let winners: Vec<MemberId> = results
            .iter()
            .filter(|(_, r)| r.is_ok())
            .map(|(member, _)| *member)
            .collect();
        assert_eq!(winners.len(), 1, "{results:?}");
        for (member, result) in &results {
            if *member != winners[0] {
                assert!(
                    matches!(
                        result,
                        Err(AppError::Claim(Refusal {
                            reason: ClaimRefused::AreaHeld { member: holder, .. },
                            member: Some(_),
                            ..
                        })) if *holder == winners[0]
                    ),
                    "{result:?}"
                );
            }
        }
        let status = race.world.app.status.execute(&race.admin).await.unwrap();
        assert_eq!(status.holds.len(), 1);
        assert_eq!(status.holds[0].member, winners[0]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn one_feature_claim_wins_a_debt_held_area_and_receives_it_when_the_debt_claim_narrows() {
        let race = Race::new().await;
        let app = &race.world.app;
        let admin_session = register(app, &race.admin, 99).await;
        let debt = create_item(app, &race.admin, 99).await;
        app.claim_item
            .execute(
                &race.admin,
                ClaimItemInput {
                    branches: Default::default(),
                    item: debt,
                    session: admin_session,
                    areas: vec!["billing".to_owned()],
                    wide: None,
                    kind: Some(ClaimKind::Debt),
                },
            )
            .await
            .unwrap();
        let mut items = Vec::new();
        for n in 0..RACERS {
            items.push(create_item(app, &race.admin, n).await);
        }
        let results = race.claim_all(&items, &["billing"]).await;
        let winners: Vec<(MemberId, ItemId)> = results
            .iter()
            .filter_map(|(member, result)| {
                result
                    .as_ref()
                    .ok()
                    .map(|made| (*member, made.outcome.claim().item))
            })
            .collect();
        assert_eq!(
            winners.len(),
            1,
            "one claim waits for the area: {results:?}"
        );
        let (winner, waiting) = winners[0];
        assert!(
            results
                .iter()
                .filter(|(member, _)| *member != winner)
                .all(|(_, result)| matches!(
                    result,
                    Err(AppError::Claim(Refusal {
                        reason: ClaimRefused::AreaWaited { member, own: false, .. },
                        ..
                    })) if *member == winner
                )),
            "the others are told the area waits for the winner: {results:?}"
        );
        let mut tx = race.world.store.begin().await.unwrap();
        let project = race.admin.project;
        let stored = tx.claim(project, waiting).await.unwrap().unwrap();
        assert!(
            stored
                .pending
                .get(&yw_domain::area::QualifiedArea::parse("default:billing").unwrap())
                .is_some_and(|pending| pending.from == debt && pending.asked_at.is_some())
        );
        drop(tx);
        let narrowed = app
            .narrow_claim
            .execute(
                &race.admin,
                NarrowClaimInput {
                    item: debt,
                    areas: vec!["billing".to_owned()],
                },
            )
            .await
            .unwrap();
        assert_eq!(narrowed.handed_over.len(), 1);
        let mut tx = race.world.store.begin().await.unwrap();
        let received = tx.claim(project, waiting).await.unwrap().unwrap();
        assert!(received.pending.is_empty());
        assert_eq!(received.areas.len(), 1);
        assert!(tx.pending_projects().await.unwrap().is_empty());
        drop(tx);
        let names = race.world.event_names(project).await;
        let tail: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| {
                matches!(
                    *name,
                    "yield_requested" | "claim_narrowed" | "area_handed_over"
                )
            })
            .collect();
        assert_eq!(
            tail,
            ["yield_requested", "claim_narrowed", "area_handed_over"]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn a_stale_claim_is_taken_over_once() {
        let race = Race::new().await;
        let app = &race.world.app;
        let item = create_item(app, &race.admin, 1).await;
        app.claim_item
            .execute(
                &race.racers[0].actor,
                ClaimItemInput {
                    branches: Default::default(),
                    wide: None,
                    item,
                    session: race.racers[0].session,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap();
        race.world.fakes.clock.advance(Duration::hours(25));
        let mut tasks = Vec::new();
        for n in 1..RACERS {
            let race = race.clone();
            tasks.push(tokio::spawn(async move {
                let racer = &race.racers[n];
                let input = TakeOverInput {
                    item,
                    session: racer.session,
                    areas: Vec::new(),
                    reason: Some(Body::parse("Picking this up.").unwrap()),
                    kind: None,
                };
                race.world.app.take_over.execute(&racer.actor, input).await
            }));
        }
        let mut won = 0;
        for task in tasks {
            match task.await.unwrap() {
                Ok(_) => won += 1,
                Err(error) => assert!(
                    matches!(
                        error,
                        AppError::Takeover(Refusal {
                            reason: TakeoverRefused::NotStale { .. },
                            ..
                        })
                    ),
                    "{error:?}"
                ),
            }
        }
        assert_eq!(won, 1);
        let names = race.world.event_names(race.admin.project).await;
        assert_eq!(names.iter().filter(|n| **n == "taken_over").count(), 1);
    }

    #[tokio::test]
    async fn a_member_of_one_project_never_reaches_another_s_records() {
        let world = World::new().await;
        let app = &world.app;
        let alice = project(app, "widgets", "alice").await;
        let dave = project(app, "gadgets", "dave").await;
        assert_ne!(alice.project, dave.project);
        let alices_session = register(app, &alice, 1).await;
        let daves_session = register(app, &dave, 2).await;

        let item = create_item(app, &alice, 7).await;
        app.claim_item
            .execute(
                &alice,
                ClaimItemInput {
                    branches: Default::default(),
                    wide: None,
                    item,
                    session: alices_session,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap();
        let thread = app
            .start_thread
            .execute(
                &alice,
                StartThreadInput {
                    subject: Subject::parse("Everyone").unwrap(),
                    to: Addressees::Project,
                    item: Some(item),
                    label: SessionLabel::parse("web").unwrap(),
                    body: Body::parse("hello widgets").unwrap(),
                    importance: yw_domain::message::Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap()
            .thread
            .record
            .id;

        let not_found = |result: Result<(), AppError>| {
            assert_eq!(result.unwrap_err().code(), "not_found");
        };
        not_found(app.get_item.execute(&dave, item).await.map(|_| ()));
        not_found(app.read_thread.execute(&dave, thread).await.map(|_| ()));
        not_found(app.mark_read.execute(&dave, thread).await.map(|_| ()));
        not_found(app.release.execute(&dave, item).await.map(|_| ()));
        not_found(
            app.claim_item
                .execute(
                    &dave,
                    ClaimItemInput {
                        branches: Default::default(),
                        wide: None,
                        item,
                        session: daves_session,
                        areas: Vec::new(),
                        kind: None,
                    },
                )
                .await
                .map(|_| ()),
        );
        not_found(
            app.heartbeat
                .execute(&dave, alices_session, None)
                .await
                .map(|_| ()),
        );
        assert!(
            app.list_items
                .execute(&dave, ItemQuery::default())
                .await
                .unwrap()
                .is_empty()
        );
        assert!(app.status.execute(&dave).await.unwrap().holds.is_empty());
        assert!(
            app.inbox
                .execute(&dave, unread_only(false))
                .await
                .unwrap()
                .threads
                .is_empty()
        );
        let daves_log = app
            .list_events
            .execute(&dave, EventCursor::Start, 500)
            .await
            .unwrap();
        assert!(daves_log.events.is_empty());
        let handles: Vec<String> = app
            .list_members
            .execute(&dave)
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.handle.to_string())
            .collect();
        assert_eq!(handles, ["dave"]);

        let alices_log = app
            .list_events
            .execute(&alice, EventCursor::Start, 500)
            .await
            .unwrap();
        assert!(!alices_log.events.is_empty());
        assert!(
            alices_log
                .events
                .iter()
                .all(|e| e.event.project == alice.project)
        );
    }

    /// Two processes of one checkout that take the same order at the same moment, each with the key
    /// of a run of its own: the one that is told no begins nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn an_order_taken_twice_at_once_is_given_once() {
        let race = Race::new().await;
        let (app, admin) = (&race.world.app, &race.admin);
        let item = create_item(app, admin, 1).await;
        let said = ListenInput {
            checkout: checkout('a'),
            machine: RunMachine {
                id: MachineId::from_bits(1),
                host: HostName::parse("alice-mac").unwrap(),
            },
            repository: RepoId::parse("default").unwrap(),
            room: 3,
            resting: RestingRuns::default(),
            lacks: std::collections::BTreeSet::new(),
            agents: None,
            pipelines: None,
            answer_only: AnswerOnly::default(),
            shows_setup: false,
            takes_commands: false,
            names_files: false,
            begins_from: false,
            ends_and_checks: false,
            keeps_candidates: false,
            version: None,
        };
        app.run_listeners.listen(admin, said).await.unwrap();
        let ask = RunOrderAsk::Start {
            item,
            areas: Vec::new(),
            listener: checkout('a'),
            seen: said_by(app, admin, item).await,
            base: None,
            profile: None,
            pipeline: None,
            from: None,
            branch: None,
            opens: None,
        };
        let order = app.run_orders.place(admin, ask).await.unwrap().order.id;
        let mut tasks = Vec::new();
        for n in 0..RACERS {
            let race = race.clone();
            tasks.push(tokio::spawn(async move {
                let run = RunKey::parse(&format!("r-{n:012x}")).unwrap();
                let listeners = &race.world.app.run_listeners;
                let here = checkout('a');
                let given = listeners.take(&race.admin, order, &here, Some(run.clone()));
                (run, given.await)
            }));
        }
        let mut winners = Vec::new();
        for task in tasks {
            let (run, given) = task.await.unwrap();
            match given {
                Ok(()) => winners.push(run),
                Err(refused) => assert_eq!(refused.code(), "run_order_gone"),
            }
        }
        let shown = app.run_orders.shown(admin).await.unwrap().orders;
        assert_eq!(winners.len(), 1, "{winners:?}");
        assert_eq!(shown[0].run.as_ref(), winners.first());
    }

    #[tokio::test]
    async fn rotating_a_token_signs_its_browser_sessions_out() {
        let world = World::new().await;
        let app = &world.app;
        let alice = project(app, "widgets", "alice").await;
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
        let browser = app
            .open_ui_session
            .execute(bob_token.expose(), None)
            .await
            .unwrap();
        let signed_in = app
            .resolve_ui_session
            .execute(browser.secret.expose())
            .await
            .unwrap();
        assert_eq!(signed_in.role, Role::Member);

        app.rotate_token
            .execute(&alice, &Handle::parse("bob").unwrap())
            .await
            .unwrap();
        assert!(matches!(
            app.resolve_ui_session
                .execute(browser.secret.expose())
                .await
                .unwrap_err(),
            AppError::Unauthorized
        ));
        assert!(matches!(
            app.authenticate
                .execute(bob_token.expose())
                .await
                .unwrap_err(),
            AppError::Unauthorized
        ));
    }
    #[tokio::test]
    async fn an_import_repeated_on_the_file_writes_and_appends_nothing_and_feeds_the_ready_list() {
        use yw_domain::import::{ImportBatch, Listing, ReportedItem};
        use yw_domain::item::{Priority, SourceId};

        let world = World::new().await;
        let admin = project(&world.app, "widgets", "alice").await;
        let importer = world
            .app
            .create_member
            .execute(
                &admin,
                CreateMemberInput {
                    member: member("board"),
                    role: Role::Importer,
                },
            )
            .await
            .unwrap();
        let bot = world
            .app
            .authenticate
            .execute(importer.token.expose())
            .await
            .unwrap();
        let reported = |text: &str, blocked_by: &[&str]| ReportedItem {
            reference: ExternalRef::parse(text).unwrap(),
            title: Title::parse(&format!("Work on {text}")).unwrap(),
            closed: false,
            listing: Some(Listing {
                areas_hint: Vec::new(),
                priority: Priority::default(),
                source_status: None,
                blocked_by: blocked_by
                    .iter()
                    .map(|b| ExternalRef::parse(b).unwrap())
                    .collect(),
            }),
        };
        let batch = || {
            ImportBatch::new(
                Some(SourceId::parse("board").unwrap()),
                true,
                vec![
                    reported("gh:acme/web#1", &["gh:acme/web#2"]),
                    reported("gh:acme/web#2", &[]),
                ],
            )
            .unwrap()
        };
        world.app.upsert_items.execute(&bot, batch()).await.unwrap();
        let after_first = world.event_names(admin.project).await;
        assert_eq!(
            after_first[after_first.len() - 3..],
            ["item_created", "item_created", "dependency_added"]
        );
        world.app.upsert_items.execute(&bot, batch()).await.unwrap();
        assert_eq!(world.event_names(admin.project).await, after_first);
        let ready = world.app.ready.execute(&admin).await.unwrap();
        let refs: Vec<String> = ready
            .ready
            .iter()
            .map(|entry| entry.item.item.external_ref.as_ref().unwrap().to_string())
            .collect();
        assert_eq!(refs, ["gh:acme/web#2"]);
        assert_eq!(ready.excluded.len(), 1);
    }

    #[tokio::test]
    async fn a_review_on_the_file_survives_a_month_and_its_merge_completes_the_claim_once() {
        use yw_app::use_cases::{AfterPr, PrReport, ReportedEnd, SettledClaim, StartReviewInput};
        use yw_domain::item::ItemStatus;
        use yw_domain::review::PrRef;

        let world = World::new().await;
        let admin = project(&world.app, "widgets", "alice").await;
        let importer = world
            .app
            .create_member
            .execute(
                &admin,
                CreateMemberInput {
                    member: member("worker"),
                    role: Role::Importer,
                },
            )
            .await
            .unwrap();
        let bot = world
            .app
            .authenticate
            .execute(importer.token.expose())
            .await
            .unwrap();
        let session = register(&world.app, &admin, 1).await;
        let item = create_item(&world.app, &admin, 42).await;
        world
            .app
            .claim_item
            .execute(
                &admin,
                ClaimItemInput {
                    branches: Default::default(),
                    item,
                    session,
                    areas: Vec::new(),
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        let pr = PrRef::parse("acme/widgets#7").unwrap();
        world
            .app
            .start_review
            .execute(
                &admin,
                StartReviewInput {
                    head: None,
                    item,
                    pr: pr.clone(),
                    more: false,
                },
            )
            .await
            .unwrap();
        world.fakes.clock.advance(Duration::days(30));
        let status = world.app.status.execute(&admin).await.unwrap();
        assert_eq!(status.live.len(), 1, "still live a month later");
        let report = || PrReport {
            pr: pr.clone(),
            end: ReportedEnd::Merged {
                base: "main".to_owned(),
                merged_at: time::OffsetDateTime::UNIX_EPOCH,
                files: None,
                head: None,
            },
        };
        assert_eq!(
            world.app.report_pr.execute(&bot, report()).await.unwrap(),
            [SettledClaim {
                item,
                became: AfterPr::Completed
            }]
        );
        let names = world.event_names(admin.project).await;
        assert_eq!(
            world.app.report_pr.execute(&bot, report()).await.unwrap(),
            []
        );
        assert_eq!(world.event_names(admin.project).await, names);
        let mut tx = world.store.begin().await.unwrap();
        assert_eq!(tx.claim(admin.project, item).await.unwrap(), None);
        assert_eq!(
            tx.item(admin.project, item).await.unwrap().unwrap().status,
            ItemStatus::Done
        );
        assert_eq!(
            tx.completions_since(admin.project, OffsetDateTime::UNIX_EPOCH, 10)
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn footprints_on_the_file_find_one_shared_file_among_thousands_and_tell_it_once() {
        use yw_app::use_cases::{FootprintInput, FootprintRecorded, FromCheckout, OnBranch};
        use yw_domain::commit::CommitSha;
        use yw_domain::paths::RelPath;
        use yw_domain::radar::{BranchName, FootprintBase, OverlapKind};
        use yw_domain::repo::RepoId;

        let world = World::new().await;
        let admin = project(&world.app, "widgets", "alice").await;
        let mut people = Vec::new();
        for handle in ["bob", "carol"] {
            let created = world
                .app
                .create_member
                .execute(
                    &admin,
                    CreateMemberInput {
                        member: member(handle),
                        role: Role::Member,
                    },
                )
                .await
                .unwrap();
            people.push(
                world
                    .app
                    .authenticate
                    .execute(created.token.expose())
                    .await
                    .unwrap(),
            );
        }
        let importer = world
            .app
            .create_member
            .execute(
                &admin,
                CreateMemberInput {
                    member: member("worker"),
                    role: Role::Importer,
                },
            )
            .await
            .unwrap();
        let bot = world
            .app
            .authenticate
            .execute(importer.token.expose())
            .await
            .unwrap();
        let mut items = Vec::new();
        for (n, person) in people.iter().enumerate() {
            let session = register(&world.app, person, n).await;
            let item = create_item(&world.app, &admin, n + 1).await;
            world
                .app
                .claim_item
                .execute(
                    person,
                    ClaimItemInput {
                        branches: Default::default(),
                        item,
                        session,
                        areas: Vec::new(),
                        wide: None,
                        kind: None,
                    },
                )
                .await
                .unwrap();
            let on = OnBranch {
                repo: RepoId::implicit(),
                branch: BranchName::parse(&format!("work-{n}")).unwrap(),
            };
            let from = FromCheckout {
                token: checkout('a'),
                branch: Some(on.clone()),
            };
            world
                .app
                .heartbeat
                .execute(person, session, Some(&from))
                .await
                .unwrap();
            let mut paths: Vec<String> = (0..2999).map(|k| format!("src/{n}/f{k}.rs")).collect();
            paths.push("config/app.yaml".to_owned());
            let report = FootprintInput {
                item,
                repo: "default".to_owned(),
                branch: on.branch.clone(),
                base: FootprintBase {
                    branch: BranchName::parse("main").unwrap(),
                    sha: CommitSha::parse("abcd").unwrap(),
                    at: OffsetDateTime::UNIX_EPOCH,
                },
                paths: paths.iter().map(|p| RelPath::parse(p).unwrap()).collect(),
                truncated: false,
            };
            for _ in 0..2 {
                world
                    .app
                    .record_footprint
                    .execute(&bot, report.clone())
                    .await
                    .unwrap();
            }
            assert_eq!(
                world
                    .app
                    .record_footprint
                    .execute(&bot, report)
                    .await
                    .unwrap(),
                FootprintRecorded::Stored { changed: false }
            );
            items.push(item);
        }
        let mut tx = world.store.begin().await.unwrap();
        let overlaps = tx.overlaps(admin.project).await.unwrap();
        assert_eq!(overlaps.len(), 1, "{overlaps:?}");
        assert_eq!(overlaps[0].kind(), OverlapKind::SameFile);
        assert_eq!(overlaps[0].items(), &items.iter().copied().collect());
        assert_eq!(overlaps[0].paths().len(), 1);
        drop(tx);
        let names = world.event_names(admin.project).await;
        let count = |name: &str| names.iter().filter(|n| **n == name).count();
        assert_eq!(count("overlap_found"), 1);
        assert_eq!(count("footprint_changed"), 2);
        assert_eq!(count("branch_recorded"), 2);
        world
            .app
            .release
            .execute(&people[0], items[0])
            .await
            .unwrap();
        let mut tx = world.store.begin().await.unwrap();
        assert!(tx.overlaps(admin.project).await.unwrap().is_empty());
        assert_eq!(tx.footprints(admin.project).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn the_checkouts_two_sessions_report_are_kept_on_the_file_and_keep_both_from_recording() {
        use yw_app::use_cases::{FromCheckout, OnBranch};
        use yw_domain::radar::BranchName;
        use yw_domain::repo::RepoId;

        let world = World::new().await;
        let app = &world.app;
        let admin = project(app, "widgets", "alice").await;
        let sessions = [
            register(app, &admin, 0).await,
            register(app, &admin, 1).await,
        ];
        let mut items = Vec::new();
        for (n, session) in sessions.iter().enumerate() {
            let item = create_item(app, &admin, n + 1).await;
            app.claim_item
                .execute(
                    &admin,
                    ClaimItemInput {
                        branches: Default::default(),
                        item,
                        session: *session,
                        areas: Vec::new(),
                        wide: None,
                        kind: None,
                    },
                )
                .await
                .unwrap();
            items.push(item);
        }
        let on = |branch: &str| FromCheckout {
            token: checkout('a'),
            branch: Some(OnBranch {
                repo: RepoId::implicit(),
                branch: BranchName::parse(branch).unwrap(),
            }),
        };
        let beat = |session: SessionId, branch: &'static str| {
            let from = on(branch);
            let admin = &admin;
            async move {
                app.heartbeat
                    .execute(admin, session, Some(&from))
                    .await
                    .unwrap();
            }
        };
        beat(sessions[0], "alice/1-first").await;
        beat(sessions[1], "alice/2-second").await;
        beat(sessions[0], "alice/1-again").await;
        let mut tx = world.store.begin().await.unwrap();
        let stored = tx
            .session_checkouts(admin.project, admin.member, OffsetDateTime::UNIX_EPOCH)
            .await
            .unwrap();
        let reported: Vec<SessionId> = stored.iter().map(|row| row.session).collect();
        assert_eq!(
            reported, sessions,
            "one row per session, by checkout then session"
        );
        let branch_of = |claim: Option<yw_domain::claim::Claim>| {
            claim.and_then(|claim| claim.branch(&RepoId::implicit()).map(ToString::to_string))
        };
        assert_eq!(
            branch_of(tx.claim(admin.project, items[0]).await.unwrap()).as_deref(),
            Some("alice/1-first"),
            "recorded while the first session was alone in the checkout, and never since"
        );
        assert_eq!(
            branch_of(tx.claim(admin.project, items[1]).await.unwrap()),
            None
        );
        drop(tx);
        let names = world.event_names(admin.project).await;
        assert_eq!(names.iter().filter(|n| **n == "branch_recorded").count(), 1);
    }

    #[tokio::test]
    async fn the_item_an_edit_teaches_a_worktree_hold_is_kept_on_the_file() {
        use yw_app::use_cases::{
            EditCheckInput, FromCheckout, OnBranch, TakeWorktreeInput, TookWorktree,
        };
        use yw_domain::paths::RepoPath;
        use yw_domain::radar::{BranchName, BranchSource, WorktreeRef};
        use yw_domain::repo::RepoId;
        use yw_domain::report::MachineId;
        use yw_domain::worktree::{AgentKey, HoldItem, PoolId, PoolKey, WorktreeName};

        let world = World::new().await;
        let app = &world.app;
        let admin = project(app, "widgets", "alice").await;
        let document: SettingsDocument =
            serde_json::from_str(r#"{"areas":[{"name":"billing","paths":["billing/**"]}]}"#)
                .unwrap();
        app.apply_settings.execute(&admin, document).await.unwrap();
        let session = register(app, &admin, 0).await;
        let item = create_item(app, &admin, 1).await;
        app.claim_item
            .execute(
                &admin,
                ClaimItemInput {
                    branches: Default::default(),
                    item,
                    session,
                    areas: vec!["billing".to_owned()],
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        let worktree = WorktreeRef {
            machine: MachineId::parse("0123456789abcdef0123456789abcdef").unwrap(),
            pool: PoolId::parse("c0ffee42").unwrap(),
            worktree: WorktreeName::parse("worktree1").unwrap(),
        };
        let took = app
            .take_worktree
            .execute(
                &admin,
                TakeWorktreeInput {
                    session,
                    machine: worktree.machine.clone(),
                    pool: worktree.pool.clone(),
                    names: vec![worktree.worktree.clone()],
                    agent: Some(AgentKey::parse("agent-1").unwrap()),
                    purpose: Purpose::parse("fix the totals").unwrap(),
                    item: HoldItem::Unknown,
                },
            )
            .await
            .unwrap();
        assert!(matches!(took, TookWorktree::Took { again: false, .. }));
        let branch = BranchName::parse("alice/1-totals").unwrap();
        app.edit_check
            .execute(
                &admin,
                EditCheckInput {
                    session,
                    paths: vec![RepoPath::parse("default:billing/totals.rs").unwrap()],
                    reserve: true,
                    checkout: Some(FromCheckout {
                        token: checkout('a'),
                        branch: Some(OnBranch {
                            repo: RepoId::implicit(),
                            branch: branch.clone(),
                        }),
                    }),
                    worktree: Some(worktree.clone()),
                },
            )
            .await
            .unwrap();
        let key = PoolKey {
            member: admin.member,
            machine: worktree.machine.clone(),
            pool: worktree.pool.clone(),
        };
        let mut tx = world.store.begin().await.unwrap();
        let pool = tx.worktree_pool(admin.project, &key).await.unwrap();
        let hold = pool.hold(&worktree.worktree).unwrap();
        assert_eq!(
            hold.item,
            yw_domain::worktree::HoldItem::Learned(item),
            "read back from the file, learned from the edit"
        );
        let claim = tx.claim(admin.project, item).await.unwrap().unwrap();
        assert_eq!(claim.branch(&RepoId::implicit()), Some(&branch));
        assert_eq!(
            claim.branch_source(&RepoId::implicit()),
            Some(&BranchSource::Worktree(worktree))
        );
    }

    /// A project whose settings declare `composer.lock` `regenerate`, with an integration and two
    /// members, bob and carol, each claiming an item with its work on a branch of its own.
    struct Regenerated {
        world: World,
        admin: Actor,
        bot: Actor,
        people: Vec<Actor>,
        items: Vec<ItemId>,
    }

    impl Regenerated {
        async fn new() -> Self {
            use yw_app::use_cases::{FromCheckout, OnBranch};
            use yw_domain::radar::BranchName;
            use yw_domain::repo::RepoId;

            let world = World::new().await;
            let app = &world.app;
            let admin = project(app, "widgets", "alice").await;
            let document: SettingsDocument = serde_json::from_str(
                r#"{"areas":[{"name":"billing","paths":["src/billing/**"]}],
                    "hot":[{"paths":["composer.lock"],"kind":"regenerate"}]}"#,
            )
            .unwrap();
            app.apply_settings.execute(&admin, document).await.unwrap();
            let importer = app
                .create_member
                .execute(
                    &admin,
                    CreateMemberInput {
                        member: member("worker"),
                        role: Role::Importer,
                    },
                )
                .await
                .unwrap();
            let bot = app
                .authenticate
                .execute(importer.token.expose())
                .await
                .unwrap();
            let mut people = Vec::new();
            let mut items = Vec::new();
            for (n, handle) in ["bob", "carol"].into_iter().enumerate() {
                let created = app
                    .create_member
                    .execute(
                        &admin,
                        CreateMemberInput {
                            member: member(handle),
                            role: Role::Member,
                        },
                    )
                    .await
                    .unwrap();
                let person = app
                    .authenticate
                    .execute(created.token.expose())
                    .await
                    .unwrap();
                let session = register(app, &person, n).await;
                let item = create_item(app, &admin, n + 1).await;
                app.claim_item
                    .execute(
                        &person,
                        ClaimItemInput {
                            branches: Default::default(),
                            item,
                            session,
                            areas: Vec::new(),
                            wide: None,
                            kind: None,
                        },
                    )
                    .await
                    .unwrap();
                let from = FromCheckout {
                    token: checkout('a'),
                    branch: Some(OnBranch {
                        repo: RepoId::implicit(),
                        branch: BranchName::parse(&format!("work-{n}")).unwrap(),
                    }),
                };
                app.heartbeat
                    .execute(&person, session, Some(&from))
                    .await
                    .unwrap();
                people.push(person);
                items.push(item);
            }
            Self {
                world,
                admin,
                bot,
                people,
                items,
            }
        }

        /// Reports that the branch of claim `n` changes `paths` against `main`, from a merge base
        /// committed at the epoch.
        async fn report(&self, n: usize, paths: &[&str]) {
            use yw_app::use_cases::FootprintInput;
            use yw_domain::commit::CommitSha;
            use yw_domain::paths::RelPath;
            use yw_domain::radar::{BranchName, FootprintBase};

            self.world
                .app
                .record_footprint
                .execute(
                    &self.bot,
                    FootprintInput {
                        item: self.items[n],
                        repo: "default".to_owned(),
                        branch: BranchName::parse(&format!("work-{n}")).unwrap(),
                        base: FootprintBase {
                            branch: BranchName::parse("main").unwrap(),
                            sha: CommitSha::parse("abcd").unwrap(),
                            at: OffsetDateTime::UNIX_EPOCH,
                        },
                        paths: paths.iter().map(|p| RelPath::parse(p).unwrap()).collect(),
                        truncated: false,
                    },
                )
                .await
                .unwrap();
        }

        /// Reports that `pr` was merged into `main` now, changing `files`.
        async fn merge(&self, pr: &str, files: &[&str]) {
            use yw_app::ports::Clock;
            use yw_app::use_cases::{PrReport, ReportedEnd};
            use yw_domain::paths::RelPath;
            use yw_domain::review::PrRef;

            self.world
                .app
                .report_pr
                .execute(
                    &self.bot,
                    PrReport {
                        pr: PrRef::parse(pr).unwrap(),
                        end: ReportedEnd::Merged {
                            base: "main".to_owned(),
                            merged_at: self.world.fakes.clock.now(),
                            files: Some(files.iter().map(|p| RelPath::parse(p).unwrap()).collect()),
                            head: None,
                        },
                    },
                )
                .await
                .unwrap();
        }

        async fn overlaps(&self) -> Vec<yw_domain::radar::Overlap> {
            let mut tx = self.world.store.begin().await.unwrap();
            tx.overlaps(self.admin.project).await.unwrap()
        }

        /// The subject and first message of every thread member `n` can read.
        async fn told(&self, n: usize) -> Vec<(String, String)> {
            let app = &self.world.app;
            let person = &self.people[n];
            let mut told = Vec::new();
            for summary in app.list_threads.execute(person, None).await.unwrap() {
                let thread = app
                    .read_thread
                    .execute(person, summary.thread.record.id)
                    .await
                    .unwrap();
                told.push((
                    summary.thread.record.subject.to_string(),
                    thread.messages[0].record.body.to_string(),
                ));
            }
            told
        }
    }

    #[tokio::test]
    async fn footprints_on_the_file_sharing_only_a_regenerated_file_do_not_overlap() {
        use yw_domain::paths::RepoPath;
        use yw_domain::radar::OverlapKind;

        let radar = Regenerated::new().await;
        radar.report(0, &["composer.lock"]).await;
        radar.report(1, &["composer.lock"]).await;
        assert!(
            radar.overlaps().await.is_empty(),
            "nobody merges composer.lock by hand"
        );
        for n in 0..2 {
            assert!(radar.told(n).await.is_empty());
        }
        let names = radar.world.event_names(radar.admin.project).await;
        assert!(!names.contains(&"overlap_found"), "{names:?}");

        let both = ["composer.lock", "src/billing/round.rs"];
        radar.report(0, &both).await;
        radar.report(1, &both).await;
        let overlaps = radar.overlaps().await;
        assert_eq!(overlaps.len(), 1, "{overlaps:?}");
        assert_eq!(overlaps[0].kind(), OverlapKind::SameFile);
        assert_eq!(
            overlaps[0].paths(),
            &[RepoPath::parse("default:src/billing/round.rs").unwrap()].into()
        );
        for n in 0..2 {
            let told = radar.told(n).await;
            assert_eq!(told.len(), 1, "{told:?}");
            let (subject, text) = &told[0];
            assert_eq!(
                subject,
                &format!("Your claim on gh:acme/widgets#{} \"Contested\"", n + 1),
                "each holder in their own claim's conversation"
            );
            assert!(text.starts_with("Overlap: "), "{text}");
            assert!(
                text.contains("change the same files: default:src/billing/round.rs. "),
                "{text}"
            );
            assert!(!text.contains("composer.lock"), "{text}");
        }
    }

    #[tokio::test]
    async fn a_merge_on_the_file_through_a_regenerated_file_alone_moves_no_base() {
        use yw_domain::paths::RepoPath;
        use yw_domain::radar::OverlapKind;

        let radar = Regenerated::new().await;
        radar
            .report(0, &["composer.lock", "src/billing/round.rs"])
            .await;
        radar.report(1, &["composer.lock"]).await;
        assert!(radar.overlaps().await.is_empty());
        radar.world.fakes.clock.advance(Duration::minutes(1));
        radar.merge("acme/widgets#9", &["composer.lock"]).await;
        assert!(
            radar.overlaps().await.is_empty(),
            "nobody merges composer.lock by hand, so no branch is behind"
        );
        for n in 0..2 {
            assert!(radar.told(n).await.is_empty());
        }

        radar
            .merge(
                "acme/widgets#10",
                &["composer.lock", "src/billing/round.rs"],
            )
            .await;
        let overlaps = radar.overlaps().await;
        assert_eq!(overlaps.len(), 1, "{overlaps:?}");
        assert_eq!(overlaps[0].kind(), OverlapKind::MainMoved);
        assert_eq!(overlaps[0].items(), &[radar.items[0]].into());
        assert_eq!(
            overlaps[0].paths(),
            &[RepoPath::parse("default:src/billing/round.rs").unwrap()].into()
        );
        let told = radar.told(0).await;
        assert_eq!(told.len(), 1, "{told:?}");
        let (subject, text) = &told[0];
        assert_eq!(subject, "Your claim on gh:acme/widgets#1 \"Contested\"");
        assert!(
            text.starts_with("Base moved: pull request acme/widgets#10 "),
            "{text}"
        );
        assert!(
            text.contains("changed files that branch changes too: default:src/billing/round.rs. "),
            "{text}"
        );
        assert!(!text.contains("composer.lock"), "{text}");
        assert!(
            radar.told(1).await.is_empty(),
            "carol's branch changes no hand-merged file of it"
        );
    }

    #[tokio::test]
    async fn an_ack_on_the_file_is_recorded_once_and_its_author_sees_it() {
        let world = World::new().await;
        let app = &world.app;
        let alice = project(app, "widgets", "alice").await;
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
        world.fakes.clock.advance(Duration::minutes(1));
        let started = app
            .start_thread
            .execute(
                &alice,
                StartThreadInput {
                    subject: Subject::parse("Freeze main").unwrap(),
                    to: Addressees::Members(vec![Handle::parse("bob").unwrap()]),
                    item: None,
                    label: SessionLabel::parse("web").unwrap(),
                    body: Body::parse("Hold every push until noon.").unwrap(),
                    importance: yw_domain::message::Importance::Urgent,
                    ack_required: true,
                },
            )
            .await
            .unwrap();
        let id = started.message.record.id;
        let waiting = app.unacked.execute(&bob).await.unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            waiting[0].message.record.importance,
            yw_domain::message::Importance::Urgent
        );
        world.fakes.clock.advance(Duration::minutes(2));
        let first = app.ack.execute(&bob, id).await.unwrap();
        assert!(first.created);
        world.fakes.clock.advance(Duration::minutes(5));
        let again = app.ack.execute(&bob, id).await.unwrap();
        assert!(!again.created);
        assert_eq!(again.ack, first.ack, "the first acknowledgement stands");
        assert!(app.unacked.execute(&bob).await.unwrap().is_empty());
        let status = app.sent_status.execute(&alice, id).await.unwrap();
        assert_eq!(status.recipients.len(), 1);
        assert_eq!(
            status.recipients[0].acked_at,
            Some(OffsetDateTime::UNIX_EPOCH + Duration::minutes(3))
        );
        assert_eq!(
            world.event_names(alice.project).await.last(),
            Some(&"acked")
        );
    }

    /// One member's sessions all claim the delivery of one urgent message at once, over `store`:
    /// exactly one delivers it, and every other one is told it was delivered.
    async fn one_delivery_wins_a_race_of_sessions(store: Arc<dyn Store>) {
        let fakes = Fakes::new(OffsetDateTime::UNIX_EPOCH);
        let deps = Dependencies {
            store,
            ..fakes.dependencies()
        };
        let app = Arc::new(UseCases::new(&deps));
        let admin = project(&app, "widgets", "alice").await;
        let token = app
            .create_member
            .execute(
                &admin,
                CreateMemberInput {
                    member: member("bob"),
                    role: Role::Member,
                },
            )
            .await
            .unwrap()
            .token;
        let bob = app.authenticate.execute(token.expose()).await.unwrap();
        let mut sessions = Vec::new();
        for n in 0..RACERS {
            sessions.push(register(&app, &bob, n).await);
        }
        let sent = app
            .start_thread
            .execute(
                &admin,
                StartThreadInput {
                    subject: Subject::parse("Staging is down").unwrap(),
                    to: Addressees::Members(vec![Handle::parse("bob").unwrap()]),
                    item: None,
                    label: SessionLabel::parse("web").unwrap(),
                    body: Body::parse("Hold every deploy.").unwrap(),
                    importance: yw_domain::message::Importance::Urgent,
                    ack_required: false,
                },
            )
            .await
            .unwrap()
            .message
            .record
            .id;
        let mut tasks = Vec::new();
        for session in sessions {
            let app = app.clone();
            let bob = bob.clone();
            tasks.push(tokio::spawn(async move {
                app.claim_delivery
                    .execute(&bob, session, DeliveryAsk::Message(sent))
                    .await
            }));
        }
        let mut won = 0;
        for task in tasks {
            match task.await.unwrap() {
                Ok(_) => won += 1,
                Err(error) => assert_eq!(error.code(), "delivered", "{error:?}"),
            }
        }
        assert_eq!(won, 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn one_delivery_wins_a_race_of_sessions_on_the_sqlite_store() {
        let world = World::new().await;
        one_delivery_wins_a_race_of_sessions(world.store.clone()).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn one_delivery_wins_a_race_of_sessions_on_the_memory_store() {
        one_delivery_wins_a_race_of_sessions(Arc::new(yw_app::fakes::MemoryStore::default())).await;
    }

    #[tokio::test]
    async fn retention_on_the_file_removes_by_date_and_keeps_an_open_items_thread() {
        let world = World::new().await;
        let app = &world.app;
        let alice = project(app, "widgets", "alice").await;
        let session = register(app, &alice, 1).await;
        let open = create_item(app, &alice, 1).await;
        app.claim_item
            .execute(
                &alice,
                ClaimItemInput {
                    branches: Default::default(),
                    item: open,
                    session,
                    areas: Vec::new(),
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        let start = |subject: &str, item: Option<ItemId>| StartThreadInput {
            subject: Subject::parse(subject).unwrap(),
            to: Addressees::Project,
            item,
            label: SessionLabel::parse("web").unwrap(),
            body: Body::parse("notes").unwrap(),
            importance: yw_domain::message::Importance::Normal,
            ack_required: false,
        };
        app.start_thread
            .execute(&alice, start("Old notes", None))
            .await
            .unwrap();
        app.start_thread
            .execute(&alice, start("About the open item", Some(open)))
            .await
            .unwrap();
        world.fakes.clock.advance(Duration::days(200));

        let report = app.prune.execute().await.unwrap();
        assert!(report.failed.is_empty());
        let (_, counts) = report.pruned[0];
        assert_eq!((counts.threads, counts.messages), (1, 1));
        let left: Vec<String> = app
            .list_threads
            .execute(&alice, None)
            .await
            .unwrap()
            .iter()
            .map(|summary| summary.thread.record.subject.to_string())
            .collect();
        assert_eq!(left, ["About the open item"]);
        assert_eq!(
            world.event_names(alice.project).await,
            ["item_created", "claimed", "pruned"],
            "the item's events outlive the retention"
        );
        let behind = app
            .list_events
            .execute(&alice, EventCursor::After(yw_domain::ids::EventId(1)), 10)
            .await
            .unwrap_err();
        assert_eq!(behind.code(), "cursor_expired");
    }

    #[tokio::test]
    async fn a_removal_on_the_file_and_the_members_own_claim_meet_one_after_the_other() {
        let world = World::new().await;
        let app = &world.app;
        let admin = project(app, "widgets", "admin").await;
        let token = app
            .create_member
            .execute(
                &admin,
                CreateMemberInput {
                    member: member("bob"),
                    role: Role::Member,
                },
            )
            .await
            .unwrap()
            .token;
        let bob = app.authenticate.execute(token.expose()).await.unwrap();
        let session = register(app, &bob, 2).await;
        let items: Vec<ItemId> = {
            let mut items = Vec::new();
            for n in 0..8 {
                items.push(create_item(app, &admin, 10 + n).await);
            }
            items
        };
        let world = Arc::new(world);
        let mut tasks = Vec::new();
        for item in items.iter().copied() {
            let (world, bob) = (world.clone(), bob.clone());
            tasks.push(tokio::spawn(async move {
                world
                    .app
                    .claim_item
                    .execute(
                        &bob,
                        ClaimItemInput {
                            branches: Default::default(),
                            item,
                            session,
                            areas: Vec::new(),
                            wide: None,
                            kind: None,
                        },
                    )
                    .await
                    .is_ok()
            }));
        }
        let remover = {
            let (world, admin) = (world.clone(), admin.clone());
            tokio::spawn(async move {
                world
                    .app
                    .remove_member
                    .execute(&admin, &Handle::parse("bob").unwrap())
                    .await
                    .unwrap()
            })
        };
        let mut claimed = 0;
        for task in tasks {
            if task.await.unwrap() {
                claimed += 1;
            }
        }
        let removed = remover.await.unwrap();
        assert_eq!(
            removed.released.len(),
            claimed,
            "every claim made before the removal was released by it, and none was made after"
        );
        let mut tx = world.store.begin().await.unwrap();
        let held: Vec<_> = tx
            .claims(admin.project)
            .await
            .unwrap()
            .into_iter()
            .filter(|claim| claim.member == bob.member)
            .collect();
        assert!(
            held.is_empty(),
            "nothing is left in a removed member's name"
        );
    }

    #[tokio::test]
    async fn messages_racing_a_removal_on_the_file_land_before_it_or_not_at_all() {
        use yw_app::use_cases::PostMessageInput;
        use yw_domain::event::EventKind;

        let world = World::new().await;
        let app = &world.app;
        let admin = project(app, "widgets", "admin").await;
        let token = app
            .create_member
            .execute(
                &admin,
                CreateMemberInput {
                    member: member("bob"),
                    role: Role::Member,
                },
            )
            .await
            .unwrap()
            .token;
        let bob = app.authenticate.execute(token.expose()).await.unwrap();
        let thread = app
            .start_thread
            .execute(
                &admin,
                StartThreadInput {
                    subject: Subject::parse("Rates").unwrap(),
                    to: Addressees::Project,
                    item: None,
                    label: SessionLabel::parse("web").unwrap(),
                    body: Body::parse("Where is the table?").unwrap(),
                    importance: yw_domain::message::Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap()
            .thread
            .record
            .id;
        let world = Arc::new(world);
        let mut tasks = Vec::new();
        for n in 0..RACERS {
            let (world, bob) = (world.clone(), bob.clone());
            tasks.push(tokio::spawn(async move {
                world
                    .app
                    .post_message
                    .execute(
                        &bob,
                        PostMessageInput {
                            thread,
                            label: SessionLabel::parse("web").unwrap(),
                            body: Body::parse(&format!("note {n}")).unwrap(),
                            importance: yw_domain::message::Importance::Normal,
                            ack_required: false,
                        },
                    )
                    .await
            }));
        }
        let remover = {
            let (world, admin) = (world.clone(), admin.clone());
            tokio::spawn(async move {
                world
                    .app
                    .remove_member
                    .execute(&admin, &Handle::parse("bob").unwrap())
                    .await
                    .unwrap()
            })
        };
        let mut posted = 0;
        for task in tasks {
            match task.await.unwrap() {
                Ok(_) => posted += 1,
                Err(error) => assert_eq!(error.code(), "unauthorized"),
            }
        }
        remover.await.unwrap();
        let mut tx = world.store.begin().await.unwrap();
        let events = tx.events_after(admin.project, None, 10_000).await.unwrap();
        let removed_at = events
            .iter()
            .position(|event| matches!(event.kind, EventKind::MemberRemoved(_)))
            .unwrap();
        let by_bob: Vec<usize> = events
            .iter()
            .enumerate()
            .filter(|(_, event)| {
                matches!(&event.kind, EventKind::MessagePosted(posted) if posted.author == Some(bob.member))
            })
            .map(|(place, _)| place)
            .collect();
        assert_eq!(by_bob.len(), posted);
        assert!(
            by_bob.iter().all(|place| *place < removed_at),
            "no message lands after the removal"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_same_report_sent_by_racing_heartbeats_on_the_file_is_kept_once_and_read_back() {
        use std::collections::BTreeMap;

        use yw_domain::report::stats::StatsRange;
        use yw_domain::report::{DayCounts, DayReport, HeartbeatReports, ReportDay, Tally};

        let world = Arc::new(World::new().await);
        world.fakes.clock.advance(Duration::days(40));
        let alice = project(&world.app, "widgets", "alice").await;
        let session = register(&world.app, &alice, 1).await;
        let today = ReportDay::of(yw_app::ports::Clock::now(&*world.fakes.clock));
        let reports = HeartbeatReports::new(
            yw_domain::report::MachineId::from_bits(1),
            vec![DayReport {
                day: today,
                counts: DayCounts::new(BTreeMap::from([(Tally::NeedsSlot, 4)]), Vec::new())
                    .unwrap(),
            }],
        )
        .unwrap();
        let mut tasks = Vec::new();
        for _ in 0..RACERS {
            let world = world.clone();
            let alice = alice.clone();
            let reports = reports.clone();
            tasks.push(tokio::spawn(async move {
                world
                    .app
                    .heartbeat
                    .execute_reporting(&alice, session, None, Some(&reports), None)
                    .await
                    .unwrap()
                    .reported
                    .len()
            }));
        }
        let mut kept = 0;
        for task in tasks {
            kept += task.await.unwrap();
        }
        assert_eq!(
            kept, 1,
            "one heartbeat kept it; the others found it unchanged"
        );
        let names = world.event_names(alice.project).await;
        assert_eq!(
            names
                .iter()
                .filter(|name| **name == "hook_reported")
                .count(),
            1
        );
        let view = world
            .app
            .read_stats
            .execute(&alice, StatsRange::week_to(today))
            .await
            .unwrap();
        assert_eq!(view.stats.reported, BTreeMap::from([(Tally::NeedsSlot, 4)]));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn reading_the_figures_on_the_file_holds_no_heartbeat_up() {
        use std::collections::BTreeSet;

        use yw_domain::event::{Claimed, EventKind};
        use yw_domain::report::ReportDay;
        use yw_domain::report::stats::StatsRange;

        let world = Arc::new(World::new().await);
        world.fakes.clock.advance(Duration::days(40));
        let alice = project(&world.app, "widgets", "alice").await;
        let session = register(&world.app, &alice, 1).await;
        let now = yw_app::ports::Clock::now(&*world.fakes.clock);
        let mut tx = world.store.begin().await.unwrap();
        for n in 0..20_000_u64 {
            tx.append_event(
                alice.project,
                now,
                &EventKind::Claimed(Claimed {
                    item: ItemId(n + 1),
                    member: alice.member,
                    session,
                    host: HostName::parse("host-1").unwrap(),
                    areas: BTreeSet::new(),
                }),
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        let held = world.store.read().await.unwrap();
        let beat = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            world.app.heartbeat.execute(&alice, session, None),
        )
        .await;
        assert!(
            matches!(beat, Ok(Ok(_))),
            "a reader open on the file holds no writer up"
        );
        drop(held);

        let reader = {
            let world = world.clone();
            let alice = alice.clone();
            tokio::spawn(async move {
                world
                    .app
                    .read_stats
                    .execute(&alice, StatsRange::week_to(ReportDay::of(now)))
                    .await
                    .unwrap()
            })
        };
        for _ in 0..10 {
            let started = std::time::Instant::now();
            world
                .app
                .heartbeat
                .execute(&alice, session, None)
                .await
                .unwrap();
            assert!(
                started.elapsed() < std::time::Duration::from_secs(1),
                "a heartbeat beside the reading takes its usual time"
            );
        }
        let view = reader.await.unwrap();
        assert_eq!(view.stats.claims, 20_000);
        assert!(!view.truncated);
    }

    #[tokio::test]
    async fn marking_yw_read_leaves_peoples_messages_and_others_private_conversations() {
        use yw_app::records::{MessageRecord, ThreadRecord};
        use yw_app::use_cases::ReadTogether;
        use yw_domain::ids::{MessageId, ThreadId};
        use yw_domain::message::{Author, Importance, Recipients};

        let world = World::new().await;
        let app = &world.app;
        let alice = project(app, "widgets", "alice").await;
        let mut people = Vec::new();
        for handle in ["bob", "carol"] {
            let token = app
                .create_member
                .execute(
                    &alice,
                    CreateMemberInput {
                        member: member(handle),
                        role: Role::Member,
                    },
                )
                .await
                .unwrap()
                .token;
            people.push(app.authenticate.execute(token.expose()).await.unwrap());
        }
        let (bob, carol) = (&people[0], &people[1]);
        let to = |handle: &str| Addressees::Members(vec![Handle::parse(handle).unwrap()]);
        let start = |to: Addressees| StartThreadInput {
            subject: Subject::parse("Rates").unwrap(),
            to,
            item: None,
            label: SessionLabel::parse("web").unwrap(),
            body: Body::parse("Where is the table?").unwrap(),
            importance: Importance::Normal,
            ack_required: false,
        };
        app.start_thread
            .execute(&alice, start(to("bob")))
            .await
            .unwrap();
        let everyone = app
            .start_thread
            .execute(&alice, start(Addressees::Project))
            .await
            .unwrap()
            .thread
            .record
            .id;
        let mut tx = world.store.begin().await.unwrap();
        let mut id = 9000;
        let mut yw_writes = |thread: ThreadId| {
            id += 1;
            MessageRecord {
                id: MessageId(id),
                thread,
                author: Author::System,
                label: SessionLabel::parse("dibs").unwrap(),
                body: Body::parse("Something happened to your claim.").unwrap(),
                importance: Importance::Normal,
                ack_required: false,
                created_at: OffsetDateTime::UNIX_EPOCH,
            }
        };
        for (thread, member) in [(ThreadId(8001), bob.member), (ThreadId(8002), carol.member)] {
            tx.insert_thread(
                alice.project,
                &ThreadRecord {
                    id: thread,
                    subject: Subject::parse("Your claim").unwrap(),
                    item: None,
                    author: Author::System,
                    recipients: Recipients::Members([member].into()),
                    created_at: OffsetDateTime::UNIX_EPOCH,
                },
            )
            .await
            .unwrap();
            tx.insert_message(alice.project, &yw_writes(thread))
                .await
                .unwrap();
        }
        tx.insert_message(alice.project, &yw_writes(everyone))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let unread = |inbox: yw_app::use_cases::InboxView| inbox.unread_conversations;
        let marked = app
            .mark_read_together
            .execute(bob, ReadTogether::FromDibs)
            .await
            .unwrap();
        assert_eq!(marked, 2, "the notice to bob and yw's message to everyone");
        let bobs = unread(app.inbox.execute(bob, unread_only(true)).await.unwrap());
        assert_eq!((bobs.from_people, bobs.from_dibs), (2, 0));
        let carols = unread(app.inbox.execute(carol, unread_only(true)).await.unwrap());
        assert_eq!(
            (carols.from_people, carols.from_dibs),
            (1, 2),
            "the notice to carol was never bob's to read, and his reading is his own"
        );
    }

    #[tokio::test]
    async fn an_idle_area_the_footprint_keeps_restarts_its_clock_on_the_file_and_is_not_read_again()
    {
        use yw_app::ports::Clock;
        use yw_app::use_cases::{FootprintInput, FootprintRecorded, FromCheckout, OnBranch};
        use yw_domain::area::QualifiedArea;
        use yw_domain::commit::CommitSha;
        use yw_domain::paths::RelPath;
        use yw_domain::radar::{BranchName, FootprintBase};
        use yw_domain::repo::RepoId;

        let world = World::new().await;
        let app = &world.app;
        let alice = project(app, "widgets", "alice").await;
        let document: SettingsDocument = serde_json::from_str(
            r#"{"stale_after": "10d", "release_after": "30d",
                "areas": [{"name": "billing", "paths": ["src/billing/**"]},
                          {"name": "search", "paths": ["src/search/**"]}]}"#,
        )
        .unwrap();
        app.apply_settings.execute(&alice, document).await.unwrap();
        let importer = app
            .create_member
            .execute(
                &alice,
                CreateMemberInput {
                    member: member("worker"),
                    role: Role::Importer,
                },
            )
            .await
            .unwrap();
        let bot = app
            .authenticate
            .execute(importer.token.expose())
            .await
            .unwrap();
        let session = register(app, &alice, 1).await;
        let item = create_item(app, &alice, 1).await;
        app.claim_item
            .execute(
                &alice,
                ClaimItemInput {
                    branches: Default::default(),
                    item,
                    session,
                    areas: vec!["billing".to_owned(), "search".to_owned()],
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        let branch = BranchName::parse("work-1").unwrap();
        let from = FromCheckout {
            token: checkout('a'),
            branch: Some(OnBranch {
                repo: RepoId::implicit(),
                branch: branch.clone(),
            }),
        };
        app.heartbeat
            .execute(&alice, session, Some(&from))
            .await
            .unwrap();
        let recorded = app
            .record_footprint
            .execute(
                &bot,
                FootprintInput {
                    item,
                    repo: "default".to_owned(),
                    branch,
                    base: FootprintBase {
                        branch: BranchName::parse("main").unwrap(),
                        sha: CommitSha::parse("abcd").unwrap(),
                        at: OffsetDateTime::UNIX_EPOCH,
                    },
                    paths: [RelPath::parse("src/billing/rates.rs").unwrap()].into(),
                    truncated: false,
                },
            )
            .await
            .unwrap();
        assert_eq!(recorded, FootprintRecorded::Stored { changed: true });
        let stored = || async {
            let mut tx = world.store.begin().await.unwrap();
            tx.claim(alice.project, item).await.unwrap().unwrap()
        };
        let before = stored().await;
        world
            .fakes
            .clock
            .advance(Duration::days(7) + Duration::minutes(1));
        let now = world.fakes.clock.now();

        let swept = app.tick_claims.execute().await.unwrap();

        assert_eq!((swept.released, swept.returned), (0, 1), "search went back");
        let billing = QualifiedArea::parse("default:billing").unwrap();
        let kept = stored().await;
        assert_eq!(
            kept.areas,
            std::collections::BTreeSet::from([billing.clone()])
        );
        assert_eq!(
            kept.areas.clock(&billing),
            Some(now),
            "the footprint keeps billing, and its clock starts again at the sweep"
        );
        assert_eq!(
            kept.last_seen, before.last_seen,
            "no sign of the claim's work"
        );

        world.fakes.clock.advance(Duration::seconds(30));
        let events = world.event_names(alice.project).await.len();
        assert_eq!(app.tick_claims.execute().await.unwrap().returned, 0);
        assert_eq!(stored().await, kept, "no candidate left to read or write");
        assert_eq!(world.event_names(alice.project).await.len(), events);
    }

    /// The key of the page number `n`.
    fn page_key(n: usize) -> SecretToken {
        SecretToken::parse(&format!("yw_{n:043}")).unwrap()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn one_of_many_who_open_a_link_at_once_joins_with_it() {
        let world = Arc::new(World::new().await);
        let admin = project(&world.app, "widgets", "admin").await;
        let input = InviteInput {
            role: PersonRole::Member,
            mail_to: None,
        };
        let made = world.app.invitations.make(&admin, input).await.unwrap();
        let secret = Arc::new(made.secret);
        let mut tasks = Vec::new();
        for n in 0..RACERS {
            let (world, secret) = (world.clone(), secret.clone());
            let who = member(&format!("racer-{n}"));
            let input = JoinInput {
                handle: who.handle,
                display_name: who.display_name,
                key: page_key(n),
                stays_signed_in: None,
            };
            tasks.push(tokio::spawn(async move {
                world.app.join_project.join(secret.expose(), input).await
            }));
        }
        let mut joined = 0;
        for task in tasks {
            match task.await.unwrap() {
                Ok(_) => joined += 1,
                Err(refused) => assert_eq!(refused.code(), "invitation_gone"),
            }
        }
        assert_eq!(joined, 1);
        let members = world.app.list_members.execute(&admin).await.unwrap();
        assert_eq!(members.len(), 2, "the admin and whoever was first");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn admins_who_make_each_other_members_at_once_leave_one_admin() {
        let world = Arc::new(World::new().await);
        let mut admins = vec![project(&world.app, "widgets", "admin-0").await];
        for n in 1..RACERS {
            let input = CreateMemberInput {
                member: member(&format!("admin-{n}")),
                role: Role::Admin,
            };
            let made = world.app.create_member.execute(&admins[0], input).await;
            let token = made.unwrap().token;
            let signed_in = world.app.authenticate.execute(token.expose()).await;
            admins.push(signed_in.unwrap());
        }
        let mut tasks = Vec::new();
        for (n, admin) in admins.iter().cloned().enumerate() {
            let world = world.clone();
            let input = ChangeRoleInput {
                member: Handle::parse(&format!("admin-{}", (n + 1) % RACERS)).unwrap(),
                was: Role::Admin,
                to: PersonRole::Member,
            };
            tasks.push(tokio::spawn(async move {
                world.app.change_role.execute(&admin, input).await
            }));
        }
        for task in tasks {
            if let Err(refused) = task.await.unwrap() {
                assert_eq!(refused.code(), "forbidden", "{refused}");
            }
        }
        let mut tx = world.store.begin().await.unwrap();
        let members = tx.members(admins[0].project).await.unwrap();
        let left = members.iter().filter(|member| member.role == Role::Admin);
        assert!(left.count() >= 1, "{members:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn what_many_write_into_one_document_at_once_all_stays_with_every_earlier_text() {
        use std::collections::BTreeSet;

        use yw_app::records::DocumentAt;
        use yw_app::use_cases::WriteDocumentInput;
        use yw_domain::document::DocumentPath;
        use yw_domain::ids::VersionId;
        use yw_domain::item::SendingKey;

        const WRITERS: usize = 5;
        let write = |from: Option<VersionId>, key: &str| WriteDocumentInput {
            document: DocumentAt::Path(DocumentPath::parse("Notes/Plan.md").unwrap()),
            from,
            key: SendingKey::parse(key).unwrap(),
            accepts_loss: false,
            run: None,
        };
        let said = |changed: &[usize]| {
            let paragraphs = (0..WRITERS).map(|n| {
                let by = if changed.contains(&n) {
                    "changed"
                } else {
                    "first"
                };
                format!("Paragraph {n}, {by}.\n")
            });
            paragraphs.collect::<Vec<_>>().join("\n")
        };

        let world = Arc::new(World::new().await);
        let alice = project(&world.app, "widgets", "alice").await;
        let on: SettingsDocument =
            serde_json::from_str(r#"{"knowledge":{"enabled":true}}"#).unwrap();
        world.app.apply_settings.execute(&alice, on).await.unwrap();
        let new = write(None, "first");
        let first = world
            .app
            .write_document
            .execute(&alice, new, said(&[]).into_bytes());
        let first = first.await.unwrap();

        let mut tasks = Vec::new();
        for n in 0..WRITERS {
            let (world, alice) = (world.clone(), alice.clone());
            let input = write(Some(first.version), &format!("writer-{n}"));
            let text = said(&[n]).into_bytes();
            tasks.push(tokio::spawn(async move {
                world.app.write_document.execute(&alice, input, text).await
            }));
        }
        for task in tasks {
            assert_eq!(task.await.unwrap().unwrap().conflicts, []);
        }

        let mut tx = world.store.begin().await.unwrap();
        let versions = tx.versions_of(alice.project, first.document.id, None, 100);
        let versions = versions.await.unwrap();
        let mut changed = Vec::new();
        for version in &versions {
            let text = tx.version_text(alice.project, version.id).await.unwrap();
            let text = text.unwrap();
            let who = (0..WRITERS).filter(|n| text.contains(&format!("{n}, changed")));
            let who = who.collect::<Vec<_>>();
            assert_eq!(text, said(&who));
            changed.push(who.into_iter().collect::<BTreeSet<_>>());
        }
        assert_eq!(changed.len(), WRITERS + 1);
        for (later, earlier) in changed.iter().zip(changed.iter().skip(1)) {
            assert!(later.len() == earlier.len() + 1 && later.is_superset(earlier));
        }
    }
}
