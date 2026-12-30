//! Telling a member outside yw, rule by rule.

use time::{Duration, OffsetDateTime};

use super::*;
use crate::handle::Handle;
use crate::ids::{MessageId, ThreadId};
use crate::message::{Importance, Subject};
use crate::project::ProjectSlug;
use crate::testing::at;

#[test]
fn a_channel_kind_reads_back_from_its_stable_key() {
    for (kind, key) in [
        (ChannelKind::Slack, "slack"),
        (ChannelKind::Telegram, "telegram"),
        (ChannelKind::Email, "email"),
    ] {
        assert_eq!(kind.key(), key);
        assert_eq!(ChannelKind::parse(key), Ok(kind));
        assert_eq!(serde_json::to_string(&kind).unwrap(), format!("\"{key}\""));
        assert_eq!(
            serde_json::from_str::<ChannelKind>(&format!("\"{key}\"")).unwrap(),
            kind
        );
    }
    assert!(ChannelKind::parse("Slack").is_err());
    assert!(ChannelKind::parse("sms").is_err());
}

#[test]
fn a_slack_address_is_a_member_id() {
    let twenty = format!("U{}", "A".repeat(20));
    let twenty_one = format!("U{}", "A".repeat(21));
    let cases: &[(&str, bool, &str)] = &[
        ("U0ALICE01", true, "a member id as Slack shows it"),
        ("W12", true, "the shortest id, with the other prefix"),
        (twenty.as_str(), true, "the longest id"),
        (twenty_one.as_str(), false, "one character too long"),
        ("U1", false, "one character too short"),
        ("U0alice01", false, "lowercase"),
        ("B0ALICE01", false, "a prefix that is not a member's"),
        ("", false, "nothing"),
    ];
    for (text, valid, why) in cases {
        let parsed = ChannelAddress::parse(ChannelKind::Slack, text);
        if *valid {
            let address = parsed.unwrap_or_else(|e| panic!("{why}: {e}"));
            assert_eq!(address.as_str(), *text, "{why}");
            assert_eq!(address.kind(), ChannelKind::Slack, "{why}");
        } else {
            assert_eq!(parsed, Err(AddressError::SlackMember), "{why}");
        }
    }
}

#[test]
fn an_email_address_is_refused_for_the_rule_it_breaks() {
    let local_64 = "a".repeat(64);
    let at_64 = format!("{local_64}@example.com");
    let at_65 = format!("{}@example.com", "a".repeat(65));
    // 64 + 1 + 189 = 254, then one more character in the domain.
    let domain_189 = format!("{}.{}.com", "b".repeat(120), "c".repeat(64));
    let total_254 = format!("{local_64}@{domain_189}");
    let total_255 = format!("{local_64}@b{domain_189}");
    assert_eq!(total_254.chars().count(), 254);
    assert_eq!(total_255.chars().count(), 255);
    let cases: &[(&str, Result<(), AddressError>, &str)] = &[
        ("alice@example.com", Ok(()), "an ordinary address"),
        (at_64.as_str(), Ok(()), "the longest local part"),
        (total_254.as_str(), Ok(()), "the longest address"),
        (
            total_255.as_str(),
            Err(AddressError::EmailTooLong),
            "one character too long",
        ),
        (
            at_65.as_str(),
            Err(AddressError::EmailLocalPart),
            "a local part one character too long",
        ),
        (
            "@example.com",
            Err(AddressError::EmailLocalPart),
            "no local part",
        ),
        ("alice.example.com", Err(AddressError::EmailAt), "no @"),
        ("alice@bob@example.com", Err(AddressError::EmailAt), "two @"),
        (
            "alice@example",
            Err(AddressError::EmailDomain),
            "a domain with no dot",
        ),
        (
            "alice@example..com",
            Err(AddressError::EmailDomain),
            "an empty label",
        ),
        (
            "alice @example.com",
            Err(AddressError::EmailCharacter),
            "whitespace",
        ),
        (
            "alice\u{7}@example.com",
            Err(AddressError::EmailCharacter),
            "a control character",
        ),
    ];
    for (text, expected, why) in cases {
        let parsed = ChannelAddress::parse(ChannelKind::Email, text);
        match expected {
            Ok(()) => assert_eq!(
                parsed.map(|a| a.as_str().to_owned()),
                Ok((*text).to_owned()),
                "{why}"
            ),
            Err(error) => assert_eq!(parsed, Err(error.clone()), "{why}"),
        }
    }
    for forbidden in ['<', '>', '(', ')', ',', ';', ':', '"', '[', ']', '\\'] {
        assert_eq!(
            ChannelAddress::parse(ChannelKind::Email, &format!("ali{forbidden}ce@example.com")),
            Err(AddressError::EmailCharacter),
            "{forbidden}"
        );
    }
    assert!(MailAddress::parse("alice@example.com").is_ok());
    assert_eq!(
        MailAddress::parse("alice@example.com\nBcc: bob@example.com"),
        Err(AddressError::EmailCharacter)
    );
}

#[test]
fn a_telegram_address_is_a_chat_id_as_telegram_writes_it() {
    let cases: &[(&str, bool, &str)] = &[
        ("4242", true, "a private chat"),
        ("-1001234567890", true, "a negative id"),
        ("9223372036854775807", true, "the largest id"),
        ("9223372036854775808", false, "out of range"),
        ("alice", false, "not a number"),
        ("+42", false, "not as Telegram writes it"),
        ("", false, "nothing"),
    ];
    for (text, valid, why) in cases {
        let parsed = ChannelAddress::parse(ChannelKind::Telegram, text);
        if *valid {
            assert_eq!(parsed.unwrap().as_str(), *text, "{why}");
        } else {
            assert_eq!(parsed, Err(AddressError::TelegramChat), "{why}");
        }
    }
}

#[test]
fn a_code_is_read_in_any_case_from_its_alphabet_only() {
    let code = ConfirmCode::parse("abcdefgh23").unwrap();
    assert_eq!(code.expose(), "ABCDEFGH23");
    for (bad, why) in [
        ("ABCDEFGHI2", "I is left out"),
        ("ABCDEFGH20", "0 is left out"),
        ("ABCDEFGH2", "one character short"),
        ("ABCDEFGH234", "one character long"),
    ] {
        assert_eq!(
            ConfirmCode::parse(bad),
            Err(ConfirmCodeError::Malformed),
            "{why}"
        );
    }
}

#[test]
fn a_code_takes_the_low_five_bits_of_each_value() {
    let first = ConfirmCode::from_values([0; CODE_LEN]);
    assert_eq!(first.expose(), "AAAAAAAAAA");
    let last = ConfirmCode::from_values([31; CODE_LEN]);
    assert_eq!(last.expose(), "9999999999");
    let wrapped = ConfirmCode::from_values([32, 63, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(wrapped.expose(), "A9AAAAAAAA", "the high bits are ignored");
    assert_eq!(
        ConfirmCode::parse(wrapped.expose()),
        Ok(wrapped.clone()),
        "a built code reads back"
    );
}

#[test]
fn a_code_never_prints_in_debug() {
    let code = ConfirmCode::parse("ABCDEFGH23").unwrap();
    assert_eq!(format!("{code:?}"), "***");
}

#[test]
fn a_code_confirms_before_it_expires_and_wrong_ones_use_up_the_tries() {
    let expires_at = at(15);
    let pending = |tries_used| PendingConfirm {
        expires_at,
        tries_used,
    };
    let just_before = expires_at - Duration::seconds(1);
    assert_eq!(decide_confirm(&pending(0), true, just_before), Ok(()));
    assert_eq!(
        decide_confirm(&pending(0), true, expires_at),
        Err(ConfirmRefused::Expired),
        "at its expiry the right code is refused too"
    );
    assert_eq!(
        decide_confirm(&pending(3), false, just_before),
        Err(ConfirmRefused::Wrong { left: 1 }),
        "the fourth wrong code leaves one try"
    );
    assert_eq!(
        decide_confirm(&pending(4), false, just_before),
        Err(ConfirmRefused::Exhausted),
        "the fifth wrong code ends the pending channel"
    );
    assert_eq!(CONFIRM_FOR, Duration::minutes(15));
}

#[test]
fn a_message_sent_a_code_s_life_ago_or_longer_can_carry_no_valid_code() {
    let sent_at = at(0);
    let cases: &[(OffsetDateTime, bool, &str)] = &[
        (
            sent_at + CONFIRM_FOR - Duration::seconds(1),
            true,
            "the last second a code it carries can still be valid",
        ),
        (
            sent_at + CONFIRM_FOR,
            false,
            "a code's life after it was sent, its code has expired however late it was made",
        ),
        (
            sent_at - Duration::minutes(20),
            true,
            "a message dated ahead of now, by a clock that runs ahead, is never too old",
        ),
    ];
    for &(now, carries, why) in cases {
        assert_eq!(message_can_carry_a_code(sent_at, now), carries, "{why}");
    }
}

#[test]
fn a_notify_subject_reads_back_from_its_key() {
    for (subject, key) in [
        (NotifySubject::Message(MessageId(42)), "message:42"),
        (NotifySubject::Escalation(MessageId(7)), "escalation:7"),
    ] {
        assert_eq!(subject.key(), key);
        assert_eq!(NotifySubject::parse(key), Ok(subject));
    }
    for bad in ["42", "message:", "message:4a", "message:+4", "thread:4"] {
        assert_eq!(
            NotifySubject::parse(bad),
            Err(NotifySubjectError::Malformed),
            "{bad}"
        );
    }
}

/// An urgent message bob wrote to alice an hour after she confirmed a channel, which reaches her
/// and nothing else keeps from notifying.
fn message() -> MessageFacts {
    MessageFacts {
        importance: Importance::Urgent,
        posted_at: at(60),
        reaches_member: true,
        written_by_dibs: false,
        shown: false,
        asks_grant: false,
        escalation_to_member: false,
        confirmed_since: Some(at(0)),
    }
}

fn ten_minutes_after_posting() -> OffsetDateTime {
    at(60) + NOTIFY_AFTER
}

#[test]
fn normal_messages_high_messages_yw_wrote_and_grant_requests_never_notify_and_yw_urgent_does() {
    let now = ten_minutes_after_posting();
    let cases: &[(Importance, bool, bool, bool, &str)] = &[
        (
            Importance::Urgent,
            false,
            false,
            true,
            "urgent from a member",
        ),
        (Importance::High, false, false, true, "high from a member"),
        (Importance::Normal, false, false, false, "normal never"),
        (
            Importance::Urgent,
            true,
            false,
            true,
            "urgent from yw, as a member's",
        ),
        (Importance::High, true, false, false, "high from yw never"),
        (
            Importance::High,
            false,
            true,
            false,
            "a request for a grant",
        ),
    ];
    for (importance, written_by_dibs, asks_grant, due, why) in cases {
        let facts = MessageFacts {
            importance: *importance,
            written_by_dibs: *written_by_dibs,
            asks_grant: *asks_grant,
            ..message()
        };
        assert_eq!(message_notification_due(&facts, now), *due, "{why}");
    }
}

#[test]
fn a_message_notifies_from_ten_minutes_until_a_day_after_it_was_posted() {
    let posted = at(60);
    let cases: &[(OffsetDateTime, bool, &str)] = &[
        (posted + NOTIFY_AFTER, true, "ten minutes"),
        (
            posted + NOTIFY_AFTER - Duration::seconds(1),
            false,
            "a second short of ten minutes",
        ),
        (posted + NOTIFY_LOOKBACK, true, "a day"),
        (
            posted + NOTIFY_LOOKBACK + Duration::seconds(1),
            false,
            "a second over a day",
        ),
    ];
    for (now, due, why) in cases {
        assert_eq!(message_notification_due(&message(), *now), *due, "{why}");
    }
    assert_eq!(NOTIFY_AFTER, Duration::minutes(10));
    assert_eq!(NOTIFY_LOOKBACK, Duration::hours(24));
}

#[test]
fn a_message_that_does_not_reach_her_was_shown_or_belongs_to_her_escalation_does_not_notify() {
    let now = ten_minutes_after_posting();
    let not_reaching = MessageFacts {
        reaches_member: false,
        ..message()
    };
    let shown = MessageFacts {
        shown: true,
        ..message()
    };
    let escalation = MessageFacts {
        escalation_to_member: true,
        ..message()
    };
    assert!(message_notification_due(&message(), now));
    assert!(
        !message_notification_due(&not_reaching, now),
        "not reaching"
    );
    assert!(!message_notification_due(&shown, now), "shown");
    assert!(
        !message_notification_due(&escalation, now),
        "the escalation's message to its arbiter"
    );
}

#[test]
fn a_raised_message_posted_before_she_confirmed_any_channel_never_notifies() {
    let now = ten_minutes_after_posting();
    let since = |confirmed_since| MessageFacts {
        confirmed_since,
        ..message()
    };
    assert!(
        !message_notification_due(&since(Some(at(60) + Duration::seconds(1))), now),
        "posted a second before the channel was confirmed"
    );
    assert!(
        message_notification_due(&since(Some(at(60))), now),
        "posted as the channel was confirmed"
    );
    assert!(
        !message_notification_due(&since(None), now),
        "no channel confirmed"
    );
}

/// An open escalation raised an hour after alice, one of its arbiters, confirmed a channel.
fn escalation() -> EscalationFacts {
    EscalationFacts {
        member_is_arbiter: true,
        settled: false,
        raised_at: at(60),
        confirmed_since: Some(at(0)),
    }
}

#[test]
fn an_open_escalation_reaches_its_arbiter_at_once() {
    let raised = at(60);
    assert!(
        escalation_notification_due(&escalation(), raised),
        "at once"
    );
    let cases: &[(EscalationFacts, OffsetDateTime, bool, &str)] = &[
        (
            EscalationFacts {
                settled: true,
                ..escalation()
            },
            raised,
            false,
            "settled",
        ),
        (
            EscalationFacts {
                member_is_arbiter: false,
                ..escalation()
            },
            raised,
            false,
            "not an arbiter",
        ),
        (
            EscalationFacts {
                confirmed_since: Some(raised + Duration::seconds(1)),
                ..escalation()
            },
            raised + Duration::seconds(1),
            false,
            "raised a second before the channel was confirmed",
        ),
        (
            EscalationFacts {
                confirmed_since: Some(raised),
                ..escalation()
            },
            raised,
            true,
            "raised as the channel was confirmed",
        ),
        (
            EscalationFacts {
                confirmed_since: None,
                ..escalation()
            },
            raised,
            false,
            "no channel confirmed",
        ),
        (escalation(), raised + NOTIFY_LOOKBACK, true, "a day after"),
        (
            escalation(),
            raised + NOTIFY_LOOKBACK + Duration::seconds(1),
            false,
            "a second over a day after",
        ),
    ];
    for (facts, now, due, why) in cases {
        assert_eq!(escalation_notification_due(facts, *now), *due, "{why}");
    }
}

#[test]
fn a_message_notification_is_withdrawn_once_shown_out_of_reach_orphaned_or_a_day_old() {
    let created = at(70);
    let now = created + Duration::minutes(1);
    let cases: &[(MessageFacts, bool, OffsetDateTime, bool, &str)] = &[
        (message(), true, now, false, "still waiting"),
        (
            MessageFacts {
                shown: true,
                ..message()
            },
            true,
            now,
            true,
            "shown",
        ),
        (
            MessageFacts {
                reaches_member: false,
                ..message()
            },
            true,
            now,
            true,
            "no longer reaching",
        ),
        (message(), false, now, true, "the member is gone"),
        (
            message(),
            true,
            created + NOTIFY_LOOKBACK - Duration::seconds(1),
            false,
            "a second short of a day pending",
        ),
        (
            message(),
            true,
            created + NOTIFY_LOOKBACK,
            true,
            "a day pending",
        ),
    ];
    for (facts, present, at_time, withdrawn, why) in cases {
        assert_eq!(
            message_notification_withdrawn(facts, *present, created, *at_time),
            *withdrawn,
            "{why}"
        );
    }
}

#[test]
fn an_escalation_notification_is_withdrawn_once_settled_out_of_hand_orphaned_or_a_day_old() {
    let created = at(60);
    let now = created + Duration::minutes(1);
    let cases: &[(EscalationFacts, bool, OffsetDateTime, bool, &str)] = &[
        (escalation(), true, now, false, "still open"),
        (
            EscalationFacts {
                settled: true,
                ..escalation()
            },
            true,
            now,
            true,
            "settled",
        ),
        (
            EscalationFacts {
                member_is_arbiter: false,
                ..escalation()
            },
            true,
            now,
            true,
            "not an arbiter",
        ),
        (escalation(), false, now, true, "the member is gone"),
        (
            escalation(),
            true,
            created + NOTIFY_LOOKBACK,
            true,
            "a day pending",
        ),
    ];
    for (facts, present, at_time, withdrawn, why) in cases {
        assert_eq!(
            escalation_notification_withdrawn(facts, *present, created, *at_time),
            *withdrawn,
            "{why}"
        );
    }
}

#[test]
fn a_transient_failure_retries_five_times_with_growing_delays_and_others_give_up_at_once() {
    let now = at(0);
    for (attempts_made, minutes) in [(1, 1), (2, 2), (3, 4), (4, 8), (5, 16)] {
        assert_eq!(
            after_failure(attempts_made, SendFailureKind::Transient, now),
            SendNext::RetryAt(now + Duration::minutes(minutes)),
            "failure {attempts_made}"
        );
    }
    assert_eq!(
        after_failure(6, SendFailureKind::Transient, now),
        SendNext::GiveUp,
        "the sixth failure"
    );
    assert_eq!(
        after_failure(0, SendFailureKind::Transient, now),
        SendNext::GiveUp,
        "a count below the first failure gives up rather than wrapping"
    );
    assert_eq!(
        after_failure(1, SendFailureKind::Permanent, now),
        SendNext::GiveUp
    );
    assert_eq!(
        after_failure(1, SendFailureKind::AddressGone, now),
        SendNext::GiveUp
    );
    assert_eq!(SEND_LEASE, Duration::minutes(2));
}

#[test]
fn only_a_gone_address_breaks_the_channel() {
    for (kind, breaks) in [
        (SendFailureKind::Transient, false),
        (SendFailureKind::Permanent, false),
        (SendFailureKind::AddressGone, true),
    ] {
        assert_eq!(kind.breaks_channel(), breaks, "{kind:?}");
    }
}

#[test]
fn a_channel_takes_four_messages_in_any_rolling_hour() {
    let now = at(120);
    let ago = |seconds: i64| now - Duration::seconds(seconds);
    assert_eq!(decide_batch(&[], now), Batch::SendNow, "nothing sent");
    assert_eq!(
        decide_batch(&[ago(10), ago(20), ago(30)], now),
        Batch::SendNow,
        "three sent"
    );
    assert_eq!(
        decide_batch(&[ago(10), ago(3599), ago(20), ago(30)], now),
        Batch::WaitUntil(ago(3599) + Duration::hours(1)),
        "four sent: wait until the oldest is an hour old"
    );
    assert_eq!(
        decide_batch(&[ago(10), ago(3600), ago(20), ago(30)], now),
        Batch::SendNow,
        "one sent exactly an hour ago no longer counts"
    );
    assert_eq!(PER_HOUR, 4);
}

fn handle(text: &str) -> Handle {
    Handle::parse(text).unwrap()
}

fn subject(text: &str) -> Subject {
    Subject::parse(text).unwrap()
}

fn line(kind: NoticeKind, from: Option<&str>, text: &str, message: u64) -> NoticeLine {
    NoticeLine {
        kind,
        from: from.map(handle),
        subject: subject(text),
        path: inbox_path(ThreadId(7), MessageId(message)),
    }
}

fn acme() -> ProjectSlug {
    ProjectSlug::parse("acme").unwrap()
}

#[test]
fn a_line_links_to_its_message_in_the_inbox() {
    assert_eq!(inbox_path(ThreadId(7), MessageId(42)), "/ui/inbox/7#m-42");
}

#[test]
fn a_message_line_takes_its_kind_from_the_importance() {
    assert_eq!(
        NoticeKind::for_message(Importance::Urgent),
        Some(NoticeKind::UrgentMessage)
    );
    assert_eq!(
        NoticeKind::for_message(Importance::High),
        Some(NoticeKind::HighMessage)
    );
    assert_eq!(NoticeKind::for_message(Importance::Normal), None);
}

#[test]
fn a_notice_of_one_line_is_titled_by_it_and_keeps_the_subject_as_written() {
    let text = notice(
        &acme(),
        vec![line(
            NoticeKind::UrgentMessage,
            Some("bob"),
            "<!channel> & <@U1>",
            42,
        )],
    );
    assert_eq!(
        text,
        NoticeText {
            title: "yw · acme: An urgent message from bob".to_owned(),
            lines: vec![NoticeTextLine {
                headline: "An urgent message from bob".to_owned(),
                subject: "<!channel> & <@U1>".to_owned(),
                path: "/ui/inbox/7#m-42".to_owned(),
            }],
            more: 0,
        }
    );
}

#[test]
fn each_line_says_what_waits_and_who_it_is_from() {
    let text = notice(
        &acme(),
        vec![
            line(NoticeKind::HighMessage, Some("bob"), "Review", 1),
            line(NoticeKind::UrgentMessage, None, "Handover", 2),
            line(NoticeKind::Escalation, None, "Deploy", 3),
        ],
    );
    assert_eq!(text.title, "yw · acme: 3 things waiting for you");
    let headlines: Vec<&str> = text.lines.iter().map(|l| l.headline.as_str()).collect();
    assert_eq!(
        headlines,
        [
            "A high message from bob",
            "A message from yw",
            "An escalation waits for you as arbiter",
        ]
    );
    assert_eq!(text.more, 0);
}

#[test]
fn a_notice_lists_twenty_lines_and_counts_the_rest() {
    let lines = (0..21)
        .map(|n| line(NoticeKind::HighMessage, Some("bob"), "Review", n))
        .collect();
    let text = notice(&acme(), lines);
    assert_eq!(text.title, "yw · acme: 21 things waiting for you");
    assert_eq!(text.lines.len(), LINES_PER_NOTICE);
    assert_eq!(text.lines.last().unwrap().path, "/ui/inbox/7#m-19");
    assert_eq!(text.more, 1);
    assert_eq!(text.more_line().as_deref(), Some("and 1 more"));
}

#[test]
fn a_notice_over_the_limit_is_shortened_and_its_last_lines_counted_in_more() {
    let long = "é".repeat(200);
    let lines = (0..21)
        .map(|n| line(NoticeKind::UrgentMessage, Some("bob"), &long, n))
        .collect();
    let text = notice(&acme(), lines);
    let base = 30;
    let limit = 2000;
    assert!(text.length(base) > limit);
    let fitted = text.clone().fit(limit, base);
    assert!(fitted.length(base) <= limit, "{}", fitted.length(base));
    assert!(fitted.lines.len() < LINES_PER_NOTICE);
    assert_eq!(
        fitted.lines.len() + fitted.more,
        21,
        "every line is shown or counted"
    );
    assert_eq!(fitted.title, text.title);
    assert_eq!(fitted.lines.first().unwrap().path, "/ui/inbox/7#m-0");
    for fitted_line in &fitted.lines {
        assert_eq!(fitted_line.subject, format!("{}…", "é".repeat(79)));
    }
    let one_more = NoticeText {
        lines: text.lines[..=fitted.lines.len()]
            .iter()
            .map(|l| NoticeTextLine {
                subject: fitted.lines[0].subject.clone(),
                ..l.clone()
            })
            .collect(),
        more: fitted.more - 1,
        ..fitted.clone()
    };
    assert!(
        one_more.length(base) > limit,
        "as many lines as fit are kept"
    );
}

#[test]
fn a_notice_too_long_for_even_one_line_keeps_its_first() {
    let lines = (0..3)
        .map(|n| line(NoticeKind::HighMessage, Some("bob"), "Review", n))
        .collect();
    let fitted = notice(&acme(), lines).fit(10, 30);
    assert_eq!(fitted.lines.len(), 1);
    assert_eq!(fitted.lines[0].path, "/ui/inbox/7#m-0");
    assert_eq!(fitted.more, 2);
}

#[test]
fn a_notice_within_the_limit_is_left_as_it_is() {
    let long = "x".repeat(200);
    let text = notice(
        &acme(),
        vec![line(NoticeKind::HighMessage, Some("bob"), &long, 1)],
    );
    assert_eq!(text.clone().fit(4000, 30), text);
}

#[test]
fn a_notice_counts_every_part_a_channel_prints() {
    let text = notice(
        &acme(),
        vec![
            line(NoticeKind::HighMessage, Some("bob"), "Révision", 1),
            line(NoticeKind::HighMessage, Some("bob"), "Révision", 2),
        ],
    );
    let base = 25;
    let title = "yw · acme: 2 things waiting for you".chars().count();
    // Characters, not bytes: "Révision" is eight.
    let per_line = "A high message from bob".len() + 8 + "/ui/inbox/7#m-1".len() + base;
    assert_eq!(
        text.length(base),
        title + 1 + 2 * (per_line + LINE_OVERHEAD),
        "no more line when nothing is left over"
    );
    let with_more = NoticeText {
        more: 3,
        ..text.clone()
    };
    assert_eq!(
        with_more.length(base),
        text.length(base) + "and 3 more".len() + 1
    );
}

#[test]
fn the_confirmation_texts_name_the_project_the_code_and_the_member() {
    let code = ConfirmCode::parse("ABCDEFGH23").unwrap();
    assert_eq!(
        confirm_text(&acme(), &code),
        "Your yw confirmation code for acme is ABCDEFGH23. It expires in 15 minutes."
    );
    assert_eq!(
        linked_text(&acme(), &handle("alice")),
        "Linked: yw will tell you here when something waits for alice in acme."
    );
}
