//! The scenarios of the checkout, as somebody who chooses one in the browser is told of them.

use yw_domain::proposal::{ProposalWords, ProposedName};
use yw_domain::run::candidates::{
    FirstOf, LackingVariables, OfferedBase, OfferedPublication, OfferedScenario, Scenarios,
    ShortLine,
};
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::run::tools::VariableName;
use yw_run_local::{ReleaseBase, ReleaseFile, ReleaseScenario};

use super::super::release_file::NoScenarios;
use crate::context::Context;

const MINUTE_MS: u128 = 60_000;

/// What is told of the `file`, where a listener has the variables of `ctx`.
pub(super) fn scenarios(file: Result<&ReleaseFile, &NoScenarios>, ctx: &Context) -> Scenarios {
    match file {
        Ok(file) => {
            let scenarios = file.scenarios().iter();
            let offered = scenarios.filter_map(|scenario| offered(scenario, ctx));
            Scenarios::Told(FirstOf::of(offered))
        }
        Err(none) => none.elsewhere().map_or(Scenarios::NoFile, |why| {
            Scenarios::Unusable(ProposalWords::of_reason(&why))
        }),
    }
}

/// The `scenario`; none for one whose name cannot be shown whole, so that nobody could choose it.
fn offered(scenario: &ReleaseScenario, ctx: &Context) -> Option<OfferedScenario> {
    let changes = scenario.changes.iter().flat_map(|one| &one.variables);
    let checked_by = &scenario.checked_by;
    let publication = scenario.publication.as_ref();
    let of_publication = publication.into_iter().flat_map(|one| &one.variables);
    let minutes = scenario.time.as_millis().div_ceil(MINUTE_MS);
    Some(OfferedScenario {
        name: ProposedName::parse(&scenario.name).ok()?,
        base: match &scenario.base {
            ReleaseBase::Ref(name) => OfferedBase::Ref(ForeignLine::of(name)),
            ReleaseBase::Tag(pattern) => OfferedBase::Tag(ForeignLine::of(pattern)),
        },
        recipient: ForeignLine::of(&scenario.recipient),
        lists_changes: scenario.changes.is_some(),
        checks: FirstOf::of(
            checked_by
                .checks()
                .iter()
                .map(|step| ShortLine::of(&step.name)),
        ),
        trials: scenario.trials,
        minutes: u32::try_from(minutes).unwrap_or(u32::MAX),
        publication: match publication {
            Some(publication) if publication.from_browser => OfferedPublication::Browser,
            Some(_) => OfferedPublication::Terminal,
            None => OfferedPublication::None,
        },
        lacks: LackingVariables {
            changes: lacking(changes.map(String::as_str), ctx),
            checks: lacking(checked_by.variables().iter().map(String::as_str), ctx),
            publication: lacking(of_publication.map(VariableName::as_str), ctx),
        },
    })
}

/// Those of `names` that no variable of `ctx` has.
fn lacking<'a>(names: impl Iterator<Item = &'a str>, ctx: &Context) -> FirstOf<VariableName, 30> {
    let missing = names.filter(|name| ctx.var(name).is_none());
    FirstOf::of(missing.filter_map(|name| VariableName::parse(name).ok()))
}
