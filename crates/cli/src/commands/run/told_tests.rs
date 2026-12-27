//! What of a failure leaves the machine when its own sentence repeats a program or the settings.

use yw_run::ForgeError;
use yw_run_local::{ProgramError, TreeError};

use super::super::order::Refusal;
use super::publication::forge_failure;
use super::taken_up::not_brought_back;
use crate::commands::run::agents::Unusable;
use crate::failure::Failure;

#[test]
fn what_a_program_printed_and_what_the_settings_hold_stays_on_the_machine() {
    let secret = "/srv/tools/run --token abc123";
    let forge = ForgeError::Refused {
        program: "gh".to_owned(),
        said: secret.to_owned(),
    };
    let git = TreeError::Refused {
        command: "worktree".to_owned(),
        said: secret.to_owned(),
    };
    let unknown = ProgramError::Unknown {
        name: secret.to_owned(),
        known: "some-agent".to_owned(),
    };
    for (failure, told) in [
        (
            forge_failure(forge),
            "The forge did not do what the run asked of it.",
        ),
        (
            not_brought_back(git),
            "The run's branch could not be checked out again: git could not complete its work.",
        ),
        (
            Failure::from(Unusable::Program(unknown)),
            "The settings in run.toml name a program yw does not run; yw runs some-agent unattended.",
        ),
    ] {
        let refusal = Refusal::of(&failure, &[]);
        assert!(refusal.in_full().contains(secret), "{refusal:?}");
        assert_eq!(
            refusal.why,
            format!("{told} The terminal of yw run listen on that machine says why.")
        );
    }
}

#[test]
fn nobody_is_sent_to_the_terminal_for_a_reason_they_have_read_in_full() {
    let gone = ProgramError::NotInstalled {
        name: "some-agent".to_owned(),
        command: "some-agent".to_owned(),
    };
    let failure = Failure::from(Unusable::Program(gone));
    assert_eq!(Refusal::of(&failure, &[]).why, failure.message);
}
