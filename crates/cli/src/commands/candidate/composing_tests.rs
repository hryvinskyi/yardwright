use std::os::unix::process::ExitStatusExt as _;
use std::process::ExitStatus;

use yw_supervise::CaptureError;

use super::*;

#[test]
fn a_list_that_cannot_be_used_is_told_elsewhere_without_what_the_command_printed() {
    let quoted = || "deploy --token".to_owned();
    let unreadable = || serde_json::from_str::<u32>("\"deploy --token\"").unwrap_err();
    let change = || ChangeName::parse("totals").unwrap();
    for (error, told) in [
        (
            SourceError::NoAnswer(CaptureError::OutOfTime),
            "The command that lists the changes did not answer: its time was up.",
        ),
        (
            SourceError::Failed {
                status: ExitStatus::from_raw(3 << 8),
                complaint: quoted(),
            },
            "The command that lists the changes failed (exit status: 3).",
        ),
        (
            SourceError::Unreadable(unreadable()),
            "The command that lists the changes printed no list of them.",
        ),
        (
            SourceError::Entry {
                id: quoted(),
                why: unreadable(),
            },
            "One of the changes that the command lists cannot be read.",
        ),
        (
            SourceError::Name {
                name: quoted(),
                why: ChangeName::parse("").unwrap_err(),
            },
            "One of the changes that the command lists has a name that none may have.",
        ),
        (
            SourceError::Revision {
                change: change(),
                revision: quoted(),
                why: yw_candidate::Revision::parse("main").unwrap_err(),
            },
            "One of the changes that the command lists names no commit.",
        ),
        (
            SourceError::Item {
                change: change(),
                item: quoted(),
                why: ItemKey::parse("deploy --token").unwrap_err(),
            },
            "One of the changes that the command lists is for an item that cannot be read.",
        ),
    ] {
        let failure = not_listed(&error);
        assert_eq!(failure.message, sentence(&error.to_string()));
        assert_eq!(failure.told.as_deref(), Some(told));
    }
}
