//! What is told of a program that is not there, and of an agent that has one.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

use tempfile::TempDir;

use super::*;
use crate::commands::run::diagnostics::inspect;
use crate::hosts::AGENT_PROGRAMS;

/// Settings that lead every run to a pipeline that only answers.
const LED: &str = "[run]\npipeline = 'research'\n";

/// A checkout with that pipeline, and the folder of its run settings.
fn checkout() -> (TempDir, PathBuf) {
    let place = tempfile::tempdir().unwrap();
    let made = Command::new("git")
        .args(["init", "-q"])
        .arg(place.path())
        .status();
    assert!(made.unwrap().success());
    let settings = place.path().join(".git/yw");
    fs::create_dir_all(settings.join("pipelines")).unwrap();
    let research = "contract = 1\ntitle = 'An answer'\n\
        [[steps]]\nname = 'research'\ndoes = 'answer'\ninstructions = 'Answer.'\n";
    fs::write(settings.join("pipelines/research.toml"), research).unwrap();
    (place, settings)
}

#[test]
fn a_missing_gh_is_told_as_a_stop_even_where_the_settings_lead_every_run_to_an_answer() {
    let (place, settings) = checkout();
    let programs = place.path().display().to_string();
    let env = HashMap::from([("PATH".to_owned(), programs)]);
    let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
    for (settings_say, standing) in [
        (checks.to_owned(), "blocked"),
        (format!("{LED}{checks}"), "live only"),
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
        let parts = report.parts(&Proven::new());
        assert!(parts.contains(&told), "{settings_say}");
    }
}

#[test]
fn a_base_that_is_no_branch_is_told_as_a_fault_of_the_settings_and_one_not_fetched_is_left_to_a_run()
 {
    let (place, settings) = checkout();
    let origin = [
        "remote",
        "add",
        "origin",
        "https://git.example.com/widgets.git",
    ];
    let added = Command::new("git")
        .arg("-C")
        .arg(place.path())
        .args(origin)
        .status();
    assert!(added.unwrap().success());
    for (base, printed_as, standing) in [
        (
            "main~0",
            "Base blocked (base_is_no_branch)",
            PartStanding::Amiss,
        ),
        (
            "origin/main",
            "Base live only (base_not_fetched)",
            PartStanding::Fit,
        ),
    ] {
        let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
        let settings_say = format!("[run]\nbase = '{base}'\n{checks}");
        fs::write(settings.join("run.toml"), settings_say).unwrap();
        let env = HashMap::from([("PATH".to_owned(), "/bin".to_owned())]);
        let report = inspect(place.path(), &env);
        let printed = report.text();
        assert!(printed.contains(printed_as), "{printed}");
        let told = report.parts(&Proven::new()).swap_remove(0);
        assert_eq!(
            (told.part, told.standing),
            (MachinePart::Settings, standing)
        );
        let names_it = told.why.is_some_and(|why| why.contains(base));
        assert_eq!(names_it, standing == PartStanding::Amiss, "{base}");
    }
}

#[test]
fn a_program_that_cannot_judge_the_work_stops_every_run_but_those_that_only_answer() {
    let (place, settings) = checkout();
    let env = HashMap::from([("PATH".to_owned(), "/bin".to_owned())]);
    let missing = place.path().join("none/extension.toml");
    let missing = missing.display().to_string();
    let checks = format!(
        "[[run.extensions]]\nmanifest = '{missing}'\n\
         [[run.checks]]\nname = 'licences'\nextension = 'example.licences'\n"
    );
    for (settings_say, standing, told) in [
        (checks.clone(), "blocked", PartStanding::Amiss),
        (format!("{LED}{checks}"), "live only", PartStanding::Unseen),
    ] {
        fs::write(settings.join("run.toml"), &settings_say).unwrap();
        let report = inspect(place.path(), &env);
        let printed = report.text();
        let line = format!("  Checks {standing} (1 required, ");
        assert!(printed.contains(&line), "{printed}");
        assert!(printed.contains(&missing), "{printed}");
        let parts = report.parts(&Proven::new());
        let is_checks = |part: &&CheckedPart| part.part == MachinePart::Checks { count: 1 };
        let checks = parts.iter().find(is_checks).unwrap();
        assert_eq!(checks.standing, told, "{settings_say}");
        assert!(checks.why.as_ref().unwrap().contains(&missing));
    }
}

#[test]
fn an_agent_whose_settings_are_right_can_still_have_a_program_that_no_run_can_use() {
    let (place, settings) = checkout();
    let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
    fs::write(settings.join("run.toml"), checks).unwrap();
    let command = AGENT_PROGRAMS[0].1.command();
    let program = place.path().join(command);
    fs::write(&program, "").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let programs = place.path().display().to_string();
    let env = HashMap::from([("PATH".to_owned(), programs)]);
    let report = inspect(place.path(), &env);
    let why = "Some Agent is not a version that yw knows.".to_owned();
    for (found, standing, why) in [
        (Some(Ok(())), PartStanding::Fit, None),
        (Some(Err(why.clone())), PartStanding::Amiss, Some(why)),
        (None, PartStanding::Unseen, None),
    ] {
        let proven: Proven = found.map(|found| (command, found)).into_iter().collect();
        let parts = report.parts(&proven).into_iter();
        let agents = parts.filter(|part| matches!(part.part, MachinePart::Agent { .. }));
        let told: Vec<_> = agents.map(|agent| (agent.standing, agent.why)).collect();
        assert_eq!(told, [(standing, why.clone()), (standing, why)]);
    }
}
