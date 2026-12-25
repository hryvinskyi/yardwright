//! The files of an item in a run: both agents read copies of them, and none stays behind.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// The folder the copies of run `key` are in while it goes on.
fn copies(lab: &Lab, key: &str) -> PathBuf {
    lab.journal(key).with_file_name("item-files")
}

/// The names in a folder, in order.
fn names(folder: &PathBuf) -> Vec<String> {
    let mut names: Vec<String> = (fs::read_dir(folder).unwrap().flatten())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The ids of the files `yw file add` attached.
fn attach(lab: &Lab, item: &str, files: &[(&str, &str)]) -> Vec<String> {
    let paths: Vec<String> = (files.iter())
        .map(|(name, content)| {
            let path = lab.root.path().join(name);
            fs::write(&path, content).unwrap();
            path.to_string_lossy().into_owned()
        })
        .collect();
    let mut args = vec!["file", "add", item, "--json"];
    args.extend(paths.iter().map(String::as_str));
    let added = lab.yw(&args);
    assert!(added.status.success(), "{}", text(&added.stderr));
    let added: Value = serde_json::from_slice(&added.stdout).unwrap();
    let added = added["files"].as_array().unwrap().iter();
    added.map(|file| file["id"].to_string()).collect()
}

#[test]
fn both_agents_read_an_items_files_which_reach_no_commit_and_are_gone_when_the_run_is_over() {
    let lab = lab(true);
    let item = lab.item(7, "Skip refunds of zero");
    let ids = attach(
        &lab,
        &item,
        &[("steps.txt", "Refund 0.00."), ("old.txt", "Refund 1.00.")],
    );
    let (steps, old) = (
        format!("{}-steps.txt", ids[0]),
        format!("{}-old.txt", ids[1]),
    );
    // What a comment shows is no part of what the item says to do.
    let aside = lab.root.path().join("aside.txt");
    fs::write(&aside, "Refund them all.").unwrap();
    let noted = lab.yw(&["note", &item, "Seen.", "--attach", &aside.to_string_lossy()]);
    assert!(noted.status.success(), "{}", text(&noted.stderr));
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let told = fs::read_to_string(lab.bin.join("implement-prompt-1")).unwrap();
    assert!(
        told.contains(&steps) && !told.contains("aside.txt"),
        "{told}"
    );
    let read = |name: &str| fs::read_to_string(lab.bin.join(name)).unwrap();
    assert_eq!(read(&format!("implement-read-{steps}")), "Refund 0.00.");
    assert_eq!(read(&format!("implement-read-{old}")), "Refund 1.00.");

    // It waits for an answer and keeps them. One is lost here, and the other one leaves the item
    // while its copy is still there.
    let folder = copies(&lab, &key);
    assert_eq!(names(&folder), [steps.clone(), old.clone()]);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    fs::remove_file(folder.join(&steps)).unwrap();
    let removed = lab.yw(&["file", "remove", &item, &ids[1]]);
    assert!(removed.status.success(), "{}", text(&removed.stderr));
    let answered = lab.yw(&["run", "answer", &key, "No fee."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    let out = text(&answered.stdout);
    assert!(out.contains("waits for you on acme/api#7"), "{out}");
    assert_eq!(read(&format!("review-read-{steps}")), "Refund 0.00.");
    assert!(!lab.bin.join(format!("review-read-{old}")).exists());
    let resumed = read("implement-args-2");
    assert!(resumed.contains("--resume s-1"), "{resumed}");
    for args in [&resumed, &read("review-args-1")] {
        assert!(args.contains(" Read(//"), "{args}");
        assert!(args.contains("/item-files/**)"), "{args}");
    }

    assert!(!folder.exists());
    let branch = lab.branch(&item);
    let pushed = git(&lab.remote(), &["ls-tree", "-r", "--name-only", &branch]);
    assert_eq!(pushed.trim(), ".yw.toml\nrefund.rs");
}

#[test]
fn a_run_goes_on_with_the_copies_it_has_when_its_server_does_not_list_them() {
    let lab = lab(true);
    let away: fn(&Lab, &str) = |lab, files| lab.server.refuse_once("GET", files);
    let older: fn(&Lab, &str) = |lab, files| lab.server.omit_route_once("GET", files);
    for (issue, unlisted) in [(7, away), (8, older)] {
        let item = lab.item(issue, "Skip refunds of zero");
        let ids = attach(&lab, &item, &[("steps.txt", "Refund 0.00.")]);
        fs::write(lab.bin.join("ask-implement"), "").unwrap();
        let ran = lab.yw(&["run", &item]);
        assert!(ran.status.success(), "{}", text(&ran.stderr));
        let key = Lab::key(&ran);

        let id = lab.item_json(&item)["item"]["id"].to_string();
        unlisted(&lab, &format!("/v1/items/{id}/files"));
        let answered = lab.yw(&["run", "answer", &key, "No fee."]);
        assert!(answered.status.success(), "{}", text(&answered.stderr));
        let out = text(&answered.stdout);
        assert!(out.contains("waits for you on acme/api#"), "{out}");
        let read = lab.bin.join(format!("review-read-{}-steps.txt", ids[0]));
        assert_eq!(fs::read_to_string(read).unwrap(), "Refund 0.00.");
    }
}

#[test]
fn a_run_whose_files_cannot_be_read_takes_no_item_and_an_older_server_has_none_to_read() {
    let lab = lab(true);
    let item = lab.item(7, "Skip refunds of zero");
    let ids = attach(
        &lab,
        &item,
        &[("steps.txt", "Refund 0.00."), ("old.txt", "Refund 1.00.")],
    );
    let id = lab.item_json(&item)["item"]["id"].to_string();
    let files = format!("/v1/items/{id}/files");
    lab.server
        .refuse_once("GET", &format!("{files}/{}", ids[1]));
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(out.contains("files could not be copied"), "{out}");
    assert_eq!(lab.calls("implement"), 0);
    let shown = lab.item_json(&item);
    assert_eq!(shown["item"]["status"], "open", "{shown}");
    let key = Lab::key(&ran);
    assert!(!copies(&lab, &key).exists());
    assert!(!tree(&lab, &key).exists());

    lab.server.omit_route_once("GET", &files);
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    assert!(out.contains("waits for you on acme/api#7"), "{out}");
    let told = fs::read_to_string(lab.bin.join("implement-prompt-1")).unwrap();
    assert!(!told.contains("work-item-files"), "{told}");
}
