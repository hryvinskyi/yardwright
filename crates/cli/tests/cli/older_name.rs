//! The program installed under its older name, `dibs`: run by that name, it adds itself under its
//! own name beside the `dibs` the person started, and each name gives its own version line.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use assert_cmd::Command;

use crate::support::{status, text};

/// `name` as the platform writes a program's file name.
fn program(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The built binary, copied into `dir` as `dibs`.
fn installed_as_dibs(dir: &Path) -> PathBuf {
    let dibs = dir.join(program("dibs"));
    yw_test_server::copy_program(Path::new(env!("CARGO_BIN_EXE_yw")), &dibs).unwrap();
    dibs
}

/// `exe` with `args`, outside any checkout, with directories of its own under `home`.
fn run(exe: impl AsRef<OsStr>, args: &[&str], home: &Path) -> Command {
    let mut command = Command::new(exe);
    command
        .args(args)
        .current_dir(home)
        .env("YW_CONFIG_DIR", home.join("config"))
        .env("YW_STATE_DIR", home.join("state"))
        .env_remove("DIBS_CONFIG_DIR")
        .env_remove("DIBS_STATE_DIR")
        .env_remove("YW_TOKEN")
        .env_remove("DIBS_TOKEN")
        .env_remove("YW_LOG")
        .env_remove("DIBS_LOG")
        .timeout(std::time::Duration::from_secs(60));
    command
}

/// `exe --version`, with directories of its own under `home`.
fn version(exe: &Path, home: &Path) -> Output {
    run(exe, &["--version"], home).output().unwrap()
}

/// The names of the files in `dir`, sorted.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn run_as_dibs_alone_it_adds_yw_beside_itself_and_each_name_gives_its_own_version_line() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let dibs = installed_as_dibs(&bin);
    let version_line = |name: &str| format!("{name} {}", env!("CARGO_PKG_VERSION"));

    let first = version(&dibs, home.path());
    assert_eq!(status(&first), 0);
    assert_eq!(text(&first.stdout).trim(), version_line("dibs"));
    let yw = bin.join(program("yw"));
    assert!(yw.is_file(), "{:?}", names_in(&bin));
    let by_new_name = version(&yw, home.path());
    assert_eq!(status(&by_new_name), 0);
    assert_eq!(text(&by_new_name.stdout).trim(), version_line("yw"));
    assert_eq!(
        names_in(&bin),
        [program("dibs"), program("yw")],
        "no temporary file is left"
    );
    #[cfg(unix)]
    assert_eq!(
        fs::read_link(&dibs).unwrap(),
        PathBuf::from("yw"),
        "dibs is a link to yw"
    );
    let again = version(&dibs, home.path());
    assert_eq!(status(&again), 0);
    assert_eq!(
        text(&again.stdout).trim(),
        version_line("dibs"),
        "through the link, the name it was run by"
    );
}

#[test]
fn run_as_dibs_alone_it_updates_itself_in_the_same_run_that_added_yw() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    let releases = home.path().join("releases");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&releases).unwrap();
    let dibs = installed_as_dibs(&bin);
    let out = run(
        &dibs,
        &["self-update", "--version", env!("CARGO_PKG_VERSION")],
        home.path(),
    )
    .env(
        "YW_RELEASE_URL",
        url::Url::from_directory_path(&releases)
            .unwrap()
            .to_string(),
    )
    .output()
    .unwrap();
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout).trim(),
        format!(
            "yw {} is installed; nothing to update.",
            env!("CARGO_PKG_VERSION")
        )
    );
    assert!(bin.join(program("yw")).is_file(), "{:?}", names_in(&bin));
}

#[cfg(unix)]
#[test]
fn run_as_dibs_through_a_link_on_the_search_path_it_adds_yw_on_that_path() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    let tools = home.path().join("tools").join("dibs-0.2.0");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&tools).unwrap();
    let target = installed_as_dibs(&tools);
    std::os::unix::fs::symlink(&target, bin.join("dibs")).unwrap();
    let first = run("dibs", &["--version"], home.path())
        .env("PATH", &bin)
        .output()
        .unwrap();
    assert_eq!(status(&first), 0, "{}", text(&first.stderr));
    assert_eq!(
        names_in(&bin),
        ["dibs", "yw"],
        "yw is added on the search path"
    );
    let by_new_name = version(&bin.join("yw"), home.path());
    assert_eq!(status(&by_new_name), 0, "{}", text(&by_new_name.stderr));
    assert_eq!(
        text(&by_new_name.stdout).trim(),
        format!("yw {}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        names_in(&tools),
        ["dibs"],
        "nothing is added off the search path"
    );
}

#[cfg(unix)]
#[test]
fn in_a_directory_it_cannot_write_dibs_still_runs_warns_once_and_nothing_changes_there() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let dibs = installed_as_dibs(&bin);
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o555)).unwrap();
    if tempfile::tempfile_in(&bin).is_ok() {
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: this user writes a directory whose mode refuses writes");
        return;
    }
    let out = version(&dibs, home.path());
    let command = run(&dibs, &["status"], home.path()).output().unwrap();
    let after = names_in(&bin);
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout).trim(),
        format!("dibs {}", env!("CARGO_PKG_VERSION"))
    );
    let warned = text(&command.stderr)
        .matches("could not be added beside dibs")
        .count();
    assert_eq!(warned, 1, "{}", text(&command.stderr));
    assert_eq!(after, ["dibs"]);
    assert!(
        fs::symlink_metadata(&dibs).unwrap().file_type().is_file(),
        "dibs is left as it was"
    );
}
