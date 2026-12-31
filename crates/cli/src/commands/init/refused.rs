//! Why `yw init` wrote nothing.

use yw_domain::run::commands::WhyInTheWay;
use yw_run_local::{ChoiceRefused, Offers, as_rows};

use super::super::run::{COMPARES, NotPut, Place};
use crate::failure::{Failure, sentence};

/// How many ids are named to a person who named another one.
const MOST_IDS: usize = 12;

/// That nothing is proposed by the name `id`.
pub(super) fn unknown(id: &str, offers: &Offers<'_>) -> Failure {
    let ids = offers.all.iter().map(|offer| &*offer.proposal.id);
    let mut named: Vec<&str> = ids.take(MOST_IDS).collect();
    let known = if named.is_empty() {
        "It proposes nothing here.".to_owned()
    } else {
        if offers.all.len() > MOST_IDS {
            named.push("and more, which yw init --look --all names");
        }
        format!("It proposes {}.", named.join(", "))
    };
    let why = format!("yw init proposes nothing by the name {id}. {known}");
    Failure::config("unknown_proposal", why)
}

/// Why nothing can be made of what was chosen of the `offers`.
pub(super) fn not_decided(why: &ChoiceRefused, offers: &Offers<'_>, place: &Place) -> Failure {
    match why {
        ChoiceRefused::Unknown(id) => unknown(id, offers),
        ChoiceRefused::Open { id, commands } => {
            let commands = commands.join("' or '");
            let why = sentence(&why.to_string());
            Failure::config(
                "open_proposal",
                format!("{why} Say it with --set {id}='<command>': '{commands}'."),
            )
        }
        ChoiceRefused::IsThere { .. } => Failure::config(
            "in_the_settings",
            format!(
                "{} yw init takes nothing out of the settings: delete the row in {}.",
                sentence(&why.to_string()),
                place.settings.display()
            ),
        ),
        ChoiceRefused::NameTaken(_) => Failure::config("name_taken", sentence(&why.to_string())),
        ChoiceRefused::NoCheck => Failure::refused(
            "no_check",
            "There are no run settings to write: a run needs a check that judges the work, and none is chosen. \
             Take one that is proposed with --take <id> or --set <id>='<command>', or name your own: --check tests='<command>'.",
        ),
        ChoiceRefused::Field { .. } => {
            let why = format!("Nothing was written. {}", sentence(&why.to_string()));
            Failure::config("unfit_command", why)
        }
        ChoiceRefused::ByHand { why, lines } => Failure::refused(
            "by_hand",
            format!(
                "{} was not changed: {} These rows can be added there by hand:\n{}",
                place.settings.display(),
                sentence(&why.to_string()),
                as_rows(lines)
            ),
        ),
        ChoiceRefused::Settings(why) => {
            let why = format!("Nothing was written: no run could follow the settings: {why}");
            Failure::config("unfit_settings", sentence(&why))
        }
    }
}

/// Why what was chosen is not in the files of the `place`.
pub(super) fn not_put(why: &NotPut, place: &Place) -> Failure {
    match why {
        NotPut::Changed => Failure::refused(
            "changed_meanwhile",
            "Nothing was written: the run settings were changed since the project was looked at. Run yw init again.",
        ),
        NotPut::Linked => {
            let folder = place.settings.parent().unwrap_or(&place.settings);
            let why = format!(
                "Nothing was written: run.toml or init.toml in {} is a link, and yw writes through none.",
                folder.display()
            );
            Failure::refused("linked_settings", why)
        }
        NotPut::InTheWay(runs) => {
            let runs = runs.all().iter().map(|(run, why)| match why {
                WhyInTheWay::Compares => run.to_string(),
                WhyInTheWay::LedByAnOlderYw
                | WhyInTheWay::OwnTree
                | WhyInTheWay::HoldsVariable
                | WhyInTheWay::HoldsServer => format!("{run}, which cannot read the new settings"),
            });
            let runs: Vec<String> = runs.collect();
            let why = format!(
                "Nothing was written, for runs that are not over began with other commands: {}. If the settings \
                 change, {COMPARES} Let them end first, or make the change with --despite-runs.",
                runs.join("; ")
            );
            Failure::refused("runs_at_work", why)
        }
        NotPut::Failed(why) => Failure::config(
            "not_written",
            sentence(&format!("Nothing was written: {why}")),
        ),
    }
}
