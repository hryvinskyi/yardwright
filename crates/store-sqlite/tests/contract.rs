//! The store's contract, case by case, run against the in-memory store the use cases are specified
//! with and against the SQLite store on a real file in a temporary directory. Every case runs on
//! both, so a behaviour one of them changes alone shows up as a failing case of the other.

#[cfg(test)]
mod contract {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    use tempfile::TempDir;
    use time::{Duration, OffsetDateTime};

    use yw_app::fakes::MemoryStore;
    use yw_app::ports::{Store, StoreError};
    use yw_app::records::{
        AskedGrantRecord, ChannelRecord, ChannelState, ClaimThread, CompletionRecord, DueSend,
        EscalationRecord, GrantRecord, InProject, ItemFilter, ItemRecord, ItemTimes, MemberRecord,
        MessageRecord, NotificationRecord, NotificationState, ProjectRecord, PrunedEvents,
        RaisedMessage, ReadMark, SendGroup, SendRecord, SendState, SessionRecord, SourceKey,
        ThreadActivity, ThreadRecord, TokenRecord, UiSessionRecord, WideAskRecord,
    };
    use yw_app::token::{TokenHash, TokenPrefix};
    use yw_domain::area::QualifiedArea;
    use yw_domain::claim::{Claim, ClaimAreas, ClaimInstance};
    use yw_domain::commit::CommitSha;
    use yw_domain::delivery::{Delivery, DeliverySubject};
    use yw_domain::dependency::{Dependency, DependencySource};
    use yw_domain::event::{
        Claimed, Completed, Event, EventKind, GrantEnd, GrantRevoked, ItemCreated, MessagePosted,
        Reserved, SettingsChanged,
    };
    use yw_domain::grant::{AskedGrant, Grant, GrantAsk, GrantBlock, GrantDecision};
    use yw_domain::handle::Handle;
    use yw_domain::handover::{ClaimKind, PendingArea};
    use yw_domain::ids::{
        BatchId, EventId, GrantId, ItemId, MemberId, MessageId, NotificationId, ProjectId,
        SessionId, ThreadId,
    };
    use yw_domain::item::{
        ExternalRef, ItemRepository, ItemStatus, Priority, SourceId, SourceStatus, Title,
    };
    use yw_domain::member::{DisplayName, ExternalLogin, PersonRole, Role};
    use yw_domain::message::{Ack, Author, Body, Importance, Recipients, SessionLabel, Subject};
    use yw_domain::notify::{ChannelAddress, ChannelKind, NotifySubject};
    use yw_domain::paths::{RelPath, RepoPath};
    use yw_domain::project::ProjectSlug;
    use yw_domain::radar::{
        BaseDistance, BranchName, BranchSource, Footprint, FootprintBase, FootprintDigest,
        MergeMark, Overlap, OverlapKind, RecordedBranch, WorktreeRef,
    };
    use yw_domain::repo::{RemoteUrl, RepoId};
    use yw_domain::reservation::SharedPath;
    use yw_domain::review::{ClaimState, More, PrRef, Review};
    use yw_domain::session::{AgentLabel, CheckoutToken, HostName, SessionCheckout};
    use yw_domain::settings::SettingsDocument;
    use yw_domain::wide::{WideAsk, WideReason, WideScope};
    use yw_store_sqlite::SqliteStore;

    /// A store under test, with the directory its file lives in.
    struct UnderTest {
        store: Arc<dyn Store>,
        _dir: Option<TempDir>,
    }

    fn memory() -> UnderTest {
        UnderTest {
            store: Arc::new(MemoryStore::default()),
            _dir: None,
        }
    }

    async fn sqlite() -> UnderTest {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("yw.db")).await.unwrap();
        UnderTest {
            store: Arc::new(store),
            _dir: Some(dir),
        }
    }

    /// One test per case and store.
    macro_rules! contract {
        ($($case:ident),* $(,)?) => {
            mod memory_store {
                $(
                    #[tokio::test]
                    async fn $case() {
                        super::$case(super::memory().store).await;
                    }
                )*
            }

            mod sqlite_store {
                $(
                    #[tokio::test]
                    async fn $case() {
                        let subject = super::sqlite().await;
                        super::$case(subject.store.clone()).await;
                    }
                )*
            }
        };
    }

    contract!(
        uncommitted_work_is_discarded,
        a_transaction_waits_for_the_one_before_it,
        a_refused_duplicate_leaves_the_transaction_usable,
        projects_are_unique_by_id_and_by_slug,
        members_are_scoped_to_their_project,
        tokens_are_found_by_hash_anywhere_and_by_prefix_in_their_project,
        a_member_gets_another_role_in_their_own_project_only,
        a_revoked_token_keeps_its_first_revocation,
        sessions_are_replaced_by_id_and_unique_by_label_per_member,
        items_are_unique_by_reference_and_filtered,
        items_keep_the_repository_they_belong_to,
        items_keep_what_an_importer_reports_and_change_only_that,
        dependencies_are_one_per_pair_scoped_and_removed,
        claims_are_kept_live_or_stale_and_replaced_per_item,
        a_claim_in_review_keeps_its_pull_requests_start_and_whether_more_follow,
        a_claim_keeps_the_branch_of_each_repository,
        a_claim_keeps_which_of_its_areas_it_gained_and_the_clock_of_each,
        session_checkouts_are_kept_per_checkout_read_by_member_and_time_and_forgotten,
        session_checkouts_reported_before_a_time_go_in_their_project_only,
        a_claim_keeps_its_kind_and_the_areas_it_waits_for,
        an_area_waits_for_one_claim_of_a_project_at_a_time,
        projects_with_a_waiting_claim_are_listed,
        footprints_keep_their_paths_and_are_replaced_per_item_and_repository,
        footprint_paths_are_found_by_path_within_their_repository_and_project,
        overlaps_are_one_per_key_and_go_with_any_item_they_name,
        an_overlap_keeps_its_order_and_a_new_order_replaces_it,
        items_are_read_together_by_id_within_their_project,
        a_footprint_or_overlap_naming_a_missing_item_fails_the_commit,
        calls_are_kept_per_member_and_replaced,
        shared_paths_are_kept_once_and_removed_explicitly,
        grants_are_listed_by_id,
        a_grant_keeps_who_decided_it,
        a_revoke_that_sticks_is_kept_once_per_claims_members_and_area,
        threads_keep_their_recipients_and_messages_their_order,
        summaries_count_what_the_reader_has_not_read,
        summaries_split_unread_into_what_members_and_yw_wrote,
        summaries_put_the_newest_activity_first_and_filter_by_item,
        messages_keep_their_importance_and_summaries_the_highest,
        summaries_keep_the_highest_importance_of_what_the_reader_has_not_read,
        acks_are_one_per_member_and_message_and_scoped,
        ack_requests_leave_out_my_own_and_the_acknowledged,
        wide_claims_keep_their_scope_and_reason,
        wide_asks_are_one_per_message_and_open_until_their_holder_acks,
        asked_grants_are_one_per_message_and_wait_until_their_holder_writes_in_the_conversation,
        unsettled_asked_grants_come_with_when_they_were_asked_until_they_are_settled,
        settling_between_an_asker_and_a_holder_in_an_area_settles_every_item_and_nothing_else,
        settling_for_an_item_settles_that_items_requests_and_nothing_else,
        a_wide_ask_yw_acknowledged_is_answered_and_keeps_why,
        a_request_left_to_its_holder_is_marked_for_yw_and_still_listed_for_the_holder,
        a_wide_ask_left_to_its_holder_is_marked_a_settled_one_is_not_judged_and_both_stay_open,
        a_wide_ask_is_settled_or_acknowledged_by_yw_whichever_comes_first,
        waiting_wide_asks_leave_out_the_settled_and_the_acknowledged,
        read_times_are_kept_per_member,
        events_only_increase_and_page_by_cursor,
        events_keep_every_field,
        completions_are_read_from_a_time_newest_first,
        the_last_times_of_items_come_from_the_events_kept_for_good,
        settings_are_replaced_whole,
        browser_sessions_are_found_by_hash_and_swept_when_ended,
        a_reference_to_a_missing_record_fails_the_commit_and_writes_nothing,
        the_largest_id_the_port_allows_is_kept,
        slot_boards_are_replaced_whole_ordered_and_scoped,
        a_slot_row_is_unique_per_slot_and_per_member_place,
        a_slot_row_naming_a_missing_record_fails_the_commit,
        worktree_pools_are_replaced_whole_ordered_and_scoped,
        a_session_and_each_of_its_agents_hold_a_worktree_of_their_own,
        two_pools_of_one_machine_are_kept_apart,
        a_worktree_hold_naming_a_missing_record_fails_the_commit,
        a_delivery_is_one_per_member_and_subject_and_scoped,
        a_delivery_naming_a_missing_session_fails_the_commit,
        raised_messages_are_counted_per_member_from_a_time,
        what_yw_writes_has_no_member_author_and_speaks_for_the_threads_starter,
        many_threads_are_marked_read_at_once_and_yws_messages_alone_when_asked,
        members_are_seen_by_their_sessions_from_a_time,
        an_ended_session_is_not_seen_until_it_is_opened_again,
        a_removed_member_is_kept_with_the_first_time_they_were_removed,
        a_deleted_thread_takes_everything_that_refers_to_its_messages,
        the_key_of_a_conversation_or_a_message_finds_it_is_held_once_in_a_project_and_goes_with_it,
        a_claims_conversation_keeps_its_claim_and_when_a_moved_base_was_last_told,
        a_claim_has_one_conversation_and_a_conversation_one_claim,
        a_claims_conversation_goes_with_its_thread,
        a_claims_conversation_outlives_the_claim_it_names,
        quiet_threads_are_found_by_their_last_activity,
        open_escalations_are_one_per_message_newest_first_until_an_arbiter_acks,
        an_escalation_keeps_whether_yw_raised_it_and_each_tie_put_to_it_once,
        old_events_go_and_the_newest_gone_is_remembered,
        a_members_browser_sessions_are_removed_together,
        every_project_is_listed,
        a_report_is_one_per_member_machine_and_day_and_read_by_days,
        a_reading_transaction_sees_what_was_committed_holds_no_writer_up_and_cannot_commit,
        a_pull_requests_state_is_replaced_forgotten_and_goes_by_age,
        events_are_read_by_kind_and_time_in_log_order,
        a_channel_is_one_per_member_and_kind_and_keeps_its_state,
        when_a_code_was_last_drawn_is_kept_per_member_and_kind_past_its_channel,
        members_count_from_their_earliest_confirmed_channel_and_projects_once_one_is_confirmed,
        a_pending_link_is_found_by_its_code_in_whichever_project_holds_it,
        expired_pending_channels_go_and_only_an_unexpired_link_keeps_links_pending,
        a_notification_is_one_per_member_and_subject_and_keeps_its_state,
        a_notification_that_leaves_pending_takes_its_pending_sends_and_keeps_what_was_sent,
        a_send_is_one_per_notification_and_kind_and_keeps_its_state,
        due_send_groups_come_oldest_first_bounded_by_group_and_each_is_read_whole,
        sent_times_are_one_per_batch_and_a_members_pending_sends_go_by_channel,
        raised_messages_are_the_high_and_urgent_of_a_window_with_their_grant_and_escalation,
        settled_notifications_go_with_their_sends_before_a_time_and_pending_ones_stay,
        a_notify_row_naming_a_missing_record_fails_the_commit,
    );

    mod closed_projects;
    mod documents;
    mod files;
    mod first_steps;
    mod invitations;
    mod item_index;
    mod item_reads;
    mod labels;
    mod mail_sign_in;
    mod news;
    mod notes;
    mod proposals;
    mod run_list;
    mod run_orders;
    mod run_pictures;
    mod runs;
    mod saved_texts;
    mod statements;
    mod tracker;
    mod tracker_tokens;
    mod word_pictures;
    mod work_items;

    const A: ProjectId = ProjectId(1);
    const B: ProjectId = ProjectId(2);
    const ALICE: MemberId = MemberId(11);
    const BOB: MemberId = MemberId(12);
    const DAVE: MemberId = MemberId(21);
    const ALICE_LAPTOP: SessionId = SessionId(31);
    const BOB_LAPTOP: SessionId = SessionId(32);
    const DAVE_LAPTOP: SessionId = SessionId(41);
    const FIRST: ItemId = ItemId(51);
    const SECOND: ItemId = ItemId(52);
    const THIRD: ItemId = ItemId(53);
    const GADGET: ItemId = ItemId(61);

    /// `seconds` after the epoch, plus a fraction that only a store keeping nanoseconds returns.
    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::seconds(seconds) + Duration::nanoseconds(123_456_789)
    }

    fn project(id: ProjectId, slug: &str) -> ProjectRecord {
        ProjectRecord::new(id, ProjectSlug::parse(slug).unwrap(), at(0))
    }

    fn member(id: MemberId, handle: &str) -> MemberRecord {
        MemberRecord {
            id,
            handle: Handle::parse(handle).unwrap(),
            display_name: DisplayName::parse(&handle.to_uppercase()).unwrap(),
            external_login: None,
            role: Role::Member,
            created_at: at(1),
            removed_at: None,
        }
    }

    fn token(hash: &str, prefix: &str, member: MemberId, created: i64) -> TokenRecord {
        TokenRecord {
            hash: TokenHash::new(hash.to_owned()),
            prefix: TokenPrefix::parse(prefix).unwrap(),
            member,
            created_at: at(created),
            revoked_at: None,
            again_key: None,
        }
    }

    fn session(id: SessionId, member: MemberId, label: &str) -> SessionRecord {
        SessionRecord {
            id,
            member,
            host: HostName::parse("laptop").unwrap(),
            label: SessionLabel::parse(label).unwrap(),
            agent: AgentLabel::parse("agent").unwrap(),
            push: false,
            last_seen: at(2),
            ended_at: None,
        }
    }

    fn item(id: ItemId, reference: Option<&str>, by: MemberId) -> ItemRecord {
        ItemRecord::new(
            id,
            reference.map(|r| ExternalRef::parse(r).unwrap()),
            Title::parse("Fix the invoice totals").unwrap(),
            ItemRepository::Unnamed,
            by,
            at(3),
        )
    }

    fn areas(names: &[&str]) -> BTreeSet<QualifiedArea> {
        names
            .iter()
            .map(|n| QualifiedArea::parse(n).unwrap())
            .collect()
    }

    fn claim(item: ItemId, member: MemberId, session: SessionId, names: &[&str]) -> Claim {
        Claim {
            item,
            member,
            session,
            run: None,
            host: HostName::parse("laptop").unwrap(),
            areas: ClaimAreas::declared(areas(names), at(10)),
            wide: None,
            claimed_at: at(10),
            renewed_at: at(11),
            last_seen: at(12),
            state: ClaimState::Working,
            branches: std::collections::BTreeMap::new(),
            kind: ClaimKind::Feature,
            pending: std::collections::BTreeMap::new(),
        }
    }

    fn shared(item: ItemId, path: &str) -> SharedPath {
        SharedPath {
            claim: item,
            path: RepoPath::parse(path).unwrap(),
        }
    }

    fn thread(id: ThreadId, author: MemberId, item: Option<ItemId>, created: i64) -> ThreadRecord {
        ThreadRecord {
            id,
            subject: Subject::parse("Invoice totals").unwrap(),
            item,
            author: Author::Member(author),
            recipients: Recipients::Project,
            created_at: at(created),
        }
    }

    fn message(id: u64, thread: ThreadId, author: MemberId, created: i64) -> MessageRecord {
        MessageRecord {
            id: MessageId(id),
            thread,
            author: Author::Member(author),
            label: SessionLabel::parse("laptop/mcp").unwrap(),
            body: Body::parse("Can I take billing for an hour?\nThanks.").unwrap(),
            importance: Importance::Normal,
            ack_required: false,
            created_at: at(created),
        }
    }

    /// A message that asks each recipient to acknowledge it.
    fn asking(id: u64, thread: ThreadId, author: MemberId, created: i64) -> MessageRecord {
        MessageRecord {
            importance: Importance::Urgent,
            ack_required: true,
            ..message(id, thread, author, created)
        }
    }

    fn ack(message: u64, member: MemberId, minutes: i64) -> Ack {
        Ack {
            message: MessageId(message),
            member,
            at: at(minutes),
        }
    }

    /// Two projects: `widgets` with alice and bob, a session each and three items; `gadgets` with
    /// dave, his session and one item.
    async fn seed(store: &Arc<dyn Store>) {
        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&project(A, "widgets")).await.unwrap();
        tx.insert_project(&project(B, "gadgets")).await.unwrap();
        tx.insert_member(A, &member(ALICE, "alice")).await.unwrap();
        tx.insert_member(A, &member(BOB, "bob")).await.unwrap();
        tx.insert_member(B, &member(DAVE, "dave")).await.unwrap();
        tx.save_session(A, &session(ALICE_LAPTOP, ALICE, "laptop/mcp"))
            .await
            .unwrap();
        tx.save_session(A, &session(BOB_LAPTOP, BOB, "laptop/mcp"))
            .await
            .unwrap();
        tx.save_session(B, &session(DAVE_LAPTOP, DAVE, "laptop/mcp"))
            .await
            .unwrap();
        tx.insert_item(A, &item(FIRST, Some("gh:acme/widgets#1"), ALICE))
            .await
            .unwrap();
        tx.insert_item(A, &item(SECOND, None, ALICE)).await.unwrap();
        tx.insert_item(A, &item(THIRD, Some("gh:acme/widgets#3"), BOB))
            .await
            .unwrap();
        tx.insert_item(B, &item(GADGET, Some("gh:acme/widgets#1"), DAVE))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn is_duplicate<T: std::fmt::Debug>(result: Result<T, StoreError>) -> bool {
        matches!(result, Err(StoreError::Duplicate))
    }

    async fn uncommitted_work_is_discarded(store: Arc<dyn Store>) {
        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&project(A, "widgets")).await.unwrap();
        tx.append_event(
            A,
            at(0),
            &EventKind::SettingsChanged(SettingsChanged { by: ALICE }),
        )
        .await
        .unwrap();
        assert!(tx.project(A).await.unwrap().is_some());
        drop(tx);

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.project(A).await.unwrap(), None);
        assert_eq!(tx.latest_event(A).await.unwrap(), None);
    }

    async fn a_transaction_waits_for_the_one_before_it(store: Arc<dyn Store>) {
        let mut first = store.begin().await.unwrap();
        first.insert_project(&project(A, "widgets")).await.unwrap();

        let second = tokio::spawn({
            let store = store.clone();
            async move {
                let mut tx = store.begin().await.unwrap();
                let seen = tx.project(A).await.unwrap();
                tx.insert_project(&project(B, "gadgets")).await.unwrap();
                tx.commit().await.unwrap();
                seen
            }
        });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(!second.is_finished());

        first.commit().await.unwrap();
        let seen = second.await.unwrap();
        assert_eq!(seen, Some(project(A, "widgets")));
        let mut tx = store.begin().await.unwrap();
        assert!(tx.project(B).await.unwrap().is_some());
    }

    async fn a_refused_duplicate_leaves_the_transaction_usable(store: Arc<dyn Store>) {
        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&project(A, "widgets")).await.unwrap();
        assert!(is_duplicate(
            tx.insert_project(&project(A, "gadgets")).await
        ));
        tx.insert_project(&project(B, "gadgets")).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.project(A).await.unwrap(), Some(project(A, "widgets")));
        assert_eq!(tx.project(B).await.unwrap(), Some(project(B, "gadgets")));
    }

    async fn projects_are_unique_by_id_and_by_slug(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.project(A).await.unwrap(), Some(project(A, "widgets")));
        let slug = ProjectSlug::parse("gadgets").unwrap();
        assert_eq!(
            tx.project_by_slug(&slug).await.unwrap(),
            Some(project(B, "gadgets"))
        );
        assert_eq!(tx.project(ProjectId(9)).await.unwrap(), None);
        let unknown = ProjectSlug::parse("nothing").unwrap();
        assert_eq!(tx.project_by_slug(&unknown).await.unwrap(), None);
        assert!(is_duplicate(tx.insert_project(&project(A, "fresh")).await));
        assert!(is_duplicate(
            tx.insert_project(&project(ProjectId(9), "widgets")).await
        ));
    }

    async fn members_are_scoped_to_their_project(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let carol = MemberRecord {
            external_login: Some(ExternalLogin::parse("carol-gh").unwrap()),
            role: Role::Admin,
            ..member(MemberId(13), "carol")
        };
        tx.insert_member(A, &carol).await.unwrap();
        let importer = MemberRecord {
            role: Role::Importer,
            ..member(MemberId(14), "aaa-importer")
        };
        tx.insert_member(A, &importer).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.member(A, MemberId(13)).await.unwrap(),
            Some(carol.clone())
        );
        let handle = Handle::parse("carol").unwrap();
        assert_eq!(tx.member_by_handle(A, &handle).await.unwrap(), Some(carol));
        let handles: Vec<String> = tx
            .members(A)
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.handle.to_string())
            .collect();
        assert_eq!(handles, ["aaa-importer", "alice", "bob", "carol"]);

        assert_eq!(tx.member(B, ALICE).await.unwrap(), None);
        assert_eq!(tx.member_by_handle(B, &handle).await.unwrap(), None);
        assert_eq!(tx.members(B).await.unwrap(), vec![member(DAVE, "dave")]);

        assert!(is_duplicate(
            tx.insert_member(A, &member(MemberId(15), "alice")).await
        ));
        assert!(is_duplicate(
            tx.insert_member(A, &member(ALICE, "alicia")).await
        ));
        tx.insert_member(B, &member(MemberId(22), "alice"))
            .await
            .unwrap();
    }

    async fn tokens_are_found_by_hash_anywhere_and_by_prefix_in_their_project(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let newer = token("hash:b", "AAAAAAAB", ALICE, 20);
        let asked = |record: TokenRecord| TokenRecord {
            again_key: Some(TokenHash::new("key:1".to_owned())),
            ..record
        };
        let older = asked(token("hash:c", "AAAAAAAC", ALICE, 10));
        let daves = asked(token("hash:dave", "AAAAAAAA", DAVE, 5));
        let same_time = token("hash:a", "AAAAAAAA", ALICE, 20);
        for record in [&newer, &older, &same_time] {
            tx.insert_token(A, record).await.unwrap();
        }
        tx.insert_token(A, &token("hash:bob", "BBBBBBBB", BOB, 5))
            .await
            .unwrap();
        tx.insert_token(B, &daves).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.token_by_hash(&TokenHash::new("hash:dave".to_owned()))
                .await
                .unwrap(),
            Some(InProject {
                project: B,
                record: daves,
            })
        );
        assert_eq!(
            tx.token_by_hash(&TokenHash::new("hash:none".to_owned()))
                .await
                .unwrap(),
            None
        );
        let prefix = TokenPrefix::parse("AAAAAAAC").unwrap();
        assert_eq!(
            tx.token_by_prefix(A, &prefix).await.unwrap(),
            Some(older.clone())
        );
        assert_eq!(tx.token_by_prefix(B, &prefix).await.unwrap(), None);
        assert_eq!(
            tx.tokens_of(A, ALICE).await.unwrap(),
            vec![older, same_time, newer]
        );
        assert!(tx.tokens_of(B, ALICE).await.unwrap().is_empty());

        assert!(is_duplicate(
            tx.insert_token(B, &token("hash:a", "CCCCCCCC", DAVE, 5))
                .await
        ));
        assert!(is_duplicate(
            tx.insert_token(A, &token("hash:new", "BBBBBBBB", ALICE, 5))
                .await
        ));
    }

    async fn a_member_gets_another_role_in_their_own_project_only(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.set_member_role(A, ALICE, PersonRole::Admin)
            .await
            .unwrap();
        tx.set_member_role(B, BOB, PersonRole::Admin).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.read().await.unwrap();
        for (member, role) in [(ALICE, Role::Admin), (BOB, Role::Member)] {
            let kept = tx.member(A, member).await.unwrap().unwrap();
            assert_eq!(kept.role, role, "{member}");
        }
        drop(tx);

        let mut tx = store.begin().await.unwrap();
        tx.set_member_role(A, ALICE, PersonRole::Member)
            .await
            .unwrap();
        assert_eq!(
            tx.member(A, ALICE).await.unwrap(),
            Some(member(ALICE, "alice"))
        );
    }

    async fn a_revoked_token_keeps_its_first_revocation(store: Arc<dyn Store>) {
        seed(&store).await;
        let hash = TokenHash::new("hash:a".to_owned());
        let mut tx = store.begin().await.unwrap();
        tx.insert_token(A, &token("hash:a", "AAAAAAAA", ALICE, 1))
            .await
            .unwrap();
        tx.revoke_token(B, &hash, at(5)).await.unwrap();
        assert_eq!(tx.tokens_of(A, ALICE).await.unwrap()[0].revoked_at, None);
        tx.revoke_token(A, &hash, at(10)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        tx.revoke_token(A, &hash, at(20)).await.unwrap();
        let stored = tx.token_by_hash(&hash).await.unwrap().unwrap().record;
        assert_eq!(stored.revoked_at, Some(at(10)));
        assert!(!stored.is_active());
        tx.revoke_token(A, &TokenHash::new("hash:none".to_owned()), at(20))
            .await
            .unwrap();
    }

    async fn sessions_are_replaced_by_id_and_unique_by_label_per_member(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let moved = SessionRecord {
            host: HostName::parse("desktop").unwrap(),
            label: SessionLabel::parse("desktop/mcp").unwrap(),
            agent: AgentLabel::parse("other-agent").unwrap(),
            push: true,
            last_seen: at(30),
            ended_at: Some(at(31)),
            ..session(ALICE_LAPTOP, ALICE, "ignored")
        };
        tx.save_session(A, &moved).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.session(A, ALICE_LAPTOP).await.unwrap(),
            Some(moved.clone())
        );
        let desktop = SessionLabel::parse("desktop/mcp").unwrap();
        let laptop = SessionLabel::parse("laptop/mcp").unwrap();
        assert_eq!(
            tx.session_by_label(A, ALICE, &desktop).await.unwrap(),
            Some(moved)
        );
        assert_eq!(tx.session_by_label(A, ALICE, &laptop).await.unwrap(), None);
        assert_eq!(
            tx.session_by_label(A, BOB, &laptop).await.unwrap(),
            Some(session(BOB_LAPTOP, BOB, "laptop/mcp"))
        );
        assert_eq!(tx.session(B, ALICE_LAPTOP).await.unwrap(), None);
        assert_eq!(tx.session_by_label(B, BOB, &laptop).await.unwrap(), None);

        assert!(is_duplicate(
            tx.save_session(A, &session(SessionId(33), BOB, "laptop/mcp"))
                .await
        ));
        tx.save_session(A, &session(SessionId(34), ALICE, "laptop/mcp"))
            .await
            .unwrap();
    }

    async fn items_are_unique_by_reference_and_filtered(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.set_item_status(A, THIRD, ItemStatus::Claimed)
            .await
            .unwrap();
        tx.set_item_status(B, FIRST, ItemStatus::Dropped)
            .await
            .unwrap();
        tx.set_item_status(A, ItemId(99), ItemStatus::Done)
            .await
            .unwrap();
        tx.save_claim(A, &claim(THIRD, BOB, BOB_LAPTOP, &[]))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let reference = ExternalRef::parse("gh:acme/widgets#1").unwrap();
        let first = item(FIRST, Some("gh:acme/widgets#1"), ALICE);
        assert_eq!(tx.item(A, FIRST).await.unwrap(), Some(first.clone()));
        assert_eq!(tx.item_by_ref(A, &reference).await.unwrap(), Some(first));
        assert_eq!(
            tx.item_by_ref(B, &reference).await.unwrap().map(|i| i.id),
            Some(GADGET)
        );
        assert_eq!(tx.item(B, FIRST).await.unwrap(), None);

        let ids = |items: Vec<ItemRecord>| items.into_iter().map(|i| i.id).collect::<Vec<_>>();
        let all = ItemFilter::default();
        assert_eq!(
            ids(tx.items(A, &all).await.unwrap()),
            [FIRST, SECOND, THIRD]
        );
        assert_eq!(ids(tx.items(B, &all).await.unwrap()), [GADGET]);
        assert_eq!(tx.count_items(A).await.unwrap(), 3);
        assert_eq!(tx.count_items(B).await.unwrap(), 1);
        for (after, limit, expected) in [
            (None, 9, vec![FIRST, SECOND, THIRD]),
            (None, 2, vec![FIRST, SECOND]),
            (Some(SECOND), 9, vec![THIRD]),
            (Some(ItemId(FIRST.get() - 1)), 1, vec![FIRST]),
            (Some(THIRD), 9, vec![]),
        ] {
            let ids = tx.item_ids_after(A, after, limit).await.unwrap();
            assert_eq!(ids, expected, "{limit} after {after:?}");
        }
        let open = ItemFilter {
            status: Some(ItemStatus::Open),
            ..ItemFilter::default()
        };
        assert_eq!(ids(tx.items(A, &open).await.unwrap()), [FIRST, SECOND]);
        let bobs = ItemFilter {
            holder: Some(BOB),
            ..ItemFilter::default()
        };
        assert_eq!(ids(tx.items(A, &bobs).await.unwrap()), [THIRD]);
        assert!(tx.items(B, &bobs).await.unwrap().is_empty());
        let by_ref = ItemFilter {
            external_ref: Some(reference),
            ..ItemFilter::default()
        };
        assert_eq!(ids(tx.items(A, &by_ref).await.unwrap()), [FIRST]);
        let none_match = ItemFilter {
            status: Some(ItemStatus::Claimed),
            ..by_ref
        };
        assert!(tx.items(A, &none_match).await.unwrap().is_empty());

        assert!(is_duplicate(
            tx.insert_item(A, &item(ItemId(54), Some("gh:acme/widgets#1"), ALICE))
                .await
        ));
        assert!(is_duplicate(
            tx.insert_item(A, &item(FIRST, Some("gh:acme/widgets#9"), ALICE))
                .await
        ));
        tx.insert_item(A, &item(ItemId(55), None, ALICE))
            .await
            .unwrap();
    }

    async fn items_keep_the_repository_they_belong_to(store: Arc<dyn Store>) {
        seed(&store).await;
        let listed = ItemRecord {
            repository: ItemRepository::Listed(RepoId::parse("api").unwrap()),
            ..item(ItemId(56), Some("gh:acme/api#7"), ALICE)
        };
        let unlisted = ItemRecord {
            repository: ItemRepository::Unlisted(
                RemoteUrl::parse("git@example.com:acme/search.git").unwrap(),
            ),
            status: ItemStatus::Done,
            ..item(ItemId(57), Some("gh:acme/search#8"), ALICE)
        };
        let mut tx = store.begin().await.unwrap();
        tx.insert_item(A, &listed).await.unwrap();
        tx.insert_item(A, &unlisted).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.item(A, ItemId(56)).await.unwrap(), Some(listed));
        assert_eq!(tx.item(A, ItemId(57)).await.unwrap(), Some(unlisted));
        assert_eq!(
            tx.item(A, SECOND).await.unwrap().map(|i| i.repository),
            Some(ItemRepository::Unnamed)
        );
    }

    async fn items_keep_what_an_importer_reports_and_change_only_that(store: Arc<dyn Store>) {
        seed(&store).await;
        let reported = ItemRecord {
            areas_hint: areas(&["api:billing", "web:checkout"]),
            priority: Priority::new(0).unwrap(),
            source_status: Some(SourceStatus::parse("In Review").unwrap()),
            closed: true,
            source: Some(SourceId::parse("board").unwrap()),
            ..item(ItemId(58), Some("gh:acme/api#8"), ALICE)
        };
        let mut tx = store.begin().await.unwrap();
        tx.insert_item(A, &reported).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.item(A, ItemId(58)).await.unwrap(),
            Some(reported.clone())
        );
        let defaults = tx.item(A, FIRST).await.unwrap().unwrap();
        assert_eq!(
            (
                defaults.priority,
                defaults.areas_hint.is_empty(),
                defaults.source_status,
                defaults.closed,
                defaults.source,
            ),
            (Priority::default(), true, None, false, None)
        );

        let mut changed = ItemRecord {
            title: Title::parse("Renamed upstream").unwrap(),
            areas_hint: BTreeSet::new(),
            priority: Priority::new(4).unwrap(),
            source_status: None,
            closed: false,
            source: None,
            status: ItemStatus::Done,
            created_by: BOB,
            created_at: at(99),
            ..reported.clone()
        };
        tx.update_item(A, &changed).await.unwrap();
        tx.update_item(B, &changed).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        changed.status = reported.status;
        changed.created_by = reported.created_by;
        changed.created_at = reported.created_at;
        assert_eq!(
            tx.item(A, ItemId(58)).await.unwrap(),
            Some(changed),
            "only the reported facts change"
        );
        assert_eq!(tx.item(B, ItemId(58)).await.unwrap(), None);
    }

    async fn dependencies_are_one_per_pair_scoped_and_removed(store: Arc<dyn Store>) {
        seed(&store).await;
        let edge = |item: ItemId, blocked_by: ItemId, source: DependencySource| Dependency {
            item,
            blocked_by,
            source,
        };
        let mut tx = store.begin().await.unwrap();
        tx.save_dependency(A, &edge(THIRD, FIRST, DependencySource::Imported))
            .await
            .unwrap();
        tx.save_dependency(A, &edge(FIRST, SECOND, DependencySource::Imported))
            .await
            .unwrap();
        tx.save_dependency(A, &edge(FIRST, SECOND, DependencySource::Manual))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.dependencies(A).await.unwrap(),
            [
                edge(FIRST, SECOND, DependencySource::Manual),
                edge(THIRD, FIRST, DependencySource::Imported),
            ]
        );
        assert!(tx.dependencies(B).await.unwrap().is_empty());
        tx.delete_dependency(B, THIRD, FIRST).await.unwrap();
        tx.delete_dependency(A, THIRD, FIRST).await.unwrap();
        tx.delete_dependency(A, THIRD, SECOND).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.dependencies(A).await.unwrap(),
            [edge(FIRST, SECOND, DependencySource::Manual)]
        );
    }

    async fn claims_are_kept_live_or_stale_and_replaced_per_item(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let third = claim(THIRD, BOB, BOB_LAPTOP, &["api:billing", "web:checkout"]);
        let stale = Claim {
            last_seen: OffsetDateTime::UNIX_EPOCH,
            ..claim(FIRST, ALICE, ALICE_LAPTOP, &["default:search"])
        };
        tx.save_claim(A, &third).await.unwrap();
        tx.save_claim(A, &stale).await.unwrap();
        tx.save_claim(B, &claim(GADGET, DAVE, DAVE_LAPTOP, &["default:search"]))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.claims(A).await.unwrap(),
            vec![stale.clone(), third.clone()]
        );
        assert_eq!(tx.claim(A, THIRD).await.unwrap(), Some(third));
        assert_eq!(tx.claim(B, THIRD).await.unwrap(), None);
        assert_eq!(tx.claim(A, SECOND).await.unwrap(), None);

        let taken = Claim {
            member: BOB,
            session: BOB_LAPTOP,
            areas: Default::default(),
            claimed_at: at(40),
            renewed_at: at(40),
            last_seen: at(40),
            ..stale
        };
        tx.save_claim(A, &taken).await.unwrap();
        assert_eq!(tx.claim(A, FIRST).await.unwrap(), Some(taken));
        tx.delete_claim(A, THIRD).await.unwrap();
        tx.delete_claim(B, FIRST).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let items: Vec<ItemId> = tx.claims(A).await.unwrap().iter().map(|c| c.item).collect();
        assert_eq!(items, [FIRST]);
        assert_eq!(tx.claims(B).await.unwrap().len(), 1);
    }

    async fn a_claim_in_review_keeps_its_pull_requests_start_and_whether_more_follow(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let prs = [
            PrRef::parse("acme/api#12").unwrap(),
            PrRef::parse("acme/web#3").unwrap(),
        ];
        let in_review = |more: More| Claim {
            state: ClaimState::InReview(Review::new(prs.clone().into(), at(20), more).unwrap()),
            ..claim(THIRD, BOB, BOB_LAPTOP, &["api:billing"])
        };
        let known = [false, true].map(|follows| [More::Reckoned(follows), More::Settled(follows)]);
        for more in known.concat() {
            let mut tx = store.begin().await.unwrap();
            tx.save_claim(A, &in_review(more)).await.unwrap();
            tx.commit().await.unwrap();
            let mut tx = store.begin().await.unwrap();
            assert_eq!(tx.claim(A, THIRD).await.unwrap(), Some(in_review(more)));
        }
        let reviewing = in_review(More::Settled(true));
        let mut tx = store.begin().await.unwrap();
        let fewer = Claim {
            state: ClaimState::InReview(
                Review::new([prs[0].clone()].into(), at(20), false).unwrap(),
            ),
            ..reviewing.clone()
        };
        tx.save_claim(A, &fewer).await.unwrap();
        assert_eq!(tx.claims(A).await.unwrap(), vec![fewer]);
        let working = Claim {
            state: ClaimState::Working,
            last_seen: at(90),
            ..reviewing
        };
        tx.save_claim(A, &working).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.claim(A, THIRD).await.unwrap(), Some(working));
    }

    async fn a_claim_keeps_which_of_its_areas_it_gained_and_the_clock_of_each(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let area = |name: &str| QualifiedArea::parse(name).unwrap();
        let mut tx = store.begin().await.unwrap();
        let mut gaining = claim(FIRST, ALICE, ALICE_LAPTOP, &["api:billing"]);
        gaining.areas.gain(area("api:search"), at(20));
        gaining.areas.gain(area("web:checkout"), at(-30));
        tx.save_claim(A, &gaining).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let read = tx.claim(A, FIRST).await.unwrap().unwrap();
        assert_eq!(read, gaining);
        assert_eq!(read.areas.gained(), &areas(&["api:search", "web:checkout"]));
        assert!(read.areas.declares(&area("api:billing")));
        assert_eq!(read.areas.clock(&area("api:billing")), Some(at(10)));
        assert_eq!(
            read.areas.clock(&area("api:search")),
            Some(at(20)),
            "to the nanosecond"
        );
        assert_eq!(read.areas.clock(&area("web:checkout")), Some(at(-30)));
        let mut declared = read;
        declared.areas.declare(area("api:search"), at(40));
        declared.areas.note_edit(&area("api:billing"), at(50));
        declared.areas.remove(&area("web:checkout"));
        tx.save_claim(A, &declared).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let read = tx.claim(A, FIRST).await.unwrap().unwrap();
        assert_eq!(read, declared, "a renewal's declaration replaces the gain");
        assert!(read.areas.gained().is_empty());
        let clocks: Vec<(String, OffsetDateTime)> = read
            .areas
            .clocks()
            .iter()
            .map(|(area, clock)| (area.to_string(), *clock))
            .collect();
        assert_eq!(
            clocks,
            [
                ("api:billing".to_owned(), at(50)),
                ("api:search".to_owned(), at(40)),
            ],
            "an area given up takes its clock with it"
        );
        assert_eq!(tx.claims(A).await.unwrap(), [declared]);
    }

    async fn a_claim_keeps_the_branch_of_each_repository(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let recorded = |name: &str, source: BranchSource| {
            RecordedBranch::new(BranchName::parse(name).unwrap(), source)
        };
        let worktree = WorktreeRef {
            machine: yw_domain::report::MachineId::from_bits(7),
            pool: yw_domain::worktree::PoolId::parse("a1").unwrap(),
            worktree: yw_domain::worktree::WorktreeName::parse("worktree2").unwrap(),
        };
        let mut branched = claim(FIRST, ALICE, ALICE_LAPTOP, &[]);
        for (repo, branch) in [
            (
                "api",
                recorded(
                    "alice/1-rates",
                    BranchSource::PullRequest(PrRef::parse("acme/api#12").unwrap()),
                ),
            ),
            (
                "web",
                recorded("alice/1-ui", BranchSource::Worktree(worktree)),
            ),
            ("docs", recorded("alice/1-docs", BranchSource::Named)),
            ("ops", recorded("main", BranchSource::Checkout)),
        ] {
            branched
                .branches
                .insert(RepoId::parse(repo).unwrap(), branch);
        }
        tx.save_claim(A, &branched).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.claim(A, FIRST).await.unwrap(), Some(branched.clone()));
        let fewer = Claim {
            branches: [(
                RepoId::parse("api").unwrap(),
                recorded("alice/1-next", BranchSource::Checkout),
            )]
            .into(),
            ..branched
        };
        tx.save_claim(A, &fewer).await.unwrap();
        assert_eq!(tx.claims(A).await.unwrap(), vec![fewer]);
    }

    async fn session_checkouts_are_kept_per_checkout_read_by_member_and_time_and_forgotten(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let alice_desktop = SessionId(33);
        let token = |n: u128| CheckoutToken::parse(&format!("{n:032x}")).unwrap();
        let reported = |session, member, checkout: u128, seconds| SessionCheckout {
            session,
            member,
            checkout: token(checkout),
            reported_at: at(seconds),
        };
        let mut tx = store.begin().await.unwrap();
        tx.save_session(A, &session(alice_desktop, ALICE, "desktop/mcp"))
            .await
            .unwrap();
        for checkout in [
            reported(ALICE_LAPTOP, ALICE, 1, 10),
            reported(ALICE_LAPTOP, ALICE, 2, 10),
            reported(alice_desktop, ALICE, 1, 5),
            reported(BOB_LAPTOP, BOB, 1, 20),
            reported(DAVE_LAPTOP, DAVE, 1, 20),
        ] {
            let project = if checkout.member == DAVE { B } else { A };
            tx.save_session_checkout(project, &checkout).await.unwrap();
        }
        tx.save_session_checkout(A, &reported(ALICE_LAPTOP, ALICE, 1, 30))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.session_checkouts(A, ALICE, at(0)).await.unwrap(),
            [
                reported(ALICE_LAPTOP, ALICE, 1, 30),
                reported(alice_desktop, ALICE, 1, 5),
                reported(ALICE_LAPTOP, ALICE, 2, 10),
            ],
            "one per session and checkout by checkout, the latest report kept, another member's \
             left out"
        );
        assert_eq!(
            tx.session_checkouts(A, ALICE, at(10)).await.unwrap(),
            [
                reported(ALICE_LAPTOP, ALICE, 1, 30),
                reported(ALICE_LAPTOP, ALICE, 2, 10),
            ],
            "reported at the time asked or later"
        );
        assert_eq!(
            tx.session_checkouts(B, DAVE, at(0)).await.unwrap(),
            [reported(DAVE_LAPTOP, DAVE, 1, 20)],
            "scoped to its project"
        );
        tx.forget_session_checkouts(A, ALICE_LAPTOP).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.session_checkouts(A, ALICE, at(0)).await.unwrap(),
            [reported(alice_desktop, ALICE, 1, 5)],
            "only the ended session's checkouts go"
        );
        assert_eq!(
            tx.session_checkouts(A, BOB, at(0)).await.unwrap(),
            [reported(BOB_LAPTOP, BOB, 1, 20)]
        );
        drop(tx);

        let mut tx = store.begin().await.unwrap();
        tx.save_session_checkout(A, &reported(SessionId(99), ALICE, 3, 40))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a checkout of a missing session fails the commit"
        );
        let mut tx = store.begin().await.unwrap();
        tx.save_session_checkout(A, &reported(ALICE_LAPTOP, MemberId(98), 3, 40))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a checkout of a missing member fails the commit"
        );
    }

    async fn session_checkouts_reported_before_a_time_go_in_their_project_only(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let token = |n: u128| CheckoutToken::parse(&format!("{n:032x}")).unwrap();
        let reported = |session, member, checkout: u128, seconds| SessionCheckout {
            session,
            member,
            checkout: token(checkout),
            reported_at: at(seconds),
        };
        let mut tx = store.begin().await.unwrap();
        for (project, checkout) in [
            (A, reported(ALICE_LAPTOP, ALICE, 1, 10)),
            (A, reported(ALICE_LAPTOP, ALICE, 2, 20)),
            (A, reported(BOB_LAPTOP, BOB, 1, 30)),
            (B, reported(DAVE_LAPTOP, DAVE, 1, 10)),
        ] {
            tx.save_session_checkout(project, &checkout).await.unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.delete_session_checkouts_before(A, at(20)).await.unwrap(),
            1
        );
        assert_eq!(
            tx.delete_session_checkouts_before(A, at(20)).await.unwrap(),
            0,
            "nothing more is older"
        );
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.session_checkouts(A, ALICE, at(0)).await.unwrap(),
            [reported(ALICE_LAPTOP, ALICE, 2, 20)],
            "one reported at the time itself stays"
        );
        assert_eq!(
            tx.session_checkouts(A, BOB, at(0)).await.unwrap(),
            [reported(BOB_LAPTOP, BOB, 1, 30)]
        );
        assert_eq!(
            tx.session_checkouts(B, DAVE, at(0)).await.unwrap(),
            [reported(DAVE_LAPTOP, DAVE, 1, 10)],
            "another project's are left alone"
        );
    }

    async fn a_claim_keeps_its_kind_and_the_areas_it_waits_for(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let debt = Claim {
            kind: ClaimKind::Debt,
            ..claim(SECOND, BOB, BOB_LAPTOP, &["api:billing", "api:search"])
        };
        let mut waiting = claim(FIRST, ALICE, ALICE_LAPTOP, &["web:checkout"]);
        waiting.pending.insert(
            QualifiedArea::parse("api:billing").unwrap(),
            PendingArea::waiting_for(SECOND),
        );
        waiting.pending.insert(
            QualifiedArea::parse("api:search").unwrap(),
            PendingArea {
                from: SECOND,
                asked_at: Some(at(20)),
                escalated_at: Some(at(50)),
                request: Some(ThreadId(70)),
            },
        );
        tx.save_claim(A, &debt).await.unwrap();
        tx.save_claim(A, &waiting).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.claim(A, FIRST).await.unwrap(), Some(waiting.clone()));
        assert_eq!(tx.claim(A, SECOND).await.unwrap(), Some(debt.clone()));
        assert_eq!(tx.claims(A).await.unwrap(), vec![waiting.clone(), debt]);
        let handed = Claim {
            areas: ClaimAreas::declared(areas(&["web:checkout", "api:billing"]), at(30)),
            pending: [(
                QualifiedArea::parse("api:search").unwrap(),
                PendingArea::waiting_for(SECOND),
            )]
            .into(),
            ..waiting
        };
        tx.save_claim(A, &handed).await.unwrap();
        assert_eq!(
            tx.claim(A, FIRST).await.unwrap(),
            Some(handed),
            "a replaced claim waits for what it waits for now, and nothing else"
        );
        tx.delete_claim(A, FIRST).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.claim(A, FIRST).await.unwrap(), None);
        assert!(tx.pending_projects().await.unwrap().is_empty());
    }

    async fn an_area_waits_for_one_claim_of_a_project_at_a_time(store: Arc<dyn Store>) {
        seed(&store).await;
        let billing = QualifiedArea::parse("api:billing").unwrap();
        let waiting = |item, member, session, from| {
            let mut made = claim(item, member, session, &[]);
            made.pending
                .insert(billing.clone(), PendingArea::waiting_for(from));
            made
        };
        let mut tx = store.begin().await.unwrap();
        tx.save_claim(A, &waiting(FIRST, ALICE, ALICE_LAPTOP, THIRD))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert!(is_duplicate(
            tx.save_claim(A, &waiting(SECOND, BOB, BOB_LAPTOP, THIRD))
                .await
        ));
        drop(tx);
        let other = ItemId(40);
        let mut tx = store.begin().await.unwrap();
        tx.save_claim(A, &waiting(FIRST, ALICE, ALICE_LAPTOP, SECOND))
            .await
            .unwrap();
        tx.insert_item(B, &item(other, None, DAVE)).await.unwrap();
        tx.save_claim(B, &waiting(GADGET, DAVE, DAVE_LAPTOP, other))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.claim(A, FIRST).await.unwrap().map(|claim| claim.pending),
            Some([(billing.clone(), PendingArea::waiting_for(SECOND))].into()),
            "its own claim saved again, and the same area in another project"
        );
        assert_eq!(tx.pending_projects().await.unwrap(), [A, B]);
    }

    async fn projects_with_a_waiting_claim_are_listed(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        assert!(tx.pending_projects().await.unwrap().is_empty());
        tx.save_claim(A, &claim(FIRST, ALICE, ALICE_LAPTOP, &["api:billing"]))
            .await
            .unwrap();
        tx.save_claim(B, &claim(GADGET, DAVE, DAVE_LAPTOP, &["api:billing"]))
            .await
            .unwrap();
        assert!(
            tx.pending_projects().await.unwrap().is_empty(),
            "a claim that waits for nothing"
        );
        let mut waiting = claim(SECOND, BOB, BOB_LAPTOP, &[]);
        waiting.pending.insert(
            QualifiedArea::parse("api:billing").unwrap(),
            PendingArea::waiting_for(FIRST),
        );
        tx.save_claim(A, &waiting).await.unwrap();
        assert_eq!(tx.pending_projects().await.unwrap(), [A]);
    }

    fn rel_paths(texts: &[&str]) -> BTreeSet<RelPath> {
        texts
            .iter()
            .map(|text| RelPath::parse(text).unwrap())
            .collect()
    }

    fn footprint(item: ItemId, repo: &str, base: &str, since: i64) -> Footprint {
        Footprint {
            item,
            repo: RepoId::parse(repo).unwrap(),
            branch: BranchName::parse("alice/1-rates").unwrap(),
            base: FootprintBase {
                branch: BranchName::parse("main").unwrap(),
                sha: CommitSha::parse(base).unwrap(),
                at: at(since),
            },
            distance: None,
            truncated: false,
            path_count: 0,
            digest: FootprintDigest {
                areas: areas(&["api:billing"]),
                unzoned: true,
                contracts: rel_paths(&["schema/a.json"]),
            },
        }
    }

    async fn footprints_keep_their_paths_and_are_replaced_per_item_and_repository(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let many: Vec<String> = (0..3000).map(|n| format!("src/f{n}.rs")).collect();
        let many: BTreeSet<RelPath> = many.iter().map(|p| RelPath::parse(p).unwrap()).collect();
        let api = Footprint {
            distance: Some(BaseDistance {
                ahead: 3,
                behind: 7,
            }),
            ..footprint(FIRST, "api", "abcd", 20)
        };
        tx.save_footprint(A, &api, &many).await.unwrap();
        let web = Footprint {
            truncated: true,
            ..footprint(FIRST, "web", "beef", 21)
        };
        tx.save_footprint(A, &web, &rel_paths(&["a.ts"]))
            .await
            .unwrap();
        tx.save_footprint(
            A,
            &footprint(SECOND, "api", "abcd", 22),
            &rel_paths(&["x.rs"]),
        )
        .await
        .unwrap();
        tx.save_footprint(
            B,
            &footprint(GADGET, "api", "abcd", 23),
            &rel_paths(&["y.rs"]),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let listed = tx.footprints(A).await.unwrap();
        let keys: Vec<(ItemId, &str, usize)> = listed
            .iter()
            .map(|f| (f.item, f.repo.as_str(), f.path_count))
            .collect();
        assert_eq!(
            keys,
            [(FIRST, "api", 3000), (FIRST, "web", 1), (SECOND, "api", 1)],
            "ordered by item and repository, each counting its paths"
        );
        assert_eq!(
            listed[0],
            Footprint {
                path_count: 3000,
                ..api.clone()
            }
        );
        assert!(listed[1].truncated);
        let api_repo = RepoId::parse("api").unwrap();
        let (read, paths) = tx.footprint(A, FIRST, &api_repo).await.unwrap().unwrap();
        assert_eq!(read.base.at, at(20), "its time to the nanosecond");
        assert_eq!(read.base.branch.as_str(), "main");
        assert_eq!(paths, many);
        assert_eq!(tx.footprint(B, FIRST, &api_repo).await.unwrap(), None);

        let replaced = footprint(FIRST, "api", "cafe", 30);
        tx.save_footprint(A, &replaced, &rel_paths(&["src/new.rs"]))
            .await
            .unwrap();
        let digest = FootprintDigest {
            areas: areas(&["api:search"]),
            unzoned: false,
            contracts: BTreeSet::new(),
        };
        tx.set_footprint_digest(A, FIRST, &api_repo, &digest)
            .await
            .unwrap();
        tx.set_footprint_digest(A, THIRD, &api_repo, &digest)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let (read, paths) = tx.footprint(A, FIRST, &api_repo).await.unwrap().unwrap();
        assert_eq!(paths, rel_paths(&["src/new.rs"]), "the old paths are gone");
        assert_eq!(read.base.sha.as_str(), "cafe");
        assert_eq!(read.digest, digest);
        assert_eq!(read.path_count, 1);
        assert!(
            tx.footprint(A, THIRD, &api_repo).await.unwrap().is_none(),
            "a digest for no footprint makes none"
        );
        let web_repo = RepoId::parse("web").unwrap();
        tx.delete_footprint(A, FIRST, &web_repo).await.unwrap();
        tx.delete_footprint(A, THIRD, &web_repo).await.unwrap();
        let left: Vec<(ItemId, String)> = tx
            .footprints(A)
            .await
            .unwrap()
            .iter()
            .map(|f| (f.item, f.repo.to_string()))
            .collect();
        assert_eq!(
            left,
            [(FIRST, "api".to_owned()), (SECOND, "api".to_owned())],
            "one repository's footprint goes, the item's others stay"
        );
        assert!(
            tx.footprint_entries(A, &web_repo, &rel_paths(&["a.ts"]))
                .await
                .unwrap()
                .is_empty(),
            "with its paths"
        );
        tx.delete_footprints(A, FIRST).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let left: Vec<ItemId> = tx
            .footprints(A)
            .await
            .unwrap()
            .iter()
            .map(|f| f.item)
            .collect();
        assert_eq!(left, [SECOND]);
        assert!(
            tx.footprint_entries(A, &api_repo, &rel_paths(&["src/new.rs"]))
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(tx.footprints(B).await.unwrap().len(), 1);
    }

    async fn footprint_paths_are_found_by_path_within_their_repository_and_project(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.save_footprint(
            A,
            &footprint(FIRST, "api", "abcd", 1),
            &rel_paths(&["a.rs", "b.rs"]),
        )
        .await
        .unwrap();
        tx.save_footprint(
            A,
            &footprint(SECOND, "api", "abcd", 1),
            &rel_paths(&["b.rs", "c.rs"]),
        )
        .await
        .unwrap();
        tx.save_footprint(
            A,
            &footprint(THIRD, "web", "abcd", 1),
            &rel_paths(&["b.rs"]),
        )
        .await
        .unwrap();
        tx.save_footprint(
            B,
            &footprint(GADGET, "api", "abcd", 1),
            &rel_paths(&["b.rs"]),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let api = RepoId::parse("api").unwrap();
        let found = tx
            .footprint_entries(A, &api, &rel_paths(&["b.rs", "c.rs", "z.rs"]))
            .await
            .unwrap();
        let named: Vec<(ItemId, String)> = found
            .iter()
            .map(|entry| (entry.item, entry.path.to_string()))
            .collect();
        assert_eq!(
            named,
            [
                (FIRST, "api:b.rs".to_owned()),
                (SECOND, "api:b.rs".to_owned()),
                (SECOND, "api:c.rs".to_owned()),
            ],
            "ordered by item and path; another repository's and project's are left out"
        );
        assert!(
            tx.footprint_entries(A, &api, &BTreeSet::new())
                .await
                .unwrap()
                .is_empty()
        );
    }

    fn overlap(kind: OverlapKind, items: &[ItemId], pr: Option<&str>, paths: &[&str]) -> Overlap {
        Overlap::new(
            kind,
            items.iter().copied().collect(),
            pr.map(|text| MergeMark {
                pr: PrRef::parse(text).unwrap(),
                at: at(70),
            }),
            paths
                .iter()
                .map(|text| RepoPath::parse(text).unwrap())
                .collect(),
        )
        .unwrap()
    }

    async fn overlaps_are_one_per_key_and_go_with_any_item_they_name(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let shared = overlap(OverlapKind::SameFile, &[FIRST, SECOND], None, &["api:a.rs"]);
        let contract = overlap(
            OverlapKind::Contract,
            &[SECOND, THIRD],
            None,
            &["api:schema/a.json"],
        );
        let moved = overlap(
            OverlapKind::MainMoved,
            &[THIRD],
            Some("acme/api#12"),
            &["api:b.rs", "api:c.rs"],
        );
        for made in [&moved, &contract, &shared] {
            tx.save_overlap(A, made).await.unwrap();
        }
        let elsewhere = overlap(
            OverlapKind::MainMoved,
            &[GADGET],
            Some("acme/api#12"),
            &["api:x"],
        );
        tx.save_overlap(B, &elsewhere).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.overlaps(A).await.unwrap(),
            vec![shared.clone(), contract.clone(), moved.clone()],
            "ordered by key: kind, then items, then pull request"
        );
        let wider = overlap(
            OverlapKind::SameFile,
            &[FIRST, SECOND],
            None,
            &["api:a.rs", "api:d.rs"],
        );
        tx.save_overlap(A, &wider).await.unwrap();
        assert_eq!(
            tx.overlaps(A).await.unwrap(),
            vec![wider.clone(), contract.clone(), moved.clone()],
            "one per key"
        );
        tx.delete_overlap(A, &moved.key()).await.unwrap();
        tx.delete_overlap(A, &moved.key()).await.unwrap();
        tx.delete_overlaps_of(A, SECOND).await.unwrap();
        tx.save_overlap(A, &moved).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.overlaps(A).await.unwrap(), vec![moved]);
        tx.delete_overlaps_of(A, THIRD).await.unwrap();
        assert!(tx.overlaps(A).await.unwrap().is_empty());
        assert_eq!(tx.overlaps(B).await.unwrap(), vec![elsewhere]);
    }

    async fn an_overlap_keeps_its_order_and_a_new_order_replaces_it(store: Arc<dyn Store>) {
        use yw_domain::radar::{OrderRule, OverlapOrder};

        seed(&store).await;
        let shared = overlap(OverlapKind::SameFile, &[FIRST, SECOND], None, &["api:a.rs"]);
        let first = OverlapOrder::First {
            item: SECOND,
            because: OrderRule::Priority,
        };
        let ordered = shared.clone().with_order(Some(first)).unwrap();
        let tied = overlap(
            OverlapKind::Contract,
            &[SECOND, THIRD],
            None,
            &["api:s.json"],
        )
        .with_order(Some(OverlapOrder::Tied))
        .unwrap();
        let moved = overlap(
            OverlapKind::MainMoved,
            &[THIRD],
            Some("acme/api#12"),
            &["api:b.rs"],
        );
        let mut tx = store.begin().await.unwrap();
        for made in [&ordered, &tied, &moved] {
            tx.save_overlap(A, made).await.unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let read = tx.overlaps(A).await.unwrap();
        assert_eq!(read, [ordered.clone(), tied.clone(), moved.clone()]);
        assert_eq!(read[0].order(), Some(&first));
        assert_eq!(read[1].order(), Some(&OverlapOrder::Tied));
        assert_eq!(read[2].order(), None, "a moved base has no order");

        let older = OverlapOrder::First {
            item: FIRST,
            because: OrderRule::Older,
        };
        let changed = shared.clone().with_order(Some(older)).unwrap();
        tx.save_overlap(A, &changed).await.unwrap();
        let untied = tied.clone().with_order(None).unwrap();
        tx.save_overlap(A, &untied).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.overlaps(A).await.unwrap(),
            [changed, untied, moved],
            "saving an overlap replaces its order, and an overlap saved without one has none"
        );
    }

    async fn items_are_read_together_by_id_within_their_project(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let asked: BTreeSet<ItemId> = [THIRD, FIRST, GADGET, ItemId(999)].into();
        let ids: Vec<ItemId> = tx
            .items_of(A, &asked)
            .await
            .unwrap()
            .iter()
            .map(|item| item.id)
            .collect();
        assert_eq!(
            ids,
            [FIRST, THIRD],
            "ordered by id; another project's item and a missing one are left out"
        );
        assert!(tx.items_of(A, &BTreeSet::new()).await.unwrap().is_empty());
        let read = tx.items_of(B, &[GADGET].into()).await.unwrap();
        assert_eq!(read, [item(GADGET, Some("gh:acme/widgets#1"), DAVE)]);
    }

    async fn a_footprint_or_overlap_naming_a_missing_item_fails_the_commit(store: Arc<dyn Store>) {
        seed(&store).await;
        let missing = ItemId(999);
        let mut tx = store.begin().await.unwrap();
        tx.save_footprint(
            A,
            &footprint(missing, "api", "abcd", 1),
            &rel_paths(&["a.rs"]),
        )
        .await
        .unwrap();
        assert!(matches!(tx.commit().await, Err(StoreError::Backend(_))));
        let mut tx = store.begin().await.unwrap();
        tx.save_overlap(
            A,
            &overlap(
                OverlapKind::SameFile,
                &[FIRST, missing],
                None,
                &["api:a.rs"],
            ),
        )
        .await
        .unwrap();
        assert!(matches!(tx.commit().await, Err(StoreError::Backend(_))));
        let mut tx = store.begin().await.unwrap();
        assert!(tx.footprints(A).await.unwrap().is_empty());
        assert!(tx.overlaps(A).await.unwrap().is_empty());
    }

    async fn calls_are_kept_per_member_and_replaced(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        assert!(tx.last_calls(A).await.unwrap().is_empty());
        tx.record_call(A, BOB, at(10)).await.unwrap();
        tx.record_call(A, ALICE, at(20)).await.unwrap();
        tx.record_call(A, BOB, at(30)).await.unwrap();
        tx.record_call(B, DAVE, at(40)).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.last_calls(A).await.unwrap(),
            [(ALICE, at(20)), (BOB, at(30))]
        );
        assert_eq!(tx.last_calls(B).await.unwrap(), [(DAVE, at(40))]);
        assert_eq!(tx.last_call(A, BOB).await.unwrap(), Some(at(30)));
        assert_eq!(
            tx.last_call(B, BOB).await.unwrap(),
            None,
            "scoped to its project"
        );
        assert_eq!(tx.last_call(A, DAVE).await.unwrap(), None);
        tx.record_call(A, MemberId(999), at(50)).await.unwrap();
        assert!(
            tx.commit().await.is_err(),
            "a call of a member who does not exist commits nothing"
        );
    }

    async fn shared_paths_are_kept_once_and_removed_explicitly(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.save_claim(A, &claim(FIRST, ALICE, ALICE_LAPTOP, &[]))
            .await
            .unwrap();
        tx.save_claim(A, &claim(THIRD, BOB, BOB_LAPTOP, &[]))
            .await
            .unwrap();
        tx.save_claim(B, &claim(GADGET, DAVE, DAVE_LAPTOP, &[]))
            .await
            .unwrap();
        for entry in [
            shared(THIRD, "api:config/app.toml"),
            shared(FIRST, "web:config/app.toml"),
            shared(FIRST, "api:config/z.toml"),
            shared(FIRST, "api:config/app.toml"),
            shared(FIRST, "api:config/app.toml"),
        ] {
            tx.insert_shared_path(A, &entry).await.unwrap();
        }
        tx.insert_shared_path(B, &shared(GADGET, "api:config/app.toml"))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.shared_paths(A).await.unwrap(),
            vec![
                shared(FIRST, "api:config/app.toml"),
                shared(FIRST, "api:config/z.toml"),
                shared(FIRST, "web:config/app.toml"),
                shared(THIRD, "api:config/app.toml"),
            ]
        );
        tx.delete_claim(A, FIRST).await.unwrap();
        assert_eq!(tx.shared_paths(A).await.unwrap().len(), 4);
        tx.delete_shared_paths(B, FIRST).await.unwrap();
        assert_eq!(tx.shared_paths(A).await.unwrap().len(), 4);
        tx.delete_shared_paths(A, FIRST).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.shared_paths(A).await.unwrap(),
            vec![shared(THIRD, "api:config/app.toml")]
        );
        assert_eq!(tx.shared_paths(B).await.unwrap().len(), 1);
    }

    async fn grants_are_listed_by_id(store: Arc<dyn Store>) {
        seed(&store).await;
        let grant = |id: u64, item: ItemId, from: MemberId, to: MemberId| GrantRecord {
            id: GrantId(id),
            grant: Grant {
                item,
                area: QualifiedArea::parse("api:billing").unwrap(),
                from,
                to,
            },
            created_at: at(50),
            decided: GrantDecision::Holder,
        };
        let mut tx = store.begin().await.unwrap();
        tx.insert_grant(A, &grant(72, THIRD, ALICE, BOB))
            .await
            .unwrap();
        tx.insert_grant(A, &grant(71, FIRST, BOB, ALICE))
            .await
            .unwrap();
        tx.insert_grant(B, &grant(73, GADGET, DAVE, DAVE))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.grants(A).await.unwrap(),
            vec![grant(71, FIRST, BOB, ALICE), grant(72, THIRD, ALICE, BOB)]
        );
        assert_eq!(
            tx.grant(A, GrantId(72)).await.unwrap(),
            Some(grant(72, THIRD, ALICE, BOB))
        );
        assert_eq!(tx.grant(B, GrantId(72)).await.unwrap(), None);
        assert!(is_duplicate(
            tx.insert_grant(A, &grant(72, FIRST, BOB, ALICE)).await
        ));
        tx.delete_grant(B, GrantId(71)).await.unwrap();
        tx.delete_grant(A, GrantId(72)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let ids: Vec<GrantId> = tx.grants(A).await.unwrap().iter().map(|g| g.id).collect();
        assert_eq!(ids, [GrantId(71)]);
    }

    async fn a_grant_keeps_who_decided_it(store: Arc<dyn Store>) {
        seed(&store).await;
        let decisions = [
            GrantDecision::Holder,
            GrantDecision::Untouched,
            GrantDecision::InReview,
            GrantDecision::Idle,
            GrantDecision::Waited,
        ];
        let records: Vec<GrantRecord> = (71..)
            .zip(decisions)
            .map(|(id, decided)| GrantRecord {
                id: GrantId(id),
                grant: Grant {
                    item: SECOND,
                    area: QualifiedArea::parse("api:billing").unwrap(),
                    from: ALICE,
                    to: BOB,
                },
                created_at: at(50),
                decided,
            })
            .collect();
        let mut tx = store.begin().await.unwrap();
        for record in &records {
            tx.insert_grant(A, record).await.unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.grants(A).await.unwrap(), records);
        assert_eq!(
            tx.grant(A, GrantId(73)).await.unwrap().map(|g| g.decided),
            Some(GrantDecision::InReview)
        );
    }

    fn block(asker_item: ItemId, holder_item: ItemId, area: &str, revoked: i64) -> GrantBlock {
        GrantBlock {
            asker: BOB,
            asker_item,
            asker_claimed_at: at(10),
            holder: ALICE,
            holder_item,
            holder_claimed_at: at(5),
            area: QualifiedArea::parse(area).unwrap(),
            revoked_at: at(revoked),
        }
    }

    async fn a_revoke_that_sticks_is_kept_once_per_claims_members_and_area(store: Arc<dyn Store>) {
        seed(&store).await;
        let billing = block(SECOND, FIRST, "api:billing", 60);
        let search = block(SECOND, FIRST, "api:search", 61);
        let later_claim = GrantBlock {
            asker_claimed_at: at(20),
            ..billing.clone()
        };
        let other_item = block(THIRD, FIRST, "api:billing", 62);
        let mut tx = store.begin().await.unwrap();
        for recorded in [&other_item, &search, &later_claim, &billing] {
            tx.insert_grant_block(A, recorded).await.unwrap();
        }
        let again = GrantBlock {
            revoked_at: at(90),
            ..billing.clone()
        };
        tx.insert_grant_block(A, &again).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.grant_blocks(A).await.unwrap(),
            [billing.clone(), search, later_claim, other_item],
            "one per key, the first revoke kept; ordered by asker's item, its claim, then area"
        );
        assert!(tx.grant_blocks(B).await.unwrap().is_empty());
        drop(tx);

        let mut tx = store.begin().await.unwrap();
        let dangling = GrantBlock {
            asker: DAVE,
            ..billing
        };
        tx.insert_grant_block(A, &dangling).await.unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a block naming a member of another project"
        );
    }

    async fn threads_keep_their_recipients_and_messages_their_order(store: Arc<dyn Store>) {
        seed(&store).await;
        let to_bob = ThreadRecord {
            recipients: Recipients::members(BTreeSet::from([BOB, ALICE])).unwrap(),
            ..thread(ThreadId(81), ALICE, Some(FIRST), 60)
        };
        let to_all = thread(ThreadId(82), BOB, None, 61);
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &to_bob).await.unwrap();
        tx.insert_thread(A, &to_all).await.unwrap();
        for record in [
            message(93, ThreadId(81), ALICE, 70),
            message(92, ThreadId(81), BOB, 70),
            message(91, ThreadId(81), ALICE, 71),
            message(94, ThreadId(82), BOB, 65),
        ] {
            tx.insert_message(A, &record).await.unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.thread(A, ThreadId(81)).await.unwrap(), Some(to_bob));
        assert_eq!(tx.thread(A, ThreadId(82)).await.unwrap(), Some(to_all));
        assert_eq!(tx.thread(B, ThreadId(81)).await.unwrap(), None);
        let ids: Vec<MessageId> = tx
            .messages(A, ThreadId(81))
            .await
            .unwrap()
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, [MessageId(92), MessageId(93), MessageId(91)]);
        assert_eq!(
            tx.messages(A, ThreadId(82)).await.unwrap(),
            vec![message(94, ThreadId(82), BOB, 65)]
        );
        assert!(tx.messages(B, ThreadId(81)).await.unwrap().is_empty());
        assert_eq!(
            tx.message(A, MessageId(94)).await.unwrap(),
            Some(message(94, ThreadId(82), BOB, 65))
        );
        assert_eq!(tx.message(B, MessageId(94)).await.unwrap(), None);
        assert_eq!(tx.message(A, MessageId(95)).await.unwrap(), None);

        assert!(is_duplicate(
            tx.insert_thread(A, &thread(ThreadId(81), BOB, None, 62))
                .await
        ));
        assert!(is_duplicate(
            tx.insert_message(A, &message(91, ThreadId(82), BOB, 66))
                .await
        ));
    }

    async fn summaries_count_what_the_reader_has_not_read(store: Arc<dyn Store>) {
        seed(&store).await;
        let t = ThreadId(81);
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(t, ALICE, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &message(91, t, ALICE, 61))
            .await
            .unwrap();
        tx.insert_message(A, &message(92, t, BOB, 62))
            .await
            .unwrap();
        tx.insert_message(A, &message(93, t, ALICE, 63))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let counts = |summaries: Vec<yw_app::records::ThreadSummary>| {
            let s = &summaries[0];
            let last = s.last_message.map(|message| message.0);
            (s.messages, s.unread, last, s.last_message_at)
        };
        assert_eq!(
            counts(tx.thread_summaries(A, BOB, None).await.unwrap()),
            (3, 2, Some(93), Some(at(63)))
        );
        assert_eq!(
            counts(tx.thread_summaries(A, ALICE, None).await.unwrap()),
            (3, 1, Some(93), Some(at(63)))
        );
        assert!(tx.thread_summaries(B, BOB, None).await.unwrap().is_empty());

        assert_eq!(tx.mark_read(B, BOB, t, at(64)).await.unwrap(), 0);
        assert_eq!(tx.mark_read(A, BOB, t, at(64)).await.unwrap(), 2);
        assert_eq!(tx.mark_read(A, BOB, t, at(65)).await.unwrap(), 0);
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            counts(tx.thread_summaries(A, BOB, None).await.unwrap()),
            (3, 0, Some(93), Some(at(63)))
        );
        assert_eq!(
            counts(tx.thread_summaries(A, ALICE, None).await.unwrap()),
            (3, 1, Some(93), Some(at(63)))
        );
        tx.insert_message(A, &message(94, t, ALICE, 66))
            .await
            .unwrap();
        assert_eq!(
            counts(tx.thread_summaries(A, BOB, None).await.unwrap()),
            (4, 1, Some(94), Some(at(66)))
        );
        assert_eq!(tx.mark_read(A, BOB, t, at(67)).await.unwrap(), 1);
        tx.insert_message(A, &message(95, t, BOB, 68))
            .await
            .unwrap();
        assert_eq!(
            counts(tx.thread_summaries(A, BOB, None).await.unwrap()),
            (5, 0, Some(95), Some(at(68)))
        );
        assert_eq!(tx.mark_read(A, BOB, t, at(69)).await.unwrap(), 0);
        assert_eq!(tx.mark_read(A, ALICE, t, at(69)).await.unwrap(), 2);
    }

    async fn summaries_split_unread_into_what_members_and_yw_wrote(store: Arc<dyn Store>) {
        seed(&store).await;
        let of_yw = ThreadRecord {
            author: Author::System,
            ..thread(ThreadId(81), ALICE, None, 60)
        };
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &of_yw).await.unwrap();
        tx.insert_message(A, &system_message(91, ThreadId(81), 61))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(92, ThreadId(81), 62))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(82), ALICE, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(93, ThreadId(82), 63))
            .await
            .unwrap();
        tx.insert_message(A, &message(94, ThreadId(82), BOB, 64))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(83), BOB, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &message(95, ThreadId(83), BOB, 65))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(96, ThreadId(83), 66))
            .await
            .unwrap();
        tx.insert_message(A, &message(97, ThreadId(83), BOB, 67))
            .await
            .unwrap();
        tx.insert_message(A, &message(98, ThreadId(83), ALICE, 68))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        /// Per thread: unread from people and from yw, every message from people and from yw,
        /// the newest writer from people and the newest unread one.
        type Split = (u64, u64, u64, u64, Option<MemberId>, Option<MemberId>);
        let split = |summaries: Vec<yw_app::records::ThreadSummary>| {
            summaries
                .iter()
                .map(|s| {
                    assert_eq!(
                        s.unread,
                        s.unread_from_people + s.unread_from_dibs,
                        "thread {}",
                        s.thread.id
                    );
                    assert_eq!(s.messages, s.from_people + s.from_dibs);
                    let counts: Split = (
                        s.unread_from_people,
                        s.unread_from_dibs,
                        s.from_people,
                        s.from_dibs,
                        s.last_from,
                        s.last_unread_from,
                    );
                    (s.thread.id.get(), counts)
                })
                .collect::<Vec<_>>()
        };
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            split(tx.thread_summaries(A, ALICE, None).await.unwrap()),
            [
                (83, (2, 1, 3, 1, Some(ALICE), Some(BOB))),
                (82, (1, 0, 1, 1, Some(BOB), Some(BOB))),
                (81, (0, 2, 0, 2, None, None)),
            ],
            "what yw wrote in a thread started in alice's name is her own, unread in neither"
        );
        assert_eq!(
            split(tx.thread_summaries(A, BOB, None).await.unwrap()),
            [
                (83, (1, 0, 3, 1, Some(ALICE), Some(ALICE))),
                (82, (0, 1, 1, 1, Some(BOB), None)),
                (81, (0, 2, 0, 2, None, None)),
            ],
            "in bob's thread what yw wrote is his own; in alice's it is yw's"
        );
        assert_eq!(
            tx.mark_read(A, ALICE, ThreadId(83), at(70)).await.unwrap(),
            3
        );
        tx.insert_message(A, &system_message(99, ThreadId(83), 71))
            .await
            .unwrap();
        assert_eq!(
            split(tx.thread_summaries(A, ALICE, None).await.unwrap())[0],
            (83, (0, 1, 3, 2, Some(ALICE), None)),
            "once read, no member is the newest unread writer"
        );
    }

    async fn summaries_put_the_newest_activity_first_and_filter_by_item(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, Some(FIRST), 60))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(82), ALICE, Some(FIRST), 61))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(83), BOB, None, 75))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(84), BOB, Some(THIRD), 70))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(85), BOB, None, 70))
            .await
            .unwrap();
        tx.insert_message(A, &message(91, ThreadId(81), BOB, 80))
            .await
            .unwrap();
        tx.insert_message(A, &message(92, ThreadId(82), BOB, 62))
            .await
            .unwrap();
        tx.insert_thread(B, &thread(ThreadId(86), DAVE, Some(GADGET), 90))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let order = |summaries: Vec<yw_app::records::ThreadSummary>| {
            summaries
                .iter()
                .map(|s| s.thread.id.get())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            order(tx.thread_summaries(A, ALICE, None).await.unwrap()),
            [81, 83, 85, 84, 82]
        );
        assert_eq!(
            order(tx.thread_summaries(A, ALICE, Some(FIRST)).await.unwrap()),
            [81, 82]
        );
        assert_eq!(
            order(tx.thread_summaries(B, DAVE, Some(GADGET)).await.unwrap()),
            [86]
        );
        assert!(order(tx.thread_summaries(A, ALICE, Some(GADGET)).await.unwrap()).is_empty());
        assert!(order(tx.thread_summaries(B, DAVE, Some(FIRST)).await.unwrap()).is_empty());
        let quiet = tx
            .thread_summaries(A, ALICE, Some(THIRD))
            .await
            .unwrap()
            .remove(0);
        assert_eq!(
            (quiet.messages, quiet.unread, quiet.last_message_at),
            (0, 0, None)
        );
        assert_eq!(quiet.thread, thread(ThreadId(84), BOB, Some(THIRD), 70));
    }

    async fn events_only_increase_and_page_by_cursor(store: Arc<dyn Store>) {
        seed(&store).await;
        let changed = |by: MemberId| EventKind::SettingsChanged(SettingsChanged { by });
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.latest_event(A).await.unwrap(), None);
        assert!(tx.events_after(A, None, 10).await.unwrap().is_empty());
        let mut appended = Vec::new();
        for n in 0..5 {
            appended.push(tx.append_event(A, at(n), &changed(ALICE)).await.unwrap());
            tx.append_event(B, at(n), &changed(DAVE)).await.unwrap();
        }
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let later = tx.append_event(A, at(9), &changed(BOB)).await.unwrap();
        tx.commit().await.unwrap();
        appended.push(later);
        assert!(appended.windows(2).all(|pair| pair[0] < pair[1]));

        let mut tx = store.begin().await.unwrap();
        let ids = |events: Vec<Event>| events.iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(tx.events_after(A, None, 100).await.unwrap()), appended);
        assert_eq!(tx.latest_event(A).await.unwrap(), Some(later));
        let first_page = ids(tx.events_after(A, None, 2).await.unwrap());
        assert_eq!(first_page, appended[..2]);
        let second_page = ids(tx.events_after(A, Some(first_page[1]), 2).await.unwrap());
        assert_eq!(second_page, appended[2..4]);
        let last_page = ids(tx.events_after(A, Some(second_page[1]), 2).await.unwrap());
        assert_eq!(last_page, appended[4..]);
        assert!(tx.events_after(A, Some(later), 2).await.unwrap().is_empty());
        assert!(tx.events_after(A, None, 0).await.unwrap().is_empty());

        let theirs = tx.events_after(B, None, 100).await.unwrap();
        assert_eq!(theirs.len(), 5);
        assert!(theirs.iter().all(|e| e.project == B));
        assert!(theirs.iter().all(|e| !appended.contains(&e.id)));
        assert_eq!(
            tx.events_after(ProjectId(9), None, 100).await.unwrap(),
            Vec::new()
        );
    }

    async fn the_last_times_of_items_come_from_the_events_kept_for_good(store: Arc<dyn Store>) {
        seed(&store).await;
        let created = |item: ItemId| {
            EventKind::ItemCreated(ItemCreated {
                item,
                external_ref: None,
                title: Title::parse("Fix the invoice totals").unwrap(),
                by: ALICE,
                similar_unchecked: None,
                parent: None,
            })
        };
        let done = |item: ItemId| {
            EventKind::Completed(Completed {
                item,
                member: ALICE,
            })
        };
        let renewed = EventKind::Renewed(yw_domain::event::Renewed {
            item: SECOND,
            member: ALICE,
            session: ALICE_LAPTOP,
            host: HostName::parse("laptop").unwrap(),
            areas: BTreeSet::new(),
        });
        let mut tx = store.begin().await.unwrap();
        for (project, seconds, kind) in [
            (A, 10, created(FIRST)),
            (A, 20, done(FIRST)),
            (A, 30, created(FIRST)),
            (A, 11, created(SECOND)),
            (A, 40, renewed),
            (A, 12, done(GADGET)),
            (B, 50, done(FIRST)),
        ] {
            tx.append_event(project, at(seconds), &kind).await.unwrap();
        }
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let asked = BTreeSet::from([FIRST, SECOND, THIRD]);
        let times = |changed: i64, completed: Option<i64>| ItemTimes {
            changed_at: at(changed),
            completed_at: completed.map(at),
        };
        assert_eq!(
            tx.item_times(A, &asked).await.unwrap(),
            BTreeMap::from([(FIRST, times(30, Some(20))), (SECOND, times(11, None))])
        );
        let none = tx.item_times(A, &BTreeSet::new()).await.unwrap();
        assert_eq!(none, BTreeMap::new());
    }

    async fn completions_are_read_from_a_time_newest_first(store: Arc<dyn Store>) {
        seed(&store).await;
        let done =
            |item: ItemId, member: MemberId| EventKind::Completed(Completed { item, member });
        let mut tx = store.begin().await.unwrap();
        assert!(tx.completions_since(A, at(0), 10).await.unwrap().is_empty());
        tx.append_event(A, at(10), &done(FIRST, ALICE))
            .await
            .unwrap();
        tx.append_event(
            A,
            at(20),
            &EventKind::SettingsChanged(SettingsChanged { by: BOB }),
        )
        .await
        .unwrap();
        tx.append_event(A, at(30), &done(SECOND, BOB))
            .await
            .unwrap();
        tx.append_event(A, at(30), &done(THIRD, ALICE))
            .await
            .unwrap();
        tx.append_event(A, at(25), &done(GADGET, BOB))
            .await
            .unwrap();
        tx.append_event(B, at(40), &done(GADGET, DAVE))
            .await
            .unwrap();
        tx.append_event(
            A,
            at(26),
            &EventKind::ReviewEnded(yw_domain::event::ReviewEnded {
                item: FIRST,
                member: ALICE,
                by: None,
            }),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let record = |item: ItemId, member: MemberId, seconds: i64| CompletionRecord {
            item,
            member,
            at: at(seconds),
        };
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.completions_since(A, at(10), 10).await.unwrap(),
            vec![
                record(THIRD, ALICE, 30),
                record(SECOND, BOB, 30),
                record(GADGET, BOB, 25),
                record(FIRST, ALICE, 10),
            ]
        );
        assert_eq!(
            tx.completions_since(A, at(10) + Duration::nanoseconds(1), 10)
                .await
                .unwrap(),
            vec![
                record(THIRD, ALICE, 30),
                record(SECOND, BOB, 30),
                record(GADGET, BOB, 25),
            ]
        );
        assert_eq!(
            tx.completions_since(A, at(0), 2).await.unwrap(),
            vec![record(THIRD, ALICE, 30), record(SECOND, BOB, 30)]
        );
        assert!(
            tx.completions_since(A, at(31), 10)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            tx.completions_since(B, at(0), 10).await.unwrap(),
            vec![record(GADGET, DAVE, 40)]
        );
        assert!(tx.completions_since(A, at(0), 0).await.unwrap().is_empty());
        tx.append_event(
            A,
            at(35),
            &EventKind::CompletedByMerge(yw_domain::event::CompletedByMerge {
                item: FIRST,
                member: BOB,
            }),
        )
        .await
        .unwrap();
        assert_eq!(
            tx.completions_since(A, at(30), 10).await.unwrap(),
            vec![
                record(FIRST, BOB, 35),
                record(THIRD, ALICE, 30),
                record(SECOND, BOB, 30),
            ],
            "a merge's completion is one too"
        );
        tx.append_event(
            A,
            at(36),
            &EventKind::CompletedByClose(yw_domain::event::CompletedByClose {
                item: SECOND,
                member: ALICE,
            }),
        )
        .await
        .unwrap();
        assert_eq!(
            tx.completions_since(A, at(35), 10).await.unwrap(),
            vec![record(SECOND, ALICE, 36), record(FIRST, BOB, 35)],
            "a tracker's close is one too"
        );
    }

    async fn events_keep_every_field(store: Arc<dyn Store>) {
        seed(&store).await;
        let kinds = vec![
            EventKind::ItemCreated(ItemCreated {
                item: FIRST,
                external_ref: Some(ExternalRef::parse("gh:acme/widgets#1").unwrap()),
                title: Title::parse("Fix the invoice totals").unwrap(),
                by: ALICE,
                similar_unchecked: None,
                parent: Some(SECOND),
            }),
            EventKind::Claimed(Claimed {
                item: FIRST,
                member: ALICE,
                session: ALICE_LAPTOP,
                host: HostName::parse("laptop").unwrap(),
                areas: areas(&["api:billing", "web:checkout"]),
            }),
            EventKind::Reserved(Reserved {
                item: FIRST,
                member: ALICE,
                areas: areas(&["api:billing"]),
                paths: BTreeSet::from([RepoPath::parse("api:config/app.toml").unwrap()]),
            }),
            EventKind::GrantRevoked(GrantRevoked {
                grant: GrantId(71),
                item: FIRST,
                area: QualifiedArea::parse("api:billing").unwrap(),
                from: ALICE,
                to: BOB,
                cause: GrantEnd::GranteeLeft,
                by: None,
            }),
            EventKind::MessagePosted(MessagePosted {
                thread: ThreadId(81),
                message: MessageId(91),
                author: Some(BOB),
            }),
            EventKind::CompletedByClose(yw_domain::event::CompletedByClose {
                item: FIRST,
                member: ALICE,
            }),
            EventKind::ReleasedStale(yw_domain::event::ReleasedStale {
                item: FIRST,
                member: BOB,
                last_seen: at(-3) + time::Duration::nanoseconds(123_456_789),
            }),
            EventKind::AreasReturned(yw_domain::event::AreasReturned {
                item: FIRST,
                member: BOB,
                areas: areas(&["api:billing", "web:checkout"]),
            }),
            EventKind::AreasHandedOn(yw_domain::event::AreasHandedOn {
                item: FIRST,
                member: BOB,
                areas: areas(&["api:billing", "web:checkout"]),
                state: yw_domain::item::SourceStatus::parse("Ready for QA").unwrap(),
            }),
        ];
        let mut tx = store.begin().await.unwrap();
        let mut expected = Vec::new();
        for (n, kind) in kinds.into_iter().enumerate() {
            let when = at(i64::try_from(n).unwrap());
            let id = tx.append_event(A, when, &kind).await.unwrap();
            expected.push(Event {
                id,
                project: A,
                at: when,
                kind,
            });
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.events_after(A, None, 100).await.unwrap(), expected);
        let after: EventId = expected[0].id;
        assert_eq!(
            tx.events_after(A, Some(after), 1).await.unwrap(),
            expected[1..2]
        );
    }

    async fn settings_are_replaced_whole(store: Arc<dyn Store>) {
        seed(&store).await;
        let several: SettingsDocument = serde_json::from_str(
            r#"{
                "stale_after": "48h",
                "edit_policy": "advise",
                "repos": [
                    {"id": "api", "remote": "git@example.com:acme/api.git",
                     "areas": [{"name": "billing", "paths": ["src/billing/**"]}],
                     "hot": [{"paths": ["Cargo.lock"], "kind": "regenerate", "note": "regenerate it"}]},
                    {"id": "web", "remote": "https://example.com/acme/web",
                     "areas": [{"name": "checkout", "paths": ["app/checkout/**"]}]}
                ]
            }"#,
        )
        .unwrap();
        let single: SettingsDocument = serde_json::from_str(
            r#"{"areas": [{"name": "search", "paths": ["packages/search/**"]}]}"#,
        )
        .unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.settings(A).await.unwrap(), None);
        tx.put_settings(A, &several).await.unwrap();
        tx.put_settings(B, &single).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.settings(A).await.unwrap(), Some(several));
        tx.put_settings(A, &single).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.settings(A).await.unwrap(), Some(single.clone()));
        assert_eq!(tx.settings(B).await.unwrap(), Some(single));
    }

    async fn browser_sessions_are_found_by_hash_and_swept_when_ended(store: Arc<dyn Store>) {
        seed(&store).await;
        let browser = |hash: &str, member: MemberId, token: &str, ends: i64| UiSessionRecord {
            hash: TokenHash::new(hash.to_owned()),
            member,
            token: TokenHash::new(token.to_owned()),
            proved_at: at(1),
            expires_at: at(ends),
        };
        let mut tx = store.begin().await.unwrap();
        tx.insert_token(A, &token("hash:alice", "AAAAAAAA", ALICE, 1))
            .await
            .unwrap();
        tx.insert_token(B, &token("hash:dave", "DDDDDDDD", DAVE, 1))
            .await
            .unwrap();
        tx.insert_ui_session(A, &browser("ui:ended", ALICE, "hash:alice", 100))
            .await
            .unwrap();
        tx.insert_ui_session(A, &browser("ui:now", ALICE, "hash:alice", 200))
            .await
            .unwrap();
        tx.insert_ui_session(B, &browser("ui:dave", DAVE, "hash:dave", 150))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let hash = |text: &str| TokenHash::new(text.to_owned());
        assert_eq!(
            tx.ui_session(&hash("ui:dave")).await.unwrap(),
            Some(InProject {
                project: B,
                record: browser("ui:dave", DAVE, "hash:dave", 150),
            })
        );
        assert_eq!(tx.ui_session(&hash("ui:none")).await.unwrap(), None);
        assert!(is_duplicate(
            tx.insert_ui_session(A, &browser("ui:dave", ALICE, "hash:alice", 300))
                .await
        ));

        tx.extend_ui_session(B, &hash("ui:now"), at(900))
            .await
            .unwrap();
        tx.delete_ui_session(B, &hash("ui:ended")).await.unwrap();
        assert_eq!(
            tx.ui_session(&hash("ui:now"))
                .await
                .unwrap()
                .map(|s| s.record.expires_at),
            Some(at(200))
        );
        assert!(tx.ui_session(&hash("ui:ended")).await.unwrap().is_some());
        tx.extend_ui_session(B, &hash("ui:dave"), at(250))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.delete_expired_ui_sessions(at(200)).await.unwrap(), 1);
        assert!(tx.ui_session(&hash("ui:ended")).await.unwrap().is_none());
        assert!(tx.ui_session(&hash("ui:now")).await.unwrap().is_some());
        assert!(tx.ui_session(&hash("ui:dave")).await.unwrap().is_some());
        tx.delete_ui_session(A, &hash("ui:now")).await.unwrap();
        assert!(tx.ui_session(&hash("ui:now")).await.unwrap().is_none());
        assert_eq!(tx.delete_expired_ui_sessions(at(251)).await.unwrap(), 1);
        assert_eq!(tx.delete_expired_ui_sessions(at(999)).await.unwrap(), 0);
    }

    async fn messages_keep_their_importance_and_summaries_the_highest(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, None, 60))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(82), ALICE, None, 61))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(83), ALICE, None, 62))
            .await
            .unwrap();
        let high = MessageRecord {
            importance: Importance::High,
            ..message(92, ThreadId(81), BOB, 64)
        };
        for record in [
            message(91, ThreadId(81), ALICE, 63),
            high.clone(),
            asking(93, ThreadId(82), ALICE, 65),
            message(94, ThreadId(82), BOB, 66),
        ] {
            tx.insert_message(A, &record).await.unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.message(A, MessageId(92)).await.unwrap(), Some(high));
        assert_eq!(
            tx.messages(A, ThreadId(82)).await.unwrap()[0],
            asking(93, ThreadId(82), ALICE, 65)
        );
        let highest: Vec<(u64, Importance)> = tx
            .thread_summaries(A, ALICE, None)
            .await
            .unwrap()
            .iter()
            .map(|s| (s.thread.id.get(), s.importance))
            .collect();
        assert_eq!(
            highest,
            [
                (82, Importance::Urgent),
                (81, Importance::High),
                (83, Importance::Normal)
            ],
            "an empty thread is normal"
        );
    }

    async fn summaries_keep_the_highest_importance_of_what_the_reader_has_not_read(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let high = |id: u64, thread: u64, author: MemberId, created: i64| MessageRecord {
            importance: Importance::High,
            ..message(id, ThreadId(thread), author, created)
        };
        let mut tx = store.begin().await.unwrap();
        for thread_id in [81, 82, 83] {
            tx.insert_thread(A, &thread(ThreadId(thread_id), ALICE, None, 60))
                .await
                .unwrap();
        }
        tx.insert_message(A, &high(91, 81, ALICE, 61))
            .await
            .unwrap();
        tx.insert_message(A, &high(92, 82, ALICE, 62))
            .await
            .unwrap();
        tx.insert_message(A, &high(93, 83, BOB, 63)).await.unwrap();
        tx.insert_message(A, &message(94, ThreadId(83), ALICE, 64))
            .await
            .unwrap();
        assert_eq!(tx.mark_read(A, BOB, ThreadId(81), at(65)).await.unwrap(), 1);
        tx.insert_message(A, &message(95, ThreadId(81), ALICE, 66))
            .await
            .unwrap();
        tx.insert_message(A, &message(96, ThreadId(81), ALICE, 67))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let importances: Vec<(u64, u64, Importance, Importance)> = tx
            .thread_summaries(A, BOB, None)
            .await
            .unwrap()
            .iter()
            .map(|s| {
                (
                    s.thread.id.get(),
                    s.unread,
                    s.importance,
                    s.unread_importance,
                )
            })
            .collect();
        assert_eq!(
            importances,
            [
                (81, 2, Importance::High, Importance::Normal),
                (83, 1, Importance::High, Importance::Normal),
                (82, 1, Importance::High, Importance::High),
            ],
            "a raised message read, or written by the reader, is not a raised unread one"
        );
        assert_eq!(
            tx.thread_summaries(A, ALICE, None).await.unwrap()[0].unread_importance,
            Importance::Normal,
            "nothing is unread for alice in 81: an empty unread set is normal"
        );
    }

    async fn acks_are_one_per_member_and_message_and_scoped(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, None, 60))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(82), ALICE, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &asking(91, ThreadId(81), ALICE, 61))
            .await
            .unwrap();
        tx.insert_message(A, &asking(92, ThreadId(81), BOB, 62))
            .await
            .unwrap();
        tx.insert_message(A, &asking(93, ThreadId(82), ALICE, 63))
            .await
            .unwrap();
        tx.insert_ack(A, &ack(91, BOB, 70)).await.unwrap();
        tx.insert_ack(A, &ack(92, ALICE, 68)).await.unwrap();
        tx.insert_ack(A, &ack(93, BOB, 69)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.acks(A, MessageId(91)).await.unwrap(), [ack(91, BOB, 70)]);
        assert!(tx.acks(B, MessageId(91)).await.unwrap().is_empty());
        assert_eq!(
            tx.thread_acks(A, ThreadId(81)).await.unwrap(),
            [ack(92, ALICE, 68), ack(91, BOB, 70)],
            "oldest first, this thread's only"
        );
        assert!(tx.thread_acks(B, ThreadId(81)).await.unwrap().is_empty());
        assert!(is_duplicate(tx.insert_ack(A, &ack(91, BOB, 75)).await));
        assert_eq!(
            tx.acks(A, MessageId(91)).await.unwrap(),
            [ack(91, BOB, 70)],
            "the first acknowledgement stands"
        );
        drop(tx);

        let mut tx = store.begin().await.unwrap();
        tx.insert_ack(B, &ack(91, DAVE, 80)).await.unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "an acknowledgement of a message of another project"
        );
    }

    async fn ack_requests_leave_out_my_own_and_the_acknowledged(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, None, 60))
            .await
            .unwrap();
        for record in [
            asking(91, ThreadId(81), ALICE, 61),
            message(92, ThreadId(81), ALICE, 62),
            asking(93, ThreadId(81), ALICE, 63),
            asking(94, ThreadId(81), BOB, 64),
            asking(95, ThreadId(81), ALICE, 63),
        ] {
            tx.insert_message(A, &record).await.unwrap();
        }
        tx.insert_ack(A, &ack(93, BOB, 65)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let ids =
            |records: Vec<MessageRecord>| records.iter().map(|m| m.id.get()).collect::<Vec<_>>();
        assert_eq!(
            ids(tx.ack_requests(A, BOB).await.unwrap()),
            [95, 91],
            "newest first; not the plain one, not his own, not the one he acknowledged"
        );
        assert_eq!(ids(tx.ack_requests(A, ALICE).await.unwrap()), [94]);
        assert!(tx.ack_requests(B, BOB).await.unwrap().is_empty());
    }

    fn scope(names: &[&str], reason: &str) -> WideScope {
        WideScope::new(areas(names), WideReason::parse(reason).unwrap()).unwrap()
    }

    fn wide_ask(
        message: u64,
        item: ItemId,
        from: MemberId,
        to: MemberId,
        names: &[&str],
    ) -> WideAsk {
        WideAsk {
            message: MessageId(message),
            item,
            from,
            to,
            areas: areas(names),
            acked_by_dibs: None,
        }
    }

    async fn wide_claims_keep_their_scope_and_reason(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let wide = Claim {
            wide: Some(scope(
                &["api:billing", "web:checkout"],
                "Upgrade the HTTP client everywhere",
            )),
            ..claim(FIRST, ALICE, ALICE_LAPTOP, &["api:search"])
        };
        tx.save_claim(A, &wide).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.claim(A, FIRST).await.unwrap(), Some(wide.clone()));
        assert_eq!(tx.claims(A).await.unwrap(), std::slice::from_ref(&wide));
        let ordinary = Claim { wide: None, ..wide };
        tx.save_claim(A, &ordinary).await.unwrap();
        assert_eq!(
            tx.claim(A, FIRST).await.unwrap(),
            Some(ordinary),
            "a claim replaced without a scope loses it"
        );
    }

    async fn wide_asks_are_one_per_message_and_open_until_their_holder_acks(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, Some(FIRST), 60))
            .await
            .unwrap();
        for id in [91, 92, 93] {
            tx.insert_message(
                A,
                &asking(id, ThreadId(81), ALICE, 60 + i64::try_from(id).unwrap()),
            )
            .await
            .unwrap();
        }
        let to_bob = wide_ask(91, FIRST, ALICE, BOB, &["api:billing", "api:search"]);
        let again_to_bob = wide_ask(92, FIRST, ALICE, BOB, &["web:checkout"]);
        let answered = wide_ask(93, FIRST, ALICE, BOB, &["web:billing"]);
        for ask in [&to_bob, &again_to_bob, &answered] {
            tx.insert_wide_ask(A, ask).await.unwrap();
        }
        tx.insert_ack(A, &ack(93, BOB, 70)).await.unwrap();
        tx.insert_ack(A, &ack(92, ALICE, 70)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.wide_ask(A, MessageId(91)).await.unwrap(),
            Some(to_bob.clone())
        );
        assert_eq!(tx.wide_ask(B, MessageId(91)).await.unwrap(), None);
        assert_eq!(tx.wide_ask(A, MessageId(94)).await.unwrap(), None);
        assert_eq!(
            tx.open_wide_asks(A).await.unwrap(),
            [to_bob.clone(), again_to_bob],
            "in message order; only the holder's own acknowledgement answers one"
        );
        assert!(tx.open_wide_asks(B).await.unwrap().is_empty());
        assert!(is_duplicate(tx.insert_wide_ask(A, &to_bob).await));
        drop(tx);

        let mut tx = store.begin().await.unwrap();
        tx.insert_wide_ask(A, &wide_ask(99, FIRST, ALICE, BOB, &["api:billing"]))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "an announcement no message carries"
        );
    }

    fn asked_grant(
        message: u64,
        asker: MemberId,
        item: ItemId,
        area: &str,
        holder: MemberId,
    ) -> AskedGrant {
        AskedGrant {
            message: MessageId(message),
            ask: GrantAsk {
                asker,
                item,
                area: QualifiedArea::parse(area).unwrap(),
            },
            holder,
        }
    }

    fn unanswered(asked: &AskedGrant, left_to_holder: bool) -> AskedGrantRecord {
        AskedGrantRecord {
            asked: asked.clone(),
            left_to_holder,
        }
    }

    async fn asked_grants_are_one_per_message_and_wait_until_their_holder_writes_in_the_conversation(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        for id in [81, 82, 83] {
            tx.insert_thread(A, &thread(ThreadId(id), BOB, Some(FIRST), 60))
                .await
                .unwrap();
        }
        tx.insert_message(A, &message(91, ThreadId(81), BOB, 61))
            .await
            .unwrap();
        tx.insert_message(A, &message(92, ThreadId(82), BOB, 62))
            .await
            .unwrap();
        tx.insert_message(A, &message(93, ThreadId(83), ALICE, 63))
            .await
            .unwrap();
        tx.insert_message(A, &message(94, ThreadId(81), BOB, 64))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(95, ThreadId(81), 65))
            .await
            .unwrap();
        tx.insert_message(A, &message(96, ThreadId(82), ALICE, 66))
            .await
            .unwrap();
        let waiting = asked_grant(91, BOB, SECOND, "api:billing", ALICE);
        let answered = asked_grant(92, BOB, THIRD, "api:search", ALICE);
        let to_bob = asked_grant(93, ALICE, FIRST, "web:checkout", BOB);
        for asked in [&waiting, &answered, &to_bob] {
            tx.insert_asked_grant(A, asked).await.unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.unanswered_asked_grants(A, ALICE).await.unwrap(),
            [unanswered(&waiting, false)],
            "the asker's own and yw' messages answer nothing; the holder's answers"
        );
        assert_eq!(
            tx.unanswered_asked_grants(A, BOB).await.unwrap(),
            [unanswered(&to_bob, false)],
            "a message of its holder's in another conversation answers nothing"
        );
        assert!(
            tx.unanswered_asked_grants(B, ALICE)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(is_duplicate(tx.insert_asked_grant(A, &waiting).await));
        drop(tx);

        let mut tx = store.begin().await.unwrap();
        tx.insert_asked_grant(A, &asked_grant(99, BOB, SECOND, "api:billing", ALICE))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a request no message carries"
        );
    }

    fn delivery(
        member: MemberId,
        subject: &DeliverySubject,
        session: SessionId,
        seconds: i64,
    ) -> Delivery {
        Delivery {
            member,
            subject: subject.clone(),
            session,
            at: at(seconds),
        }
    }

    async fn a_delivery_is_one_per_member_and_subject_and_scoped(store: Arc<dyn Store>) {
        seed(&store).await;
        let message = DeliverySubject::Message(MessageId(91));
        let offer = DeliverySubject::Offer {
            slot: slot_name("deploy:prod"),
            until: at(300) + Duration::nanoseconds(7),
        };
        let mut tx = store.begin().await.unwrap();
        let first = delivery(BOB, &message, BOB_LAPTOP, 10);
        tx.insert_delivery(A, &first).await.unwrap();
        tx.insert_delivery(A, &delivery(ALICE, &message, ALICE_LAPTOP, 11))
            .await
            .unwrap();
        tx.insert_delivery(A, &delivery(BOB, &offer, BOB_LAPTOP, 12))
            .await
            .unwrap();
        assert!(
            is_duplicate(
                tx.insert_delivery(A, &delivery(BOB, &message, BOB_LAPTOP, 13))
                    .await
            ),
            "a member is delivered a subject once, whichever session claims it"
        );
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.delivery(A, BOB, &message).await.unwrap(),
            Some(first.clone())
        );
        assert_eq!(
            tx.delivery(A, BOB, &offer)
                .await
                .unwrap()
                .map(|d| d.subject),
            Some(offer.clone()),
            "the deadline survives to the nanosecond"
        );
        assert_eq!(tx.delivery(B, BOB, &message).await.unwrap(), None);
        let lapsed = DeliverySubject::Offer {
            slot: slot_name("deploy:prod"),
            until: at(900),
        };
        assert_eq!(tx.delivery(A, BOB, &lapsed).await.unwrap(), None);
        let found = tx
            .deliveries(A, BOB, &[lapsed, offer.clone(), message.clone()])
            .await
            .unwrap();
        let subjects: Vec<DeliverySubject> = found.into_iter().map(|d| d.subject).collect();
        assert_eq!(subjects, [offer, message], "in the order asked");
    }

    async fn a_delivery_naming_a_missing_session_fails_the_commit(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_delivery(
            A,
            &delivery(
                BOB,
                &DeliverySubject::Message(MessageId(91)),
                SessionId(999),
                10,
            ),
        )
        .await
        .unwrap();
        assert!(matches!(tx.commit().await, Err(StoreError::Backend(_))));
    }

    async fn raised_messages_are_counted_per_member_from_a_time(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, None, 60))
            .await
            .unwrap();
        for (id, author) in [(91, ALICE), (92, ALICE), (93, BOB), (94, ALICE)] {
            tx.insert_message(A, &message(id, ThreadId(81), author, 60))
                .await
                .unwrap();
        }
        for (id, member, seconds) in [
            (94, ALICE, 300),
            (91, ALICE, 100),
            (92, ALICE, 200),
            (93, BOB, 150),
        ] {
            tx.insert_raised(A, member, MessageId(id), at(seconds))
                .await
                .unwrap();
        }
        assert!(is_duplicate(
            tx.insert_raised(A, ALICE, MessageId(91), at(400)).await
        ));
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.raised_since(A, ALICE, at(150)).await.unwrap(),
            [at(200), at(300)],
            "oldest first, from the time given"
        );
        assert_eq!(tx.raised_since(A, BOB, at(0)).await.unwrap(), [at(150)]);
        assert!(tx.raised_since(B, ALICE, at(0)).await.unwrap().is_empty());
        drop(tx);
        let mut tx = store.begin().await.unwrap();
        tx.insert_raised(A, ALICE, MessageId(999), at(500))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a counted message that does not exist"
        );
    }

    /// alice holds billing on `FIRST`; bob asks her for it for `SECOND` (message 91, unanswered),
    /// for `THIRD` (92, which alice answered in its conversation) and for search for `SECOND`
    /// (93); alice asks bob for checkout (94).
    async fn four_requests(store: &Arc<dyn Store>) -> [AskedGrant; 4] {
        seed(store).await;
        let mut tx = store.begin().await.unwrap();
        for id in [81, 82, 83, 84] {
            tx.insert_thread(A, &thread(ThreadId(id), BOB, Some(FIRST), 60))
                .await
                .unwrap();
        }
        for (id, thread_id, author, minutes) in [
            (91, 81, BOB, 61),
            (92, 82, BOB, 62),
            (93, 83, BOB, 63),
            (94, 84, ALICE, 64),
            (95, 82, ALICE, 65),
        ] {
            tx.insert_message(A, &message(id, ThreadId(thread_id), author, minutes))
                .await
                .unwrap();
        }
        let requests = [
            asked_grant(91, BOB, SECOND, "api:billing", ALICE),
            asked_grant(92, BOB, THIRD, "api:billing", ALICE),
            asked_grant(93, BOB, SECOND, "api:search", ALICE),
            asked_grant(94, ALICE, FIRST, "api:billing", BOB),
        ];
        for asked in &requests {
            tx.insert_asked_grant(A, asked).await.unwrap();
        }
        tx.commit().await.unwrap();
        requests
    }

    async fn unsettled_asked_grants_come_with_when_they_were_asked_until_they_are_settled(
        store: Arc<dyn Store>,
    ) {
        let [billing, answered, search, to_bob] = four_requests(&store).await;
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.unsettled_asked_grants(A).await.unwrap(),
            [
                (unanswered(&billing, false), at(61)),
                (unanswered(&answered, false), at(62)),
                (unanswered(&search, false), at(63)),
                (unanswered(&to_bob, false), at(64)),
            ],
            "answered or not, each with the time of the message that asked"
        );
        assert!(tx.unsettled_asked_grants(B).await.unwrap().is_empty());
        tx.settle_asked_grant(A, billing.message, at(70))
            .await
            .unwrap();
        tx.settle_asked_grant(A, billing.message, at(80))
            .await
            .unwrap();
        tx.settle_asked_grant(A, MessageId(99), at(70))
            .await
            .unwrap();
        tx.settle_asked_grant(B, search.message, at(70))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.unsettled_asked_grants(A).await.unwrap(),
            [
                (unanswered(&answered, false), at(62)),
                (unanswered(&search, false), at(63)),
                (unanswered(&to_bob, false), at(64))
            ],
            "only the settled request goes; another project settles nothing here"
        );
        assert_eq!(
            tx.unanswered_asked_grants(A, ALICE).await.unwrap(),
            [unanswered(&search, false)],
            "a settled request no longer waits for its holder, even unanswered"
        );
        assert_eq!(
            tx.unanswered_asked_grants(A, BOB).await.unwrap(),
            [unanswered(&to_bob, false)]
        );
    }

    async fn settling_between_an_asker_and_a_holder_in_an_area_settles_every_item_and_nothing_else(
        store: Arc<dyn Store>,
    ) {
        let [billing, answered, search, to_bob] = four_requests(&store).await;
        let mut tx = store.begin().await.unwrap();
        let area = QualifiedArea::parse("api:billing").unwrap();
        tx.settle_asked_grants_between(A, BOB, ALICE, &area, at(70))
            .await
            .unwrap();
        tx.settle_asked_grants_between(
            B,
            BOB,
            ALICE,
            &QualifiedArea::parse("api:search").unwrap(),
            at(70),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let left: Vec<AskedGrant> = tx
            .unsettled_asked_grants(A)
            .await
            .unwrap()
            .into_iter()
            .map(|(record, _)| record.asked)
            .collect();
        assert_eq!(
            left,
            [search, to_bob],
            "both of bob's requests for billing of alice go, for either item; another area and \
             the other way round stay"
        );
        assert!(!left.contains(&billing) && !left.contains(&answered));
    }

    async fn settling_for_an_item_settles_that_items_requests_and_nothing_else(
        store: Arc<dyn Store>,
    ) {
        let [billing, answered, search, to_bob] = four_requests(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.settle_asked_grants_for_item(A, &billing.ask, ALICE, at(70))
            .await
            .unwrap();
        tx.settle_asked_grants_for_item(A, &billing.ask, ALICE, at(80))
            .await
            .unwrap();
        tx.settle_asked_grants_for_item(B, &search.ask, ALICE, at(70))
            .await
            .unwrap();
        tx.settle_asked_grants_for_item(A, &answered.ask, BOB, at(70))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let left: Vec<AskedGrant> = tx
            .unsettled_asked_grants(A)
            .await
            .unwrap()
            .into_iter()
            .map(|(record, _)| record.asked)
            .collect();
        assert_eq!(
            left,
            [answered, search, to_bob],
            "only bob's request to alice for billing for that item goes; his request for billing \
             for another item, another area, another project, another holder and the other way \
             round stay"
        );
        assert!(!left.contains(&billing));
    }

    async fn a_request_left_to_its_holder_is_marked_for_yw_and_still_listed_for_the_holder(
        store: Arc<dyn Store>,
    ) {
        let [billing, answered, search, to_bob] = four_requests(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.leave_asked_grant_to_holder(A, billing.message)
            .await
            .unwrap();
        tx.leave_asked_grant_to_holder(A, billing.message)
            .await
            .unwrap();
        tx.leave_asked_grant_to_holder(A, answered.message)
            .await
            .unwrap();
        tx.leave_asked_grant_to_holder(A, MessageId(99))
            .await
            .unwrap();
        tx.leave_asked_grant_to_holder(B, search.message)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.unsettled_asked_grants(A).await.unwrap(),
            [
                (unanswered(&billing, true), at(61)),
                (unanswered(&answered, true), at(62)),
                (unanswered(&search, false), at(63)),
                (unanswered(&to_bob, false), at(64)),
            ],
            "a request left to its holder is still listed, marked, so that yw settles it once it \
             closes and decides nothing else of it; another project leaves nothing here"
        );
        assert_eq!(
            tx.unanswered_asked_grants(A, ALICE).await.unwrap(),
            [unanswered(&billing, true), unanswered(&search, false)],
            "the holder still decides it, so it is listed for them, saying it is left to them"
        );
        tx.settle_asked_grant(A, billing.message, at(70))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.unanswered_asked_grants(A, ALICE).await.unwrap(),
            [unanswered(&search, false)],
            "a request left to its holder is settled as any other"
        );
        assert_eq!(
            tx.unanswered_asked_grants(A, BOB).await.unwrap(),
            [unanswered(&to_bob, false)]
        );
    }

    /// Four announcements of alice's wide claim to bob, in one conversation, sent at minutes 61 to
    /// 64.
    async fn four_announcements(store: &Arc<dyn Store>) -> [WideAsk; 4] {
        seed(store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, Some(FIRST), 60))
            .await
            .unwrap();
        for (id, minutes) in [(91, 61), (92, 62), (93, 63), (94, 64)] {
            tx.insert_message(A, &asking(id, ThreadId(81), ALICE, minutes))
                .await
                .unwrap();
        }
        let asks = [
            wide_ask(91, FIRST, ALICE, BOB, &["api:billing"]),
            wide_ask(92, FIRST, ALICE, BOB, &["api:search"]),
            wide_ask(93, FIRST, ALICE, BOB, &["web:checkout"]),
            wide_ask(94, FIRST, ALICE, BOB, &["web:search"]),
        ];
        for ask in &asks {
            tx.insert_wide_ask(A, ask).await.unwrap();
        }
        tx.commit().await.unwrap();
        asks
    }

    fn marked(ask: &WideAsk, left_to_holder: bool) -> WideAskRecord {
        WideAskRecord {
            ask: ask.clone(),
            left_to_holder,
        }
    }

    async fn a_wide_ask_left_to_its_holder_is_marked_a_settled_one_is_not_judged_and_both_stay_open(
        store: Arc<dyn Store>,
    ) {
        let [left, settled, judged, acked] = four_announcements(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.leave_wide_ask_to_holder(A, left.message).await.unwrap();
        tx.leave_wide_ask_to_holder(A, left.message).await.unwrap();
        tx.settle_wide_ask(A, settled.message, at(70))
            .await
            .unwrap();
        tx.settle_wide_ask(A, settled.message, at(80))
            .await
            .unwrap();
        tx.insert_ack(A, &ack(94, BOB, 71)).await.unwrap();
        tx.leave_wide_ask_to_holder(A, MessageId(99)).await.unwrap();
        tx.settle_wide_ask(A, MessageId(99), at(70)).await.unwrap();
        tx.leave_wide_ask_to_holder(B, judged.message)
            .await
            .unwrap();
        tx.settle_wide_ask(B, judged.message, at(70)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.open_wide_asks_with_time(A).await.unwrap(),
            [
                (marked(&left, true), at(61)),
                (marked(&judged, false), at(63))
            ],
            "one left to its holder is listed, marked, so that yw settles it once it closes and \
             judges nothing else of it; one settled is not; another project changes nothing here"
        );
        assert_eq!(
            tx.open_wide_asks(A).await.unwrap(),
            [left.clone(), settled.clone(), judged.clone()],
            "both stay open for the holder to acknowledge; the one the holder acknowledged does not"
        );
        assert_eq!(
            tx.wide_ask(A, settled.message).await.unwrap(),
            Some(settled.clone()),
            "a settled announcement is not acknowledged by yw"
        );
        assert_eq!(
            tx.wide_ask(A, acked.message).await.unwrap(),
            Some(acked.clone())
        );
        tx.insert_ack(A, &ack(91, BOB, 72)).await.unwrap();
        tx.insert_ack(A, &ack(92, BOB, 72)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.open_wide_asks(A).await.unwrap(),
            std::slice::from_ref(&judged),
            "the holder answers them by acknowledging"
        );
    }

    async fn a_wide_ask_is_settled_or_acknowledged_by_yw_whichever_comes_first(
        store: Arc<dyn Store>,
    ) {
        let [settled, acked, _, _] = four_announcements(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.settle_wide_ask(A, settled.message, at(70))
            .await
            .unwrap();
        tx.mark_wide_ask_acked_by_dibs(A, settled.message, at(71), GrantDecision::Waited)
            .await
            .unwrap();
        tx.mark_wide_ask_acked_by_dibs(A, acked.message, at(70), GrantDecision::Idle)
            .await
            .unwrap();
        tx.settle_wide_ask(A, acked.message, at(71)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let acked = WideAsk {
            acked_by_dibs: Some(GrantDecision::Idle),
            ..acked
        };
        assert_eq!(
            tx.wide_ask(A, acked.message).await.unwrap(),
            Some(acked),
            "one yw acknowledged stays acknowledged"
        );
        assert_eq!(
            tx.wide_ask(A, settled.message).await.unwrap(),
            Some(settled.clone()),
            "a settled announcement is not acknowledged by yw"
        );
        assert!(
            tx.open_wide_asks(A)
                .await
                .unwrap()
                .iter()
                .any(|open| open.message == settled.message),
            "the settled one is still open for its holder"
        );
    }

    async fn waiting_wide_asks_leave_out_the_settled_and_the_acknowledged(store: Arc<dyn Store>) {
        let [left, settled, open, holder_acked] = four_announcements(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.leave_wide_ask_to_holder(A, left.message).await.unwrap();
        tx.settle_wide_ask(A, settled.message, at(70))
            .await
            .unwrap();
        tx.insert_ack(A, &ack(94, BOB, 71)).await.unwrap();
        tx.settle_wide_ask(B, open.message, at(70)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.waiting_wide_asks(A).await.unwrap(),
            [left.clone(), open.clone()],
            "one left to its holder still waits for them; a settled one and one its holder \
             acknowledged do not; another project settles nothing here"
        );
        assert!(tx.waiting_wide_asks(B).await.unwrap().is_empty());
        assert_ne!(
            tx.open_wide_asks(A).await.unwrap(),
            tx.waiting_wide_asks(A).await.unwrap(),
            "the settled one is still open for its holder"
        );
        tx.mark_wide_ask_acked_by_dibs(A, open.message, at(72), GrantDecision::Idle)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.waiting_wide_asks(A).await.unwrap(),
            std::slice::from_ref(&left),
            "one yw acknowledged no longer waits"
        );
        assert!(
            !tx.waiting_wide_asks(A)
                .await
                .unwrap()
                .contains(&holder_acked)
        );
    }

    async fn a_wide_ask_yw_acknowledged_is_answered_and_keeps_why(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, Some(FIRST), 60))
            .await
            .unwrap();
        for (id, minutes) in [(91, 61), (92, 62), (93, 63)] {
            tx.insert_message(A, &asking(id, ThreadId(81), ALICE, minutes))
                .await
                .unwrap();
        }
        let acked = wide_ask(91, FIRST, ALICE, BOB, &["api:billing"]);
        let open = wide_ask(92, FIRST, ALICE, BOB, &["api:search"]);
        let both = wide_ask(93, FIRST, ALICE, BOB, &["web:checkout"]);
        for ask in [&acked, &open, &both] {
            tx.insert_wide_ask(A, ask).await.unwrap();
        }
        assert_eq!(
            tx.open_wide_asks_with_time(A).await.unwrap(),
            [
                (marked(&acked, false), at(61)),
                (marked(&open, false), at(62)),
                (marked(&both, false), at(63))
            ],
            "each with when its message was sent"
        );
        tx.mark_wide_ask_acked_by_dibs(A, acked.message, at(70), GrantDecision::Untouched)
            .await
            .unwrap();
        tx.mark_wide_ask_acked_by_dibs(A, acked.message, at(80), GrantDecision::Waited)
            .await
            .unwrap();
        tx.mark_wide_ask_acked_by_dibs(A, both.message, at(70), GrantDecision::InReview)
            .await
            .unwrap();
        tx.insert_ack(A, &ack(93, BOB, 71)).await.unwrap();
        tx.mark_wide_ask_acked_by_dibs(A, MessageId(99), at(70), GrantDecision::Idle)
            .await
            .unwrap();
        tx.mark_wide_ask_acked_by_dibs(B, open.message, at(70), GrantDecision::Idle)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let acked = WideAsk {
            acked_by_dibs: Some(GrantDecision::Untouched),
            ..acked
        };
        let both = WideAsk {
            acked_by_dibs: Some(GrantDecision::InReview),
            ..both
        };
        assert_eq!(
            tx.wide_ask(A, acked.message).await.unwrap(),
            Some(acked.clone()),
            "the first acknowledgement by yw is kept"
        );
        assert_eq!(
            tx.wide_ask(A, open.message).await.unwrap(),
            Some(open.clone())
        );
        assert_eq!(
            tx.open_wide_asks(A).await.unwrap(),
            std::slice::from_ref(&open),
            "an announcement yw acknowledged is answered"
        );
        assert_eq!(
            tx.open_wide_asks_with_time(A).await.unwrap(),
            [(marked(&open, false), at(62))]
        );
        assert_eq!(
            tx.wide_ask(A, both.message).await.unwrap(),
            Some(both),
            "whether or not its holder acknowledged it too"
        );
        assert!(matches!(
            tx.mark_wide_ask_acked_by_dibs(A, open.message, at(90), GrantDecision::Holder)
                .await,
            Err(StoreError::Backend(_))
        ));
        let preacked = WideAsk {
            acked_by_dibs: Some(GrantDecision::Idle),
            ..wide_ask(94, FIRST, ALICE, BOB, &["web:search"])
        };
        assert!(matches!(
            tx.insert_wide_ask(A, &preacked).await,
            Err(StoreError::Backend(_))
        ));
    }

    async fn read_times_are_kept_per_member(store: Arc<dyn Store>) {
        seed(&store).await;
        let t = ThreadId(81);
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(t, ALICE, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &message(91, t, ALICE, 61))
            .await
            .unwrap();
        tx.insert_message(A, &message(92, t, BOB, 62))
            .await
            .unwrap();
        tx.mark_read(A, BOB, t, at(70)).await.unwrap();
        tx.mark_read(A, BOB, t, at(75)).await.unwrap();
        tx.mark_read(A, ALICE, t, at(72)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.reads_of(A, MessageId(91)).await.unwrap(),
            [ReadMark {
                member: BOB,
                at: at(70)
            }],
            "the first read stands, and the author never reads their own"
        );
        assert_eq!(
            tx.reads_of(A, MessageId(92)).await.unwrap(),
            [ReadMark {
                member: ALICE,
                at: at(72)
            }]
        );
        assert!(tx.reads_of(B, MessageId(91)).await.unwrap().is_empty());
    }

    async fn a_reference_to_a_missing_record_fails_the_commit_and_writes_nothing(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_token(B, &token("hash:dave", "DDDDDDDD", DAVE, 1))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let fresh = project(ProjectId(3), "fresh");
        let refused = |what: &'static str| {
            move |result: Result<(), StoreError>| {
                assert!(matches!(result, Err(StoreError::Backend(_))), "{what}");
            }
        };

        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&fresh).await.unwrap();
        tx.save_claim(A, &claim(ItemId(99), ALICE, ALICE_LAPTOP, &[]))
            .await
            .unwrap();
        refused("a claim on a missing item")(tx.commit().await);

        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&fresh).await.unwrap();
        tx.save_claim(A, &claim(GADGET, ALICE, ALICE_LAPTOP, &[]))
            .await
            .unwrap();
        refused("a claim on another project's item")(tx.commit().await);

        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&fresh).await.unwrap();
        tx.insert_message(A, &message(91, ThreadId(99), ALICE, 60))
            .await
            .unwrap();
        refused("a message in a missing thread")(tx.commit().await);

        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&fresh).await.unwrap();
        tx.insert_member(ProjectId(9), &member(MemberId(19), "erin"))
            .await
            .unwrap();
        refused("a member of a missing project")(tx.commit().await);

        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&fresh).await.unwrap();
        let grant = GrantRecord {
            id: GrantId(71),
            grant: Grant {
                item: FIRST,
                area: QualifiedArea::parse("api:billing").unwrap(),
                from: ALICE,
                to: DAVE,
            },
            created_at: at(50),
            decided: GrantDecision::Holder,
        };
        tx.insert_grant(A, &grant).await.unwrap();
        refused("a grant to a member of another project")(tx.commit().await);

        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&fresh).await.unwrap();
        let browser = UiSessionRecord {
            hash: TokenHash::new("ui:borrowed".to_owned()),
            member: ALICE,
            token: TokenHash::new("hash:dave".to_owned()),
            proved_at: at(1),
            expires_at: at(100),
        };
        tx.insert_ui_session(A, &browser).await.unwrap();
        refused("a browser session opened by another project's token")(tx.commit().await);

        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&fresh).await.unwrap();
        tx.save_dependency(
            A,
            &Dependency {
                item: FIRST,
                blocked_by: GADGET,
                source: DependencySource::Manual,
            },
        )
        .await
        .unwrap();
        refused("a dependency on another project's item")(tx.commit().await);

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.project(ProjectId(3)).await.unwrap(), None);
        assert_eq!(tx.claim(A, ItemId(99)).await.unwrap(), None);
        assert_eq!(tx.claim(A, GADGET).await.unwrap(), None);
        assert!(tx.messages(A, ThreadId(99)).await.unwrap().is_empty());
        assert!(tx.members(ProjectId(9)).await.unwrap().is_empty());
        assert!(tx.grants(A).await.unwrap().is_empty());
        assert!(tx.dependencies(A).await.unwrap().is_empty());
        assert_eq!(
            tx.ui_session(&TokenHash::new("ui:borrowed".to_owned()))
                .await
                .unwrap(),
            None
        );
        tx.insert_project(&fresh).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn the_largest_id_the_port_allows_is_kept(store: Arc<dyn Store>) {
        let largest = u64::try_from(i64::MAX).unwrap();
        let mut tx = store.begin().await.unwrap();
        tx.insert_project(&project(ProjectId(largest), "widgets"))
            .await
            .unwrap();
        tx.insert_member(ProjectId(largest), &member(MemberId(largest), "alice"))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.member(ProjectId(largest), MemberId(largest))
                .await
                .unwrap(),
            Some(member(MemberId(largest), "alice"))
        );
        tx.append_event(
            ProjectId(largest),
            at(1),
            &EventKind::SettingsChanged(SettingsChanged {
                by: MemberId(largest),
            }),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    fn slot_name(text: &str) -> yw_domain::slot::SlotName {
        yw_domain::slot::SlotName::parse(text).unwrap()
    }

    fn purpose(text: &str) -> yw_domain::slot::Purpose {
        yw_domain::slot::Purpose::parse(text).unwrap()
    }

    fn slot_hold(
        slot: &str,
        member: MemberId,
        session: SessionId,
        liveness: yw_domain::slot::Liveness,
    ) -> yw_domain::slot::SlotHold {
        yw_domain::slot::SlotHold {
            slot: slot_name(slot),
            member,
            session,
            host: HostName::parse("laptop").unwrap(),
            purpose: purpose("ship 2.4"),
            item: None,
            liveness,
            taken_at: at(10),
            expires_at: at(1810),
            last_seen: at(11),
            stalled_at: None,
        }
    }

    fn slot_waiter(
        id: u64,
        slot: &str,
        member: MemberId,
        since: i64,
    ) -> yw_domain::slot::SlotWaiter {
        yw_domain::slot::SlotWaiter {
            id: yw_domain::ids::WaiterId(id),
            slot: slot_name(slot),
            member,
            purpose: purpose("next deploy"),
            since: at(since),
            last_seen: at(since + 1),
        }
    }

    async fn slot_boards_are_replaced_whole_ordered_and_scoped(store: Arc<dyn Store>) {
        use yw_domain::commit::CommitSha;
        use yw_domain::slot::{Liveness, SlotBoard, SlotOffer, WorkflowName};
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        assert!(tx.slot_board(A).await.unwrap().is_empty());
        assert!(tx.busy_slot_projects().await.unwrap().is_empty());
        let stalled = yw_domain::slot::SlotHold {
            stalled_at: Some(at(200)),
            item: Some(FIRST),
            ..slot_hold(
                "migrate",
                BOB,
                BOB_LAPTOP,
                Liveness::Run {
                    run: yw_domain::ids::RunId(77),
                },
            )
        };
        let until = slot_hold(
            "deploy:prod",
            ALICE,
            ALICE_LAPTOP,
            Liveness::UntilRun {
                workflow: WorkflowName::parse("deploy.yml").unwrap(),
                sha: CommitSha::parse("abc1234").unwrap(),
            },
        );
        let session = slot_hold("db:staging", ALICE, ALICE_LAPTOP, Liveness::Session);
        let board = SlotBoard {
            holds: vec![stalled.clone(), until.clone(), session.clone()],
            waiters: vec![
                slot_waiter(9, "deploy:prod", BOB, 30),
                slot_waiter(3, "deploy:prod", ALICE, 30),
                slot_waiter(5, "migrate", ALICE, 20),
            ],
            offers: vec![SlotOffer {
                slot: slot_name("release"),
                member: BOB,
                purpose: purpose("cut 2.4"),
                until: at(500),
            }],
        };
        tx.put_slot_board(A, &board).await.unwrap();
        let dave = SlotBoard {
            holds: vec![slot_hold(
                "deploy:prod",
                DAVE,
                DAVE_LAPTOP,
                Liveness::Session,
            )],
            ..SlotBoard::default()
        };
        tx.put_slot_board(B, &dave).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let read = tx.slot_board(A).await.unwrap();
        assert_eq!(read.holds, [session, until, stalled], "holds by slot");
        let places: Vec<u64> = read.waiters.iter().map(|w| w.id.get()).collect();
        assert_eq!(places, [5, 3, 9], "waiters by since, then id");
        assert_eq!(read.offers, board.offers);
        assert_eq!(tx.slot_board(B).await.unwrap(), dave);
        assert_eq!(tx.busy_slot_projects().await.unwrap(), [A, B]);
        tx.put_slot_board(A, &SlotBoard::default()).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert!(tx.slot_board(A).await.unwrap().is_empty());
        assert_eq!(tx.busy_slot_projects().await.unwrap(), [B]);
    }

    async fn a_slot_row_is_unique_per_slot_and_per_member_place(store: Arc<dyn Store>) {
        use yw_domain::slot::{Liveness, SlotBoard};
        seed(&store).await;
        let twice = SlotBoard {
            holds: vec![
                slot_hold("deploy:prod", ALICE, ALICE_LAPTOP, Liveness::Session),
                slot_hold("deploy:prod", BOB, BOB_LAPTOP, Liveness::Session),
            ],
            ..SlotBoard::default()
        };
        let mut tx = store.begin().await.unwrap();
        assert!(is_duplicate(tx.put_slot_board(A, &twice).await));
        drop(tx);
        let queued_twice = SlotBoard {
            waiters: vec![
                slot_waiter(1, "deploy:prod", BOB, 1),
                slot_waiter(2, "deploy:prod", BOB, 2),
            ],
            ..SlotBoard::default()
        };
        let mut tx = store.begin().await.unwrap();
        assert!(is_duplicate(tx.put_slot_board(A, &queued_twice).await));
    }

    async fn a_slot_row_naming_a_missing_record_fails_the_commit(store: Arc<dyn Store>) {
        use yw_domain::slot::{Liveness, SlotBoard};
        seed(&store).await;
        let boards = [
            (
                "a hold of a member of another project",
                SlotBoard {
                    holds: vec![slot_hold(
                        "deploy:prod",
                        DAVE,
                        ALICE_LAPTOP,
                        Liveness::Session,
                    )],
                    ..SlotBoard::default()
                },
            ),
            (
                "a hold on a missing item",
                SlotBoard {
                    holds: vec![yw_domain::slot::SlotHold {
                        item: Some(ItemId(999)),
                        ..slot_hold("deploy:prod", ALICE, ALICE_LAPTOP, Liveness::Session)
                    }],
                    ..SlotBoard::default()
                },
            ),
            (
                "a waiter who is no member",
                SlotBoard {
                    waiters: vec![slot_waiter(1, "deploy:prod", MemberId(999), 1)],
                    ..SlotBoard::default()
                },
            ),
        ];
        for (what, board) in boards {
            let mut tx = store.begin().await.unwrap();
            tx.put_slot_board(A, &board).await.unwrap();
            assert!(
                matches!(tx.commit().await, Err(StoreError::Backend(_))),
                "{what}"
            );
            let mut tx = store.begin().await.unwrap();
            assert!(tx.slot_board(A).await.unwrap().is_empty(), "{what}");
        }
    }

    fn pool_key(member: MemberId, host: &str, pool: &str) -> yw_domain::worktree::PoolKey {
        yw_domain::worktree::PoolKey {
            member,
            machine: machine(host),
            pool: yw_domain::worktree::PoolId::parse(pool).unwrap(),
        }
    }

    fn agent(session: SessionId, key: &str) -> yw_domain::worktree::Holder {
        yw_domain::worktree::Holder::Agent {
            session,
            agent: yw_domain::worktree::AgentKey::parse(key).unwrap(),
        }
    }

    fn worktree_hold(
        worktree: &str,
        holder: yw_domain::worktree::Holder,
        seen: i64,
    ) -> yw_domain::worktree::WorktreeHold {
        yw_domain::worktree::WorktreeHold {
            worktree: yw_domain::worktree::WorktreeName::parse(worktree).unwrap(),
            holder,
            host: HostName::parse("laptop").unwrap(),
            purpose: purpose("fix the invoice totals"),
            item: yw_domain::worktree::HoldItem::Unknown,
            taken_at: at(10),
            last_seen: at(seen),
        }
    }

    fn worktree_pool(
        key: yw_domain::worktree::PoolKey,
        holds: Vec<yw_domain::worktree::WorktreeHold>,
    ) -> yw_domain::worktree::WorktreePool {
        yw_domain::worktree::WorktreePool::new(key, holds).unwrap()
    }

    async fn worktree_pools_are_replaced_whole_ordered_and_scoped(store: Arc<dyn Store>) {
        use yw_domain::worktree::{Holder, WorktreePool};
        seed(&store).await;
        let alice = pool_key(ALICE, "laptop", "a1");
        let bob = pool_key(BOB, "desk", "b1");
        let dave = pool_key(DAVE, "laptop", "a1");
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.worktree_pool(A, &alice).await.unwrap(),
            WorktreePool::empty(alice.clone()),
            "nothing held is an empty pool of that key"
        );
        assert!(tx.worktree_pools(A).await.unwrap().is_empty());
        assert!(tx.busy_worktree_pools().await.unwrap().is_empty());
        let for_item = yw_domain::worktree::WorktreeHold {
            item: yw_domain::worktree::HoldItem::Learned(FIRST),
            ..worktree_hold("worktree3", agent(ALICE_LAPTOP, "agent-7f"), 40)
        };
        let alices = worktree_pool(
            alice.clone(),
            vec![
                for_item.clone(),
                worktree_hold("worktree1", Holder::Session(ALICE_LAPTOP), 30),
            ],
        );
        let bobs = worktree_pool(
            bob.clone(),
            vec![yw_domain::worktree::WorktreeHold {
                item: yw_domain::worktree::HoldItem::Named(FIRST),
                ..worktree_hold("worktree2", Holder::Session(BOB_LAPTOP), 20)
            }],
        );
        let daves = worktree_pool(
            dave.clone(),
            vec![worktree_hold("worktree1", Holder::Session(DAVE_LAPTOP), 20)],
        );
        tx.put_worktree_pool(A, &bobs).await.unwrap();
        tx.put_worktree_pool(A, &alices).await.unwrap();
        tx.put_worktree_pool(B, &daves).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let read = tx.worktree_pool(A, &alice).await.unwrap();
        assert_eq!(read, alices);
        let names: Vec<&str> = read.holds().iter().map(|h| h.worktree.as_str()).collect();
        assert_eq!(names, ["worktree1", "worktree3"], "holds by worktree");
        assert_eq!(read.hold_of(&for_item.holder), Some(&for_item));
        assert_eq!(
            tx.worktree_pools(A).await.unwrap(),
            [alices.clone(), bobs.clone()],
            "the project's pools by key, and no other project's"
        );
        assert_eq!(tx.worktree_pools(B).await.unwrap(), [daves]);
        assert_eq!(
            tx.busy_worktree_pools().await.unwrap(),
            [(A, alice.clone()), (A, bob.clone()), (B, dave.clone())]
        );

        let replaced = worktree_pool(
            alice.clone(),
            vec![worktree_hold(
                "worktree2",
                agent(ALICE_LAPTOP, "agent-9c"),
                50,
            )],
        );
        tx.put_worktree_pool(A, &replaced).await.unwrap();
        tx.put_worktree_pool(A, &WorktreePool::empty(bob.clone()))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.worktree_pool(A, &alice).await.unwrap(), replaced);
        assert_eq!(
            tx.worktree_pool(A, &bob).await.unwrap(),
            WorktreePool::empty(bob.clone()),
            "an empty pool removes every hold"
        );
        assert_eq!(tx.worktree_pools(A).await.unwrap(), [replaced]);
        assert_eq!(
            tx.busy_worktree_pools().await.unwrap(),
            [(A, alice), (B, dave)]
        );
    }

    async fn a_session_and_each_of_its_agents_hold_a_worktree_of_their_own(store: Arc<dyn Store>) {
        use yw_domain::worktree::Holder;
        seed(&store).await;
        let key = pool_key(ALICE, "laptop", "a1");
        let session = Holder::Session(ALICE_LAPTOP);
        let first = agent(ALICE_LAPTOP, "agent-1");
        let second = agent(ALICE_LAPTOP, "agent-2");
        let pool = worktree_pool(
            key.clone(),
            vec![
                worktree_hold("worktree1", session.clone(), 10),
                worktree_hold("worktree2", first.clone(), 11),
                worktree_hold("worktree3", second.clone(), 12),
            ],
        );
        let mut tx = store.begin().await.unwrap();
        tx.put_worktree_pool(A, &pool).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let read = tx.worktree_pool(A, &key).await.unwrap();
        let held: Vec<(&str, Holder)> = read
            .holds()
            .iter()
            .map(|h| (h.worktree.as_str(), h.holder.clone()))
            .collect();
        assert_eq!(
            held,
            [
                ("worktree1", session),
                ("worktree2", first),
                ("worktree3", second)
            ],
            "a session without an agent and its agents are three holders"
        );
    }

    async fn two_pools_of_one_machine_are_kept_apart(store: Arc<dyn Store>) {
        use yw_domain::worktree::{Holder, WorktreePool};
        seed(&store).await;
        let checkout = pool_key(ALICE, "laptop", "a1");
        let other_checkout = pool_key(ALICE, "laptop", "a2");
        let other_machine = pool_key(ALICE, "desk", "a1");
        let holder = Holder::Session(ALICE_LAPTOP);
        let pools: Vec<WorktreePool> = [&checkout, &other_checkout, &other_machine]
            .into_iter()
            .zip([10, 20, 30])
            .map(|(key, seen)| {
                worktree_pool(
                    key.clone(),
                    vec![worktree_hold("worktree1", holder.clone(), seen)],
                )
            })
            .collect();
        let mut tx = store.begin().await.unwrap();
        for pool in &pools {
            tx.put_worktree_pool(A, pool).await.unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        for pool in &pools {
            assert_eq!(&tx.worktree_pool(A, pool.key()).await.unwrap(), pool);
        }
        assert_eq!(tx.worktree_pools(A).await.unwrap().len(), 3);
        tx.put_worktree_pool(A, &WorktreePool::empty(checkout.clone()))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert!(tx.worktree_pool(A, &checkout).await.unwrap().is_empty());
        assert_eq!(
            tx.worktree_pools(A).await.unwrap(),
            pools[1..],
            "emptying one pool leaves the others of the machine and the member"
        );
    }

    async fn a_worktree_hold_naming_a_missing_record_fails_the_commit(store: Arc<dyn Store>) {
        use yw_domain::worktree::Holder;
        seed(&store).await;
        let alice = pool_key(ALICE, "laptop", "a1");
        let cases = [
            (
                "a pool of a member of another project",
                worktree_pool(
                    pool_key(DAVE, "laptop", "a1"),
                    vec![worktree_hold("worktree1", Holder::Session(ALICE_LAPTOP), 1)],
                ),
            ),
            (
                "a hold of a missing session",
                worktree_pool(
                    alice.clone(),
                    vec![worktree_hold(
                        "worktree1",
                        Holder::Session(SessionId(999)),
                        1,
                    )],
                ),
            ),
            (
                "a hold of an agent of another project's session",
                worktree_pool(
                    alice.clone(),
                    vec![worktree_hold("worktree1", agent(DAVE_LAPTOP, "agent-1"), 1)],
                ),
            ),
            (
                "a hold for a missing item",
                worktree_pool(
                    alice.clone(),
                    vec![yw_domain::worktree::WorktreeHold {
                        item: yw_domain::worktree::HoldItem::Named(ItemId(999)),
                        ..worktree_hold("worktree1", Holder::Session(ALICE_LAPTOP), 1)
                    }],
                ),
            ),
            (
                "a hold for another project's item",
                worktree_pool(
                    alice.clone(),
                    vec![yw_domain::worktree::WorktreeHold {
                        item: yw_domain::worktree::HoldItem::Learned(GADGET),
                        ..worktree_hold("worktree1", Holder::Session(ALICE_LAPTOP), 1)
                    }],
                ),
            ),
        ];
        for (what, pool) in cases {
            let mut tx = store.begin().await.unwrap();
            tx.put_worktree_pool(A, &pool).await.unwrap();
            assert!(
                matches!(tx.commit().await, Err(StoreError::Backend(_))),
                "{what}"
            );
            let mut tx = store.begin().await.unwrap();
            assert!(tx.worktree_pools(A).await.unwrap().is_empty(), "{what}");
            assert!(tx.busy_worktree_pools().await.unwrap().is_empty(), "{what}");
        }
    }

    fn system_message(id: u64, thread: ThreadId, created: i64) -> MessageRecord {
        MessageRecord {
            author: Author::System,
            label: SessionLabel::parse("dibs").unwrap(),
            ..asking(id, thread, ALICE, created)
        }
    }

    async fn what_yw_writes_has_no_member_author_and_speaks_for_the_threads_starter(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, None, 60))
            .await
            .unwrap();
        let of_yw = ThreadRecord {
            author: Author::System,
            ..thread(ThreadId(82), ALICE, None, 61)
        };
        tx.insert_thread(A, &of_yw).await.unwrap();
        tx.insert_message(A, &system_message(91, ThreadId(81), 62))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(92, ThreadId(82), 63))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.thread(A, ThreadId(82)).await.unwrap(), Some(of_yw));
        assert_eq!(
            tx.message(A, MessageId(91)).await.unwrap(),
            Some(system_message(91, ThreadId(81), 62))
        );
        let ids =
            |records: Vec<MessageRecord>| records.iter().map(|m| m.id.get()).collect::<Vec<_>>();
        assert_eq!(
            ids(tx.ack_requests(A, ALICE).await.unwrap()),
            [92],
            "what yw wrote for alice asks her nothing"
        );
        assert_eq!(ids(tx.ack_requests(A, BOB).await.unwrap()), [92, 91]);
        let unread = |summaries: Vec<yw_app::records::ThreadSummary>| {
            summaries
                .iter()
                .map(|s| (s.thread.id.get(), s.unread))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            unread(tx.thread_summaries(A, ALICE, None).await.unwrap()),
            [(82, 1), (81, 0)]
        );
        assert_eq!(
            unread(tx.thread_summaries(A, BOB, None).await.unwrap()),
            [(82, 1), (81, 1)]
        );
        assert_eq!(
            tx.mark_read(A, ALICE, ThreadId(81), at(70)).await.unwrap(),
            0,
            "nothing in alice's thread is unread to her"
        );
        assert_eq!(tx.mark_read(A, BOB, ThreadId(81), at(70)).await.unwrap(), 1);
        assert_eq!(
            tx.mark_read(A, ALICE, ThreadId(82), at(70)).await.unwrap(),
            1
        );
    }

    async fn many_threads_are_marked_read_at_once_and_yws_messages_alone_when_asked(
        store: Arc<dyn Store>,
    ) {
        use yw_app::records::WrittenBy;

        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let of_yw = ThreadRecord {
            author: Author::System,
            ..thread(ThreadId(81), ALICE, None, 60)
        };
        tx.insert_thread(A, &of_yw).await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(82), ALICE, None, 60))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(83), BOB, None, 60))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(84), BOB, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(91, ThreadId(81), 61))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(92, ThreadId(82), 62))
            .await
            .unwrap();
        tx.insert_message(A, &message(93, ThreadId(82), BOB, 63))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(94, ThreadId(83), 64))
            .await
            .unwrap();
        tx.insert_message(A, &message(95, ThreadId(83), ALICE, 65))
            .await
            .unwrap();
        tx.insert_message(A, &message(96, ThreadId(84), BOB, 66))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let threads = |ids: &[u64]| ids.iter().copied().map(ThreadId).collect::<BTreeSet<_>>();
        let read_by = |reads: Vec<ReadMark>| {
            reads
                .iter()
                .map(|mark| (mark.member, mark.at))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            tx.mark_read_in(A, ALICE, &threads(&[]), WrittenBy::Anyone, None, at(70))
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            tx.mark_read_in(
                B,
                ALICE,
                &threads(&[81, 82, 83]),
                WrittenBy::Dibs,
                None,
                at(70)
            )
            .await
            .unwrap(),
            0,
            "another project's threads of these ids hold nothing"
        );
        assert_eq!(
            tx.mark_read_in(
                A,
                ALICE,
                &threads(&[81, 82, 83]),
                WrittenBy::Dibs,
                None,
                at(70)
            )
            .await
            .unwrap(),
            2,
            "what yw wrote in a thread of yw's own and in bob's; in alice's own it is hers"
        );
        assert_eq!(
            read_by(tx.reads_of(A, MessageId(91)).await.unwrap()),
            [(ALICE, at(70))]
        );
        assert_eq!(
            read_by(tx.reads_of(A, MessageId(94)).await.unwrap()),
            [(ALICE, at(70))]
        );
        assert!(tx.reads_of(A, MessageId(92)).await.unwrap().is_empty());
        assert!(
            tx.reads_of(A, MessageId(93)).await.unwrap().is_empty(),
            "a member's message stays unread"
        );
        assert_eq!(
            tx.mark_read_in(
                A,
                ALICE,
                &threads(&[81, 82, 83]),
                WrittenBy::Anyone,
                Some(MessageId(92)),
                at(71)
            )
            .await
            .unwrap(),
            0,
            "bob's message is stored after the last one to mark"
        );
        assert_eq!(
            tx.mark_read_in(
                A,
                ALICE,
                &threads(&[81, 82, 83]),
                WrittenBy::Anyone,
                Some(MessageId(93)),
                at(71)
            )
            .await
            .unwrap(),
            1,
            "bob's message; her own and what she read are not counted again"
        );
        assert_eq!(
            read_by(tx.reads_of(A, MessageId(91)).await.unwrap()),
            [(ALICE, at(70))]
        );
        assert!(
            tx.reads_of(A, MessageId(96)).await.unwrap().is_empty(),
            "a thread it was not handed"
        );
        assert_eq!(
            tx.mark_read_in(
                A,
                BOB,
                &threads(&[82, 83, 84, 99]),
                WrittenBy::Anyone,
                None,
                at(72)
            )
            .await
            .unwrap(),
            2,
            "yw's message in alice's thread and alice's message; no thread 99 exists"
        );
    }

    async fn members_are_seen_by_their_sessions_from_a_time(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let desktop = SessionRecord {
            last_seen: at(40),
            ..session(SessionId(33), ALICE, "desktop/mcp")
        };
        tx.save_session(A, &desktop).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.members_seen_since(A, at(2)).await.unwrap(),
            BTreeSet::from([ALICE, BOB]),
            "seen exactly then counts"
        );
        assert_eq!(
            tx.members_seen_since(A, at(3)).await.unwrap(),
            BTreeSet::from([ALICE]),
            "one recent session of alice's is enough"
        );
        assert!(tx.members_seen_since(A, at(41)).await.unwrap().is_empty());
        assert_eq!(
            tx.members_seen_since(B, at(0)).await.unwrap(),
            BTreeSet::from([DAVE])
        );
    }

    async fn an_ended_session_is_not_seen_until_it_is_opened_again(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let mut desktop = SessionRecord {
            last_seen: at(40),
            ..session(SessionId(33), ALICE, "desktop/mcp")
        };
        desktop.end(at(41));
        tx.save_session(A, &desktop).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.session(A, SessionId(33)).await.unwrap(),
            Some(desktop.clone()),
            "the session stays, marked ended"
        );
        assert_eq!(
            tx.members_seen_since(A, at(3)).await.unwrap(),
            BTreeSet::new(),
            "alice's only recent session ended"
        );
        assert_eq!(
            tx.members_seen_since(A, at(2)).await.unwrap(),
            BTreeSet::from([ALICE, BOB]),
            "her open session of before still counts"
        );
        desktop.seen(at(50));
        tx.save_session(A, &desktop).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.session(A, SessionId(33)).await.unwrap(),
            Some(desktop),
            "opened again"
        );
        assert_eq!(
            tx.members_seen_since(A, at(3)).await.unwrap(),
            BTreeSet::from([ALICE])
        );
    }

    async fn a_removed_member_is_kept_with_the_first_time_they_were_removed(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.remove_member(A, BOB, at(50)).await.unwrap();
        tx.remove_member(A, BOB, at(90)).await.unwrap();
        tx.remove_member(B, ALICE, at(90)).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let bob = tx.member(A, BOB).await.unwrap().unwrap();
        assert_eq!(bob.removed_at, Some(at(50)));
        assert!(!bob.is_present());
        assert_eq!(
            tx.member_by_handle(A, &Handle::parse("bob").unwrap())
                .await
                .unwrap(),
            Some(bob)
        );
        assert_eq!(tx.members(A).await.unwrap().len(), 2, "still listed");
        assert_eq!(
            tx.member(A, ALICE).await.unwrap().unwrap().removed_at,
            None,
            "another project's removal touches nothing here"
        );
    }

    async fn the_key_of_a_conversation_or_a_message_finds_it_is_held_once_in_a_project_and_goes_with_it(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let key = |text| SourceKey::parse(text).unwrap();
        let (first, second) = (
            thread(ThreadId(81), ALICE, Some(FIRST), 60),
            thread(ThreadId(82), ALICE, None, 61),
        );
        let mut tx = store.begin().await.unwrap();
        for record in [&first, &second] {
            tx.insert_thread(A, record).await.unwrap();
        }
        tx.insert_thread(B, &thread(ThreadId(81), DAVE, None, 60))
            .await
            .unwrap();
        tx.set_thread_source_key(A, first.id, &key("s-1"))
            .await
            .unwrap();
        assert!(is_duplicate(
            tx.set_thread_source_key(A, second.id, &key("s-1")).await
        ));
        tx.set_thread_source_key(B, ThreadId(81), &key("s-1"))
            .await
            .unwrap();
        assert_eq!(
            tx.thread_by_source_key(A, &key("s-1")).await.unwrap(),
            Some(first.clone())
        );
        assert_eq!(tx.thread_by_source_key(A, &key("s-2")).await.unwrap(), None);

        let said = message(91, first.id, ALICE, 62);
        let another = message(92, second.id, ALICE, 63);
        for record in [&said, &another] {
            tx.insert_message(A, record).await.unwrap();
        }
        tx.set_message_source_key(A, said.id, &key("s-1"))
            .await
            .unwrap();
        assert!(is_duplicate(
            tx.set_message_source_key(A, another.id, &key("s-1")).await
        ));
        let found = tx.message_by_source_key(A, &key("s-1")).await.unwrap();
        assert_eq!(found, Some(said));
        let elsewhere = tx.message_by_source_key(B, &key("s-1")).await.unwrap();
        assert_eq!(elsewhere, None, "a key counts in its own project");

        tx.delete_thread(A, first.id).await.unwrap();
        assert_eq!(tx.thread_by_source_key(A, &key("s-1")).await.unwrap(), None);
        let gone = tx.message_by_source_key(A, &key("s-1")).await.unwrap();
        assert_eq!(gone, None);
        tx.set_thread_source_key(A, second.id, &key("s-1"))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn a_deleted_thread_takes_everything_that_refers_to_its_messages(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let to_bob = ThreadRecord {
            recipients: Recipients::members([BOB].into()).unwrap(),
            ..thread(ThreadId(81), ALICE, Some(FIRST), 60)
        };
        tx.insert_thread(A, &to_bob).await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(82), ALICE, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &asking(91, ThreadId(81), ALICE, 61))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(92, ThreadId(81), 62))
            .await
            .unwrap();
        tx.insert_message(A, &asking(93, ThreadId(82), ALICE, 63))
            .await
            .unwrap();
        tx.mark_read(A, BOB, ThreadId(81), at(64)).await.unwrap();
        tx.insert_ack(A, &ack(91, BOB, 65)).await.unwrap();
        tx.insert_ack(A, &ack(93, BOB, 65)).await.unwrap();
        tx.insert_wide_ask(A, &wide_ask(91, FIRST, ALICE, BOB, &["default:billing"]))
            .await
            .unwrap();
        tx.insert_asked_grant(A, &asked_grant(91, ALICE, FIRST, "default:billing", BOB))
            .await
            .unwrap();
        tx.insert_asked_grant(A, &asked_grant(93, ALICE, FIRST, "default:search", BOB))
            .await
            .unwrap();
        tx.insert_raised(A, ALICE, MessageId(91), at(61))
            .await
            .unwrap();
        let delivered = DeliverySubject::Message(MessageId(91));
        let kept = DeliverySubject::Message(MessageId(93));
        tx.insert_delivery(A, &delivery(BOB, &delivered, BOB_LAPTOP, 66))
            .await
            .unwrap();
        tx.insert_delivery(A, &delivery(BOB, &kept, BOB_LAPTOP, 66))
            .await
            .unwrap();
        tx.insert_escalation(A, &escalation(92, ThreadId(81), 62))
            .await
            .unwrap();
        for (id, thread) in [(101, ThreadId(81)), (102, ThreadId(82))] {
            tx.insert_notification(A, &notification(id, BOB, id, thread, 67))
                .await
                .unwrap();
            tx.insert_send(A, &pending_send(id, ChannelKind::Slack, 70))
                .await
                .unwrap();
            tx.insert_send(A, &sent(id, ChannelKind::Email, 1, 68))
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.delete_thread(A, ThreadId(81)).await.unwrap(), 2);
        assert_eq!(tx.delete_thread(A, ThreadId(81)).await.unwrap(), 0);
        assert_eq!(
            tx.delete_thread(B, ThreadId(82)).await.unwrap(),
            0,
            "another project's thread is not reached"
        );
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.thread(A, ThreadId(81)).await.unwrap(), None);
        assert!(tx.messages(A, ThreadId(81)).await.unwrap().is_empty());
        assert!(tx.acks(A, MessageId(91)).await.unwrap().is_empty());
        assert!(tx.reads_of(A, MessageId(91)).await.unwrap().is_empty());
        assert_eq!(tx.wide_ask(A, MessageId(91)).await.unwrap(), None);
        let left: Vec<MessageId> = tx
            .unanswered_asked_grants(A, BOB)
            .await
            .unwrap()
            .iter()
            .map(|record| record.asked.message)
            .collect();
        assert_eq!(left, [MessageId(93)], "the other thread's request stays");
        assert!(tx.raised_since(A, ALICE, at(0)).await.unwrap().is_empty());
        assert_eq!(tx.delivery(A, BOB, &delivered).await.unwrap(), None);
        assert!(tx.open_escalations(A).await.unwrap().is_empty());
        assert_eq!(tx.messages(A, ThreadId(82)).await.unwrap().len(), 1);
        assert_eq!(tx.acks(A, MessageId(93)).await.unwrap().len(), 1);
        assert!(tx.delivery(A, BOB, &kept).await.unwrap().is_some());
        assert_eq!(tx.notification(A, NotificationId(101)).await.unwrap(), None);
        assert!(
            tx.sends_of(A, NotificationId(101))
                .await
                .unwrap()
                .is_empty(),
            "a notification's sends go with it, sent or not"
        );
        assert!(
            tx.notification(A, NotificationId(102))
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(tx.sends_of(A, NotificationId(102)).await.unwrap().len(), 2);
    }

    /// The conversation yw keeps with bob about his claim on the first item, taken at `claimed`.
    fn claim_thread(thread: ThreadId, claimed: i64) -> ClaimThread {
        ClaimThread {
            thread,
            claim: ClaimInstance {
                item: FIRST,
                member: BOB,
                claimed_at: at(claimed),
            },
            base_moved_told_at: None,
        }
    }

    /// A conversation yw started with bob about the first item, with one message.
    async fn yw_thread_to_bob(tx: &mut Box<dyn yw_app::ports::Tx>, id: u64) -> ThreadId {
        let thread = ThreadRecord {
            author: Author::System,
            recipients: Recipients::members([BOB].into()).unwrap(),
            ..thread(ThreadId(id), ALICE, Some(FIRST), 60)
        };
        tx.insert_thread(A, &thread).await.unwrap();
        tx.insert_message(A, &system_message(id + 100, thread.id, 61))
            .await
            .unwrap();
        thread.id
    }

    async fn a_claims_conversation_keeps_its_claim_and_when_a_moved_base_was_last_told(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let thread = yw_thread_to_bob(&mut tx, 81).await;
        let other = yw_thread_to_bob(&mut tx, 82).await;
        tx.insert_claim_thread(A, &claim_thread(thread, 10))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        let link = claim_thread(thread, 10);
        assert_eq!(tx.claim_thread(A, &link.claim).await.unwrap(), Some(link));
        assert_eq!(
            tx.claim_thread(A, &claim_thread(thread, 11).claim)
                .await
                .unwrap(),
            None,
            "another time is another claim"
        );
        assert_eq!(
            tx.claim_thread(B, &link.claim).await.unwrap(),
            None,
            "another project's claim is not reached"
        );
        tx.set_base_moved_told_at(A, thread, at(70)).await.unwrap();
        tx.set_base_moved_told_at(A, thread, at(90)).await.unwrap();
        tx.set_base_moved_told_at(A, other, at(95)).await.unwrap();
        tx.set_base_moved_told_at(B, thread, at(99)).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.claim_thread(A, &link.claim).await.unwrap(),
            Some(ClaimThread {
                base_moved_told_at: Some(at(90)),
                ..link
            }),
            "the last time told replaces the one before, and a conversation of no claim or of \
             another project changes nothing"
        );
    }

    async fn a_claim_has_one_conversation_and_a_conversation_one_claim(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let thread = yw_thread_to_bob(&mut tx, 81).await;
        let other = yw_thread_to_bob(&mut tx, 82).await;
        tx.insert_claim_thread(A, &claim_thread(thread, 10))
            .await
            .unwrap();
        assert!(is_duplicate(
            tx.insert_claim_thread(A, &claim_thread(other, 10)).await
        ));
        assert!(is_duplicate(
            tx.insert_claim_thread(A, &claim_thread(thread, 11)).await
        ));
        tx.insert_claim_thread(A, &claim_thread(other, 11))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.claim_thread(A, &claim_thread(other, 11).claim)
                .await
                .unwrap()
                .map(|link| link.thread),
            Some(other)
        );
    }

    async fn a_claims_conversation_goes_with_its_thread(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let thread = yw_thread_to_bob(&mut tx, 81).await;
        tx.insert_claim_thread(A, &claim_thread(thread, 10))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.delete_thread(A, thread).await.unwrap(), 1);
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.thread(A, thread).await.unwrap(), None);
        assert_eq!(
            tx.claim_thread(A, &claim_thread(thread, 10).claim)
                .await
                .unwrap(),
            None
        );
        let again = yw_thread_to_bob(&mut tx, 83).await;
        tx.insert_claim_thread(A, &claim_thread(again, 10))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn a_claims_conversation_outlives_the_claim_it_names(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let held = claim(FIRST, BOB, BOB_LAPTOP, &[]);
        tx.save_claim(A, &held).await.unwrap();
        let thread = yw_thread_to_bob(&mut tx, 81).await;
        let link = ClaimThread {
            thread,
            claim: held.instance(),
            base_moved_told_at: None,
        };
        tx.insert_claim_thread(A, &link).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        tx.delete_claim(A, FIRST).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.claim(A, FIRST).await.unwrap(), None);
        assert_eq!(
            tx.claim_thread(A, &held.instance()).await.unwrap(),
            Some(link)
        );
    }

    async fn quiet_threads_are_found_by_their_last_activity(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), ALICE, Some(FIRST), 10))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(82), ALICE, None, 10))
            .await
            .unwrap();
        tx.insert_thread(A, &thread(ThreadId(83), ALICE, None, 20))
            .await
            .unwrap();
        tx.insert_message(A, &message(91, ThreadId(81), ALICE, 30))
            .await
            .unwrap();
        tx.insert_message(A, &message(92, ThreadId(82), ALICE, 100))
            .await
            .unwrap();
        tx.insert_thread(B, &thread(ThreadId(84), DAVE, None, 10))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.quiet_threads(A, at(50)).await.unwrap(),
            [
                ThreadActivity {
                    thread: ThreadId(81),
                    item: Some(FIRST),
                    last_activity: at(30),
                },
                ThreadActivity {
                    thread: ThreadId(83),
                    item: None,
                    last_activity: at(20),
                },
            ],
            "a thread without messages counts from its start; a recent message keeps one"
        );
        assert!(
            tx.quiet_threads(A, at(20)).await.unwrap().is_empty(),
            "before is strict"
        );
    }

    fn escalation(message: u64, thread: ThreadId, seconds: i64) -> EscalationRecord {
        EscalationRecord {
            message: MessageId(message),
            thread,
            subject: yw_domain::escalation::EscalationSubject::Slot(slot_name("deploy:prod")),
            by: BOB,
            raised_by_dibs: false,
            ties: BTreeSet::new(),
            arbiters: [ALICE].into(),
            created_at: at(seconds),
        }
    }

    async fn an_escalation_keeps_whether_yw_raised_it_and_each_tie_put_to_it_once(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), BOB, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(91, ThreadId(81), 61))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(92, ThreadId(81), 62))
            .await
            .unwrap();
        let raised = EscalationRecord {
            subject: yw_domain::escalation::EscalationSubject::Item(FIRST),
            raised_by_dibs: true,
            ties: BTreeSet::from([[FIRST, SECOND]]),
            ..escalation(91, ThreadId(81), 61)
        };
        tx.insert_escalation(A, &raised).await.unwrap();
        tx.insert_escalation(A, &escalation(92, ThreadId(81), 62))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.open_escalations(A).await.unwrap(),
            [escalation(92, ThreadId(81), 62), raised.clone()],
            "both read back as written"
        );
        let third = ItemId(53);
        for tie in [[FIRST, third], [FIRST, SECOND], [FIRST, third]] {
            tx.add_escalation_tie(A, MessageId(91), tie).await.unwrap();
        }
        tx.add_escalation_tie(A, MessageId(99), [FIRST, third])
            .await
            .unwrap();
        tx.add_escalation_tie(B, MessageId(92), [FIRST, third])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.open_escalations(A).await.unwrap(),
            [
                escalation(92, ThreadId(81), 62),
                EscalationRecord {
                    ties: BTreeSet::from([[FIRST, SECOND], [FIRST, third]]),
                    ..raised
                },
            ],
            "each pair is kept once, on its own escalation only"
        );
    }

    async fn open_escalations_are_one_per_message_newest_first_until_an_arbiter_acks(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &thread(ThreadId(81), BOB, None, 60))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(91, ThreadId(81), 61))
            .await
            .unwrap();
        tx.insert_message(A, &system_message(92, ThreadId(81), 62))
            .await
            .unwrap();
        tx.insert_escalation(A, &escalation(91, ThreadId(81), 61))
            .await
            .unwrap();
        let item_subject = EscalationRecord {
            subject: yw_domain::escalation::EscalationSubject::Item(FIRST),
            arbiters: [ALICE, BOB].into(),
            ..escalation(92, ThreadId(81), 62)
        };
        tx.insert_escalation(A, &item_subject).await.unwrap();
        assert!(is_duplicate(
            tx.insert_escalation(A, &escalation(91, ThreadId(81), 70))
                .await
        ));
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.open_escalations(A).await.unwrap(),
            [item_subject, escalation(91, ThreadId(81), 61)]
        );
        assert!(tx.open_escalations(B).await.unwrap().is_empty());
        tx.insert_ack(A, &ack(91, BOB, 70)).await.unwrap();
        tx.insert_ack(A, &ack(92, BOB, 70)).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.open_escalations(A).await.unwrap(),
            [escalation(91, ThreadId(81), 61)],
            "an arbiter's acknowledgement settles one; anyone else's settles nothing"
        );
    }

    async fn old_events_go_and_the_newest_gone_is_remembered(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let mut ids = Vec::new();
        for (project, seconds) in [(A, 10), (B, 15), (A, 20), (A, 30)] {
            ids.push(
                tx.append_event(
                    project,
                    at(seconds),
                    &EventKind::SettingsChanged(SettingsChanged { by: ALICE }),
                )
                .await
                .unwrap(),
            );
        }
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.events_pruned_through(A).await.unwrap(), None);
        assert_eq!(
            tx.delete_events_before(A, at(25)).await.unwrap(),
            PrunedEvents {
                count: 2,
                through: Some(ids[2]),
            }
        );
        assert_eq!(
            tx.delete_events_before(A, at(25)).await.unwrap(),
            PrunedEvents::default(),
            "nothing left before then"
        );
        assert_eq!(tx.events_pruned_through(A).await.unwrap(), Some(ids[2]));
        assert_eq!(tx.events_pruned_through(B).await.unwrap(), None);
        let left: Vec<EventId> = tx
            .events_after(A, None, 10)
            .await
            .unwrap()
            .iter()
            .map(|event| event.id)
            .collect();
        assert_eq!(left, [ids[3]]);
        assert_eq!(tx.events_after(B, None, 10).await.unwrap().len(), 1);
        assert_eq!(tx.delete_events_before(A, at(40)).await.unwrap().count, 1);
        assert_eq!(tx.events_pruned_through(A).await.unwrap(), Some(ids[3]));
        tx.commit().await.unwrap();
    }

    async fn a_members_browser_sessions_are_removed_together(store: Arc<dyn Store>) {
        seed(&store).await;
        let browser = |hash: &str, member: MemberId, token: &str| UiSessionRecord {
            hash: TokenHash::new(hash.to_owned()),
            member,
            token: TokenHash::new(token.to_owned()),
            proved_at: at(1),
            expires_at: at(500),
        };
        let mut tx = store.begin().await.unwrap();
        tx.insert_token(A, &token("hash:alice", "AAAAAAAA", ALICE, 1))
            .await
            .unwrap();
        tx.insert_token(A, &token("hash:bob", "BBBBBBBB", BOB, 1))
            .await
            .unwrap();
        for (hash, member, token) in [
            ("ui:a1", ALICE, "hash:alice"),
            ("ui:a2", ALICE, "hash:alice"),
            ("ui:b1", BOB, "hash:bob"),
        ] {
            tx.insert_ui_session(A, &browser(hash, member, token))
                .await
                .unwrap();
        }
        assert_eq!(tx.delete_ui_sessions_of(B, ALICE).await.unwrap(), 0);
        assert_eq!(tx.delete_ui_sessions_of(A, ALICE).await.unwrap(), 2);
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let hash = |text: &str| TokenHash::new(text.to_owned());
        assert_eq!(tx.ui_session(&hash("ui:a1")).await.unwrap(), None);
        assert!(tx.ui_session(&hash("ui:b1")).await.unwrap().is_some());
    }

    async fn every_project_is_listed(store: Arc<dyn Store>) {
        let mut tx = store.begin().await.unwrap();
        assert!(tx.live_project_ids().await.unwrap().is_empty());
        drop(tx);
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.live_project_ids().await.unwrap(), [A, B]);
    }

    fn day(text: &str) -> yw_domain::report::ReportDay {
        yw_domain::report::ReportDay::parse(text).unwrap()
    }

    /// The id of the machine of this name, one per name.
    fn machine(host: &str) -> yw_domain::report::MachineId {
        let bits = match host {
            "laptop" => 1,
            "desk" => 2,
            _ => 3,
        };
        yw_domain::report::MachineId::from_bits(bits)
    }

    fn hook_report(
        member: MemberId,
        host: &str,
        on: &str,
        held: u64,
    ) -> yw_domain::report::HookReport {
        use yw_domain::report::{
            DayCounts, DayReport, DurationBuckets, HookDurations, HookEventName, Tally,
        };
        yw_domain::report::HookReport {
            member,
            machine: machine(host),
            host: HostName::parse(host).unwrap(),
            report: DayReport {
                day: day(on),
                counts: DayCounts::new(
                    std::collections::BTreeMap::from([(Tally::HeldBy, held)]),
                    vec![HookDurations {
                        agent: AgentLabel::parse("neutral").unwrap(),
                        event: HookEventName::parse("before_tool").unwrap(),
                        buckets: DurationBuckets::new([held, 1, 0, 0, 0, 0, 0]),
                    }],
                )
                .unwrap(),
            },
        }
    }

    async fn a_report_is_one_per_member_machine_and_day_and_read_by_days(store: Arc<dyn Store>) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        let laptop = machine("laptop");
        assert_eq!(
            tx.hook_report(A, ALICE, &laptop, day("2026-03-02"))
                .await
                .unwrap(),
            None
        );
        for report in [
            hook_report(BOB, "laptop", "2026-03-02", 1),
            hook_report(ALICE, "laptop", "2026-03-02", 2),
            hook_report(ALICE, "desk", "2026-03-02", 3),
            hook_report(ALICE, "laptop", "2026-03-03", 4),
            hook_report(ALICE, "laptop", "2026-03-02", 5),
        ] {
            tx.save_hook_report(A, &report).await.unwrap();
        }
        tx.save_hook_report(B, &hook_report(DAVE, "laptop", "2026-03-02", 6))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.hook_report(A, ALICE, &laptop, day("2026-03-02"))
                .await
                .unwrap(),
            Some(hook_report(ALICE, "laptop", "2026-03-02", 5).report.counts),
            "the second report of a day replaced the first"
        );
        assert_eq!(
            tx.hook_reports(A, day("2026-03-02"), day("2026-03-02"))
                .await
                .unwrap(),
            [
                hook_report(ALICE, "laptop", "2026-03-02", 5),
                hook_report(ALICE, "desk", "2026-03-02", 3),
                hook_report(BOB, "laptop", "2026-03-02", 1),
            ],
            "by day, member and machine id, in its project only"
        );
        assert_eq!(
            tx.hook_reports(A, day("2026-03-01"), day("2026-03-09"))
                .await
                .unwrap()
                .len(),
            4
        );
        assert_eq!(
            tx.delete_hook_reports_before(A, day("2026-03-03"))
                .await
                .unwrap(),
            3
        );
        assert_eq!(
            tx.hook_reports(A, day("2026-03-01"), day("2026-03-09"))
                .await
                .unwrap(),
            [hook_report(ALICE, "laptop", "2026-03-03", 4)]
        );
        assert_eq!(
            tx.hook_reports(B, day("2026-03-02"), day("2026-03-02"))
                .await
                .unwrap()
                .len(),
            1,
            "another project keeps its own"
        );
    }

    async fn a_pull_requests_state_is_replaced_forgotten_and_goes_by_age(store: Arc<dyn Store>) {
        seed(&store).await;
        let first = PrRef::parse("acme/widgets#1").unwrap();
        let second = PrRef::parse("acme/widgets#2").unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.pr_mergeable(A, &first).await.unwrap(), None);
        tx.save_pr_mergeable(A, &first, false, at(10))
            .await
            .unwrap();
        tx.save_pr_mergeable(A, &first, true, at(30)).await.unwrap();
        tx.save_pr_mergeable(A, &second, false, at(20))
            .await
            .unwrap();
        tx.save_pr_mergeable(B, &second, true, at(5)).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.pr_mergeable(A, &first).await.unwrap(), Some(true));
        assert_eq!(tx.pr_mergeable(A, &second).await.unwrap(), Some(false));
        assert_eq!(tx.pr_mergeable(B, &second).await.unwrap(), Some(true));
        assert_eq!(tx.delete_pr_states_before(A, at(25)).await.unwrap(), 1);
        assert_eq!(tx.pr_mergeable(A, &second).await.unwrap(), None);
        assert_eq!(tx.pr_mergeable(A, &first).await.unwrap(), Some(true));
        assert_eq!(tx.pr_mergeable(B, &second).await.unwrap(), Some(true));
        tx.save_pr_mergeable(A, &second, false, at(40))
            .await
            .unwrap();
        tx.forget_pr_mergeable(A, &second).await.unwrap();
        assert_eq!(tx.pr_mergeable(A, &second).await.unwrap(), None);
        assert_eq!(tx.pr_mergeable(A, &first).await.unwrap(), Some(true));
        assert_eq!(tx.pr_mergeable(B, &second).await.unwrap(), Some(true));
    }

    async fn events_are_read_by_kind_and_time_in_log_order(store: Arc<dyn Store>) {
        seed(&store).await;
        let done = |item: ItemId| {
            EventKind::Completed(Completed {
                item,
                member: ALICE,
            })
        };
        let changed = EventKind::SettingsChanged(SettingsChanged { by: BOB });
        let mut tx = store.begin().await.unwrap();
        tx.append_event(A, at(10), &done(FIRST)).await.unwrap();
        tx.append_event(A, at(20), &changed).await.unwrap();
        tx.append_event(A, at(5), &done(SECOND)).await.unwrap();
        tx.append_event(A, at(40), &done(THIRD)).await.unwrap();
        tx.append_event(B, at(20), &done(GADGET)).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let read = tx
            .events_of_kinds(
                A,
                &["completed", "settings_changed"],
                (at(5), at(40)),
                None,
                10,
            )
            .await
            .unwrap();
        let kinds: Vec<EventKind> = read.iter().map(|event| event.kind.clone()).collect();
        assert_eq!(
            kinds,
            [done(FIRST), changed.clone(), done(SECOND)],
            "in log order, from the first time on and before the last"
        );
        assert!(read.windows(2).all(|pair| pair[0].id < pair[1].id));
        let only = tx
            .events_of_kinds(A, &["settings_changed"], (at(0), at(100)), None, 10)
            .await
            .unwrap();
        assert_eq!(only.len(), 1);
        let few = tx
            .events_of_kinds(A, &["completed"], (at(0), at(100)), None, 2)
            .await
            .unwrap();
        assert_eq!(few.len(), 2);
        let rest = tx
            .events_of_kinds(
                A,
                &["completed"],
                (at(0), at(100)),
                few.last().map(|event| event.id),
                2,
            )
            .await
            .unwrap();
        let rest: Vec<EventKind> = rest.into_iter().map(|event| event.kind).collect();
        assert_eq!(
            rest,
            [done(THIRD)],
            "the next page starts after the last one read"
        );
        assert!(
            tx.events_of_kinds(A, &[], (at(0), at(100)), None, 10)
                .await
                .unwrap()
                .is_empty()
        );
    }

    async fn a_reading_transaction_sees_what_was_committed_holds_no_writer_up_and_cannot_commit(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut reading = store.read().await.unwrap();
        assert!(reading.project(A).await.unwrap().is_some());
        let mut writer = tokio::time::timeout(std::time::Duration::from_secs(2), store.begin())
            .await
            .expect("a writer opens while a reader is open")
            .unwrap();
        writer
            .insert_project(&project(ProjectId(3), "tools"))
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), writer.commit())
            .await
            .expect("and commits while it is open")
            .unwrap();
        assert!(
            reading.project(ProjectId(3)).await.unwrap().is_none(),
            "the reader keeps the state it started from"
        );
        assert!(matches!(
            reading.commit().await,
            Err(StoreError::Backend(_))
        ));
        let mut later = store.read().await.unwrap();
        assert!(later.project(ProjectId(3)).await.unwrap().is_some());
    }

    fn address(kind: ChannelKind, text: &str) -> ChannelAddress {
        ChannelAddress::parse(kind, text).unwrap()
    }

    fn code(text: &str) -> TokenHash {
        TokenHash::new(text.to_owned())
    }

    /// A channel the member confirmed `seconds` after the epoch, its code drawn a second before.
    fn confirmed(member: MemberId, kind: ChannelKind, text: &str, seconds: i64) -> ChannelRecord {
        ChannelRecord {
            member,
            kind,
            state: ChannelState::Confirmed {
                address: address(kind, text),
                at: at(seconds),
                signs_in: false,
            },
            created_at: at(seconds - 1),
        }
    }

    /// A Telegram link waiting for its code, which stops being valid at `expires`.
    fn pending_link(member: MemberId, hash: &str, expires: i64) -> ChannelRecord {
        ChannelRecord {
            member,
            kind: ChannelKind::Telegram,
            state: ChannelState::Pending {
                address: None,
                code: code(hash),
                expires_at: at(expires),
                tries_used: 0,
            },
            created_at: at(expires - 900),
        }
    }

    /// An email channel waiting for the code sent to it.
    fn pending_email(member: MemberId, text: &str, hash: &str, expires: i64) -> ChannelRecord {
        ChannelRecord {
            member,
            kind: ChannelKind::Email,
            state: ChannelState::Pending {
                address: Some(address(ChannelKind::Email, text)),
                code: code(hash),
                expires_at: at(expires),
                tries_used: 2,
            },
            created_at: at(expires - 900),
        }
    }

    /// A pending notification of the message `subject` to `member`.
    fn notification(
        id: u64,
        member: MemberId,
        subject: u64,
        thread: ThreadId,
        created: i64,
    ) -> NotificationRecord {
        NotificationRecord {
            id: NotificationId(id),
            member,
            subject: NotifySubject::Message(MessageId(subject)),
            thread,
            created_at: at(created),
            state: NotificationState::Pending,
        }
    }

    fn pending_send(notification: u64, kind: ChannelKind, next: i64) -> SendRecord {
        SendRecord {
            notification: NotificationId(notification),
            kind,
            state: SendState::Pending,
            attempts: 0,
            next_attempt_at: at(next),
        }
    }

    fn sent(notification: u64, kind: ChannelKind, batch: u64, seconds: i64) -> SendRecord {
        SendRecord {
            state: SendState::Sent {
                at: at(seconds),
                batch: BatchId(batch),
            },
            attempts: 1,
            ..pending_send(notification, kind, seconds)
        }
    }

    /// The seeded projects with a conversation each: thread 81 in `widgets`, started by bob, with
    /// messages 91 and 92; thread 83 in `gadgets`, started by dave, with message 95.
    async fn seed_conversations(store: &Arc<dyn Store>) -> (ThreadRecord, ThreadRecord) {
        seed(store).await;
        let widgets = thread(ThreadId(81), BOB, None, 60);
        let gadgets = thread(ThreadId(83), DAVE, None, 60);
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &widgets).await.unwrap();
        tx.insert_thread(B, &gadgets).await.unwrap();
        for id in [91, 92] {
            tx.insert_message(A, &message(id, widgets.id, BOB, 61))
                .await
                .unwrap();
        }
        tx.insert_message(B, &message(95, gadgets.id, DAVE, 61))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (widgets, gadgets)
    }

    async fn a_channel_is_one_per_member_and_kind_and_keeps_its_state(store: Arc<dyn Store>) {
        seed(&store).await;
        let email = pending_email(ALICE, "alice@example.com", "code-email", 900);
        let link = pending_link(ALICE, "code-link", 900);
        let slack = ChannelRecord {
            member: ALICE,
            kind: ChannelKind::Slack,
            state: ChannelState::Broken {
                address: address(ChannelKind::Slack, "U0ALICE01"),
                at: at(50),
                reason: "refused address".to_owned(),
            },
            created_at: at(10),
        };
        let mut tx = store.begin().await.unwrap();
        for channel in [&email, &link, &slack] {
            tx.put_channel(A, channel).await.unwrap();
        }
        tx.put_channel(A, &confirmed(BOB, ChannelKind::Slack, "U0BOB0001", 20))
            .await
            .unwrap();
        tx.put_channel(
            B,
            &confirmed(DAVE, ChannelKind::Email, "dave@example.com", 20),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.channels_of(A, ALICE).await.unwrap(),
            [email.clone(), slack.clone(), link],
            "ordered by the kind's key"
        );
        assert!(tx.channels_of(B, ALICE).await.unwrap().is_empty());
        let linked = confirmed(ALICE, ChannelKind::Telegram, "4242", 60);
        tx.put_channel(A, &linked).await.unwrap();
        assert!(
            tx.delete_channel(A, ALICE, ChannelKind::Email)
                .await
                .unwrap()
        );
        assert!(
            !tx.delete_channel(A, ALICE, ChannelKind::Email)
                .await
                .unwrap(),
            "nothing is left to delete"
        );
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.channels_of(A, ALICE).await.unwrap(),
            [slack, linked],
            "a channel set again replaces the one of its kind"
        );
        assert_eq!(tx.delete_channels_of(A, ALICE).await.unwrap(), 2);
        assert!(tx.channels_of(A, ALICE).await.unwrap().is_empty());
        assert_eq!(tx.channels_of(A, BOB).await.unwrap().len(), 1);
        assert_eq!(tx.channels_of(B, DAVE).await.unwrap().len(), 1);
    }

    async fn when_a_code_was_last_drawn_is_kept_per_member_and_kind_past_its_channel(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.put_channel(
            A,
            &pending_email(ALICE, "alice@example.com", "code-email", 900),
        )
        .await
        .unwrap();
        tx.record_code_drawn(A, ALICE, ChannelKind::Email, at(10))
            .await
            .unwrap();
        tx.record_code_drawn(A, ALICE, ChannelKind::Slack, at(20))
            .await
            .unwrap();
        tx.record_code_drawn(A, BOB, ChannelKind::Email, at(30))
            .await
            .unwrap();
        tx.record_code_drawn(B, DAVE, ChannelKind::Email, at(40))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert!(
            tx.delete_channel(A, ALICE, ChannelKind::Email)
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.code_drawn_at(A, ALICE, ChannelKind::Email)
                .await
                .unwrap(),
            Some(at(10)),
            "the moment outlives the channel"
        );
        assert_eq!(
            tx.code_drawn_at(A, ALICE, ChannelKind::Slack)
                .await
                .unwrap(),
            Some(at(20))
        );
        assert_eq!(
            tx.code_drawn_at(A, ALICE, ChannelKind::Telegram)
                .await
                .unwrap(),
            None,
            "per kind"
        );
        assert_eq!(
            tx.code_drawn_at(A, BOB, ChannelKind::Email).await.unwrap(),
            Some(at(30)),
            "per member"
        );
        tx.record_code_drawn(A, ALICE, ChannelKind::Email, at(70))
            .await
            .unwrap();
        assert!(
            tx.forget_code_drawn(A, ALICE, ChannelKind::Slack)
                .await
                .unwrap()
        );
        assert!(
            !tx.forget_code_drawn(A, ALICE, ChannelKind::Slack)
                .await
                .unwrap(),
            "nothing is left to forget"
        );
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.code_drawn_at(A, ALICE, ChannelKind::Email)
                .await
                .unwrap(),
            Some(at(70)),
            "a later code replaces the moment"
        );
        assert_eq!(
            tx.code_drawn_at(A, ALICE, ChannelKind::Slack)
                .await
                .unwrap(),
            None
        );
        tx.delete_channels_of(A, BOB).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.code_drawn_at(A, BOB, ChannelKind::Email).await.unwrap(),
            None,
            "it goes with the member's channels"
        );
        assert_eq!(
            tx.code_drawn_at(A, ALICE, ChannelKind::Email)
                .await
                .unwrap(),
            Some(at(70))
        );
        assert_eq!(
            tx.code_drawn_at(B, DAVE, ChannelKind::Email).await.unwrap(),
            Some(at(40))
        );
    }

    async fn members_count_from_their_earliest_confirmed_channel_and_projects_once_one_is_confirmed(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.put_channel(A, &confirmed(ALICE, ChannelKind::Slack, "U0ALICE01", 30))
            .await
            .unwrap();
        tx.put_channel(
            A,
            &confirmed(ALICE, ChannelKind::Email, "alice@example.com", 20),
        )
        .await
        .unwrap();
        tx.put_channel(A, &pending_link(ALICE, "code-alice", 900))
            .await
            .unwrap();
        let broken = ChannelRecord {
            member: BOB,
            kind: ChannelKind::Slack,
            state: ChannelState::Broken {
                address: address(ChannelKind::Slack, "U0BOB0001"),
                at: at(15),
                reason: "refused address".to_owned(),
            },
            created_at: at(5),
        };
        tx.put_channel(A, &broken).await.unwrap();
        tx.put_channel(A, &pending_email(BOB, "bob@example.com", "code-bob", 900))
            .await
            .unwrap();
        tx.put_channel(B, &pending_link(DAVE, "code-dave", 900))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.members_confirmed_since(A).await.unwrap(),
            [(ALICE, at(20))],
            "a pending or a broken channel is not confirmed"
        );
        assert!(tx.members_confirmed_since(B).await.unwrap().is_empty());
        assert_eq!(tx.notify_projects().await.unwrap(), [A]);
        tx.put_channel(B, &confirmed(DAVE, ChannelKind::Telegram, "4244", 40))
            .await
            .unwrap();
        assert_eq!(tx.notify_projects().await.unwrap(), [A, B]);
    }

    async fn a_pending_link_is_found_by_its_code_in_whichever_project_holds_it(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let dave = pending_link(DAVE, "code-dave", 900);
        let mut tx = store.begin().await.unwrap();
        tx.put_channel(B, &dave).await.unwrap();
        tx.put_channel(
            A,
            &pending_email(ALICE, "alice@example.com", "code-alice", 900),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.pending_link_by_code_any_project(&code("code-dave"))
                .await
                .unwrap(),
            Some(InProject {
                project: B,
                record: dave,
            })
        );
        assert_eq!(
            tx.pending_link_by_code_any_project(&code("code-alice"))
                .await
                .unwrap(),
            None,
            "a pending email channel is no Telegram link"
        );
        assert!(
            is_duplicate(
                tx.put_channel(A, &pending_link(ALICE, "code-dave", 900))
                    .await
            ),
            "a pending code is unique across projects"
        );
        tx.put_channel(B, &confirmed(DAVE, ChannelKind::Telegram, "4244", 40))
            .await
            .unwrap();
        assert_eq!(
            tx.pending_link_by_code_any_project(&code("code-dave"))
                .await
                .unwrap(),
            None,
            "a confirmed link is not found by the code that confirmed it"
        );
    }

    async fn expired_pending_channels_go_and_only_an_unexpired_link_keeps_links_pending(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let email = pending_email(ALICE, "alice@example.com", "code-email", 1200);
        let mut tx = store.begin().await.unwrap();
        tx.put_channel(A, &pending_link(ALICE, "code-alice", 900))
            .await
            .unwrap();
        tx.put_channel(A, &email).await.unwrap();
        tx.put_channel(A, &confirmed(BOB, ChannelKind::Slack, "U0BOB0001", 20))
            .await
            .unwrap();
        tx.put_channel(B, &pending_link(DAVE, "code-dave", 300))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert!(
            tx.unexpired_link_pending_any_project(at(899))
                .await
                .unwrap()
        );
        assert!(
            !tx.unexpired_link_pending_any_project(at(900))
                .await
                .unwrap(),
            "a code stops being valid when it expires, and a pending email channel is no link"
        );
        assert_eq!(
            tx.delete_expired_pending_channels(A, at(900))
                .await
                .unwrap(),
            1
        );
        assert_eq!(tx.channels_of(A, ALICE).await.unwrap(), [email]);
        assert_eq!(tx.channels_of(A, BOB).await.unwrap().len(), 1);
        assert_eq!(
            tx.channels_of(B, DAVE).await.unwrap().len(),
            1,
            "another project's expired link is its own retention's"
        );
    }

    async fn a_notification_is_one_per_member_and_subject_and_keeps_its_state(
        store: Arc<dyn Store>,
    ) {
        let (widgets, _) = seed_conversations(&store).await;
        let urgent = notification(101, ALICE, 91, widgets.id, 70);
        let escalated = NotificationRecord {
            subject: NotifySubject::Escalation(MessageId(92)),
            ..notification(102, BOB, 92, widgets.id, 71)
        };
        let bobs = notification(104, BOB, 91, widgets.id, 73);
        let mut tx = store.begin().await.unwrap();
        assert!(tx.insert_notification(A, &urgent).await.unwrap());
        assert!(tx.insert_notification(A, &escalated).await.unwrap());
        assert!(
            !tx.insert_notification(A, &notification(103, ALICE, 91, widgets.id, 72))
                .await
                .unwrap(),
            "a second notification of the same subject to the same member is no new one"
        );
        assert!(tx.insert_notification(A, &bobs).await.unwrap());
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.notification(A, NotificationId(103)).await.unwrap(), None);
        assert_eq!(
            tx.notification(A, NotificationId(101)).await.unwrap(),
            Some(urgent.clone())
        );
        assert!(
            tx.has_notification(A, ALICE, NotifySubject::Message(MessageId(91)))
                .await
                .unwrap()
        );
        assert!(
            !tx.has_notification(A, ALICE, NotifySubject::Escalation(MessageId(92)))
                .await
                .unwrap()
        );
        assert!(
            !tx.has_notification(B, ALICE, NotifySubject::Message(MessageId(91)))
                .await
                .unwrap()
        );
        assert_eq!(
            tx.pending_notifications(A).await.unwrap(),
            [urgent.clone(), escalated.clone(), bobs.clone()]
        );
        let withdrawn = NotificationState::Withdrawn { at: at(80) };
        let done = NotificationState::Done { at: at(81) };
        assert!(
            tx.set_notification_state(A, urgent.id, withdrawn)
                .await
                .unwrap()
        );
        assert!(
            tx.set_notification_state(A, escalated.id, done)
                .await
                .unwrap()
        );
        assert!(
            !tx.set_notification_state(A, NotificationId(999), done)
                .await
                .unwrap()
        );
        assert!(
            !tx.set_notification_state(B, bobs.id, done).await.unwrap(),
            "another project's notification is not reached"
        );
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.notification(A, urgent.id).await.unwrap(),
            Some(NotificationRecord {
                state: withdrawn,
                ..urgent
            })
        );
        assert_eq!(
            tx.notification(A, escalated.id).await.unwrap(),
            Some(NotificationRecord {
                state: done,
                ..escalated
            })
        );
        assert_eq!(tx.pending_notifications(A).await.unwrap(), [bobs]);
        assert!(
            !tx.insert_notification(A, &notification(105, ALICE, 91, widgets.id, 90))
                .await
                .unwrap(),
            "a settled notification still holds its subject"
        );
    }

    async fn a_notification_that_leaves_pending_takes_its_pending_sends_and_keeps_what_was_sent(
        store: Arc<dyn Store>,
    ) {
        let (widgets, _) = seed_conversations(&store).await;
        let mut tx = store.begin().await.unwrap();
        for id in [101, 102, 103] {
            tx.insert_notification(A, &notification(id, ALICE, id, widgets.id, 70))
                .await
                .unwrap();
            tx.insert_send(A, &pending_send(id, ChannelKind::Slack, 80))
                .await
                .unwrap();
        }
        let earlier = sent(101, ChannelKind::Email, 1, 75);
        tx.insert_send(A, &earlier).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        for (id, state) in [
            (101, NotificationState::Withdrawn { at: at(90) }),
            (102, NotificationState::Done { at: at(90) }),
            (103, NotificationState::Pending),
        ] {
            tx.set_notification_state(A, NotificationId(id), state)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.sends_of(A, NotificationId(101)).await.unwrap(),
            [earlier]
        );
        assert!(
            tx.sends_of(A, NotificationId(102))
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            tx.sends_of(A, NotificationId(103)).await.unwrap(),
            [pending_send(103, ChannelKind::Slack, 80)],
            "a notification still pending keeps its sends"
        );
    }

    async fn a_send_is_one_per_notification_and_kind_and_keeps_its_state(store: Arc<dyn Store>) {
        let (widgets, _) = seed_conversations(&store).await;
        let slack = pending_send(101, ChannelKind::Slack, 80);
        let email = pending_send(101, ChannelKind::Email, 80);
        let telegram = pending_send(101, ChannelKind::Telegram, 85);
        let mut tx = store.begin().await.unwrap();
        tx.insert_notification(A, &notification(101, ALICE, 91, widgets.id, 70))
            .await
            .unwrap();
        assert!(tx.insert_send(A, &slack).await.unwrap());
        assert!(
            !tx.insert_send(
                A,
                &SendRecord {
                    attempts: 3,
                    ..pending_send(101, ChannelKind::Slack, 99)
                }
            )
            .await
            .unwrap(),
            "a notification has one send per kind of channel"
        );
        assert!(tx.insert_send(A, &email).await.unwrap());
        assert!(tx.insert_send(A, &telegram).await.unwrap());
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.sends_of(A, NotificationId(101)).await.unwrap(),
            [email.clone(), slack.clone(), telegram.clone()],
            "ordered by the kind's key"
        );
        let delivered = sent(101, ChannelKind::Slack, 7, 81);
        let failed = SendRecord {
            state: SendState::Failed {
                at: at(82),
                reason: "http 503".to_owned(),
            },
            attempts: 6,
            next_attempt_at: at(82),
            ..email
        };
        let retried = SendRecord {
            attempts: 1,
            next_attempt_at: at(145),
            ..telegram
        };
        assert!(tx.update_send(A, &delivered).await.unwrap());
        assert!(tx.update_send(A, &failed).await.unwrap());
        assert!(tx.update_send(A, &retried).await.unwrap());
        assert!(
            !tx.update_send(A, &pending_send(999, ChannelKind::Slack, 80))
                .await
                .unwrap()
        );
        assert!(!tx.update_send(B, &delivered).await.unwrap());
        assert_eq!(
            tx.sends_of(A, NotificationId(101)).await.unwrap(),
            [failed.clone(), delivered.clone(), retried.clone()]
        );
        tx.delete_send(A, NotificationId(101), ChannelKind::Telegram)
            .await
            .unwrap();
        assert!(
            !tx.update_send(A, &retried).await.unwrap(),
            "a send that is gone is not made again"
        );
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.sends_of(A, NotificationId(101)).await.unwrap(),
            [failed, delivered]
        );
        assert!(
            tx.sends_of(B, NotificationId(101))
                .await
                .unwrap()
                .is_empty()
        );
    }

    async fn due_send_groups_come_oldest_first_bounded_by_group_and_each_is_read_whole(
        store: Arc<dyn Store>,
    ) {
        use ChannelKind::{Email, Slack, Telegram};

        let (widgets, gadgets) = seed_conversations(&store).await;
        let mut tx = store.begin().await.unwrap();
        for (id, member) in [(101, ALICE), (102, ALICE), (103, BOB), (106, ALICE)] {
            tx.insert_notification(A, &notification(id, member, id, widgets.id, 70))
                .await
                .unwrap();
        }
        tx.insert_notification(
            A,
            &NotificationRecord {
                state: NotificationState::Done { at: at(75) },
                ..notification(104, BOB, 104, widgets.id, 70)
            },
        )
        .await
        .unwrap();
        tx.insert_notification(B, &notification(105, DAVE, 105, gadgets.id, 70))
            .await
            .unwrap();
        for send in [
            pending_send(101, Slack, 120),
            pending_send(101, Email, 100),
            pending_send(102, Slack, 100),
            pending_send(103, Slack, 100),
            sent(103, Email, 1, 60),
            pending_send(104, Slack, 50),
            pending_send(106, Telegram, 150),
            pending_send(106, Slack, 151),
        ] {
            tx.insert_send(A, &send).await.unwrap();
        }
        for send in [
            pending_send(105, Email, 90),
            pending_send(105, Telegram, 100),
        ] {
            tx.insert_send(B, &send).await.unwrap();
        }
        tx.commit().await.unwrap();

        let group = |project, member, kind| SendGroup {
            project,
            member,
            kind,
        };
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.due_send_groups_any_project(at(150), 10).await.unwrap(),
            [
                group(B, DAVE, Email),
                group(A, ALICE, Email),
                group(A, ALICE, Slack),
                group(A, BOB, Slack),
                group(B, DAVE, Telegram),
                group(A, ALICE, Telegram),
            ],
            "by the earliest due send, then project, member and kind; a send due at the moment is \
             due; a send of a settled notification, a sent one and a later one are not"
        );
        assert_eq!(
            tx.due_send_groups_any_project(at(150), 3).await.unwrap(),
            [
                group(B, DAVE, Email),
                group(A, ALICE, Email),
                group(A, ALICE, Slack),
            ],
            "the bound counts groups, not sends"
        );
        let second = notification(102, ALICE, 102, widgets.id, 70);
        let first = notification(101, ALICE, 101, widgets.id, 70);
        assert_eq!(
            tx.due_sends_of(A, ALICE, Slack, at(150)).await.unwrap(),
            [
                DueSend {
                    send: pending_send(102, Slack, 100),
                    notification: second,
                    thread: widgets.clone(),
                },
                DueSend {
                    send: pending_send(101, Slack, 120),
                    notification: first,
                    thread: widgets,
                },
            ],
            "every due send of the group, oldest due first, and none due later"
        );
        let bobs: Vec<NotificationId> = tx
            .due_sends_of(A, BOB, Slack, at(150))
            .await
            .unwrap()
            .into_iter()
            .map(|due| due.notification.id)
            .collect();
        assert_eq!(bobs, [NotificationId(103)]);
        assert!(
            tx.due_sends_of(B, ALICE, Slack, at(150))
                .await
                .unwrap()
                .is_empty()
        );
    }

    async fn sent_times_are_one_per_batch_and_a_members_pending_sends_go_by_channel(
        store: Arc<dyn Store>,
    ) {
        use ChannelKind::{Email, Slack};

        let (widgets, _) = seed_conversations(&store).await;
        let mut tx = store.begin().await.unwrap();
        for id in [101, 102, 103, 104, 106, 107] {
            tx.insert_notification(A, &notification(id, ALICE, id, widgets.id, 5))
                .await
                .unwrap();
        }
        for id in [105, 108] {
            tx.insert_notification(A, &notification(id, BOB, id, widgets.id, 5))
                .await
                .unwrap();
        }
        let failed = SendRecord {
            state: SendState::Failed {
                at: at(25),
                reason: "timeout".to_owned(),
            },
            ..pending_send(104, Slack, 25)
        };
        for send in [
            sent(101, Slack, 1, 10),
            sent(102, Slack, 1, 10),
            sent(103, Slack, 2, 20),
            failed,
            sent(101, Email, 3, 15),
            sent(105, Slack, 4, 12),
            pending_send(106, Slack, 30),
            pending_send(107, Email, 30),
            pending_send(108, Slack, 30),
        ] {
            tx.insert_send(A, &send).await.unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.sent_batches_since(A, ALICE, Slack, at(10))
                .await
                .unwrap(),
            [at(10), at(20)],
            "one time for each batch sent on the channel from the moment on"
        );
        assert_eq!(
            tx.sent_batches_since(A, ALICE, Slack, at(11))
                .await
                .unwrap(),
            [at(20)]
        );
        assert!(
            tx.sent_batches_since(B, ALICE, Slack, at(0))
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            tx.delete_pending_sends_of(A, ALICE, Slack).await.unwrap(),
            1
        );
        assert!(
            tx.sends_of(A, NotificationId(106))
                .await
                .unwrap()
                .is_empty()
        );
        for (id, what) in [
            (107, "her pending send on another channel"),
            (108, "another member's pending send"),
            (103, "her sent send"),
        ] {
            assert_eq!(
                tx.sends_of(A, NotificationId(id)).await.unwrap().len(),
                1,
                "{what} stays"
            );
        }
    }

    async fn raised_messages_are_the_high_and_urgent_of_a_window_with_their_grant_and_escalation(
        store: Arc<dyn Store>,
    ) {
        seed(&store).await;
        let to_bob = ThreadRecord {
            recipients: Recipients::members([BOB].into()).unwrap(),
            ..thread(ThreadId(81), ALICE, Some(FIRST), 60)
        };
        let raised = |id, author, importance, created| MessageRecord {
            importance,
            ..message(id, to_bob.id, author, created)
        };
        let high = raised(92, ALICE, Importance::High, 100);
        let asks = raised(93, BOB, Importance::Urgent, 110);
        let escalated = system_message(94, to_bob.id, 120);
        let mut tx = store.begin().await.unwrap();
        tx.insert_thread(A, &to_bob).await.unwrap();
        for record in [
            raised(91, ALICE, Importance::Normal, 150),
            high.clone(),
            asks.clone(),
            escalated.clone(),
            raised(95, ALICE, Importance::High, 200),
            raised(96, ALICE, Importance::Urgent, 99),
        ] {
            tx.insert_message(A, &record).await.unwrap();
        }
        tx.insert_asked_grant(A, &asked_grant(93, BOB, FIRST, "default:billing", ALICE))
            .await
            .unwrap();
        tx.settle_asked_grant(A, MessageId(93), at(115))
            .await
            .unwrap();
        tx.insert_escalation(
            A,
            &EscalationRecord {
                arbiters: [ALICE, BOB].into(),
                ..escalation(94, to_bob.id, 120)
            },
        )
        .await
        .unwrap();
        tx.insert_ack(A, &ack(94, ALICE, 125)).await.unwrap();
        tx.insert_thread(B, &thread(ThreadId(83), DAVE, None, 60))
            .await
            .unwrap();
        tx.insert_message(
            B,
            &MessageRecord {
                importance: Importance::High,
                ..message(97, ThreadId(83), DAVE, 150)
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.read().await.unwrap();
        let candidate = |message, asks_grant, escalation_arbiters| RaisedMessage {
            message,
            thread: to_bob.clone(),
            asks_grant,
            escalation_arbiters,
        };
        assert_eq!(
            tx.raised_messages(A, at(100), at(200)).await.unwrap(),
            [
                candidate(high, false, None),
                candidate(asks, true, None),
                candidate(escalated, false, Some([ALICE, BOB].into())),
            ],
            "oldest first from the window's start up to its end; a normal message, one outside \
             the window and another project's are left out; a settled request and a settled \
             escalation are still reported"
        );
    }

    async fn settled_notifications_go_with_their_sends_before_a_time_and_pending_ones_stay(
        store: Arc<dyn Store>,
    ) {
        let (widgets, gadgets) = seed_conversations(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.insert_notification(
            A,
            &NotificationRecord {
                state: NotificationState::Withdrawn { at: at(10) },
                ..notification(101, ALICE, 101, widgets.id, 5)
            },
        )
        .await
        .unwrap();
        tx.insert_send(A, &sent(101, ChannelKind::Slack, 1, 8))
            .await
            .unwrap();
        tx.insert_notification(
            A,
            &NotificationRecord {
                state: NotificationState::Done { at: at(20) },
                ..notification(102, ALICE, 102, widgets.id, 5)
            },
        )
        .await
        .unwrap();
        tx.insert_notification(A, &notification(103, ALICE, 103, widgets.id, 0))
            .await
            .unwrap();
        tx.insert_notification(
            B,
            &NotificationRecord {
                state: NotificationState::Done { at: at(5) },
                ..notification(105, DAVE, 105, gadgets.id, 0)
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.delete_settled_notifications_before(A, at(20))
                .await
                .unwrap(),
            1
        );
        tx.commit().await.unwrap();
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.notification(A, NotificationId(101)).await.unwrap(), None);
        assert!(
            tx.sends_of(A, NotificationId(101))
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            tx.notification(A, NotificationId(102))
                .await
                .unwrap()
                .is_some(),
            "settled at the moment itself, so not before it"
        );
        assert!(
            tx.notification(A, NotificationId(103))
                .await
                .unwrap()
                .is_some(),
            "a pending notification is never pruned, however old"
        );
        assert!(
            tx.notification(B, NotificationId(105))
                .await
                .unwrap()
                .is_some()
        );
    }

    async fn a_notify_row_naming_a_missing_record_fails_the_commit(store: Arc<dyn Store>) {
        let (widgets, _) = seed_conversations(&store).await;
        let mut tx = store.begin().await.unwrap();
        tx.put_channel(
            A,
            &confirmed(MemberId(99), ChannelKind::Slack, "U0NOBODY1", 20),
        )
        .await
        .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a channel of no member"
        );
        let mut tx = store.begin().await.unwrap();
        tx.record_code_drawn(A, MemberId(99), ChannelKind::Slack, at(20))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a code drawn for no member"
        );
        let mut tx = store.begin().await.unwrap();
        tx.insert_notification(A, &notification(101, ALICE, 91, ThreadId(99), 70))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a notification of no thread"
        );
        let mut tx = store.begin().await.unwrap();
        tx.insert_notification(A, &notification(101, MemberId(99), 91, widgets.id, 70))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a notification to no member"
        );
        let mut tx = store.begin().await.unwrap();
        tx.insert_send(A, &pending_send(999, ChannelKind::Slack, 80))
            .await
            .unwrap();
        assert!(
            matches!(tx.commit().await, Err(StoreError::Backend(_))),
            "a send of no notification"
        );
    }
}
