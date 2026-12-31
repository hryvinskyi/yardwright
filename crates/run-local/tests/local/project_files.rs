//! A project looked at on the disk, with real git.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use tempfile::TempDir;

use yw_discovery::NotRead;
use yw_run_local::{NoLook, ProjectFiles, ProjectLook};

use crate::trees::{git, repository};

fn look(top: &Path, is_repository: bool) -> Result<ProjectLook, NoLook> {
    let deadline = Instant::now() + Duration::from_secs(20);
    Ok(ProjectFiles::of(top, is_repository, deadline)?.look(&[], deadline))
}

/// The folders of the components of what was found.
fn roots(look: &ProjectLook) -> Vec<&str> {
    look.found
        .components
        .iter()
        .map(|component| &*component.root)
        .collect()
}

fn write(top: &Path, name: &str, text: impl AsRef<[u8]>) {
    let file = top.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// Everything below `folder`, with when it was changed and what is in it.
fn all_in(folder: &Path) -> BTreeMap<String, (SystemTime, u64, Vec<u8>)> {
    let mut all = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let standing = path.symlink_metadata().unwrap();
            let text = if standing.is_file() {
                fs::read(&path).unwrap()
            } else {
                Vec::new()
            };
            let about = (standing.modified().unwrap(), standing.ino(), text);
            all.insert(path.to_string_lossy().into_owned(), about);
            if standing.is_dir() {
                folders.push(path);
            }
        }
    }
    all
}

#[test]
fn a_look_goes_by_what_git_tracks_and_by_new_files_that_it_does_not_ignore() {
    let dir = TempDir::new().unwrap();
    let top = dir.path().join("project");
    repository(&top);
    write(&top, "tracked/package.json", "{}");
    write(&top, "gone/package.json", "{}");
    write(&top, ".gitignore", "ignored/");
    repository(&dir.path().join("other"));
    git(&top, &["add", "."]);
    let other = dir.path().join("other");
    let commit = git(&other, &["rev-parse", "HEAD"]);
    let link = format!("160000,{commit},linked");
    git(&top, &["update-index", "--add", "--cacheinfo", &link]);
    fs::remove_dir_all(top.join("gone")).unwrap();
    write(&top, "ignored/package.json", "{}");
    write(&top, "new/package.json", "{}");
    repository(&top.join("inside"));
    write(&top, "inside/package.json", "{}");

    let look = look(&top, true).unwrap();
    assert_eq!(roots(&look), ["new", "tracked"]);
    assert_eq!(look.repositories, ["inside", "linked"]);
    assert_eq!((look.files, look.left_out), (4, 0));
}

#[test]
fn a_repository_can_have_a_look_start_nothing_change_nothing_and_read_nothing_outside() {
    let dir = TempDir::new().unwrap();
    let top = dir.path().join("project");
    repository(&top);
    let outside = dir.path().join("outside");
    let script = r#"{ "scripts": { "test": "from outside" } }"#;
    write(&outside, "package.json", script);
    write(&outside, "part/package.json", script);
    write(&top, ".gitattributes", "* filter=trap diff=trap\n");
    write(&top, "own/package.json", "{}");
    symlink(&outside, top.join("folder")).unwrap();
    fs::create_dir(top.join("file")).unwrap();
    symlink(outside.join("package.json"), top.join("file/package.json")).unwrap();
    git(&top, &["add", "."]);
    // Git still lists the name, and only a link leads to it now.
    fs::remove_dir_all(top.join("own")).unwrap();
    symlink(&outside, top.join("own")).unwrap();

    let trap = dir.path().join("trap");
    fs::write(
        &trap,
        format!("#!/bin/sh\ntouch {}/sprung\n", dir.path().display()),
    )
    .unwrap();
    fs::set_permissions(&trap, fs::Permissions::from_mode(0o755)).unwrap();
    let trap = trap.to_str().unwrap();
    for name in [
        "core.fsmonitor",
        "filter.trap.clean",
        "filter.trap.process",
        "diff.trap.textconv",
    ] {
        git(&top, &["config", name, trap]);
    }
    git(
        &top,
        &["config", "core.hooksPath", dir.path().to_str().unwrap()],
    );
    git(
        &top,
        &["config", "core.worktree", outside.to_str().unwrap()],
    );

    let before = all_in(dir.path());
    let look = look(&top, true).unwrap();
    assert_eq!(all_in(dir.path()), before);
    assert_eq!(look.found.proposals, []);
    let expected = ["file/package.json", "own/package.json"]
        .map(|name| (name.to_owned(), NotRead::NotOrdinary));
    assert_eq!(look.found.not_looked_at.files, expected);
}

#[test]
fn a_folder_that_is_no_repository_is_looked_at_without_the_code_of_others() {
    let dir = TempDir::new().unwrap();
    let folders = [
        "web",
        "web/node_modules/a",
        "vendor/b",
        ".hidden",
        "target/c",
    ];
    for folder in folders {
        write(dir.path(), &format!("{folder}/package.json"), "{}");
    }
    symlink(dir.path(), dir.path().join("around")).unwrap();
    let look = look(dir.path(), false).unwrap();
    assert_eq!((roots(&look), look.files), (vec!["web"], 1));
}

#[test]
fn a_folder_that_cannot_be_read_is_told() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "web/package.json", "{}");
    let closed = dir.path().join("closed");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    // Whoever may read everything can read it all the same.
    let is_closed = fs::read_dir(&closed).is_err();
    let look = look(dir.path(), false).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(roots(&look), ["web"]);
    let not_read = &look.found.not_looked_at.files;
    let told: Vec<_> = not_read.iter().map(|(name, _)| &**name).collect();
    let expected: &[&str] = if is_closed { &["closed"] } else { &[] };
    assert_eq!(told, expected);
}

#[test]
fn a_file_that_is_too_long_or_no_text_is_told_and_the_others_are_read() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "a/package.json", " ".repeat(1024 * 1024 + 1));
    write(dir.path(), "b/package.json", [0xff, 0xfe]);
    write(
        dir.path(),
        "c/package.json",
        r#"{ "scripts": { "test": "node --test" } }"#,
    );
    let look = look(dir.path(), false).unwrap();
    let not_read: Vec<_> = look
        .found
        .not_looked_at
        .files
        .iter()
        .map(|(_, why)| why)
        .collect();
    assert_eq!(
        not_read,
        [&NotRead::TooLong(1024 * 1024), &NotRead::NotText]
    );
    assert_eq!(look.found.proposals.len(), 1);
}

#[test]
fn a_look_ends_when_its_time_is_up_or_git_refuses() {
    let dir = TempDir::new().unwrap();
    repository(dir.path());
    for is_repository in [true, false] {
        let ended = ProjectFiles::of(dir.path(), is_repository, Instant::now());
        assert!(matches!(ended, Err(NoLook::OutOfTime)), "{ended:?}");
    }
    fs::write(dir.path().join(".git/config"), "[core").unwrap();
    let refused = look(dir.path(), true);
    assert!(
        matches!(&refused, Err(NoLook::Git(said)) if said.contains("config")),
        "{refused:?}"
    );
}
