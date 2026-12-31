//! Whether everything in the run settings that the browser does not change is still there after a
//! change: the commands, the limits and how long an agent may take for one of its own.
//!
//! A role that a profile names no agent for has the limit, the variables and the tool servers of the usual
//! one. An agent that a profile begins to name takes them along, but for what its program does not take:
//! the runs with the profile would have none otherwise.

use toml::{Table, Value};

use yw_domain::run::setup::{RunRole, WantedProfile, WantedRole, WantedSetup};

use super::options_of;
use super::works::HandedOn;
use crate::run_text::{Changed, Tables};

/// What the browser changes in the table of runs and in that of a profile, beside the profiles.
const CHANGED: Changed<'_> = Changed {
    keys: &[
        "implementer",
        "reviewer",
        "pipeline",
        "base",
        "branch_prefix",
        "describe",
    ],
    within: &[
        ("implementer_profile", &["model", "reasoning_effort"]),
        ("reviewer_profile", &["model", "reasoning_effort"]),
        ("pull_request", &["draft", "template"]),
    ],
};

/// Whether `after` says beside the setup just what `before` does, when the setup became the `wanted`
/// one. The profile that another was made of gives it the rest of what it says, and the usual agent what is
/// `handed` on.
pub(super) fn is_kept(
    before: &str,
    after: &str,
    wanted: &WantedSetup,
    handed: &HandedOn<'_>,
) -> bool {
    let (Some(before), Some(after)) = (Rest::of(before), Rest::of(after)) else {
        return false;
    };
    before.rest == after.rest
        && wanted.profiles.iter().all(|profile| {
            let has = after.profiles.get(profile.name.as_str());
            has.map(rest_of) == Some(before.expected(profile, handed))
        })
}

/// What a file says without the setup.
struct Rest {
    /// All of it, without the profiles.
    rest: Tables,
    /// The profiles as they are.
    profiles: Table,
}

impl Rest {
    fn of(text: &str) -> Option<Self> {
        let mut tables = Tables::of(text)?;
        let profiles = tables.run.remove("profiles");
        let profiles = profiles.and_then(|profiles| profiles.as_table().cloned());
        Some(Self {
            rest: tables.without(&CHANGED),
            profiles: profiles.unwrap_or_default(),
        })
    }

    /// The rest of what `profile` is to say: that of the one it is made of, without the roles it
    /// leaves, and what is `handed` on to each agent it begins to name.
    fn expected(&self, profile: &WantedProfile, handed: &HandedOn<'_>) -> Table {
        let of = profile.was.as_ref();
        let of = of.and_then(|was| self.profiles.get(was.as_str()));
        let mut rest = of.map(rest_of).unwrap_or_default();
        let roles = [
            (RunRole::Implementer, &profile.implementer),
            (RunRole::Reviewer, &profile.reviewer),
        ];
        for (role, wanted) in roles {
            let options = options_of(role);
            match wanted {
                WantedRole::Left => {
                    rest.remove(options);
                }
                WantedRole::Agent(_) if !names(of, role) => {
                    let usual = self.rest.run.get(options);
                    let handed = handed.to(profile, role).filter_map(|key| {
                        let item = usual.and_then(|usual| usual.get(key))?;
                        Some((key.to_owned(), item.clone()))
                    });
                    let handed = Table::from_iter(handed);
                    if !handed.is_empty() {
                        rest.insert(options.to_owned(), Value::Table(handed));
                    }
                }
                WantedRole::Agent(_) | WantedRole::Kept => {}
            }
        }
        rest
    }
}

/// Whether `profile` names an agent for `role`.
fn names(profile: Option<&Value>, role: RunRole) -> bool {
    let has = |key: &str| profile.is_some_and(|profile| profile.get(key).is_some());
    has(role.as_str()) || has(options_of(role))
}

/// What a profile says without the setup.
fn rest_of(profile: &Value) -> Table {
    CHANGED.rest_of(profile.as_table().cloned().unwrap_or_default())
}
