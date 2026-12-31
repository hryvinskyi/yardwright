//! A project for the use cases' tests: an admin, a member and an importer with their tokens and
//! sessions, under settings the test chooses.

pub(crate) mod credentials;
pub(crate) mod log;
pub(crate) mod proposals;

use time::{Duration, OffsetDateTime};

use yw_domain::event::{Event, EventKind};
use yw_domain::grant::GrantDecision;
use yw_domain::handle::Handle;
use yw_domain::ids::{ActionId, ItemId, MemberId, MessageId, ProjectId, SessionId, ThreadId};
use yw_domain::item::{ExternalRef, Title};
use yw_domain::member::Role;
use yw_domain::message::SessionLabel;
use yw_domain::notify::{ChannelAddress, ChannelKind};
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};
use yw_domain::session::HostName;
use yw_domain::settings::SettingsDocument;
use yw_domain::tracker::{Action, ActionOn, ActionPayload, ActionState, NewAction};
use yw_domain::wide::WideReason;

use crate::actor::Actor;
use crate::authority::Operator;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::fakes::Fakes;
use crate::ports::{Store, Tx};
use crate::public_url::PublicUrl;
use crate::records::{ChannelRecord, ChannelState, Moved, ProjectRecord};
use crate::token::SecretToken;
use crate::use_cases::{
    ApplySettings, Authenticate, ClaimItem, ClaimItemInput, CreateItem, CreateItemInput,
    CreateMember, CreateMemberInput, CreatedMember, InitProject, InitProjectInput, JoinInput,
    JoinProject, NewMember, RegisterSession, RegisterSessionInput, ReportedRuns, WideInput,
};
use yw_domain::member::DisplayName;
use yw_domain::project::{Ends, ProjectSlug};
use yw_domain::session::AgentLabel;

/// The instant every test starts at.
pub(crate) const START: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

/// Two areas of a single-repository project, and two hot-file rules.
pub(crate) const SETTINGS: &str = r#"{
    "stale_after": "24h",
    "edit_policy": "require-claim",
    "areas": [
        {"name": "billing", "paths": ["packages/billing/**"]},
        {"name": "search", "paths": ["packages/search/**"]}
    ],
    "hot": [
        {"paths": ["**/*.lock"], "kind": "regenerate", "note": "regenerate it"},
        {"paths": ["config/**"], "kind": "warn-shared"}
    ]
}"#;

/// A project of one tracked repository, `acme/widgets`, read by alice.
pub(crate) const TRACKED: &str = r#"{
    "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets"}],
    "tracker": {"kind": "github",
                "board": {"owner": "acme", "number": 3, "owner_type": "organization"},
                "repos": ["acme/widgets"], "default_repo": "acme/widgets",
                "reader": "alice",
                "publish": {"when": "claimed_or_severity", "min_severity": "S3"}}
}"#;

pub(crate) fn new_member(handle: &str) -> NewMember {
    NewMember {
        handle: Handle::parse(handle).unwrap(),
        display_name: DisplayName::parse(&handle.to_uppercase()).unwrap(),
        external_login: None,
    }
}

pub(crate) fn document(json: &str) -> SettingsDocument {
    serde_json::from_str(json).unwrap()
}

/// Whoever joins as `handle` from the page this digit names, in a browser nobody is signed in in.
pub(crate) fn joining(handle: &str, page: char) -> JoinInput {
    let who = new_member(handle);
    JoinInput {
        handle: who.handle,
        display_name: who.display_name,
        key: page_key(page),
        stays_signed_in: None,
    }
}

/// The key of the page this digit names.
pub(crate) fn page_key(page: char) -> SecretToken {
    SecretToken::parse(&format!("yw_{}", page.to_string().repeat(43))).unwrap()
}

/// A member with one session.
pub(crate) struct Person {
    pub(crate) actor: Actor,
    pub(crate) session: SessionId,
}

/// The project as the tests see it.
pub(crate) struct Env {
    pub(crate) fakes: Fakes,
    pub(crate) deps: Dependencies,
    pub(crate) project: ProjectId,
    pub(crate) alice: Person,
    pub(crate) bob: Person,
    pub(crate) importer: Actor,
}

impl Env {
    /// A project whose settings are the `SETTINGS` document.
    pub(crate) async fn new() -> Self {
        Self::with_settings(SETTINGS).await
    }

    /// Gives the project the [`TRACKED`] settings, as stored, so its tracker is read from now on:
    /// applying them asks for a token of the reader.
    pub(crate) async fn read_the_tracker(&self) {
        let mut tx = self.deps.store.begin().await.unwrap();
        tx.put_settings(self.project, &document(TRACKED))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A project with an admin `alice`, a member `bob` (each with a session on their own machine)
    /// and an importer, under these settings.
    pub(crate) async fn with_settings(json: &str) -> Self {
        let fakes = Fakes::new(START);
        let deps = fakes.dependencies();
        let created = InitProject::new(&deps)
            .execute(InitProjectInput {
                slug: ProjectSlug::parse("widgets").unwrap(),
                admin: new_member("alice"),
            })
            .await
            .unwrap();
        let authenticate = Authenticate::new(&deps);
        let alice = authenticate.execute(created.token.expose()).await.unwrap();
        ApplySettings::new(&deps)
            .execute(&alice, document(json))
            .await
            .unwrap();
        let create = CreateMember::new(&deps);
        let bob_token = create
            .execute(
                &alice,
                CreateMemberInput {
                    member: new_member("bob"),
                    role: Role::Member,
                },
            )
            .await
            .unwrap()
            .token;
        let importer_token = create
            .execute(
                &alice,
                CreateMemberInput {
                    member: new_member("importer"),
                    role: Role::Importer,
                },
            )
            .await
            .unwrap()
            .token;
        let bob = authenticate.execute(bob_token.expose()).await.unwrap();
        let importer = authenticate.execute(importer_token.expose()).await.unwrap();
        let alice_session = session(&deps, &alice, "laptop", "laptop/4f2a91c0").await;
        let bob_session = session(&deps, &bob, "desktop", "desktop/77aa01bc").await;
        Self {
            project: created.project.id,
            fakes,
            deps,
            alice: Person {
                actor: alice,
                session: alice_session,
            },
            bob: Person {
                actor: bob,
                session: bob_session,
            },
            importer,
        }
    }

    /// Adds a member of this handle and role, and answers them signed in.
    pub(crate) async fn signed_in(&self, handle: &str, role: Role) -> Actor {
        let input = CreateMemberInput {
            member: new_member(handle),
            role,
        };
        let created = CreateMember::new(&self.deps)
            .execute(&self.alice.actor, input)
            .await
            .unwrap();
        let authenticate = Authenticate::new(&self.deps);
        authenticate.execute(created.token.expose()).await.unwrap()
    }

    /// Sends the join of `handle` with an invitation's secret from the page this digit names.
    pub(crate) async fn joins(
        &self,
        secret: &str,
        handle: &str,
        page: char,
    ) -> Result<CreatedMember, AppError> {
        let join = JoinProject::new(&self.deps);
        join.join(secret, joining(handle, page)).await
    }

    /// The operator of the service, acting on the project.
    pub(crate) fn operator(&self) -> Operator {
        Operator::of(self.project)
    }

    /// Creates an item with this reference and title, as alice.
    pub(crate) async fn item(&self, reference: &str) -> ItemId {
        CreateItem::new(&self.deps)
            .execute(
                &self.alice.actor,
                CreateItemInput::new(
                    Some(ExternalRef::parse(reference).unwrap()),
                    Title::parse(&format!("Work on {reference}")).unwrap(),
                ),
            )
            .await
            .unwrap()
            .item
            .item
            .id
    }

    /// The project's events so far.
    pub(crate) async fn events(&self) -> Vec<Event> {
        self.fakes
            .store
            .all_events()
            .await
            .into_iter()
            .filter(|event| event.project == self.project)
            .collect()
    }

    /// The kinds of the project's events appended after the first `skip`.
    pub(crate) async fn kinds_after(&self, skip: usize) -> Vec<EventKind> {
        self.events()
            .await
            .into_iter()
            .skip(skip)
            .map(|event| event.kind)
            .collect()
    }

    /// Marks the project as moved to another server, at this address when one is given.
    pub(crate) async fn move_away(&self, to: Option<&str>) {
        move_away(&*self.deps.store, self.project, to).await;
    }

    /// Marks the project as one that `by` asked to delete just now.
    pub(crate) async fn ends(&self, by: Option<MemberId>) -> Ends {
        let ends = Ends::begun(self.now(), by);
        set_ends(&*self.deps.store, self.project, Some(ends)).await;
        ends
    }

    /// The project as it is stored.
    pub(crate) async fn stored(&self) -> ProjectRecord {
        let mut tx = self.deps.store.read().await.unwrap();
        tx.project(self.project).await.unwrap().unwrap()
    }

    /// The project's mark that it moved to another server, if it has one.
    pub(crate) async fn moved(&self) -> Option<Moved> {
        let mut tx = self.deps.store.read().await.unwrap();
        tx.project(self.project).await.unwrap().unwrap().moved
    }

    /// bob creates an item of this title: what any change of the board by a member comes to.
    pub(crate) async fn bob_writes(&self, title: &str) -> Result<(), AppError> {
        CreateItem::new(&self.deps)
            .execute(
                &self.bob.actor,
                CreateItemInput::new(None, Title::parse(title).unwrap()),
            )
            .await
            .map(drop)
    }

    /// Links a Telegram chat to the member.
    pub(crate) async fn link_chat(&self, who: &Person) {
        let at = self.deps.clock.now();
        let mut tx = self.deps.store.begin().await.unwrap();
        let chat = ChannelRecord {
            member: who.actor.member,
            kind: ChannelKind::Telegram,
            state: ChannelState::Confirmed {
                address: ChannelAddress::parse(ChannelKind::Telegram, "4242").unwrap(),
                at,
                signs_in: false,
            },
            created_at: at,
        };
        tx.put_channel(self.project, &chat).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Has a link sent to this address sign the member in, in place of whatever stood of their address.
    pub(crate) async fn signs_in_by(&self, who: &Actor, address: &str) {
        let at = self.now();
        let mail = ChannelRecord {
            member: who.member,
            kind: ChannelKind::Email,
            state: ChannelState::Confirmed {
                address: ChannelAddress::parse(ChannelKind::Email, address).unwrap(),
                at,
                signs_in: true,
            },
            created_at: at,
        };
        let mut tx = self.deps.store.begin().await.unwrap();
        tx.put_channel(who.project, &mail).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// The admin of another project on this server.
    pub(crate) async fn admin_of(&self, slug: &str, handle: &str) -> Actor {
        let input = InitProjectInput {
            slug: ProjectSlug::parse(slug).unwrap(),
            admin: new_member(handle),
        };
        let created = InitProject::new(&self.deps).execute(input).await.unwrap();
        let authenticate = Authenticate::new(&self.deps);
        authenticate.execute(created.token.expose()).await.unwrap()
    }

    /// Whether the member has a linked chat.
    pub(crate) async fn chat_linked(&self, who: &Person) -> bool {
        let mut tx = self.deps.store.begin().await.unwrap();
        let linked = tx
            .channels_of(self.project, who.actor.member)
            .await
            .unwrap();
        !linked.is_empty()
    }

    /// Moves the clock.
    pub(crate) fn advance(&self, by: Duration) {
        self.fakes.clock.advance(by);
    }

    /// The clock's time.
    pub(crate) fn now(&self) -> OffsetDateTime {
        crate::ports::Clock::now(&*self.deps.clock)
    }

    /// alice claims `#1` holding billing, and bob claims `#2` wide over billing, which announces
    /// it to alice. Answers the message that carries the announcement and its conversation.
    pub(crate) async fn announce_billing_to_alice(&self) -> (MessageId, ThreadId) {
        let held = self.item("gh:acme/widgets#1").await;
        let wide = self.item("gh:acme/widgets#2").await;
        let claim = ClaimItem::new(&self.deps);
        for (who, item, areas, wide) in [
            (&self.alice, held, vec!["billing".to_owned()], None),
            (
                &self.bob,
                wide,
                Vec::new(),
                Some(WideInput {
                    areas: vec!["billing".to_owned()],
                    reason: WideReason::parse("Upgrade the HTTP client").unwrap(),
                }),
            ),
        ] {
            claim
                .execute(
                    &who.actor,
                    ClaimItemInput {
                        branches: Default::default(),
                        item,
                        session: who.session,
                        areas,
                        wide,
                        kind: None,
                    },
                )
                .await
                .unwrap();
        }
        let mut tx = self.deps.store.begin().await.unwrap();
        let open = tx.open_wide_asks(self.project).await.unwrap();
        let [ask] = open.as_slice() else {
            panic!("one announcement to alice: {open:?}");
        };
        let message = tx
            .message(self.project, ask.message)
            .await
            .unwrap()
            .unwrap();
        (message.id, message.thread)
    }

    /// Records that yw acknowledged the announcement the message carries on its holder's behalf.
    pub(crate) async fn ack_for_holder(&self, message: MessageId, because: GrantDecision) {
        let mut tx = self.deps.store.begin().await.unwrap();
        tx.mark_wide_ask_acked_by_dibs(self.project, message, self.now(), because)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

/// Marks `project` as one to be deleted, or as kept with `None`.
pub(crate) async fn set_ends(store: &dyn Store, project: ProjectId, ends: Option<Ends>) {
    let mut tx = store.begin().await.unwrap();
    tx.set_project_ends(project, ends.as_ref()).await.unwrap();
    tx.commit().await.unwrap();
}

/// Marks `project` as moved to another server, at this address when one is given.
pub(crate) async fn move_away(store: &dyn Store, project: ProjectId, to: Option<&str>) {
    let moved = Moved {
        at: START,
        to: to.map(|address| PublicUrl::parse(address).unwrap()),
    };
    let mut tx = store.begin().await.unwrap();
    tx.set_project_moved(project, Some(&moved)).await.unwrap();
    tx.commit().await.unwrap();
}

/// A run of `who` on the item is in this state.
pub(crate) async fn runs(env: &Env, who: &Person, key: &str, item: ItemId, state: RunState) {
    let report = RunReport {
        seq: 1,
        standing: RunStanding {
            state,
            held_up: false,
            round: 1,
            checks: None,
        },
        reason: None,
        items: RunItems::new(vec![RunItem {
            item,
            claimed_at: None,
        }])
        .unwrap(),
        machine: None,
        spending: None,
        story: None,
        pipeline: None,
        sessions: None,
        began: None,
        drift: None,
    };
    let reported = ReportedRuns::new(&env.deps);
    let key = RunKey::parse(key).unwrap();
    reported.report(&who.actor, key, report).await.unwrap();
}

/// Files a write of the item's board row, as a change of the board does in its transaction.
pub(crate) async fn file_write(tx: &mut dyn Tx, project: ProjectId, item: ItemId) -> ActionId {
    let row = NewAction {
        on: ActionOn::Item(item),
        key: None,
        author: None,
        payload: ActionPayload::SetFields,
        login: None,
        held: false,
        at: START,
    };
    tx.insert_tracker_action(project, &row).await.unwrap()
}

/// Leaves one write of the project in each of these states.
pub(crate) async fn writes_in(env: &Env, states: &[ActionState]) {
    let item = env.item("gh:acme/widgets#42").await;
    let mut tx = env.deps.store.begin().await.unwrap();
    for state in states {
        let id = file_write(&mut *tx, env.project, item).await;
        let filed = tx.tracker_action(env.project, id).await.unwrap().unwrap();
        let moved = Action {
            state: *state,
            ..filed
        };
        let stored = tx.update_tracker_action(env.project, &moved, moved.version);
        assert!(stored.await.unwrap());
    }
    tx.commit().await.unwrap();
}

/// Registers a session and answers its id.
pub(crate) async fn session(
    deps: &Dependencies,
    actor: &Actor,
    host: &str,
    label: &str,
) -> SessionId {
    RegisterSession::new(deps)
        .execute(
            actor,
            RegisterSessionInput {
                host: HostName::parse(host).unwrap(),
                label: SessionLabel::parse(label).unwrap(),
                agent: AgentLabel::parse("agent").unwrap(),
                push: false,
            },
        )
        .await
        .unwrap()
        .id
}

/// The checkout a test names by `digit`: its token is the digit 32 times, so two digits are two
/// checkouts.
pub(crate) fn checkout(digit: char) -> yw_domain::session::CheckoutToken {
    yw_domain::session::CheckoutToken::parse(&digit.to_string().repeat(32)).unwrap()
}

/// The checkout `digit`, on `branch` of the project's one repository; on no branch when `branch`
/// is `None`.
pub(crate) fn in_checkout(digit: char, branch: Option<&str>) -> crate::use_cases::FromCheckout {
    crate::use_cases::FromCheckout {
        token: checkout(digit),
        branch: branch.map(|name| crate::use_cases::OnBranch {
            repo: yw_domain::repo::RepoId::implicit(),
            branch: yw_domain::radar::BranchName::parse(name).unwrap(),
        }),
    }
}
