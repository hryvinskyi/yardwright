//! `yw try`: what it makes for a person who agrees, what it never touches, and what is left after it.

mod desk;

use std::fs;

use desk::{Desk, PERSON, PROJECT, said};
use serde_json::Value;

use crate::support::{API_REMOTE, git, json, status};

/// `yw try --yes` that comes to a running server; what it answers.
fn running(desk: &Desk) -> Value {
    let out = desk.run(&["try", "--yes", "--json"]);
    assert_eq!(status(&out), 0);
    json(&out)
}

#[test]
fn a_person_who_agrees_works_in_the_repository_at_once() {
    let desk = Desk::new();
    let out = desk.answered(&["try"], "y");
    assert_eq!(status(&out), 0);
    assert!(said(&out).contains("in emulation"), "{}", said(&out));
    assert_eq!(desk.listed_by_git(), "");

    let who = json(&desk.run(&["whoami", "--json"]));
    assert_eq!(who["member"]["handle"], PERSON);
    assert_eq!(who["project"], PROJECT);
    let item = json(&desk.run(&["new", "Refund rounding", "--json"]));
    let id = item["item"]["id"].to_string();
    let claimed = desk.run(&["claim", &id, "--area", "all"]);
    assert_eq!(status(&claimed), 0);

    let asked = desk.asked();
    assert!(asked.contains("--publish 127.0.0.1:"), "{asked}");
    let made = "admin init --project=my-widgets --admin=carol --name=Carol Example";
    assert!(asked.contains(made), "{asked}");
}

#[test]
fn nothing_is_made_until_the_person_agrees() {
    let desk = Desk::new();
    let before = desk.traces();
    for (out, code) in [
        (desk.answered(&["try", "--json"], "n"), "not_agreed"),
        (desk.answered(&["try", "--json"], ""), "not_agreed"),
        (desk.run(&["try", "--json"]), "not_a_terminal"),
    ] {
        assert_ne!(status(&out), 0);
        assert_eq!(json(&out)["error"]["code"], code);
        assert!(said(&out).contains(".yw.toml"), "{}", said(&out));
    }
    assert_eq!(
        desk.held("containers").len() + desk.held("volumes").len(),
        0
    );
    assert_eq!(desk.traces(), before);
}

#[test]
fn a_container_program_of_another_computer_is_only_asked_where_it_is() {
    let desk = Desk::new();
    let before = desk.traces();
    fs::write(desk.engine.join("address"), "ssh://root@192.0.2.7").unwrap();
    let out = desk.run(&["try", "--yes", "--json"]);
    assert_eq!(status(&out), 2);
    assert_eq!(json(&out)["error"]["code"], "engine_elsewhere");
    assert!(
        said(&out).contains("ssh://root@192.0.2.7"),
        "{}",
        said(&out)
    );
    assert!(!desk.asked().contains("--host"), "{}", desk.asked());
    assert_eq!(desk.traces(), before);
}

#[test]
fn a_computer_without_a_container_program_that_answers_is_told_what_is_missing() {
    let desk = Desk::new();
    let mut without = desk.yw(&["try", "--yes", "--json"]);
    let out = without.env("PATH", desk.git_alone()).output().unwrap();
    assert_eq!(status(&out), 2);
    assert_eq!(json(&out)["error"]["code"], "no_container_program");

    desk.set("down");
    let out = desk.run(&["try", "--yes", "--json"]);
    assert_eq!(status(&out), 3);
    assert_eq!(json(&out)["error"]["code"], "engine_silent");
    assert!(said(&out).contains("no engine answers"), "{}", said(&out));
}

#[test]
fn a_repository_or_a_terminal_that_is_set_up_already_is_left_as_it_is() {
    let desk = Desk::new();
    let api = desk.setup.checkout("api", Some("api"), API_REMOTE);
    let deep = api.join("src");
    fs::create_dir_all(&deep).unwrap();
    let mut set_up = desk.yw(&["try", "--yes", "--json"]);
    let mut signed_in = desk.yw(&["try", "--yes", "--json"]);
    let elsewhere = desk.setup.elsewhere();
    let mut nowhere = desk.yw(&["try", "--yes", "--json"]);
    for (yw, code) in [
        (set_up.current_dir(&deep), "set_up_already"),
        (
            signed_in.env("YW_TOKEN", "yw_made_up"),
            "token_in_environment",
        ),
        (nowhere.current_dir(&elsewhere), "not_a_repository"),
    ] {
        let out = yw.output().unwrap();
        assert_ne!(status(&out), 0);
        assert_eq!(json(&out)["error"]["code"], code);
    }
    assert_eq!(desk.asked(), "");
}

#[test]
fn a_try_keeps_its_address_and_its_data_from_one_start_to_the_next() {
    let desk = Desk::new();
    let first = running(&desk);
    let stopped = desk.run(&["try", "--stop"]);
    assert_eq!(status(&stopped), 0);
    assert_eq!(desk.held("running").len(), 0);
    assert_eq!(status(&desk.run(&["whoami"])), 3);

    assert_eq!(running(&desk), first);
    assert_eq!(status(&desk.run(&["whoami"])), 0);

    // Somebody tidied the containers up, and the data is still there.
    desk.tidy_up(first["container"].as_str().unwrap());
    assert_eq!(running(&desk), first);
    assert_eq!(status(&desk.run(&["whoami"])), 0);
    let made = desk.asked().matches("volume create").count();
    assert_eq!(made, 1, "{}", desk.asked());
}

#[test]
fn a_try_without_its_data_is_not_passed_off_as_the_same_one() {
    let desk = Desk::new();
    let name = running(&desk)["container"].as_str().unwrap().to_owned();
    assert_eq!(status(&desk.run(&["try", "--stop"])), 0);
    fs::remove_file(desk.engine.join("volumes").join(name)).unwrap();
    let out = desk.run(&["try", "--yes", "--json"]);
    assert_eq!(status(&out), 1);
    assert_eq!(json(&out)["error"]["code"], "try_lost");
}

#[test]
fn removing_a_try_leaves_nothing_of_it_and_touches_nothing_of_anybody_else() {
    let desk = Desk::new();
    let before = desk.traces();
    let foreign = "yw-try-0000000000000000";
    for kind in ["containers", "volumes"] {
        fs::write(desk.engine.join(kind).join(foreign), "yw.try=other").unwrap();
    }
    running(&desk);
    let out = desk.answered(&["try", "--remove"], "no");
    assert_eq!(status(&out), 1);
    assert_eq!(status(&desk.run(&["whoami"])), 0, "it is there still");

    let kept = ["runs", "run-orders", "worktrees", "cache"].map(|kind| desk.kept(kind));
    let listener = desk.listens();
    let out = desk.run(&["try", "--remove", "--yes", "--json"]);
    assert_eq!(status(&out), 1);
    assert_eq!(json(&out)["error"]["code"], "state_in_use");
    assert_eq!(status(&desk.run(&["whoami"])), 0, "it is there still");
    drop(listener);

    let out = desk.answered(&["try", "--remove"], "yes");
    assert_eq!(status(&out), 0);
    assert!(said(&out).contains("for good"), "{}", said(&out));
    for dir in kept {
        assert!(!dir.exists(), "{}", dir.display());
    }
    assert_eq!(desk.held("containers"), [foreign]);
    assert_eq!(desk.held("volumes"), [foreign]);
    assert_eq!(desk.traces(), before);

    let out = desk.run(&["try", "--remove", "--yes", "--json"]);
    assert_eq!(status(&out), 1);
    assert_eq!(json(&out)["error"]["code"], "no_try");
}

#[test]
fn a_container_that_took_the_name_and_a_settings_file_that_was_changed_stay() {
    let desk = Desk::new();
    let name = running(&desk)["container"].as_str().unwrap().to_owned();
    fs::write(desk.engine.join("containers").join(&name), "of=another").unwrap();
    let settings = desk.folder.join(".yw.toml");
    let wrote = fs::read_to_string(&settings).unwrap();
    let lines = wrote.lines().map(|line| match line.split_once(" = ") {
        Some(("project", _)) => "project = \"mine\"\n".to_owned(),
        _ => format!("{line}\n"),
    });
    let changed: String = lines.collect();
    assert_ne!(changed, wrote);
    fs::write(&settings, &changed).unwrap();

    let out = desk.run(&["try", "--remove", "--yes"]);
    assert_eq!(status(&out), 0);
    let told = said(&out);
    assert!(told.contains("stays"), "{told}");
    assert!(told.contains("delete it before the next yw try"), "{told}");
    assert_eq!(desk.held("containers"), [name]);
    assert_eq!(desk.held("volumes").len(), 0);
    assert_eq!(fs::read_to_string(&settings).unwrap(), changed);
    assert_eq!(desk.listed_by_git().trim(), "?? .yw.toml");
}

#[test]
fn a_settings_file_of_another_server_is_not_said_to_lead_nowhere() {
    let desk = Desk::new();
    running(&desk);
    let settings = desk.folder.join(".yw.toml");
    let another = "server = \"https://yw.example.com\"\nproject = \"api\"\n";
    fs::write(&settings, another).unwrap();

    let out = desk.run(&["try", "--remove", "--yes"]);
    assert_eq!(status(&out), 0);
    let said = said(&out);
    assert!(said.contains("stays"), "{said}");
    assert!(!said.contains("delete"), "{said}");
    assert_eq!(fs::read_to_string(&settings).unwrap(), another);
}

#[test]
fn a_try_whose_removal_took_nothing_away_goes_on() {
    let desk = Desk::new();
    let first = running(&desk);
    desk.set("down");
    let out = desk.run(&["try", "--remove", "--yes", "--json"]);
    assert_eq!(json(&out)["error"]["code"], "engine_silent");
    desk.unset("down");
    assert_eq!(running(&desk), first);
}

#[test]
fn a_try_that_was_not_made_to_its_end_stays_while_somebody_works_with_it() {
    let desk = Desk::new();
    let name = running(&desk)["container"].as_str().unwrap().to_owned();
    desk.leave_unfinished();
    let listener = desk.listens();
    let out = desk.run(&["try", "--yes", "--json"]);
    assert_eq!(status(&out), 1);
    assert_eq!(json(&out)["error"]["code"], "state_in_use");
    assert_eq!(desk.held("volumes"), [name.as_str()]);
    assert_eq!(status(&desk.run(&["whoami"])), 0);

    drop(listener);
    assert_ne!(running(&desk)["container"], name.as_str());
}

#[test]
fn a_try_that_was_taken_away_in_part_is_not_started_again() {
    let desk = Desk::new();
    let name = running(&desk)["container"].as_str().unwrap().to_owned();
    desk.set("clings");
    let out = desk.run(&["try", "--remove", "--yes", "--json"]);
    assert_eq!(json(&out)["error"]["code"], "left_behind");
    assert_eq!(desk.held("volumes"), [name.as_str()]);

    desk.unset("clings");
    let next = running(&desk);
    assert_ne!(next["container"], name.as_str());
    assert_eq!(desk.held("volumes"), [next["container"].as_str().unwrap()]);
    assert_eq!(status(&desk.run(&["whoami"])), 0);
}

#[test]
fn a_settings_file_that_is_written_again_is_one_git_does_not_list() {
    let desk = Desk::new();
    running(&desk);
    // The folder is gone, and the repository is cloned anew at its place.
    fs::remove_dir_all(&desk.folder).unwrap();
    fs::create_dir_all(&desk.folder).unwrap();
    git(&desk.folder, &["init", "-q", "-b", "main"]);
    running(&desk);
    assert!(desk.folder.join(".yw.toml").is_file());
    assert_eq!(desk.listed_by_git(), "");
}

#[test]
fn a_try_that_fails_takes_back_what_it_made_and_the_next_one_what_was_left() {
    let desk = Desk::new();
    let before = desk.traces();
    desk.set("fails");
    let out = desk.run(&["try", "--yes", "--json"]);
    assert_eq!(status(&out), 1);
    assert!(said(&out).contains("the disk is full"), "{}", said(&out));
    assert_eq!(
        desk.held("containers").len() + desk.held("volumes").len(),
        0
    );
    assert_eq!(desk.traces(), before);

    // This time the container program is gone before anything can be taken back.
    desk.set("dies");
    let out = desk.run(&["try", "--yes"]);
    assert_eq!(status(&out), 1);
    let left = desk.held("volumes");
    assert!(said(&out).contains(&left[0]), "{}", said(&out));

    for how in ["fails", "dies", "down"] {
        desk.unset(how);
    }
    // Without the program that has it, the volume can only be named.
    let mut yw = desk.yw(&["try", "--yes"]);
    let out = yw.env("PATH", desk.git_alone()).output().unwrap();
    assert!(said(&out).contains(&left[0]), "{}", said(&out));
}

#[test]
fn what_a_try_left_is_taken_away_before_the_next_one() {
    let desk = Desk::new();
    desk.set("fails");
    desk.set("dies");
    assert_eq!(status(&desk.run(&["try", "--yes"])), 1);
    let left = desk.held("volumes");
    for how in ["fails", "dies", "down"] {
        desk.unset(how);
    }
    let name = running(&desk)["container"].as_str().unwrap().to_owned();
    assert_ne!(name, left[0]);
    assert_eq!(desk.held("containers"), [name.as_str()]);
    assert_eq!(desk.held("volumes"), [name.as_str()]);
}

#[test]
fn a_port_that_somebody_takes_first_is_given_up_for_another() {
    let desk = Desk::new();
    desk.set("taken");
    let name = running(&desk)["container"].as_str().unwrap().to_owned();
    assert_eq!(status(&desk.run(&["whoami"])), 0);
    assert_eq!(desk.held("containers"), [name]);
}

#[test]
fn podman_does_the_same_where_there_is_no_docker() {
    let desk = Desk::with("podman", "docker");
    let here = fs::read_to_string(desk.engine.join("address")).unwrap();
    let mut yw = desk.yw(&["try", "--yes"]);
    let out = yw.env("CONTAINER_HOST", &here).output().unwrap();
    assert_eq!(status(&out), 0);
    assert!(!said(&out).contains("emulation"), "{}", said(&out));
    assert_eq!(status(&desk.run(&["whoami"])), 0);
    assert_eq!(status(&desk.run(&["try", "--remove", "--yes"])), 0);
    assert_eq!(
        desk.held("containers").len() + desk.held("volumes").len(),
        0
    );
}
