//! How a command is run, whatever it does: how long its requests may take, who reads its output, and
//! whether what the hooks counted is sent after it.

use yw_client::ClientOptions;

use super::{Command, RunAction};

impl Command {
    /// Whether the command, once done, starts the background sync that sends what the hooks
    /// counted and no heartbeat carried yet: every command but the sync itself, the tool server,
    /// which runs for a whole session, `self-update`, which replaces the binary such a sync would
    /// run, the commands of `yw run` that only look at what is on this machine, `yw candidate` and
    /// `yw compare`, which may know no server, and the pre-push check while the guard is switched off.
    pub fn reports_after(&self, switched_off: bool) -> bool {
        if let Self::Run(args) = self {
            return !matches!(
                args.action,
                Some(
                    RunAction::Preflight
                        | RunAction::Pipelines { .. }
                        | RunAction::Log { .. }
                        | RunAction::Conflicts { .. }
                )
            );
        }
        if let Self::Check(args) = self {
            return !(args.push && switched_off);
        }
        !matches!(
            self,
            Self::Sync(_)
                | Self::Mcp(_)
                | Self::SelfUpdate(_)
                | Self::Candidate(_)
                | Self::Compare(_)
        )
    }

    /// Whether an agent host reads the command's standard streams: the tool server speaks its
    /// protocol on them, so nothing else may be written there.
    pub fn speaks_to_an_agent_host(&self) -> bool {
        matches!(self, Self::Mcp(_))
    }

    /// The time limits of the command's requests. A person who runs a command and watches it
    /// waits longer, and a repeatable request of theirs is sent once more when its connection is
    /// lost; the background sync, the tool server an agent calls, and the checks git's hooks run
    /// (`--push`, `--git-range`) keep the short limits the caller waiting on them allows.
    pub fn client_options(&self) -> ClientOptions {
        let nobody_watches = matches!(self, Self::Sync(_) | Self::Mcp(_))
            || matches!(self, Self::Check(args) if args.push || args.git_range.is_some());
        if nobody_watches {
            ClientOptions::default()
        } else {
            ClientOptions::for_person()
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;

    use super::super::{Cli, Invocation};
    use super::*;

    #[test]
    fn every_command_but_the_sync_the_tool_server_and_self_update_reports_after_it_ran() {
        let reports = |line: &[&str], off: bool| {
            let Invocation::Service(command) = Cli::try_parse_from(line).unwrap().command else {
                panic!("{line:?} is no command of the server");
            };
            command.reports_after(off)
        };
        for line in [
            &["yw", "status"][..],
            &["yw", "whoami"],
            &["yw", "ready"],
            &["yw", "claim", "12"],
            &["yw", "release", "12"],
            &["yw", "inbox"],
            &["yw", "slot", "list"],
            &["yw", "check", "src/a.rs"],
            &[
                "yw",
                "feedback",
                "false-refusal",
                "r-7f3a51",
                "--reason",
                "free",
            ],
            &["yw", "admin", "force-release", "12"],
        ] {
            assert!(reports(line, false), "{line:?}");
            assert!(
                reports(line, true),
                "the switch silences hooks only: {line:?}"
            );
        }
        for line in [
            &["yw", "sync"][..],
            &["yw", "sync", "--report"],
            &["yw", "mcp"],
            &["yw", "mcp", "--host", "neutral"],
            &["yw", "self-update"],
            &["yw", "candidate", "show", "test"],
        ] {
            assert!(!reports(line, false), "{line:?}");
        }
        assert!(reports(&["yw", "check", "--push"], false));
        assert!(!reports(&["yw", "check", "--push"], true));
    }

    #[test]
    fn a_persons_commands_wait_longer_than_the_sync_the_tool_server_and_gits_hooks() {
        let options = |line: &[&str]| {
            let Invocation::Service(command) = Cli::try_parse_from(line).unwrap().command else {
                panic!("{line:?} is no command of the server");
            };
            command.client_options()
        };
        for line in [
            &["yw", "login"][..],
            &["yw", "whoami"],
            &["yw", "status"],
            &["yw", "claim", "12"],
            &["yw", "check", "src/a.rs"],
            &["yw", "admin", "token", "rotate", "bob"],
            &["yw", "admin", "member", "add", "carol", "--name", "Carol"],
        ] {
            assert_eq!(options(line), ClientOptions::for_person(), "{line:?}");
        }
        for line in [
            &["yw", "sync"][..],
            &["yw", "sync", "--report"],
            &["yw", "mcp"],
            &["yw", "check", "--push"],
            &["yw", "check", "--push", "--remote", "origin"],
            &["yw", "check", "--git-range", "origin/main..HEAD"],
        ] {
            assert_eq!(options(line), ClientOptions::default(), "{line:?}");
        }
    }
}
