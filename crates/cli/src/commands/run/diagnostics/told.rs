//! What a report says to a person who looks at this machine from the browser.

use yw_domain::run::agents::ProfileName;
use yw_domain::run::machine_check::{CheckedPart, MachinePart, PartStanding};
use yw_domain::run::tools::AgentPlace;

use super::{Finding, Profile, Proven, Report, Roles, Status};
use crate::commands::run::work::GH;

impl Finding {
    /// This, found of `part`.
    fn of(&self, part: MachinePart) -> CheckedPart {
        let standing = match self.status {
            Status::Verified => PartStanding::Fit,
            Status::Blocked => PartStanding::Amiss,
            Status::LiveOnly => PartStanding::Unseen,
        };
        CheckedPart {
            why: self.why.clone(),
            ..CheckedPart::of(part, standing)
        }
    }
}

impl Profile {
    /// This agent as `part`, by what is `proven` of its program. One of which nothing is, only a run shows.
    fn of(&self, part: MachinePart, proven: &Proven) -> CheckedPart {
        let found = self.profile.of(part);
        if found.standing != PartStanding::Fit {
            return found;
        }
        let (standing, why) = match self.command.and_then(|command| proven.get(command)) {
            Some(Ok(())) => (PartStanding::Fit, None),
            Some(Err(why)) => (PartStanding::Amiss, Some(why.clone())),
            None => (PartStanding::Unseen, None),
        };
        CheckedPart {
            standing,
            why,
            ..found
        }
    }
}

/// The programs among what a run depends on; how the rest stands the checkout knows better, or only a run
/// shows it.
const PROGRAMS: [&str; 3] = ["git", GH, "sh"];

/// How the agents of `profile` stand, by what is `proven` of their programs.
fn agents(profile: Option<&ProfileName>, roles: &Roles, proven: &Proven) -> Vec<CheckedPart> {
    let roles = roles.iter().map(|(role, found)| {
        let agent = AgentPlace {
            profile: profile.cloned(),
            role: *role,
        };
        let program = found.host.map(str::to_owned);
        found.of(MachinePart::Agent { agent, program }, proven)
    });
    roles.collect()
}

impl Report {
    /// What was found of a run here, with what is `proven` of the programs of its agents. Of settings that
    /// cannot be used it says that alone, and nothing of what they would have named. A base that is no branch
    /// is told as a fault of the settings, which name it.
    pub(in crate::commands) fn parts(&self, proven: &Proven) -> Vec<CheckedPart> {
        let settings = match (&self.settings.status, &self.base.status) {
            (Status::Verified, Status::Blocked) => &self.base,
            (Status::Verified, Status::Verified | Status::LiveOnly)
            | (Status::Blocked | Status::LiveOnly, _) => &self.settings,
        };
        let mut parts = vec![settings.of(MachinePart::Settings)];
        parts.extend(PROGRAMS.into_iter().filter_map(|name| {
            let program = MachinePart::Program {
                name: name.to_owned(),
            };
            // Without any of them some run that can be asked for there stops, whatever the settings lead to.
            let standing = match self.dependencies.get(name)?.status {
                Status::Verified => PartStanding::Fit,
                Status::Blocked | Status::LiveOnly => PartStanding::Amiss,
            };
            Some(CheckedPart::of(program, standing))
        }));
        if !matches!(self.settings.status, Status::Verified) {
            return parts;
        }
        parts.extend(agents(None, &self.profiles, proven));
        for (name, roles) in &self.named_profiles {
            parts.extend(agents(Some(name), roles, proven));
        }
        parts.push(self.pool.use_for_run.of(MachinePart::Pool));
        let count = self.checks.required;
        parts.push(self.checks.finding.of(MachinePart::Checks { count }));
        let at_work = CheckedPart::of(MachinePart::AgentsAtWork, PartStanding::Unseen);
        parts.push(at_work);
        parts
    }
}

#[cfg(test)]
#[path = "told_tests.rs"]
mod tests;
