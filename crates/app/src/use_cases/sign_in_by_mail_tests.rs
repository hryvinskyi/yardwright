use time::Duration;

use yw_domain::notify::{ChannelKind, SendFailureKind};
use yw_domain::project::ProjectSlug;

use super::*;
use crate::fakes::FakeMailer;
use crate::ports::{FailureReason, SendFailure};
use crate::use_cases::testing::Env;
use crate::use_cases::testing::log::Log;
use crate::use_cases::{ChannelStanding, Chosen, ManageChannels};

const PAGE: &str = "/ui/enter?by=mail";

/// A project on a server that sends mail.
struct World {
    env: Env,
    deps: Dependencies,
    mailer: Arc<FakeMailer>,
    tickets: Arc<SignInTickets>,
    by_mail: SignInByMail,
}

impl World {
    async fn new() -> Self {
        let env = Env::new().await;
        let mailer = Arc::new(FakeMailer::default());
        let deps = Dependencies {
            mailer: Some(mailer.clone()),
            public_url: Some(PublicUrl::parse("https://yw.example.com").unwrap()),
            ..env.deps.clone()
        };
        let tickets = Arc::new(SignInTickets::new(&deps));
        let by_mail = SignInByMail::new(&deps, tickets.clone());
        Self {
            env,
            deps,
            mailer,
            tickets,
            by_mail,
        }
    }

    async fn ask(&self, address: &str) {
        let address = MailAddress::parse(address).unwrap();
        self.by_mail.ask(&address, PAGE).await.unwrap();
    }

    /// Where the letters went, oldest first.
    fn went_to(&self) -> Vec<String> {
        let sent = self.mailer.sent();
        sent.iter().map(|one| one.to.as_str().to_owned()).collect()
    }
}

/// The ticket of the link in a letter.
fn ticket_in(letter: &Letter) -> String {
    let link = format!("https://yw.example.com{PAGE}#");
    let (_, after) = letter.body.split_once(&link).unwrap();
    after.lines().next().unwrap().to_owned()
}

#[tokio::test]
async fn a_link_goes_to_the_address_as_its_member_wrote_it_and_signs_that_member_in() {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    world.env.signs_in_by(bob, "bob@example.com").await;
    let carol = world.env.admin_of("globex", "carol").await;
    world.env.signs_in_by(&carol, "BOB@example.com").await;
    world.ask("Bob@Example.com").await;

    let mut sent = world.mailer.sent();
    sent.sort_by(|one, other| other.to.as_str().cmp(one.to.as_str()));
    let [to_bob, to_carol] = sent.try_into().unwrap();
    for (letter, address, who) in [
        (to_bob, "bob@example.com", bob),
        (to_carol, "BOB@example.com", &carol),
    ] {
        assert_eq!(letter.to.as_str(), address);
        let let_in = world.tickets.look(&ticket_in(&letter)).await.unwrap();
        assert_eq!(let_in.members, std::slice::from_ref(who));
        for private in ["widgets", "globex", "carol", "CAROL"] {
            assert!(!letter.body.contains(private), "{private}: {}", letter.body);
        }
        assert!(
            letter.body.contains("until 1970-01-01 00:15 UTC"),
            "{}",
            letter.body
        );
    }
}

#[tokio::test]
async fn no_link_goes_to_an_address_that_signs_nobody_in_or_from_a_server_that_does_not_offer_it() {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    world.ask("bob@example.com").await;
    world.env.signs_in_by(bob, "bob@example.com").await;
    world.ask("mallory@example.com").await;
    assert_eq!(world.went_to(), Vec::<String>::new());

    let bob_signs_in = |deps: Dependencies| {
        let tickets = Arc::new(SignInTickets::new(&deps));
        SignInByMail::new(&deps, tickets)
    };
    let address = MailAddress::parse("bob@example.com").unwrap();
    for deps in [
        Dependencies {
            mail_sign_in: false,
            ..world.deps.clone()
        },
        Dependencies {
            public_url: None,
            ..world.deps.clone()
        },
    ] {
        let off = bob_signs_in(deps);
        assert!(!off.is_offered());
        off.ask(&address, PAGE).await.unwrap();
    }
    assert_eq!(world.went_to(), Vec::<String>::new());

    assert!(world.by_mail.is_offered());
    world.ask("bob@example.com").await;
    assert_eq!(world.went_to(), ["bob@example.com"]);
}

#[tokio::test]
async fn an_address_that_was_just_written_to_gets_no_second_letter_and_others_get_theirs() {
    let world = World::new().await;
    world
        .env
        .signs_in_by(&world.env.bob.actor, "bob@example.com")
        .await;
    world
        .env
        .signs_in_by(&world.env.alice.actor, "alice@example.com")
        .await;
    world.ask("bob@example.com").await;
    world.env.advance(Duration::seconds(59));
    world.ask("bob@example.com").await;
    world.ask("alice@example.com").await;
    assert_eq!(world.went_to(), ["bob@example.com", "alice@example.com"]);
    world.env.advance(Duration::seconds(1));
    world.ask("bob@example.com").await;
    assert_eq!(world.went_to().len(), 3);

    world.env.advance(Duration::seconds(59 * 60 + 59));
    assert_eq!(world.by_mail.forget(), 1, "alice's letter is an hour old");
    world.env.advance(Duration::seconds(1));
    assert_eq!(world.by_mail.forget(), 1);
}

#[tokio::test]
async fn a_letter_the_mail_server_is_too_busy_for_goes_a_little_later() {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    world.env.signs_in_by(bob, "bob@example.com").await;
    world.mailer.be_busy_for(2);
    let asked_at = world.env.now();
    world.ask("bob@example.com").await;
    let [letter] = world.mailer.sent().try_into().unwrap();
    let waited = world.env.now() - asked_at;
    assert!(waited >= Duration::seconds(20), "it went after {waited}");
    let let_in = world.tickets.look(&ticket_in(&letter)).await.unwrap();
    assert_eq!(let_in.members, std::slice::from_ref(bob));
}

#[tokio::test]
async fn a_letter_that_may_have_arrived_goes_once_and_its_link_works() {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    world.env.signs_in_by(bob, "bob@example.com").await;
    world.mailer.answer_no_more();
    world.ask("bob@example.com").await;
    let [letter] = world.mailer.sent().try_into().unwrap();
    let let_in = world.tickets.look(&ticket_in(&letter)).await.unwrap();
    assert_eq!(let_in.members, std::slice::from_ref(bob));
}

#[tokio::test]
async fn after_the_letters_of_an_hour_the_next_goes_as_soon_as_no_link_to_the_address_works() {
    let five = async |world: &World| {
        let bob = &world.env.bob.actor;
        world.env.signs_in_by(bob, "bob@example.com").await;
        for _ in 0..5 {
            world.ask("bob@example.com").await;
            world.env.advance(Duration::minutes(1));
        }
    };
    let world = World::new().await;
    five(&world).await;
    world.ask("bob@example.com").await;
    assert_eq!(world.went_to().len(), 5, "the last link works");
    let last = ticket_in(world.mailer.sent().last().unwrap());
    let bob = Chosen {
        member: world.env.bob.actor.member,
        project: ProjectSlug::parse("widgets").unwrap(),
    };
    let signed_in = world.tickets.exchange(&last, &bob, None, None).await;
    signed_in.unwrap();
    world.ask("bob@example.com").await;
    assert_eq!(world.went_to().len(), 6, "signing in ended every link");

    let world = World::new().await;
    world.mailer.refuse(Some(SendFailure {
        kind: SendFailureKind::Permanent,
        reason: FailureReason::Refused,
    }));
    five(&world).await;
    world.mailer.refuse(None);
    world.ask("bob@example.com").await;
    assert_eq!(world.went_to(), ["bob@example.com"], "no link arrived");
}

#[tokio::test]
async fn a_letter_the_mail_server_refuses_is_told_in_the_log_without_the_address() {
    let world = World::new().await;
    world
        .env
        .signs_in_by(&world.env.bob.actor, "bob@example.com")
        .await;
    world.mailer.refuse(Some(SendFailure {
        kind: SendFailureKind::Transient,
        reason: FailureReason::Timeout,
    }));
    let log = Log::default();
    let guard = log.capture();
    world.ask("bob@example.com").await;
    drop(guard);
    let told = log.events();
    let [told] = told.as_slice() else {
        panic!("one line: {told:?}");
    };
    assert_eq!(told.field("reason"), Some("timeout"));
    assert!(!told.mentions("bob"), "{told:?}");

    let channels = ManageChannels::new(&world.deps);
    let mut channels = channels.list(&world.env.bob.actor).await.unwrap();
    channels.retain(|one| one.kind == ChannelKind::Email);
    assert!(
        matches!(
            channels.as_slice(),
            [one] if matches!(one.standing, Some(ChannelStanding::Confirmed { signs_in: true, .. }))
        ),
        "the address stays as it was: {channels:?}"
    );
}
