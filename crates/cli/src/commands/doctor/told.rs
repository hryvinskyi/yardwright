//! What `yw doctor` says to a person who looks at this machine from the browser.

use std::collections::HashMap;
use std::path::Path;

use yw_domain::run::machine_check::{CheckedPart, MachineCheck, MachinePart, PartStanding};

use super::{Report, SignIn, checkout_at, report};
use crate::commands::run::diagnostics::Proven;

/// How a part stands that no run can do without.
const fn needed(is_fit: bool) -> PartStanding {
    if is_fit {
        PartStanding::Fit
    } else {
        PartStanding::Amiss
    }
}

/// How a part stands that only the agents beside a run use.
const fn beside_a_run(is_there: bool) -> PartStanding {
    if is_there {
        PartStanding::Fit
    } else {
        PartStanding::Absent
    }
}

/// What this machine has for the sessions and the runs of the checkout `cwd`. Whether `gh` is signed in,
/// `forge_signed_in`, and what is `proven` of the programs of agents are for the caller to know.
pub fn machine_check(
    cwd: &Path,
    env: &HashMap<String, String>,
    forge_signed_in: Option<bool>,
    proven: &Proven,
) -> MachineCheck {
    let (checkout, unreadable) = match checkout_at(cwd) {
        Ok(checkout) => (checkout, None),
        Err(failure) => (None, Some(failure.message)),
    };
    let found = report(cwd, checkout.as_ref(), env);
    let mut parts = found.run.parts(proven);
    if let Some(is_signed_in) = forge_signed_in {
        parts.push(CheckedPart::of(
            MachinePart::ForgeSignIn,
            needed(is_signed_in),
        ));
    }
    parts.extend(found.of_sessions(unreadable));
    MachineCheck { parts }
}

impl SignIn {
    /// It as a part. A token that could not be read in time stops no run by itself.
    fn part(&self) -> CheckedPart {
        let standing = self.signed_in.map_or(PartStanding::Unseen, needed);
        CheckedPart {
            why: self.why.clone(),
            ..CheckedPart::of(MachinePart::SignIn, standing)
        }
    }
}

impl Report {
    /// What was found for sessions of agents, with a run or without. `unreadable` is why the file cannot be
    /// read that names the server of the checkout.
    fn of_sessions(&self, unreadable: Option<String>) -> Vec<CheckedPart> {
        let sign_in = self.checkout.as_ref().map_or_else(
            || CheckedPart {
                why: unreadable,
                ..CheckedPart::of(MachinePart::SignIn, PartStanding::Amiss)
            },
            |checkout| checkout.sign_in.part(),
        );
        let probes = self.hosts.iter().flat_map(|host| &host.installed);
        let installed = probes.map(|probe| {
            let what = probe.what.to_owned();
            CheckedPart::of(MachinePart::Installed { what }, beside_a_run(probe.found))
        });
        [
            sign_in,
            // The hooks of a run's agents work whatever this process was started with.
            CheckedPart::of(MachinePart::Hooks, beside_a_run(!self.switched_off)),
        ]
        .into_iter()
        .chain(installed)
        .collect()
    }
}

#[cfg(test)]
#[path = "told_tests.rs"]
mod tests;
