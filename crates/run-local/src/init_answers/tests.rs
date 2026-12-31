use std::collections::BTreeSet;

use yw_discovery::{Certainty, Command, Runs, Source};
use yw_domain::run::commands::{CommandsDraft, CommandsFault, RowDraft};
use yw_domain::run::machine_project::{OwnCheck, ProjectDraft, ProposalChoice};

use super::*;
use crate::run_text::ChangeRefused;
use crate::settings::RunFile;

/// A check of the package in `root` that a manifest names, a good first answer.
fn check(root: &str, name: &str, commands: &[&str]) -> Proposal {
    let command = |text: &&str| Command {
        text: (*text).to_owned(),
        program: Some("npm".to_owned()),
    };
    Proposal {
        id: format!("check:{root}:npm:{name}"),
        stage: Stage::Check,
        root: root.to_owned(),
        kind: "npm".to_owned(),
        name: name.to_owned(),
        row: name.to_owned(),
        commands: commands.iter().map(command).collect(),
        runs: Vec::new(),
        said_by: vec![Source {
            file: "package.json".to_owned(),
            line: Some(3),
        }],
        certainty: Certainty::Named,
        in_workflow: false,
        is_recommended: true,
        by: None,
    }
}

fn not_recommended(proposal: Proposal) -> Proposal {
    Proposal {
        is_recommended: false,
        ..proposal
    }
}

/// What is said of the proposals with these ids.
fn choices<const N: usize>(proposals: [(&str, ProposalChoice); N]) -> ProjectDraft {
    ProjectDraft {
        proposals: proposals.map(|(id, choice)| (id.to_owned(), choice)).into(),
        checks: Vec::new(),
    }
}

fn set(command: &str) -> ProposalChoice {
    ProposalChoice::Set(command.to_owned())
}

fn own_check(name: &str) -> OwnCheck {
    OwnCheck {
        name: name.to_owned(),
        command: "./own".to_owned(),
    }
}

/// What a checkout keeps of `yw init`.
#[derive(Default)]
struct Kept {
    file: Option<CommandsFile>,
    answers: Answers,
}

impl Kept {
    fn offers(&self, proposals: &[Proposal]) -> Offers<'_> {
        self.offers_beside(&[], proposals)
    }

    /// The offers when these other readers told of the project too.
    fn offers_beside(&self, told_by: &[&str], proposals: &[Proposal]) -> Offers<'_> {
        let told_by: Vec<String> = told_by.iter().map(|by| (*by).to_owned()).collect();
        Offers::of(
            proposals.to_vec(),
            &told_by,
            self.file.as_ref(),
            &self.answers,
        )
    }

    /// Takes over what comes of the `choices`, as two files would keep it, and says which rows it changed.
    fn decide(&mut self, proposals: &[Proposal], choices: &ProjectDraft) -> Vec<String> {
        let decided = self.offers(proposals).decide(choices, None).unwrap();
        if let Some(file) = decided.settings {
            self.file = Some(CommandsFile::read(file.text().to_owned()).unwrap());
        }
        if let Some(answers) = decided.answers {
            self.answers = Answers::read(&answers.text().unwrap()).unwrap();
        }
        let lines = decided.lines.into_iter();
        lines
            .map(|line| format!("{}: {}", line.name, line.command))
            .collect()
    }

    /// The person writes the settings anew.
    fn write(&mut self, old: &str, new: &str) {
        let text = self.file.as_ref().unwrap().text();
        assert!(text.contains(old), "{text}");
        self.file = Some(CommandsFile::read(text.replace(old, new)).unwrap());
    }

    /// How the proposal at `at` stands, and whether it is marked.
    fn stands(&self, proposals: &[Proposal], at: usize) -> (Stands, bool) {
        let offer = self.offers(proposals).all.swap_remove(at);
        (offer.stands, offer.is_marked)
    }
}

const NOTHING: [String; 0] = [];

#[test]
fn a_first_file_has_what_was_marked_and_the_second_look_finds_nothing_to_write() {
    let proposals = [
        check("", "test", &["npm run test"]),
        not_recommended(check("", "e2e", &["npm run e2e"])),
        check("web", "lint", &["npm run lint", "pnpm run lint"]),
        check("web", "types", &["cd web && npm run types"]),
    ];
    let proposals = proposals.map(|proposal| Proposal {
        is_recommended: proposal.is_recommended && proposal.commands.len() == 1,
        ..proposal
    });
    let choices = ProjectDraft {
        checks: vec![own_check("own")],
        ..choices([
            ("check:web:npm:types", ProposalChoice::Leave),
            ("check::npm:e2e", set("npm run e2e -- --one")),
        ])
    };
    let kept = Kept::default();
    let decided = kept
        .offers(&proposals)
        .decide(&choices, Some("origin/trunk"))
        .unwrap();
    let text = decided.settings.as_ref().unwrap().text();
    let (_, written) = text.split_once("[run]").unwrap();
    assert_eq!(
        written,
        "
base = \"origin/trunk\"

[[run.checks]]
name = \"test\"
command = \"npm run test\"

[[run.checks]]
name = \"e2e\"
command = \"npm run e2e -- --one\"

[[run.checks]]
name = \"own\"
command = \"./own\"
"
    );

    let mut kept = Kept::default();
    kept.decide(&proposals, &choices);
    let ways: [&ProjectDraft; 2] = [&ProjectDraft::default(), &choices];
    for choices in ways {
        let again = kept.offers(&proposals).decide(choices, None).unwrap();
        assert_eq!((again.lines, again.settings), (vec![], None));
        assert_eq!(again.answers, None);
    }
    let stands: Vec<_> = kept.offers(&proposals).all;
    let left: Vec<_> = stands
        .iter()
        .map(|offer| offer.stands == Stands::LeftOut)
        .collect();
    assert_eq!(left, [false, false, true, true]);
}

#[test]
fn what_the_person_changed_in_the_settings_stays_as_it_is() {
    let proposals = [check("", "test", &["npm run test"])];
    let yours = |command: &str| {
        let command = command.to_owned();
        (Stands::Yours { command }, false)
    };
    let there = |command: &str| {
        let command = command.to_owned();
        (Stands::There { command }, false)
    };
    let (row, checks) = ("npm run test", "[[run.checks]]\nname = \"test\"");
    let another = "[[run.checks]]\nname = \"another\"\ncommand = \"true\"\n";
    for (old, new, stands) in [
        // Another command, another name, another part, and gone.
        (
            row,
            "npm run test -- --bail",
            yours("npm run test -- --bail"),
        ),
        ("\"test\"", "\"unit\"", there(row)),
        (
            checks,
            &*format!("{another}\n[[run.before_push]]\nname = \"test\""),
            there(row),
        ),
        (
            "[[run.checks]]\nname = \"test\"\ncommand = \"npm run test\"\n",
            another,
            (Stands::LeftOut, false),
        ),
    ] {
        let mut kept = Kept::default();
        kept.decide(&proposals, &ProjectDraft::default());
        kept.write(old, new);
        assert_eq!(kept.stands(&proposals, 0), stands, "{new}");
        assert_eq!(kept.decide(&proposals, &ProjectDraft::default()), NOTHING);
    }
}

#[test]
fn a_change_of_the_project_is_proposed_alone_and_in_the_row_that_is_there() {
    let before = [
        check("", "test", &["npm run test"]),
        check("", "lint", &["npm run lint"]),
    ];
    let mut now = before.clone();
    now[0].commands[0].text = "pnpm run test".to_owned();
    let mut kept = Kept::default();
    kept.decide(&before, &ProjectDraft::default());
    kept.write("name = \"test\"", "name = \"unit\" # the slow one");
    let text = kept.file.as_ref().unwrap().text().to_owned();
    assert_eq!(
        kept.decide(&now, &ProjectDraft::default()),
        ["unit: pnpm run test"]
    );
    let after = text.replace("npm run test", "pnpm run test");
    assert_eq!(kept.file.as_ref().unwrap().text(), after);

    // What cannot be shown whole or is not decided waits for the person.
    let mut unseen = before.clone();
    unseen[0].runs = vec![Runs {
        text: "node --test".to_owned(),
        more: 40,
    }];
    let open = check("", "test", &["yarn run test", "bun run test"]);
    for proposal in [unseen[0].clone(), open] {
        let command = "pnpm run test".to_owned();
        let stands = (Stands::Changed { command }, false);
        assert_eq!(kept.stands(&[proposal], 0), stands);
    }
}

#[test]
fn a_command_that_the_person_gave_outlives_what_the_project_says() {
    let own = "npm run test -- --bail";
    let before = [check("", "test", &["npm run test"])];
    let now = [check("", "test", &["pnpm run test"])];
    let command = || own.to_owned();
    let mut kept = Kept::default();
    kept.decide(&before, &choices([("check::npm:test", set(own))]));
    let there = (Stands::There { command: command() }, false);
    assert_eq!(kept.stands(&before, 0), there);
    let yours = (Stands::Yours { command: command() }, false);
    assert_eq!(kept.stands(&now, 0), yours);
    assert_eq!(kept.decide(&now, &ProjectDraft::default()), NOTHING);

    // Asked for by name it is taken all the same.
    let take = choices([("check::npm:test", ProposalChoice::Take)]);
    assert_eq!(kept.decide(&now, &take), ["test: pnpm run test"]);

    // So does the one that was there when they left a change of the project aside.
    let leave = choices([("check::npm:test", ProposalChoice::Leave)]);
    assert_eq!(kept.decide(&before, &leave), NOTHING);
    let command = || "pnpm run test".to_owned();
    let there = (Stands::There { command: command() }, false);
    assert_eq!(kept.stands(&before, 0), there);

    // Once they leave what the project says, it is not proposed again.
    let other = [check("", "test", &["yarn run test"])];
    let yours = (Stands::Yours { command: command() }, false);
    assert_eq!(kept.stands(&other, 0), yours);
    assert_eq!(kept.decide(&other, &leave), NOTHING);
    assert_eq!(kept.stands(&other, 0), there);
}

#[test]
fn a_row_that_the_person_wrote_is_theirs_though_the_project_says_the_same() {
    let lint = check("", "lint", &["npm run lint"]);
    let before = [check("", "test", &["npm run test"]), lint.clone()];
    let now = [check("", "test", &["pnpm run test"]), lint];
    let written = "[[run.checks]]\nname = \"test\"\ncommand = \"npm run test\"\n";
    let take_lint = ("check::npm:lint", ProposalChoice::Take);
    for (said, stands, changes) in [
        (None, false, &NOTHING[..]),
        // Whoever takes it by its name follows the project from then on.
        (
            Some(ProposalChoice::Take),
            true,
            &["test: pnpm run test".to_owned()],
        ),
    ] {
        let mut kept = Kept {
            file: Some(CommandsFile::read(written.to_owned()).unwrap()),
            ..Kept::default()
        };
        let mut all = choices([take_lint.clone()]);
        all.proposals
            .extend(said.map(|choice| ("check::npm:test".to_owned(), choice)));
        assert_eq!(kept.decide(&before, &all), ["lint: npm run lint"]);
        assert_eq!(kept.stands(&now, 0).1, stands);
        assert_eq!(kept.decide(&now, &ProjectDraft::default()), changes);
    }
}

#[test]
fn an_answer_goes_with_its_command_and_not_with_the_number_of_its_id() {
    let left = check("", "test", &["npm run test -- --all"]);
    let taken = check("", "test", &["npm run test"]);
    let mut kept = Kept::default();
    let ids = [taken.clone(), left.clone()];
    let ids = ids.map(|proposal| Proposal {
        id: proposal.commands[0].text.clone(),
        ..proposal
    });
    kept.decide(
        &ids,
        &choices([("npm run test -- --all", ProposalChoice::Leave)]),
    );

    // Another one of the same name comes first now.
    let first = check("", "test", &["npm run test -- --quick"]);
    let now = [first, taken, left];
    let offers = kept.offers(&now);
    let stands: Vec<_> = offers.all.iter().map(|offer| &offer.stands).collect();
    let command = "npm run test".to_owned();
    assert_eq!(
        stands,
        [&Stands::New, &Stands::There { command }, &Stands::LeftOut]
    );
    // It is no first answer in settings that a person has, and gets a name of its own there.
    let first = &offers.all[0];
    assert_eq!((&*first.row, first.is_marked), ("test-npm", false));
}

#[test]
fn what_the_project_says_no_more_is_named_and_what_it_says_anew_is_asked_again() {
    let [test, lint] = [
        check("", "test", &["npm run test"]),
        check("", "lint", &["npm run lint"]),
    ];
    let mut kept = Kept::default();
    let leave = choices([("check::npm:lint", ProposalChoice::Leave)]);
    kept.decide(&[test.clone(), lint.clone()], &leave);

    let row = |name: &str| (CommandsPart::Checks, name.to_owned());
    let not_named: Vec<_> = kept
        .offers(&[])
        .not_named
        .into_iter()
        .map(|row| (row.part, row.row))
        .collect();
    assert_eq!(not_named, [row("test")]);
    assert_eq!(kept.stands(&[lint], 0), (Stands::LeftOut, false));
    let another = check("", "lint", &["npm run lint -- --strict"]);
    assert_eq!(kept.stands(&[another], 0), (Stands::New, false));

    // Without the settings what was taken is proposed as if for the first time.
    kept.file = None;
    assert_eq!(kept.stands(&[test], 0), (Stands::New, true));
}

#[test]
fn what_another_reader_told_is_never_marked_and_is_gone_only_when_that_reader_says_so() {
    let own = check("", "test", &["npm run test"]);
    let told = |command: &str| Proposal {
        id: "example.npm/check".to_owned(),
        by: Some("example.npm".to_owned()),
        ..not_recommended(check("", "test", &[command]))
    };
    let mut kept = Kept::default();
    let take = choices([("example.npm/check", ProposalChoice::Take)]);
    kept.decide(&[own.clone(), told("npm run test -- --all")], &take);
    let there = |command: &str| {
        let command = command.to_owned();
        (Stands::There { command }, false)
    };
    let now = [own.clone(), told("npm run test -- --every")];
    assert_eq!(kept.stands(&now, 0), there("npm run test"));
    let command = "npm run test -- --all".to_owned();
    assert_eq!(kept.stands(&now, 1), (Stands::Changed { command }, false));

    // The answer of the look and the one of the other reader are two.
    let same = [own.clone(), told("npm run test")];
    assert_eq!(kept.stands(&same, 0), there("npm run test"));

    let alone = [own];
    let gone = |told_by: &[&str]| kept.offers_beside(told_by, &alone).not_named.len();
    assert_eq!([gone(&[]), gone(&["example.npm"])], [0, 1]);
}

#[test]
fn a_part_gets_no_more_rows_than_the_form_of_commands_can_change() {
    let mut proposals: Vec<Proposal> = (0..25)
        .map(|at| {
            check(
                &format!("p{at}/a"),
                &format!("t{at}"),
                &[&format!("run {at}")],
            )
        })
        .collect();
    proposals[23].in_workflow = true;
    proposals[24].root = "p".to_owned();
    let mut kept = Kept::default();
    let offers = kept.offers(&proposals);
    assert_eq!(offers.without_room, 5);
    let marked = offers.all.iter().filter(|offer| offer.is_marked);
    let marked: Vec<_> = marked.map(|offer| &*offer.row).collect();
    assert_eq!(marked.len(), 20);
    assert_eq!(marked[17..], ["t17", "t23", "t24"]);

    let one_more = choices([("check:p20/a:npm:t20", ProposalChoice::Take)]);
    let refused = offers.decide(&one_more, None).unwrap_err();
    assert!(
        matches!(refused, ChoiceRefused::Field { refused, .. } if refused.why == CommandsFault::Many),
        "{refused:?}"
    );
    kept.decide(&proposals, &ProjectDraft::default());
    let file = kept.file.unwrap();
    let rows = file.named(CommandsPart::Checks).enumerate();
    let rows = rows.map(|(at, (name, command))| RowDraft {
        was: Some(at),
        name: name.to_owned(),
        command: format!("{} --quiet", command.unwrap()),
    });
    let draft = CommandsDraft {
        checks: Some(rows.collect()),
        ..CommandsDraft::default()
    };
    file.changed(file.digest(), &draft.parse().unwrap())
        .unwrap();
}

#[test]
fn choices_that_cannot_be_followed_are_refused() {
    let proposals = [
        not_recommended(check("", "test", &["npm run test", "pnpm run test"])),
        check("", "lint", &["npm run lint"]),
    ];
    let mut kept = Kept::default();
    let refused = |kept: &Kept, choices: ProjectDraft| {
        let decided = kept.offers(&proposals).decide(&choices, None);
        decided.unwrap_err().to_string()
    };
    let leave = choices([("check::npm:lint", ProposalChoice::Leave)]);
    assert_eq!(
        refused(&kept, leave.clone()),
        "a run needs one check at least"
    );
    let unknown = choices([("check::npm:tset", ProposalChoice::Take)]);
    assert_eq!(
        refused(&kept, unknown),
        "the look proposed nothing that is called 'check::npm:tset'"
    );
    let open = choices([("check::npm:test", ProposalChoice::Take)]);
    assert_eq!(
        refused(&kept, open),
        "the project does not say which command 'check::npm:test' is"
    );
    let own = |name: &str| ProjectDraft {
        checks: vec![own_check(name)],
        ..ProjectDraft::default()
    };
    assert_eq!(
        refused(&kept, own("lint")),
        "another check is called 'lint'"
    );

    kept.decide(&proposals, &ProjectDraft::default());
    assert_eq!(
        refused(&kept, leave),
        "'check::npm:lint' is in the settings, as 'lint'"
    );
    assert_eq!(
        refused(&kept, own("lint")),
        "another check is called 'lint'"
    );
}

#[test]
fn lines_for_a_part_that_only_the_file_changes_are_left_to_the_person() {
    let judged = "[[run.checks]]\nname = \"test\"\nextension = \"example.token\"\n
[[run.extensions]]\nmanifest = \"/opt/token.toml\"\n";
    let kept = Kept {
        file: Some(CommandsFile::read(judged.to_owned()).unwrap()),
        answers: Answers::default(),
    };
    let proposals = [check("", "test", &["npm run \"test\""])];
    let take = choices([("check::npm:test", ProposalChoice::Take)]);
    let refused = kept.offers(&proposals).decide(&take, None).unwrap_err();
    let ChoiceRefused::ByHand { why, lines } = refused else {
        panic!("{refused:?}");
    };
    assert!(matches!(why, ChangeRefused::Field(field) if field.why == CommandsFault::InFile));
    let rows = "\n[[run.checks]]\nname = \"test-npm\"\ncommand = 'npm run \"test\"'\n";
    assert_eq!(as_rows(&lines), rows);
}

#[test]
fn answers_of_another_form_are_not_read_as_none() {
    let newer = Answers::read("version = 2\nsomething = 1\n");
    assert_eq!(newer, Err(AnswersUnread::Newer));
    for text in ["version = 1\nanswer = []\n", "", "version ="] {
        let malformed = Answers::read(text);
        assert!(
            matches!(malformed, Err(AnswersUnread::Malformed(_))),
            "{text}"
        );
    }
}

#[test]
fn proposals_that_a_person_is_not_shown_are_neither_taken_nor_forgotten() {
    let proposals =
        ["test", "lint", "types"].map(|name| check("", name, &[&format!("npm run {name}")]));
    let types = choices([("check::npm:types", ProposalChoice::Leave)]);
    let mut kept = Kept::default();
    let own = ProjectDraft {
        checks: vec![own_check("own")],
        ..types.clone()
    };
    kept.decide(&proposals[2..], &own);

    let offers = kept.offers(&proposals).first(1);
    let take = choices([("check::npm:test", ProposalChoice::Take)]);
    let decided = offers.decide(&take, None).unwrap();
    let rows: Vec<_> = decided.lines.iter().map(|line| &*line.name).collect();
    assert_eq!(rows, ["test"]);
    let unknown = offers.decide(&types, None).unwrap_err();
    assert!(matches!(unknown, ChoiceRefused::Unknown(_)), "{unknown:?}");
    kept.answers = decided.answers.unwrap();
    assert_eq!(kept.stands(&proposals, 1), (Stands::New, false));
    assert_eq!(kept.stands(&proposals, 2), (Stands::LeftOut, false));
}

#[test]
fn new_settings_that_name_no_base_have_the_place_where_a_person_writes_it() {
    let proposals = [check("", "test", &["npm run test"])];
    let mut kept = Kept::default();
    kept.decide(&proposals, &ProjectDraft::default());
    let text = kept.file.unwrap().text().replace(
        "# base = \"<remote>/<branch>\"",
        "base = \"upstream/trunk\"",
    );
    let read = RunFile::parse(&text).unwrap();
    assert_eq!(read.settings.base, "upstream/trunk");
}

#[test]
fn what_was_taken_into_settings_that_are_gone_is_asked_again_also_when_it_is_not_shown() {
    let proposals = ["test", "lint"].map(|name| check("", name, &[&format!("npm run {name}")]));
    let mut kept = Kept::default();
    kept.decide(&proposals, &ProjectDraft::default());
    kept.file = None;

    let offers = kept.offers(&proposals).first(1);
    let decided = offers.decide(&ProjectDraft::default(), None).unwrap();
    kept.answers = decided.answers.unwrap();
    kept.file = decided.settings;
    let (test, _) = kept.stands(&proposals, 0);
    assert!(matches!(test, Stands::There { .. }), "{test:?}");
    assert_eq!(kept.stands(&proposals, 1), (Stands::New, false));
}

#[test]
fn a_digest_tells_whatever_decides_what_is_written() {
    let proposal = check("", "test", &["npm run test"]);
    let mut kept = Kept::default();
    let digest = |kept: &Kept, proposal: &Proposal, base| {
        let offers = kept.offers(std::slice::from_ref(proposal));
        offers.digest(base).unwrap()
    };
    let first = digest(&kept, &proposal, None);
    let mut moved = proposal.clone();
    moved.said_by[0].line = Some(9);
    assert_eq!(digest(&kept, &moved, None), first);

    let mut command = proposal.clone();
    command.commands[0].text = "npm test".to_owned();
    let mut script = proposal.clone();
    script.runs = vec![Runs {
        text: "node --test".to_owned(),
        more: 0,
    }];
    let mut others = vec![
        digest(&kept, &command, None),
        digest(&kept, &script, None),
        digest(&kept, &not_recommended(proposal.clone()), None),
        digest(&kept, &proposal, Some("main")),
    ];
    let answers = Kept::default().answers;
    kept.decide(std::slice::from_ref(&proposal), &ProjectDraft::default());
    others.push(digest(&kept, &proposal, None));
    kept.write("npm run test", "npm run test -- --all");
    others.push(digest(&kept, &proposal, None));
    kept.answers = answers;
    others.push(digest(&kept, &proposal, None));
    others.push(first);
    let each: BTreeSet<_> = others.iter().map(ToString::to_string).collect();
    assert_eq!(each.len(), others.len(), "{others:?}");
}
