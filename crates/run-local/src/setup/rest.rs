//! Whether everything in the run settings that the browser does not change is still there after a
//! change: the commands, the limits and how long an agent may take for one of its own.
//!
//! A role that a profile names no agent for has the limit of the usual one. A profile that begins to
//! name one takes that limit along, since the runs with it would have none otherwise.

use toml::{Table, Value};

use yw_domain::run::setup::{RunRole, WantedProfile, WantedRole, WantedSetup};

use super::{LIMIT, options_of};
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
/// one. The profile that another was made of gives it the rest of what it says.
pub(super) fn is_kept(before: &str, after: &str, wanted: &WantedSetup) -> bool {
    let (Some(before), Some(after)) = (Rest::of(before), Rest::of(after)) else {
        return false;
    };
    before.rest == after.rest
        && wanted.profiles.iter().all(|profile| {
            let has = after.profiles.get(profile.name.as_str());
            has.map(rest_of) == Some(before.expected(profile))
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
    /// leaves, and the limit of each role it begins to name an agent for.
    fn expected(&self, profile: &WantedProfile) -> Table {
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
                    let limit = self
                        .rest
                        .run
                        .get(options)
                        .and_then(|usual| usual.get(LIMIT));
                    rest.extend(limit.map(|limit| {
                        let limit = Table::from_iter([(LIMIT.to_owned(), limit.clone())]);
                        (options.to_owned(), Value::Table(limit))
                    }));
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
