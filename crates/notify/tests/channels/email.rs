//! The email channel: the mail it sends and how it reports each answer of the mail server.

use yw_app::ports::{ChannelSender, FailureReason, SendFailure};
use yw_domain::notify::{ChannelAddress, ChannelKind, SendFailureKind};
use yw_fake_endpoints::{FakeSmtp, SmtpCommand, silent, unreachable};
use yw_notify::{EmailSender, Secret, SmtpLogin, SmtpSecurity, SmtpSettings};

use crate::support::{BASE, PATH, notice, within_request_limit};

const PASSWORD: &str = "made-up-smtp-password";

fn alice() -> ChannelAddress {
    ChannelAddress::parse(ChannelKind::Email, "alice@example.com").expect("an email address")
}

fn settings(host: String, port: u16, login: Option<SmtpLogin>) -> SmtpSettings {
    SmtpSettings {
        host,
        port,
        security: SmtpSecurity::None,
        login,
        from: "yw <yw@example.com>".to_owned(),
    }
}

fn sender(smtp: &FakeSmtp) -> EmailSender {
    EmailSender::new(settings(smtp.host(), smtp.port(), None)).expect("an email sender")
}

fn login() -> SmtpLogin {
    SmtpLogin {
        user: "yw".to_owned(),
        password: Secret::new(PASSWORD),
    }
}

#[tokio::test]
async fn a_notice_is_mailed_to_the_member_with_the_title_as_subject_and_the_full_link() {
    let smtp = FakeSmtp::start().expect("an endpoint");

    let sent = sender(&smtp).send(&alice(), &notice("billing")).await;

    assert_eq!(sent, Ok(()));
    let mails = smtp.mails();
    assert_eq!(mails.len(), 1);
    let mail = &mails[0];
    assert_eq!(mail.from, "yw@example.com");
    assert_eq!(mail.to, vec!["alice@example.com".to_owned()]);
    assert!(
        mail.data
            .lines()
            .any(|line| line == "Subject: yw - acme: An urgent message from bob"),
        "{}",
        mail.data
    );
    assert!(mail.data.contains("billing"), "{}", mail.data);
    assert!(
        mail.data.contains(&format!("{BASE}{PATH}")),
        "{}",
        mail.data
    );
}

#[tokio::test]
async fn each_answer_of_the_mail_server_is_reported_as_transient_permanent_or_address_gone() {
    let gone = Err(SendFailure {
        kind: SendFailureKind::AddressGone,
        reason: FailureReason::UnknownAddress,
    });
    let refused = Err(SendFailure {
        kind: SendFailureKind::Permanent,
        reason: FailureReason::Smtp5xx,
    });
    let rows = [
        (
            SmtpCommand::Mail,
            "451 4.3.0 try again later",
            Err(SendFailure {
                kind: SendFailureKind::Transient,
                reason: FailureReason::Smtp4xx,
            }),
        ),
        // a refusal of the server's own sender breaks no member's channel
        (SmtpCommand::Mail, "550 5.7.1 sender refused", refused),
        // the recipient does not exist, in each of the codes that say so
        (SmtpCommand::Rcpt, "550 5.1.1 no such user", gone),
        (SmtpCommand::Rcpt, "551 5.1.6 user not local", gone),
        (
            SmtpCommand::Rcpt,
            "553 5.1.3 mailbox name not allowed",
            gone,
        ),
        // any other refusal of the recipient is given up, and the channel stays
        (SmtpCommand::Rcpt, "552 5.2.2 mailbox full", refused),
    ];
    for (command, reply, expected) in rows {
        let smtp = FakeSmtp::refusing(command, reply).expect("an endpoint");

        let sent = sender(&smtp).send(&alice(), &notice("billing")).await;

        assert_eq!(sent, expected, "{command:?} {reply}");
        assert!(smtp.mails().is_empty(), "{command:?} {reply}");
    }
}

#[tokio::test]
async fn a_refused_login_is_a_matter_of_the_server_credentials() {
    let smtp = FakeSmtp::refusing(SmtpCommand::Auth, "535 5.7.8 authentication failed")
        .expect("an endpoint");
    let sender = EmailSender::new(settings(smtp.host(), smtp.port(), Some(login())))
        .expect("an email sender");

    let sent = sender.send(&alice(), &notice("billing")).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Permanent,
            reason: FailureReason::Credentials,
        })
    );
    assert!(smtp.mails().is_empty());
}

#[tokio::test]
async fn a_mail_server_that_never_answers_is_a_transient_timeout_within_the_request_limit() {
    let address = silent().expect("a silent endpoint");
    let sender = EmailSender::new(settings(address.ip().to_string(), address.port(), None))
        .expect("an email sender");

    let sent = within_request_limit(sender.send(&alice(), &notice("billing"))).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Timeout,
        })
    );
}

#[tokio::test]
async fn a_mail_that_the_mail_server_said_it_took_is_sent_whatever_it_answers_after_that() {
    let smtp = FakeSmtp::falling_silent().expect("an endpoint");

    let sent = within_request_limit(sender(&smtp).send(&alice(), &notice("billing"))).await;

    assert_eq!(sent, Ok(()));
    assert_eq!(smtp.mails().len(), 1);
}

#[tokio::test]
async fn a_mail_server_that_hangs_up_once_it_has_the_mail_leaves_open_whether_it_took_it() {
    let smtp = FakeSmtp::hanging_up().expect("an endpoint");

    let sent = sender(&smtp).send(&alice(), &notice("billing")).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Unanswered,
        })
    );
    assert_eq!(smtp.mails().len(), 1);
}

#[tokio::test]
async fn a_mail_server_that_refuses_the_connection_is_a_transient_refusal() {
    let address = unreachable().expect("an unused address");
    let sender = EmailSender::new(settings(address.ip().to_string(), address.port(), None))
        .expect("an email sender");

    let sent = sender.send(&alice(), &notice("billing")).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Refused,
        })
    );
}
