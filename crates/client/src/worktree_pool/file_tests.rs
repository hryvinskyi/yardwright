use std::fs;

use yw_domain::worktree::settings::{PoolDraft, PoolSays, StandingField};

use super::*;

const POOL: &str = "\
# The trees that are lent.
[worktrees]
count = 3 # one for each of us
# Everything a tree needs.
prepare = \"./scripts/prepare\"
reset   = \"./scripts/reset\"

# About no key of its own.

# Stops what a tree left running.
idle = \"./scripts/stop\" # at once
base = \"origin/main\"
# Nothing below.
";

fn read(text: &str) -> PoolFile {
    let path = Path::new("/home/alice/widgets/.git/yw/worktrees.toml");
    let text = Some(text.to_owned());
    PoolFile::read(path, text, Path::new("/home/alice/widgets")).unwrap()
}

fn says(file: &PoolFile) -> PoolSays {
    file.standing(Vec::new(), None, None).says
}

/// The pool as a person has it in the form, who was shown `file`.
fn shown(file: &PoolFile) -> PoolDraft {
    let is = |field: Option<StandingField>| match field {
        Some(StandingField::Is(text)) => Some(text),
        Some(StandingField::InFile) | None => None,
    };
    match says(file) {
        PoolSays::None => PoolDraft {
            count: 2,
            prepare: Some("./scripts/prepare".to_owned()),
            reset: Some("./scripts/reset".to_owned()),
            idle: None,
            idle_after: None,
            root: None,
            prefix: None,
            base: None,
        },
        PoolSays::Fields(fields) => PoolDraft {
            count: fields.count.into(),
            prepare: is(Some(fields.prepare)),
            reset: is(Some(fields.reset)),
            idle: is(fields.idle),
            idle_after: is(fields.idle_after),
            root: is(fields.root),
            prefix: is(fields.prefix),
            base: is(fields.base),
        },
    }
}

/// What becomes of `file` when a person changes this in the form.
fn ask(
    file: &PoolFile,
    change: impl FnOnce(&mut PoolDraft),
) -> Result<PoolEdit, PoolChangeRefused> {
    let mut draft = shown(file);
    change(&mut draft);
    file.changed(file.digest(), &draft.parse()?)
}

#[test]
fn another_command_changes_one_text_however_the_file_is_written() {
    let dotted = "worktrees.count = 3\nworktrees.prepare = \"./scripts/prepare\" # all\nworktrees.reset = \"true\"\n";
    let inline =
        "worktrees = { count = 3, prepare = \"./scripts/prepare\", reset = \"true\" } # all\n";
    let windows = POOL.replace('\n', "\r\n");
    for text in [POOL, dotted, inline, &windows] {
        let edit = ask(&read(text), |draft| {
            draft.prepare = Some("./scripts/all".to_owned());
        });
        let edit = edit.unwrap();
        let changed = text.replace("\"./scripts/prepare\"", "\"./scripts/all\"");
        assert_eq!(edit.file.text(), changed);
        assert_eq!(edit.fields, BTreeSet::from([PoolField::Prepare]));
    }
    let same = ask(&read(POOL), |_| {}).unwrap();
    assert_eq!((same.file.text(), same.fields), (POOL, BTreeSet::new()));
}

#[test]
fn a_field_that_is_emptied_leaves_the_file_with_what_is_written_about_it() {
    for (text, end) in [
        (POOL.to_owned(), "\n"),
        (POOL.replace('\n', "\r\n"), "\r\n"),
    ] {
        let edit = ask(&read(&text), |draft| draft.idle = None).unwrap();
        let gone = [
            "# Stops what a tree left running.",
            "idle = \"./scripts/stop\" # at once",
        ];
        let gone: String = gone.map(|line| line.to_owned() + end).concat();
        assert_eq!(edit.file.text(), text.replace(&gone, ""));
        assert_eq!(edit.file.settings().unwrap().idle, None);
    }
}

#[test]
fn a_command_of_several_lines_is_the_same_command_in_a_file_from_windows() {
    let lines = "./scripts/prepare\n./scripts/link \"all\"";
    let edit = ask(&read(&POOL.replace('\n', "\r\n")), |draft| {
        draft.prepare = Some(lines.to_owned());
    });
    assert_eq!(edit.unwrap().file.settings().unwrap().prepare, lines);
}

#[test]
fn a_pool_is_made_of_what_was_typed_and_of_nothing_that_holds_by_default() {
    let made = "[worktrees]\ncount = 2\nprepare = \"./scripts/prepare\"\nreset = \"./scripts/reset\"\nroot = \"../pool\"\n";
    let note = "# Kept from before.\n";
    for (text, expected) in [
        ("", made.to_owned()),
        (note, format!("{note}\n{made}")),
        (
            &note.replace('\n', "\r\n"),
            format!("{note}\n{made}").replace('\n', "\r\n"),
        ),
    ] {
        let none = read(text);
        assert_eq!(none.settings(), None);
        let edit = ask(&none, |draft| draft.root = Some("../pool".to_owned())).unwrap();
        assert_eq!(edit.file.text(), expected);
        assert_eq!(edit.change.before, None);
    }
}

#[test]
fn a_change_of_another_pool_than_the_one_that_was_shown_is_refused() {
    let path = Path::new("/home/alice/widgets/.git/yw/worktrees.toml");
    let none = PoolFile::read(path, None, Path::new("/home/alice/widgets")).unwrap();
    let shown_to_her = read(POOL);
    let wanted = shown(&none).parse().unwrap();
    // What the form does not show of a command is told apart too.
    let long = |last: char| POOL.replace("./scripts/stop", &format!("{}{last}", "a".repeat(1001)));
    let (long, longer) = (read(&long('a')), read(&long('b')));
    assert_eq!(says(&long), says(&longer));
    let spelled_out = read(&POOL.replace("base", "prefix = \"worktree\"\nbase"));
    for (seen, now) in [
        (&none, &shown_to_her),
        (&long, &longer),
        (&shown_to_her, &spelled_out),
    ] {
        let refused = now.changed(seen.digest(), &wanted).unwrap_err();
        assert_eq!(refused, PoolChangeRefused::Changed);
    }
    let commented = read(&POOL.replace("Everything", "All that"));
    assert_eq!(commented.digest(), shown_to_her.digest());
}

#[test]
fn what_only_the_file_shows_stays_when_another_field_changes() {
    let long = "a".repeat(1001);
    for name in ["stop", "reset"] {
        let text = POOL.replace(&format!("./scripts/{name}"), &long);
        let edit = ask(&read(&text), |draft| draft.count = 4).unwrap();
        assert_eq!(edit.file.text(), text.replace("= 3", "= 4"));
    }
    let text = POOL.replace("./scripts/stop", &long);
    let refused = ask(&read(&text), |draft| draft.idle = Some("true".to_owned()));
    let why = PoolFault::InFile;
    assert_eq!(refused, Err(PoolField::Idle.refused(why).into()));
}

#[test]
fn a_change_that_no_pool_of_this_checkout_can_have_names_its_field() {
    use PoolField::{Reset, Root};
    let refused = |change: fn(&mut PoolDraft)| ask(&read(POOL), change).unwrap_err();
    let inside = refused(|draft| draft.root = Some("../widgets/pool".to_owned()));
    assert_eq!(inside, Root.refused(PoolFault::InsideCheckout).into());
    let none = refused(|draft| draft.reset = None);
    assert_eq!(none, Reset.refused(PoolFault::Empty).into());
}

#[test]
fn a_file_whose_lines_end_in_two_ways_is_named_and_left_as_it_is() {
    let mixed = read(&POOL.replacen('\n', "\r\n", 1));
    let refused = ask(&mixed, |draft| draft.count = 4).unwrap_err();
    assert_eq!(refused, PoolChangeRefused::Text(TextRefused::LineEnds));
    assert!(refused.to_string().starts_with("worktrees.toml ends some"));
}

#[test]
fn a_pool_is_the_same_place_however_its_directory_is_spelled() {
    let spelled = |root: &str| {
        let edit = ask(&read(POOL), |draft| draft.root = Some(root.to_owned())).unwrap();
        assert_eq!(edit.fields, BTreeSet::from([PoolField::Root]));
        edit.change.concerns_holders()
    };
    assert!(!spelled("../widgets-worktrees"));
    assert!(spelled("../pool"));
}

#[cfg(unix)]
mod on_disk {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;

    #[test]
    fn worktrees_live_beside_a_checkout_in_a_directory_that_can_be_made() {
        use PoolFault::{AroundCheckout, InsideCheckout, NoParent, NotWritable};
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let checkout = at("work/widgets");
        fs::create_dir_all(checkout.join("tools")).unwrap();
        symlink(checkout.join("tools"), at("link")).unwrap();
        symlink(at("nowhere"), at("dangling")).unwrap();
        fs::write(at("file"), "").unwrap();
        for closed in ["closed/made", "mounts/open"] {
            fs::create_dir_all(at(closed)).unwrap();
        }
        let close = |name, mode| fs::set_permissions(at(name), fs::Permissions::from_mode(mode));
        for name in ["closed/made", "closed", "mounts"] {
            close(name, 0o555).unwrap();
        }
        let found = [
            ("work/widgets/pool", Err(InsideCheckout)),
            ("link/pool", Err(InsideCheckout)),
            ("work", Err(AroundCheckout)),
            ("nowhere/pool", Err(NoParent)),
            ("closed/pool", Err(NotWritable)),
            ("closed/made", Err(NotWritable)),
            ("file", Err(NotWritable)),
            ("dangling", Err(NotWritable)),
            ("work/widgets-worktrees", Ok(())),
            // What it is in takes nothing new, and need not.
            ("mounts/open", Ok(())),
        ]
        .map(|(root, expected)| (root, check_root(&checkout, &at(root)), expected));
        for name in ["closed", "closed/made", "mounts"] {
            close(name, 0o755).unwrap();
        }
        for (root, found, expected) in found {
            assert_eq!(found, expected, "{root}");
        }
        let left = fs::read_dir(at("work")).unwrap().count();
        assert_eq!(left, 1, "nothing is left of having tried");
    }

    #[test]
    fn a_directory_is_looked_at_when_the_pool_is_new_or_moves() {
        let dir = tempfile::tempdir().unwrap();
        let checkout = dir.path().join("widgets");
        fs::create_dir_all(checkout.join(".git/yw")).unwrap();
        let dirs = GitDirs::at(&checkout).unwrap();
        let no_parent = Err(PoolField::Root.refused(PoolFault::NoParent));

        let none = PoolFile::at(&dirs, &checkout).unwrap();
        let nowhere = |draft: &mut PoolDraft| draft.root = Some("../nowhere/pool".to_owned());
        let new = ask(&none, nowhere).unwrap();
        assert_eq!(new.root_can_be_used(), no_parent);

        fs::write(settings_file(&dirs), new.file.text()).unwrap();
        let stands = PoolFile::at(&dirs, &checkout).unwrap();
        assert_eq!(stands, new.file);
        let larger = ask(&stands, |draft| draft.count = 4).unwrap();
        assert_eq!(larger.root_can_be_used(), Ok(()));
        let moved = ask(&stands, |draft| {
            draft.root = Some("../nowhere/other".to_owned());
        });
        assert_eq!(moved.unwrap().root_can_be_used(), no_parent);
    }
}
