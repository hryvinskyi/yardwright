use super::*;
use crate::testing::{ALICE, BOB};

/// `days` and `seconds` after the invitations of these tests are made.
fn later(days: i64, seconds: i64) -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + Duration::days(days) + Duration::seconds(seconds)
}

fn made(end: Option<InvitationEnd>) -> Invitation {
    Invitation {
        end,
        ..Invitation::new(
            InvitationId(1),
            PersonRole::Member,
            Some(ALICE),
            None,
            later(0, 0),
        )
    }
}

/// One nobody used, one somebody joined with on the third day, and one taken back on the third day.
fn each_way() -> [Invitation; 3] {
    let at = later(3, 0);
    [
        made(None),
        made(Some(InvitationEnd::Used { at, member: BOB })),
        made(Some(InvitationEnd::Withdrawn { at })),
    ]
}

#[test]
fn nobody_joins_with_an_invitation_that_ran_out_was_used_or_was_taken_back() {
    let [unused, used, withdrawn] = each_way();
    assert!(unused.is_open(later(7, -1)));
    assert!(!unused.is_open(later(7, 0)));
    for ended in [used, withdrawn] {
        assert!(!ended.is_open(later(3, 0)), "{ended:?}");
    }
}

#[test]
fn an_invitation_stays_on_record_for_thirty_days_after_nobody_can_join_with_it() {
    let [unused, used, withdrawn] = each_way();
    for (invitation, goes_on_day) in [(unused, 37), (used, 33), (withdrawn, 33)] {
        assert!(!invitation.is_old(later(goes_on_day, -1)), "{invitation:?}");
        assert!(invitation.is_old(later(goes_on_day, 0)), "{invitation:?}");
    }
}

#[test]
fn a_project_has_fifty_open_invitations_and_sends_twenty_an_hour_by_mail() {
    use InvitationRefused::{Full, MailsLimited};
    for (open, mailed, by_mail, made) in [
        (49, 19, true, Ok(())),
        (50, 0, false, Err(Full)),
        (49, 20, true, Err(MailsLimited)),
        (49, 20, false, Ok(())),
    ] {
        assert_eq!(
            may_invite(open, mailed, by_mail),
            made,
            "{open} {mailed} {by_mail}"
        );
    }
}
