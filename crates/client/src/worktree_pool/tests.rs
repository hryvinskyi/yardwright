use super::*;

const POOL: &str =
    "[worktrees]\ncount = 3\nprepare = \"/opt/kit/prepare.sh\"\nreset = \"/opt/kit/reset.sh\"\n";

fn parse(text: &str) -> Result<Option<WorktreeSettings>, CheckoutError> {
    parse_settings(
        Path::new("/home/alice/widgets/.git/yw/worktrees.toml"),
        text,
        Path::new("/home/alice/widgets"),
    )
}

#[test]
fn a_worktrees_table_fills_in_its_defaults_beside_the_checkout() {
    let pool = parse(POOL).unwrap().unwrap();
    assert_eq!(pool.root, PathBuf::from("/home/alice/widgets-worktrees"));
    assert_eq!(pool.count, 3);
    assert_eq!(pool.base, "origin/main");
    assert_eq!(pool.prepare, "/opt/kit/prepare.sh");
    assert_eq!(pool.reset, "/opt/kit/reset.sh");
    assert_eq!(pool.idle, None);
    assert_eq!(pool.idle_after, Duration::minutes(30));
    let names: Vec<String> = pool.names().iter().map(ToString::to_string).collect();
    assert_eq!(names, ["worktree1", "worktree2", "worktree3"]);
    assert_eq!(
        pool.path_of(&pool.names()[1]),
        PathBuf::from("/home/alice/widgets-worktrees/worktree2")
    );

    let custom = format!(
        "{POOL}root = \"../pools/widgets\"\nprefix = \"wt-\"\nbase = \"main\"\nidle = \"stop.sh\"\nidle_after = \"1h\"\n"
    );
    let pool = parse(&custom).unwrap().unwrap();
    assert_eq!(
        pool.root,
        PathBuf::from("/home/alice/pools/widgets"),
        "a relative root is taken from the checkout, not from the git directory"
    );
    assert_eq!(pool.names()[0].as_str(), "wt-1");
    assert_eq!(pool.base, "main");
    assert_eq!(pool.idle.as_deref(), Some("stop.sh"));
    assert_eq!(pool.idle_after, Duration::hours(1));
    assert_eq!(parse("").unwrap(), None, "a file without the table");
}

#[test]
fn a_broken_rule_or_an_unknown_key_is_refused_naming_the_file() {
    for (text, needle) in [
        (format!("{POOL}size = 4\n"), "size"),
        (
            format!("server = \"https://yw.example.com\"\n{POOL}"),
            "server",
        ),
        (POOL.replace("count = 3", "count = 0"), "count is 1 to 32"),
        (POOL.replace("count = 3", "count = 33"), "count is 1 to 32"),
        (POOL.replace("count = 3\n", ""), "count is required"),
        (
            POOL.replace("reset = \"/opt/kit/reset.sh\"\n", ""),
            "reset is required",
        ),
        (format!("{POOL}prefix = \"Work Tree\"\n"), "prefix"),
        (format!("{POOL}root = \"pool\"\n"), "inside it"),
        (format!("{POOL}base = \"--force\"\n"), "base"),
        (format!("{POOL}idle_after = \"soon\"\n"), "idle_after"),
        (
            POOL.replace("\"/opt/kit/prepare.sh\"", "\" \""),
            "prepare is a command",
        ),
    ] {
        let error = parse(&text).unwrap_err().to_string();
        assert!(error.contains("worktrees.toml"), "{error}");
        assert!(error.contains(needle), "{text:?}: {error}");
    }
}

fn git_dirs(dir: &Path) -> GitDirs {
    fs::create_dir_all(dir.join(".git")).unwrap();
    GitDirs::at(dir).unwrap()
}

#[test]
fn the_settings_are_read_from_the_common_directory_and_absent_ones_are_no_pool() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = dir.path().join("widgets");
    let dirs = git_dirs(&checkout);
    assert_eq!(read_settings(&dirs, &checkout).unwrap(), None);
    assert_eq!(
        settings_file(&dirs),
        checkout.join(".git/yw/worktrees.toml")
    );
    fs::create_dir_all(checkout.join(".git/dibs")).unwrap();
    fs::write(checkout.join(".git/dibs/worktrees.toml"), POOL).unwrap();
    assert_eq!(
        settings_file(&dirs),
        checkout.join(".git/dibs/worktrees.toml"),
        "the older directory is used while the new one does not exist"
    );
    let pool = read_settings(&dirs, &checkout).unwrap().unwrap();
    assert_eq!(pool.count, 3);
    fs::create_dir_all(checkout.join(".git/yw")).unwrap();
    assert_eq!(
        read_settings(&dirs, &checkout).unwrap(),
        None,
        "once the new directory exists, the older one is not read"
    );
    fs::write(settings_file(&dirs), POOL).unwrap();
    let pool = read_settings(&dirs, &checkout).unwrap().unwrap();
    assert_eq!(pool.root, dir.path().join("widgets-worktrees"));
}

#[test]
fn a_mark_in_the_older_directory_is_read_and_written_there() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = dir.path().join("worktree2");
    let dirs = git_dirs(&worktree);
    fs::create_dir_all(worktree.join(".git/dibs")).unwrap();
    let mark = PoolWorktree {
        checkout: dir.path().join("widgets"),
        name: WorktreeName::parse("worktree2").unwrap(),
    };
    write_marker(&dirs, &mark).unwrap();
    assert!(worktree.join(".git/dibs/pool-worktree.toml").is_file());
    assert!(
        !worktree.join(".git/yw").exists(),
        "no new directory is made"
    );
    assert_eq!(read_marker(&dirs), Some(mark));
}

#[test]
fn a_mark_is_written_into_the_git_directory_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = dir.path().join("worktree2");
    let dirs = git_dirs(&worktree);
    assert_eq!(read_marker(&dirs), None);
    let mark = PoolWorktree {
        checkout: dir.path().join("widgets"),
        name: WorktreeName::parse("worktree2").unwrap(),
    };
    write_marker(&dirs, &mark).unwrap();
    write_marker(&dirs, &mark).unwrap();
    assert_eq!(read_marker(&dirs), Some(mark));
    assert!(worktree.join(".git/yw/pool-worktree.toml").is_file());
    let text = fs::read_to_string(marker_file(&dirs)).unwrap();
    assert!(text.contains("[pool_worktree]"), "{text}");
    fs::write(
        marker_file(&dirs),
        "[pool_worktree]\ncheckout = \"widgets\"\nname = \"worktree2\"\n",
    )
    .unwrap();
    assert_eq!(
        read_marker(&dirs),
        None,
        "a relative checkout marks nothing"
    );
}

#[cfg(windows)]
#[test]
fn the_files_of_a_repository_reached_by_its_verbatim_spelling_are_named_in_the_ordinary_one() {
    let dir = tempfile::tempdir().unwrap();
    let verbatim = fs::canonicalize(dir.path()).unwrap();
    assert!(verbatim.to_string_lossy().starts_with(r"\\?\"));
    let ordinary = plain(&verbatim);

    let dirs = git_dirs(&verbatim.join("widgets"));
    assert_eq!(
        settings_file(&dirs).to_string_lossy(),
        ordinary
            .join(r"widgets\.git\yw\worktrees.toml")
            .to_string_lossy()
    );

    let worktree = verbatim.join("worktree2");
    let dirs = git_dirs(&worktree);
    let mark = PoolWorktree {
        checkout: ordinary.join("widgets"),
        name: WorktreeName::parse("worktree2").unwrap(),
    };
    write_marker(&dirs, &mark).unwrap();
    assert!(
        ordinary
            .join(r"worktree2\.git\yw\pool-worktree.toml")
            .is_file(),
        "the mark lies in the git directory's yw directory"
    );
    assert_eq!(read_marker(&dirs), Some(mark));
}

#[cfg(unix)]
#[test]
fn a_pool_is_named_by_its_directory_however_it_is_spelled() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("widgets-worktrees");
    let before = pool_id(&root).unwrap();
    fs::create_dir_all(&root).unwrap();
    assert_eq!(
        pool_id(&root).unwrap(),
        before,
        "made or not, one directory"
    );
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    assert_eq!(pool_id(&link).unwrap(), before);
    assert_eq!(
        pool_id(&dir.path().join("other/../widgets-worktrees")).unwrap(),
        before
    );
    assert_ne!(
        pool_id(&dir.path().join("gadgets-worktrees")).unwrap(),
        before
    );
    assert!(pool_id(&root).unwrap().as_str().len() <= PoolId::MAX_CHARS);
}
