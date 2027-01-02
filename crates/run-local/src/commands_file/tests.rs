use yw_domain::run::commands::{
    CommandsDraft, CommandsFault, CommandsPlace, RowDraft, RowField, TextDraft,
};

use super::*;

type Refused = ChangeRefused<CommandsFieldRefused>;

fn read(text: &str) -> CommandsFile {
    CommandsFile::read(text.to_owned()).unwrap()
}

/// What becomes of `file` when a person who sees it as it is asks for this.
fn ask(file: &CommandsFile, draft: &CommandsDraft) -> Result<CommandsFile, Refused> {
    file.changed(file.digest(), &draft.parse()?)
}

fn row(was: Option<usize>, name: &str, command: &str) -> RowDraft {
    RowDraft {
        was,
        name: name.to_owned(),
        command: command.to_owned(),
    }
}

fn checks(rows: Vec<RowDraft>) -> CommandsDraft {
    CommandsDraft {
        checks: Some(rows),
        ..CommandsDraft::default()
    }
}

fn texts(rows: &[(Option<usize>, &str)]) -> Option<Vec<TextDraft>> {
    let text = |(was, text): &(Option<usize>, &str)| TextDraft {
        was: *was,
        text: (*text).to_owned(),
    };
    Some(rows.iter().map(text).collect())
}

fn variables(rows: &[(Option<usize>, &str)]) -> CommandsDraft {
    CommandsDraft {
        variables: texts(rows),
        ..CommandsDraft::default()
    }
}

/// The parts that have rows only for some runs, each with none.
fn emptied(parts: &[CommandsPart]) -> CommandsDraft {
    use CommandsPart::{BeforePush, CleanUp, Copy, Prepare};
    let none = |part| parts.contains(&part).then(Vec::new);
    CommandsDraft {
        prepare: none(Prepare),
        before_push: none(BeforePush),
        clean_up: none(CleanUp),
        copy: parts.contains(&Copy).then(Vec::new),
        ..CommandsDraft::default()
    }
}

/// A file with a comment at everything the form could take it from.
const FILE: &str = "\
# How runs work here.
[run]
time = \"90m\" # long enough
implementer = \"alpha\"
commands = [\"./scripts/format\"] # it changes files

# What proves the work.
[[run.checks]]
name = \"tests\"
command = \"./scripts/check\" # the slow one

# Nobody likes it.
[[run.checks]] # but it stays
name = 'lint'
command = \"./scripts/lint\"

# Its options.
[run.implementer_profile]
model = \"example-1\"

# Nothing below.
";

/// The second check comes first, a new one stands between the two, and the first runs another command.
fn turned_round() -> CommandsDraft {
    checks(vec![
        row(Some(1), "lint", "./scripts/lint"),
        row(None, "types", "./scripts/types"),
        row(Some(0), "tests", "./scripts/check --all"),
    ])
}

#[test]
fn checks_change_their_places_with_what_is_written_beside_them() {
    let tables = "\
# How runs work here.
[run]
time = \"90m\" # long enough
implementer = \"alpha\"
commands = [\"./scripts/format\"] # it changes files

# Nobody likes it.
[[run.checks]] # but it stays
name = 'lint'
command = \"./scripts/lint\"

[[run.checks]]
name = \"types\"
command = \"./scripts/types\"

# What proves the work.
[[run.checks]]
name = \"tests\"
command = \"./scripts/check --all\" # the slow one

# Its options.
[run.implementer_profile]
model = \"example-1\"

# Nothing below.
";
    // Each row takes the place of another one, also where a table stands between them.
    let parted = "\
[[run.checks]]
name = \"tests\"
command = \"./scripts/check\"

[run.pull_request]
draft = true

[[run.checks]]
name = \"lint\"
command = \"./scripts/lint\"
";
    let parted_after = "
[[run.checks]]
name = \"lint\"
command = \"./scripts/lint\"

[run.pull_request]
draft = true

[[run.checks]]
name = \"types\"
command = \"./scripts/types\"
[[run.checks]]
name = \"tests\"
command = \"./scripts/check --all\"
";
    let one_line = |before: &str, after: &str| {
        let line =
            |rows: &str| format!("[run]\ntime = \"90m\"\nchecks = [{rows}] # in this order\n");
        (line(before), line(after))
    };
    let (in_a_line, in_a_line_after) = one_line(
        "{ name = \"tests\", command = \"./scripts/check\" }, { name = 'lint', command = \"./scripts/lint\" }",
        "{ name = 'lint', command = \"./scripts/lint\" }, { name = \"types\", command = \"./scripts/types\" }, { name = \"tests\", command = \"./scripts/check --all\" }",
    );
    let (in_lines, in_lines_after) = one_line(
        " # the first one first
    # What proves the work.
    { name = \"tests\", command = \"./scripts/check\" }, # the slow one

    # Nobody likes it.
    { name = \"lint\", command = \"./scripts/lint\" } # quick
    # That is all.
",
        " # the first one first

    # Nobody likes it.
    { name = \"lint\", command = \"./scripts/lint\" }, # quick
    { name = \"types\", command = \"./scripts/types\" },
    # What proves the work.
    { name = \"tests\", command = \"./scripts/check --all\" } # the slow one
    # That is all.
",
    );
    let within = |rows: &str| format!("run = {{ checks = [ {rows} ], time = \"90m\" }}\n");
    let braces = within(
        "{ command = \"./scripts/check\", name = \"tests\" }, { name = \"lint\", command = \"./scripts/lint\" }",
    );
    let braces_after = within(
        "{ name = \"lint\", command = \"./scripts/lint\" }, { name = \"types\", command = \"./scripts/types\" }, { command = \"./scripts/check --all\", name = \"tests\" }",
    );
    for (before, after) in [
        (FILE, tables),
        (parted, parted_after),
        (&in_a_line, &in_a_line_after),
        (&in_lines, &in_lines_after),
        (&braces, &braces_after),
    ] {
        let changed = ask(&read(before), &turned_round()).unwrap();
        assert_eq!(changed.text(), after);
    }
}

#[test]
fn a_row_goes_with_what_is_written_beside_it_and_leaves_the_others() {
    let last = "\n[[run.checks]]\nname = \"types\"\ncommand = \"./scripts/types\"\n";
    let lint = "\n# Nobody likes it.\n[[run.checks]] # but it stays\nname = 'lint'\ncommand = \"./scripts/lint\"\n";
    let three = FILE.replace(lint, &format!("{lint}{last}"));
    let without = checks(vec![
        row(Some(0), "tests", "./scripts/check"),
        row(Some(2), "types", "./scripts/types"),
    ]);
    let changed = ask(&read(&three), &without).unwrap();
    assert_eq!(changed.text(), FILE.replace(lint, last));

    // A name that is put right is the same row, wherever it goes.
    let line = "commands = [\"./scripts/format\"] # it changes files\n";
    let with = |rows: &str| FILE.replace(line, &format!("{line}variables = [\n{rows}]\n"));
    let wrong = with("  \"DATABSE_URL\", # the local one, never staging\n  \"TOKEN\",\n");
    let right = with("  \"TOKEN\",\n  \"DATABASE_URL\", # the local one, never staging\n");
    let put_right = variables(&[(Some(1), "TOKEN"), (Some(0), "DATABASE_URL")]);
    let changed = ask(&read(&wrong), &put_right).unwrap();
    assert_eq!(changed.text(), right);
}

/// A blank line parts such a comment from the row below it.
#[test]
fn a_comment_above_a_whole_list_is_about_none_of_its_rows() {
    let head = "# How runs work here.\n";
    let tests =
        "\n# The slow one.\n[[run.checks]]\nname = \"tests\"\ncommand = \"./scripts/check\"\n";
    let lint = "\n[[run.checks]]\nname = \"lint\"\ncommand = \"./scripts/lint\"\n";
    let file = read(&format!("{head}{tests}{lint}"));
    let [first, second] = [
        row(Some(0), "tests", "./scripts/check"),
        row(Some(1), "lint", "./scripts/lint"),
    ];
    let swapped = ask(&file, &checks(vec![second.clone(), first])).unwrap();
    assert_eq!(swapped.text(), format!("{head}{lint}{tests}"));
    let left = ask(&file, &checks(vec![second])).unwrap();
    assert_eq!(left.text(), format!("{head}{lint}"));
}

/// A row goes with the comment beside it and the one right above it. Each other one stands above what
/// comes next in the file, or ends it.
#[test]
fn a_comment_about_no_row_stays_in_its_place_when_rows_go() {
    use CommandsPart::{BeforePush, CleanUp, Copy, Prepare};
    let run = "[run]\nbase = \"main\"\n";
    let budget = "# budget_usd = 20\n";
    let list = |part: &str| {
        format!("\n# Slow.\n[[run.{part}]]\nname = \"{part}\"\ncommand = \"true\" # so far\n")
    };
    let (prepare, before_push) = (list("prepare"), list("before_push"));
    let tests = list("checks");
    let more = tests.replace("\"checks\"", "\"more\"");
    let last = tests.replace("\"checks\"", "\"last\"");
    let first_and_last = checks(vec![
        row(Some(0), "checks", "true"),
        row(Some(2), "last", "true"),
    ]);
    let in_brackets = "\
[run]
# budget_usd = 20

# What git does not keep.
copy = [ # from the checkout
    # All of it is made up.

    # Mine.
    \"config/local.toml\", # nobody else has it
    # \"fixtures\",
] # two at most
time = \"90m\"
";
    let out_of_brackets = "\
[run]
# budget_usd = 20

# All of it is made up.

# \"fixtures\",

time = \"90m\"
";
    let named = "\
[run]
variables = [
    # For the tests.

    \"TOKEN\",
    # For the pages.

    # Where they are.
    \"HOME_PAGE\", # nobody reads it
    \"REGION\",
    # \"DATABASE_URL\",
]
";
    let named_after = "\
[run]
variables = [
    # For the tests.

    # For the pages.

    \"REGION\",
    # \"DATABASE_URL\",
]
";
    let in_a_line = "copy = [\"fixtures\",\n    # \"config\",\n]";
    let in_braces = "run = { checks = [{ name = \"tests\", command = \"true\" }]";
    let in_long_braces = |copy: &str| {
        format!("{in_braces}, # just one\n    {budget}\n{copy}    time = \"90m\",\n}}\n")
    };
    let copy = "    # Mine.\n    copy = [\"config/local.toml\"], # nobody else has it\n";
    for (before, draft, after) in [
        (
            format!("{budget}{prepare}{tests}"),
            emptied(&[Prepare]),
            format!("{budget}{tests}"),
        ),
        (
            format!("{run}{budget}{prepare}{tests}"),
            emptied(&[Prepare]),
            format!("{run}{budget}{tests}"),
        ),
        (
            format!("{run}{tests}\n{budget}{prepare}"),
            emptied(&[Prepare]),
            format!("{run}{tests}\n{budget}"),
        ),
        (
            format!("{run}{budget}{prepare}# views = 1\n{before_push}\n# Nothing below.\n{tests}"),
            emptied(&[Prepare, BeforePush]),
            format!("{run}{budget}\n# views = 1\n\n# Nothing below.\n{tests}"),
        ),
        (
            format!("{run}{tests}{budget}{more}{last}"),
            first_and_last,
            format!("{run}{tests}{budget}{last}"),
        ),
        (
            format!("{in_brackets}{tests}"),
            emptied(&[Copy]),
            format!("{out_of_brackets}{tests}"),
        ),
        (
            format!("{named}{tests}"),
            variables(&[(Some(2), "REGION")]),
            format!("{named_after}{tests}"),
        ),
        (
            format!(
                "{in_braces}, {in_a_line}, clean_up = [{{ name = \"stack\", command = \"true\" }}] }}\n"
            ),
            emptied(&[Copy, CleanUp]),
            format!("# \"config\",\n{in_braces} }}\n"),
        ),
        (in_long_braces(copy), emptied(&[Copy]), in_long_braces("")),
    ] {
        let changed = ask(&read(&before), &draft).unwrap();
        assert_eq!(changed.text(), after);
    }
}

/// Two rows can share a line of a list that has several.
#[test]
fn a_row_that_comes_first_in_a_list_of_several_lines_stands_on_one_of_its_own() {
    let line = "commands = [\"./scripts/format\"]";
    let list = |rows: &str| FILE.replace(line, &format!("commands = [{rows}\n]"));
    let file = read(&list("\n  \"one\", \"two\", # both\n  \"three\""));
    let draft = CommandsDraft {
        commands: texts(&[(Some(1), "two"), (Some(2), "three"), (Some(0), "one")]),
        ..CommandsDraft::default()
    };
    let changed = ask(&file, &draft).unwrap();
    let after = list("\n  \"two\", # both\n  \"three\",\n  \"one\"");
    assert_eq!(changed.text(), after);
}

#[test]
fn a_part_is_written_where_it_was_or_beside_the_rest_and_no_other_is() {
    let clean_up = |rows| CommandsDraft {
        clean_up: Some(rows),
        ..CommandsDraft::default()
    };
    let commands = |rows: &[(Option<usize>, &str)]| CommandsDraft {
        commands: texts(rows),
        ..CommandsDraft::default()
    };
    let copy = |rows: &[(Option<usize>, &str)]| CommandsDraft {
        copy: texts(rows),
        ..CommandsDraft::default()
    };
    let variables = variables(&[
        (Some(2), "TOKEN"),
        (None, "REGION"),
        (Some(0), "DATABASE_URL"),
    ]);

    let last = "model = \"example-1\"\n";
    let stack =
        format!("{last}\n[[run.clean_up]]\nname = \"stack\"\ncommand = \"./scripts/down\"\n");
    let with_stack = FILE.replace(last, &stack);
    let line = "commands = [\"./scripts/format\"] # it changes files\n";
    let with = |more: &str| FILE.replace(line, &format!("{line}{more}"));
    let paths = with("copy = [\"config/local.toml\"]\n");
    let listed = with(
        "variables = [\n  # Where the data is.\n  \"DATABASE_URL\", # a local one\n  \"HOME_PAGE\", # nobody reads it\n  \"TOKEN\",\n]\n",
    );
    let relisted = with(
        "variables = [\n  \"TOKEN\",\n  \"REGION\",\n  # Where the data is.\n  \"DATABASE_URL\", # a local one\n]\n",
    );
    let two = FILE.replace("format\"]", "format\", \"./scripts/fix\"]");
    let none = FILE.replace("[\"./scripts/format\"]", "[]");
    let stack = "{ name = \"stack\", command = \"./scripts/down\" }";
    let bracketed = with(&format!(
        "# So that nothing is left.\nclean_up = [\n  # All of it.\n  {stack}, # slow\n] # after a run\n"
    ));
    let checks = "checks = [{ name = \"tests\", command = \"true\" }]";
    let dotted = |more: &str| format!("run.{checks}\n{more}run.time = \"90m\"\n");
    let dotted_paths = dotted("run.copy = [\"config/local.toml\"]\n");
    let braced = |more: &str| format!("run = {{ {checks}, {more}time = \"90m\" }}\n");
    let braced_stack = braced(&format!("clean_up = [{stack}], "));
    for (before, draft, after) in [
        (
            FILE,
            clean_up(vec![row(None, "stack", "./scripts/down")]),
            with_stack.as_str(),
        ),
        // An older yw reads no file with this key, so it does not stay behind.
        (&with_stack, clean_up(vec![]), FILE),
        (FILE, clean_up(vec![]), FILE),
        (&bracketed, clean_up(vec![]), FILE),
        (&dotted_paths, copy(&[]), &dotted("")),
        (&braced_stack, clean_up(vec![]), &braced("")),
        (FILE, copy(&[(None, "config/local.toml")]), &paths),
        (&paths, copy(&[]), FILE),
        (FILE, copy(&[]), FILE),
        (&listed, variables, &relisted),
        (
            FILE,
            commands(&[(Some(0), "./scripts/format"), (None, "./scripts/fix")]),
            &two,
        ),
        (FILE, commands(&[]), &none),
        (&none, commands(&[(None, "./scripts/format")]), FILE),
    ] {
        let changed = ask(&read(before), &draft).unwrap();
        assert_eq!(changed.text(), after, "{draft:?}");
    }
}

#[test]
fn a_part_beyond_the_bounds_of_the_form_is_changed_in_the_file_alone() {
    let long = "a".repeat(1001);
    let beyond = format!(
        "[run]\nvariables = [\"NOT-ONE\"]\nprepare = [{{ name = \"long\", command = \"{long}\" }}]\n"
    );
    let text = FILE.replace("[run]\n", &beyond);
    let file = read(&text);
    let standing = file.standing();
    assert_eq!(standing.prepare, StandingPart::InFile);
    assert_eq!(standing.variables, StandingPart::InFile);
    let names = |part: &StandingPart<NamedCommands>| match part {
        StandingPart::Rows(rows) => {
            let names = rows.all().iter().map(|row| row.name().to_owned());
            names.collect::<Vec<_>>()
        }
        StandingPart::InFile => panic!("{standing:?}"),
    };
    assert_eq!(names(&standing.checks), ["tests", "lint"]);

    let prepare = CommandsDraft {
        prepare: Some(vec![]),
        ..turned_round()
    };
    let place = CommandsPlace {
        part: CommandsPart::Prepare,
        row: None,
        field: None,
    };
    let why = CommandsFault::InFile;
    let refused = CommandsFieldRefused { place, why };
    assert_eq!(ask(&file, &prepare), Err(refused.into()));
    let changed = ask(&file, &turned_round()).unwrap();
    assert!(changed.text().contains(&long));
}

#[test]
fn checks_with_one_made_by_a_program_are_changed_in_the_file_alone() {
    let own = "[[run.checks]]\nname = \"licences\"\nextension = \"example.licences\"\n\
               settings = { allow = [\"MIT\"] }\n";
    let text = format!("{FILE}{own}");
    let file = read(&text);
    assert_eq!(file.standing().checks, StandingPart::InFile);

    let place = CommandsPlace {
        part: CommandsPart::Checks,
        row: None,
        field: None,
    };
    let why = CommandsFault::InFile;
    let refused = CommandsFieldRefused { place, why };
    assert_eq!(ask(&file, &turned_round()), Err(refused.into()));

    let other = CommandsDraft {
        commands: texts(&[(Some(0), "./scripts/fix")]),
        ..CommandsDraft::default()
    };
    let changed = ask(&file, &other).unwrap();
    let wanted = text.replace("./scripts/format", "./scripts/fix");
    assert_eq!(changed.text(), wanted);
}

#[test]
fn a_row_made_of_one_that_is_not_there_is_refused_at_its_place() {
    let draft = checks(vec![
        row(Some(1), "lint", "./scripts/lint"),
        row(Some(2), "types", "./scripts/types"),
    ]);
    let one_command = CommandsDraft {
        commands: texts(&[(Some(0), "./scripts/format"), (Some(1), "./scripts/fix")]),
        ..CommandsDraft::default()
    };
    for (part, draft) in [
        (CommandsPart::Checks, draft),
        (CommandsPart::Commands, one_command),
    ] {
        let place = CommandsPlace {
            part,
            row: Some(1),
            field: Some(RowField::Was),
        };
        let why = CommandsFault::Was;
        let refused = CommandsFieldRefused { place, why };
        assert_eq!(ask(&read(FILE), &draft), Err(refused.into()));
    }
}

#[test]
fn a_change_is_made_on_the_commands_that_were_shown() {
    let shown = read(FILE);
    let wanted = turned_round().parse().unwrap();
    let change = |file: &CommandsFile| file.changed(shown.digest(), &wanted);

    let agent = read(&FILE.replace("example-1", "example-2"));
    assert_eq!(agent.digest(), shown.digest());
    assert!(change(&agent).unwrap().text().contains("example-2"));

    let command = FILE.replace("./scripts/lint", "./scripts/lint --fix");
    // The form shows it no more than the one before it.
    let long = |of: char| {
        let command = of.to_string().repeat(1001);
        read(&format!(
            "{FILE}[[run.prepare]]\nname = \"long\"\ncommand = \"{command}\"\n"
        ))
    };
    assert_eq!(long('a').standing(), long('b').standing());
    assert_ne!(long('a').digest(), long('b').digest());
    for since in [read(&command), long('a'), change(&shown).unwrap()] {
        assert_eq!(change(&since), Err(ChangeRefused::Changed));
    }
}

#[test]
fn a_text_that_says_anything_else_is_no_change_of_the_commands() {
    let file = read(FILE);
    let wanted = turned_round().parse().unwrap();
    let after = ask(&file, &turned_round()).unwrap();
    assert!(file.is_changed_alone(&after, &wanted));
    for (had, has) in [
        ("90m", "9m"),
        ("example-1", "example-2"),
        ("./scripts/format", "./scripts/fix"),
        ("[run]\n", "[run]\ncopy = []\n"),
        ("./scripts/types", "./scripts/tapes"),
        ("--all", "--some"),
    ] {
        let lost = after.text().replace(had, has);
        assert_ne!(lost, after.text());
        assert!(
            !file.is_changed_alone(&read(&lost), &wanted),
            "{had} to {has}"
        );
    }
}

#[test]
fn a_change_tells_which_parts_it_moved_and_which_keys_are_new() {
    use CommandsPart::{Checks, CleanUp, Copy};
    let before = read(FILE);
    let mut draft = turned_round();
    draft.copy = texts(&[(None, "config/local.toml")]);
    draft.clean_up = Some(vec![row(None, "stack", "./scripts/down")]);
    // It is asked for as it stands.
    draft.commands = texts(&[(Some(0), "./scripts/format")]);
    let after = ask(&before, &draft).unwrap();
    let moved = BTreeSet::from([Checks, CleanUp, Copy]);
    assert_eq!(before.differs_in(&after), moved);
    assert_eq!(
        before.lacks_keys_of(&after),
        BTreeSet::from([CleanUp, Copy])
    );

    let more = CommandsDraft {
        copy: texts(&[(Some(0), "fixtures")]),
        ..CommandsDraft::default()
    };
    let more = ask(&after, &more).unwrap();
    assert_eq!(after.differs_in(&more), BTreeSet::from([Copy]));
    assert_eq!(after.lacks_keys_of(&more), BTreeSet::new());

    let began_with = RunFile::parse(FILE).unwrap().settings;
    assert_eq!(before.differs_from(Some(&began_with)), BTreeSet::new());
    assert_eq!(after.differs_from(Some(&began_with)), moved);
    // Nobody knows of a run that does not say it.
    assert_eq!(before.differs_from(None), CommandsPart::ALL.into());
}

#[test]
fn a_file_keeps_the_ends_of_its_lines() {
    let windows = FILE.replace('\n', "\r\n");
    let lines = checks(vec![
        row(Some(0), "tests", "./scripts/check"),
        row(Some(1), "lint", "./scripts/lint\n./scripts/types \"all\""),
    ]);
    let changed = ask(&read(&windows), &lines).unwrap();
    let text = changed.text().replace("\r\n", "");
    assert!(!text.contains('\n'), "{}", changed.text());
    let StandingPart::Rows(rows) = &changed.standing().checks else {
        panic!("{changed:?}");
    };
    let command = rows.all()[1].command();
    assert_eq!(command, "./scripts/lint\n./scripts/types \"all\"");

    // One line was pasted from elsewhere, and none of them can be written again as it is.
    let mixed = read(&FILE.replacen('\n', "\r\n", 1));
    assert_eq!(ask(&mixed, &lines), Err(ChangeRefused::LineEnds));
    let same = checks(vec![
        row(Some(0), "tests", "./scripts/check"),
        row(Some(1), "lint", "./scripts/lint"),
    ]);
    assert_eq!(ask(&mixed, &same), Ok(mixed));
}

/// The form would take the place away from the command, and the command would run here.
#[test]
fn a_part_whose_command_runs_in_another_place_is_changed_in_the_file_alone() {
    let on = "command = \"./scripts/there\"\non = \"php\"\n";
    let text = format!(
        "{FILE}[[run.clean_up]]\nname = \"there\"\n{on}\
         [[run.executors]]\nname = \"php\"\nextension = \"example.places\"\n"
    );
    let file = read(&text);
    assert_eq!(file.standing().clean_up, StandingPart::InFile);
    let here = read(&text.replace("on = \"php\"\n[[run.ex", "[[run.ex"));
    assert!(matches!(here.standing().clean_up, StandingPart::Rows(_)));
}
