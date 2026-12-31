use std::os::unix::process::ExitStatusExt as _;
use std::process::ExitStatus;

use yw_run::Expect;

use super::{Verdict, verdict};

/// How a command ended that a signal did not end.
fn exited(code: i32) -> ExitStatus {
    ExitStatus::from_raw(code << 8)
}

#[test]
fn a_command_is_judged_by_how_it_had_to_end_and_one_that_never_judged_the_work_confirms_no_failure()
{
    let killed = ExitStatus::from_raw(9);
    // How the command ended, and what that says where it had to pass and where it had to fail.
    for (status, had_to_pass, had_to_fail) in [
        (exited(0), Verdict::Passed, Verdict::Failed),
        (exited(1), Verdict::Failed, Verdict::Passed),
        (exited(75), Verdict::NotTheWork, Verdict::NotTheWork),
        (exited(125), Verdict::Failed, Verdict::Passed),
        (exited(126), Verdict::Failed, Verdict::Nothing),
        (exited(127), Verdict::Failed, Verdict::Nothing),
        // The shell tells of a signal by a status from 129 on.
        (exited(128), Verdict::Failed, Verdict::Passed),
        (exited(129), Verdict::Failed, Verdict::Nothing),
        (exited(192), Verdict::Failed, Verdict::Nothing),
        (exited(193), Verdict::Failed, Verdict::Passed),
        (killed, Verdict::Failed, Verdict::Nothing),
    ] {
        assert_eq!(verdict(status, Expect::Pass), had_to_pass, "{status}");
        assert_eq!(verdict(status, Expect::Fail), had_to_fail, "{status}");
    }
}
