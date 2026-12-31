use time::Duration;

use yw_domain::handle::Handle;
use yw_domain::notify::ChannelAddress;

use super::*;
use crate::fakes::{FakeMailer, RecordingSender};
use crate::ports::{ChannelRegistry, ChannelSender, Outgoing};
use crate::public_url::PublicUrl;
use crate::use_cases::testing::Env;
use crate::use_cases::{OpenUiSession, RotateToken, SignInTickets};

const BOBS: &str = "bob@example.com";

/// bob in a browser he just signed in in, on a server that sends mail.
struct World {
    env: Env,
    deps: Dependencies,
    sender: Arc<RecordingSender>,
    slack: Arc<RecordingSender>,
    mail: MailOfMember,
    token: String,
    session: String,
}

impl World {
    async fn new() -> Self {
        let env = Env::new().await;
        let sender = Arc::new(RecordingSender::new(ChannelKind::Email));
        let slack = Arc::new(RecordingSender::new(ChannelKind::Slack));
        let senders: [Arc<dyn ChannelSender>; 2] = [sender.clone(), slack.clone()];
        let deps = Dependencies {
            channels: Arc::new(ChannelRegistry::new(senders)),
            mailer: Some(Arc::new(FakeMailer::default())),
            public_url: Some(PublicUrl::parse("https://yw.example.com").unwrap()),
            ..env.deps.clone()
        };
        let mail = mail_of(&deps);
        let rotate = RotateToken::new(&deps);
        let bob = Handle::parse("bob").unwrap();
        let issued = rotate.execute(&env.alice.actor, &bob).await.unwrap();
        let token = issued.token.expose().to_owned();
        let opened = OpenUiSession::new(&deps)
            .execute(&token, None)
            .await
            .unwrap();
        Self {
            env,
            deps,
            sender,
            slack,
            mail,
            token,
            session: opened.secret.expose().to_owned(),
        }
    }

    async fn read(&self) -> MemberMail {
        self.mail
            .read(&self.env.bob.actor, &self.session)
            .await
            .unwrap()
    }

    /// Sets bob's address, which waits for its code then.
    async fn sets(&self, address: &str) {
        let bob = &self.env.bob.actor;
        let set = self.mail.set_address(bob, &self.session, address);
        set.await.unwrap();
    }

    /// The code that went to the address last.
    fn code(&self) -> String {
        code_sent_by(&self.sender)
    }
}

/// The code in what was sent on a channel last.
fn code_sent_by(sender: &RecordingSender) -> String {
    let calls = sender.calls();
    let Outgoing::Plain(text) = &calls.last().unwrap().what else {
        panic!("no code: {calls:?}");
    };
    let (_, after) = text.split_once(" is ").unwrap();
    after.chars().take(10).collect()
}

fn mail_of(deps: &Dependencies) -> MailOfMember {
    let tickets = Arc::new(SignInTickets::new(deps));
    MailOfMember::new(deps, &SignInByMail::new(deps, tickets))
}

fn code<T: std::fmt::Debug>(refused: Result<T, AppError>) -> &'static str {
    refused.unwrap_err().code()
}

#[tokio::test]
async fn a_member_who_just_signed_in_sets_the_address_confirms_it_and_lets_it_sign_them_in() {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    let nothing_yet = MemberMail {
        offered: true,
        standing: None,
        may_change: true,
    };
    assert_eq!(world.read().await, nothing_yet);
    let allow = async |address| world.mail.allow(bob, &world.session, address).await;
    assert_eq!(code(allow(BOBS).await), "no_confirmed_address");

    world.sets(BOBS).await;
    let too_early = code(allow(BOBS).await);
    assert_eq!(too_early, "no_confirmed_address", "nobody entered the code");
    world.mail.confirm(bob, &world.code()).await.unwrap();
    let at = world.env.now();
    let address = ChannelAddress::parse(ChannelKind::Email, BOBS).unwrap();
    for signs_in in [false, true, false] {
        if signs_in {
            allow(BOBS).await.unwrap();
        } else {
            world.mail.disallow(bob).await.unwrap();
        }
        world.env.advance(Duration::seconds(1));
        let confirmed = ChannelStanding::Confirmed {
            address: address.clone(),
            at,
            signs_in,
        };
        assert_eq!(world.read().await.standing, Some(confirmed));
    }
}

#[tokio::test]
async fn a_code_typed_for_the_mail_address_is_tried_on_that_address_alone() {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    let channels = ManageChannels::new(&world.deps);
    let slack = channels.set(bob, ChannelKind::Slack, Some("U0BOB0001"));
    slack.await.unwrap();
    let slacks = code_sent_by(&world.slack);
    world.sets(BOBS).await;
    for refused in [
        "confirm_wrong",
        "confirm_wrong",
        "confirm_wrong",
        "confirm_wrong",
        "confirm_exhausted",
    ] {
        assert_eq!(code(world.mail.confirm(bob, &slacks).await), refused);
    }
    let confirmed = channels.confirm(bob, &slacks).await.unwrap();
    assert_eq!(confirmed.kind, ChannelKind::Slack, "every try is left");
}

#[tokio::test]
async fn an_address_that_took_the_place_of_the_one_the_person_saw_signs_nobody_in() {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    world.env.signs_in_by(bob, BOBS).await;
    world.mail.disallow(bob).await.unwrap();
    world.sets("office@example.com").await;
    world.mail.confirm(bob, &world.code()).await.unwrap();
    let before = world.read().await;
    let seen_before = world.mail.allow(bob, &world.session, BOBS).await;
    assert_eq!(code(seen_before), "address_changed");
    assert_eq!(world.read().await, before);
}

#[tokio::test]
async fn whoever_signed_in_long_ago_takes_the_mail_back_and_gives_it_nothing_until_they_sign_in_again()
 {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    world.env.signs_in_by(bob, BOBS).await;
    world.env.advance(Duration::minutes(15));
    let before = world.read().await;
    assert!(!before.may_change);
    let elsewhere = world
        .mail
        .set_address(bob, &world.session, "eve@example.com");
    assert_eq!(code(elsewhere.await), "sign_in_again");
    assert_eq!(world.sender.calls().len(), 0);
    let allowed = world.mail.allow(bob, &world.session, BOBS).await;
    assert_eq!(code(allowed), "sign_in_again");
    assert_eq!(world.read().await, before);
    world.mail.disallow(bob).await.unwrap();

    let held = Some(world.session.as_str());
    let opening = OpenUiSession::new(&world.deps);
    let again = opening.execute(&world.token, held).await.unwrap();
    assert_eq!(again.secret.expose(), world.session);
    assert!(
        world.read().await.may_change,
        "the same session, proved anew"
    );
    world.mail.allow(bob, &world.session, BOBS).await.unwrap();
    let alices = world
        .mail
        .read(&world.env.alice.actor, &world.session)
        .await;
    assert!(
        !alices.unwrap().may_change,
        "a session proves its own member"
    );

    world.env.advance(Duration::minutes(15));
    assert!(world.mail.remove(bob).await.unwrap());
    assert_eq!(world.read().await.standing, None);
}

#[tokio::test]
async fn where_nobody_signs_in_by_mail_a_member_can_only_take_it_back() {
    let world = World::new().await;
    let bob = &world.env.bob.actor;
    world.env.signs_in_by(bob, BOBS).await;
    let off = mail_of(&Dependencies {
        mail_sign_in: false,
        ..world.deps.clone()
    });
    assert!(!off.read(bob, &world.session).await.unwrap().offered);
    let set = off
        .set_address(bob, &world.session, "robert@example.com")
        .await;
    assert_eq!(code(set), "channel_unavailable");
    let allowed = off.allow(bob, &world.session, BOBS).await;
    assert_eq!(code(allowed), "channel_unavailable");
    off.disallow(bob).await.unwrap();
    assert!(off.remove(bob).await.unwrap());
}
