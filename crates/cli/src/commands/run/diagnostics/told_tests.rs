//! What is told of a program that is not there.

use std::collections::HashMap;
use std::fs;

use super::*;
use crate::commands::run::diagnostics::inspect;

#[test]
fn a_missing_gh_stops_no_run_where_all_only_answer_but_stops_those_from_the_browser() {
    let place = tempfile::tempdir().unwrap();
    let settings = place.path().join(".git/yw");
    fs::create_dir_all(settings.join("pipelines")).unwrap();
    fs::write(place.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let research = "contract = 1\ntitle = 'An answer'\n\
        [[steps]]\nname = 'research'\ndoes = 'answer'\ninstructions = 'Answer.'\n";
    fs::write(settings.join("pipelines/research.toml"), research).unwrap();
    let programs = place.path().display().to_string();
    let env = HashMap::from([("PATH".to_owned(), programs)]);
    let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
    let led = "[run]\npipeline = 'research'\n";
    for (settings_say, standing) in [
        (checks.to_owned(), "blocked"),
        (format!("{led}{checks}"), "live only"),
    ] {
        fs::write(settings.join("run.toml"), &settings_say).unwrap();
        let report = inspect(place.path(), &env);
        let printed = report.text();
        assert!(printed.contains(&format!("  gh {standing} (")), "{printed}");
        assert!(printed.contains("  git blocked ("), "{printed}");
        let gh = MachinePart::Program {
            name: GH.to_owned(),
        };
        let told = CheckedPart::of(gh, PartStanding::Amiss);
        assert!(report.parts().contains(&told), "{settings_say}");
    }
}
