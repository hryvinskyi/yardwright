use yw_domain::event::{EventKind, PrMerged, PrReported, ReviewStarted};
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::review::PrRef;

use super::label_association::{LabelAssociation, label_association};

#[test]
fn a_pull_keeps_its_recording_member_until_that_pull_is_dropped() {
    let pr = PrRef::parse("acme/widgets#7").unwrap();
    let other = PrRef::parse("acme/widgets#8").unwrap();
    let member = MemberId(11);
    let item = ItemId(51);
    let report = PrReported {
        item,
        member,
        pr: pr.clone(),
    };
    let review = ReviewStarted {
        item,
        member,
        prs: [pr.clone(), other.clone()].into(),
    };
    for (event, expected) in [
        (
            EventKind::ReviewStarted(review),
            Some(LabelAssociation::Member(member)),
        ),
        (
            EventKind::PrClosed(report.clone()),
            Some(LabelAssociation::Member(member)),
        ),
        (
            EventKind::PrMerged(PrMerged {
                item,
                member,
                pr: pr.clone(),
                delivered: Some(true),
            }),
            Some(LabelAssociation::Member(member)),
        ),
        (
            EventKind::PrDropped(report),
            Some(LabelAssociation::Dropped),
        ),
        (
            EventKind::PrDropped(PrReported {
                item,
                member,
                pr: other,
            }),
            None,
        ),
    ] {
        assert_eq!(label_association(&event, &pr), expected);
    }
}
