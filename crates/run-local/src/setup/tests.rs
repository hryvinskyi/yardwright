use std::collections::BTreeMap;

use yw_domain::run::pipeline::PipelineChoice;
use yw_domain::run::setup::{
    AgentDraft, ProfileDraft, ProgramId, PullRequestDraft, ReportedModel, RoleDraft, SetProfile,
    SetupDraft, TemplateText, TemplateUse,
};

use super::*;

const CHECK: &str = "[[run.checks]]\nname = \"tests\"\ncommand = \"make test\"\n";

/// A machine with two programs it chooses from and one that has to be named, which takes no variables, all
/// installed, one described pipeline a run can follow, and two remotes.
fn machine() -> Catalogue {
    let program = |id: &str, efforts: &[&str], is_explicit: bool| MachineProgram {
        offered: OfferedProgram {
            id: ProgramId::parse(id).unwrap(),
            name: id.parse().unwrap(),
            efforts: efforts
                .iter()
                .map(|effort| effort.parse().unwrap())
                .collect(),
            models: Vec::new(),
            is_explicit,
        },
        takes: Takes {
            environment: !is_explicit,
            tool_servers: true,
        },
        is_installed: true,
    };
    let pipelines = [
        ("bug", PipelineChoice::Fit("Fix a bug".parse().unwrap())),
        ("broken", PipelineChoice::Unfit),
    ];
    let pipelines: BTreeMap<_, _> = pipelines
        .into_iter()
        .map(|(name, choice)| (name.parse().unwrap(), choice))
        .collect();
    Catalogue {
        programs: vec![
            program("alpha", &["low", "high", "max"], false),
            program("beta", &["low", "high"], false),
            program("delta", &["low"], true),
        ],
        pipelines: MachinePipelines::new(pipelines).unwrap(),
        remotes: Remotes::new(["origin", "fork"].map(str::to_owned)),
    }
}

fn read(text: &str) -> SetupFile {
    SetupFile::read(text.to_owned(), OwnTemplate::Absent, &machine()).unwrap()
}

/// What a page asks for that shows this setup and changes nothing.
fn as_shown(setup: &RunSetup) -> SetupDraft {
    let role = |agent: &Option<SetAgent>| match agent {
        None => RoleDraft::Left,
        Some(_) => RoleDraft::Kept,
    };
    let profile = |(name, profile): (&_, &SetProfile)| {
        let name = ToString::to_string(name);
        ProfileDraft {
            was: Some(name.clone()),
            name,
            implementer: role(&profile.implementer),
            reviewer: role(&profile.reviewer),
        }
    };
    SetupDraft {
        implementer: None,
        reviewer: None,
        profiles: setup.profiles.iter().map(profile).collect(),
        pipeline: None,
        base: None,
        branch_prefix: setup.branch_prefix.clone().map(String::from),
        pull_request: PullRequestDraft {
            describe: setup.pull_request.describe,
            draft: setup.pull_request.draft,
            template: setup.pull_request.template,
            own_template: None,
        },
    }
}

/// What becomes of `file` when a person who sees it as it is asks for this.
fn ask(file: &SetupFile, ask: impl FnOnce(&mut SetupDraft)) -> Result<SetupFile, ChangeRefused> {
    ask_on(&machine(), file, ask)
}

/// The same on this machine.
fn ask_on(
    machine: &Catalogue,
    file: &SetupFile,
    ask: impl FnOnce(&mut SetupDraft),
) -> Result<SetupFile, ChangeRefused> {
    let mut draft = as_shown(file.setup());
    ask(&mut draft);
    file.changed(file.digest(), &draft.parse().unwrap(), machine)
}

/// The field for which a change is refused; `None` for one that is made.
fn refused_field(changed: Result<SetupFile, ChangeRefused>) -> Option<String> {
    match changed {
        Ok(_) => None,
        Err(ChangeRefused::Field(refused)) => Some(refused.field.to_string()),
        Err(other) => panic!("{other:?}"),
    }
}

fn agent(program: Option<&str>, model: Option<&str>, effort: Option<&str>) -> AgentDraft {
    let text = |text: Option<&str>| text.map(str::to_owned);
    AgentDraft {
        program: text(program),
        model: text(model),
        effort: text(effort),
    }
}

#[test]
fn another_model_changes_one_word_however_the_file_is_written() {
    let commented = format!(
        "# How runs work here.\n[run]\nimplementer = \"alpha\" # the strong one\ntime = \"90m\"\n\n# Its options.\n[run.implementer_profile]\nmodel   = \"example-1\"   # until the new one\ntimeout = \"20m\"\n\n{CHECK}\n# Nothing below.\n"
    );
    let dotted = format!(
        "run.implementer = \"alpha\"\nrun.implementer_profile.model = \"example-1\"\n{CHECK}"
    );
    let inline = "run = { implementer = \"alpha\", implementer_profile = { model = \"example-1\" }, checks = [{ name = \"tests\", command = \"make test\" }] }\n";
    let windows = commented.replace('\n', "\r\n");
    for text in [commented.as_str(), &dotted, inline, &windows] {
        let to_another = |draft: &mut SetupDraft| {
            draft.implementer = Some(agent(Some("alpha"), Some("example-2"), None));
        };
        let changed = ask(&read(text), to_another).unwrap();
        assert_eq!(changed.text(), text.replace("example-1", "example-2"));
    }

    // One line was pasted from elsewhere, and none of them can be written again as it is.
    let mixed = commented.replacen('\n', "\r\n", 1);
    let refused = ask(&read(&mixed), |draft| draft.pull_request.draft = true);
    assert_eq!(refused, Err(ChangeRefused::LineEnds));
    // The template stands in a file of its own.
    let last = CHECK.trim_end();
    let unended = format!("[run]\r\nimplementer = \"alpha\"\n{last}");
    for text in [mixed, unended] {
        let template = ask(&read(&text), |draft| {
            draft.pull_request.own_template = Some("## Why".to_owned());
        });
        assert_eq!(template.unwrap().text(), text);
    }
}

#[test]
fn what_the_file_does_not_say_yet_is_written_beside_the_rest_of_it() {
    let all = |draft: &mut SetupDraft| {
        draft.reviewer = Some(agent(Some("beta"), None, Some("low")));
        draft.pipeline = Some("bug".to_owned());
        draft.base = Some("release/2".to_owned());
        draft.branch_prefix = Some("agents".to_owned());
        draft.pull_request = PullRequestDraft {
            describe: true,
            draft: true,
            template: TemplateUse::Own,
            own_template: Some("## Why\n".to_owned()),
        };
    };
    let changed = ask(&read(CHECK), all).unwrap();
    let said = "[run]\nreviewer = \"beta\"\npipeline = \"bug\"\nbase = \"origin/release/2\"\nbranch_prefix = \"agents\"\ndescribe = true\n";
    assert!(changed.text().starts_with(said), "{}", changed.text());
    assert!(changed.text().contains(CHECK), "{}", changed.text());
    let own = &changed.setup().pull_request.own_template;
    assert_eq!(
        *own,
        OwnTemplate::Text(TemplateText::parse("## Why").unwrap())
    );

    // An older yw knows neither of the two, so none is left behind for it when it is not used.
    let without = ask(&changed, |draft| {
        draft.branch_prefix = None;
        draft.pull_request.template = TemplateUse::None;
    });
    let without = without.unwrap();
    assert!(
        !without.text().contains("branch_prefix"),
        "{}",
        without.text()
    );
    assert!(!without.text().contains("own"), "{}", without.text());
}

/// The profiles of the tests below. No page shows the limit and the variable of the first and the tool
/// server of the second.
const PROFILES: &str = "\
[run]
base = \"origin/main\"

[[run.tool_servers]]
name = \"tracker\"
command = \"./bin/tracker-tools\"

# For what money goes through.
[run.profiles.careful]
reviewer = \"beta\"

[run.profiles.careful.reviewer_profile]
model = \"example-3\"
timeout = \"40m\" # it reads slowly
environment = { LOG_LEVEL = \"debug\" } # to see what it read

# For small things.
[run.profiles.quick.implementer_profile]
reasoning_effort = \"low\"
tool_servers = [\"tracker\"]

";

fn profile(name: &str, was: Option<&str>) -> ProfileDraft {
    ProfileDraft {
        name: name.to_owned(),
        was: was.map(str::to_owned),
        implementer: RoleDraft::Left,
        reviewer: RoleDraft::Kept,
    }
}

#[test]
fn a_profile_keeps_what_no_page_shows_under_another_name_and_in_a_copy() {
    let text = format!("{PROFILES}{CHECK}");
    let file = read(&text);
    let renamed = ask(&file, |draft| {
        draft.profiles[0].name = "thorough".to_owned()
    });
    assert_eq!(renamed.unwrap().text(), text.replace("careful", "thorough"));

    let copied = ask(&file, |draft| {
        draft.profiles.push(profile("night", Some("careful")))
    });
    let copied = copied.unwrap();
    let copy = "\n[run.profiles.night]\nreviewer = \"beta\"\n\n[run.profiles.night.reviewer_profile]\nmodel = \"example-3\"\ntimeout = \"40m\" # it reads slowly\nenvironment = { LOG_LEVEL = \"debug\" } # to see what it read\n";
    let quick = "[run.profiles.quick.implementer_profile]\nreasoning_effort = \"low\"\ntool_servers = [\"tracker\"]\n";
    assert_eq!(
        copied.text(),
        text.replace(quick, &format!("{quick}{copy}"))
    );

    // Each of the two takes the name of the other.
    let swapped = ask(&file, |draft| {
        draft.profiles[0].name = "quick".to_owned();
        draft.profiles[1].name = "careful".to_owned();
    });
    let names = text.replace("careful", "night").replace("quick", "careful");
    assert_eq!(swapped.unwrap().text(), names.replace("night", "quick"));

    let left_out = ask(&file, |draft| {
        draft.profiles.remove(0);
    });
    let left_out = left_out.unwrap();
    assert!(!left_out.text().contains("careful"), "{}", left_out.text());
    assert!(left_out.text().contains(quick), "{}", left_out.text());
}

/// The form says of such an agent that the limit of the usual one holds.
#[test]
fn an_agent_that_a_profile_begins_to_name_has_the_limit_the_role_had_without_it() {
    let text = format!(
        "[run.implementer_profile]\ntimeout = \"15m\"\n\n[run.profiles.open.implementer_profile]\nmodel = \"example-1\"\n\n[run.profiles.careful]\nreviewer = \"beta\"\n\n{CHECK}"
    );
    let named = || RoleDraft::Agent(agent(Some("beta"), None, None));
    let changed = ask(&read(&text), |draft| {
        for profile in &mut draft.profiles {
            profile.implementer = named();
        }
        draft.profiles.push(ProfileDraft {
            implementer: named(),
            reviewer: named(),
            ..profile("plain", None)
        });
    });
    let changed = changed.unwrap();
    let is_timed = |name: &str| {
        let profile = &changed.setup().profiles[&name.parse().unwrap()];
        let of = |role: &Option<SetAgent>| role.as_ref().is_some_and(|agent| agent.is_timed);
        (of(&profile.implementer), of(&profile.reviewer))
    };
    assert_eq!(is_timed("plain"), (true, false));
    assert_eq!(is_timed("careful"), (true, false));
    // The person gave this one none in the file.
    assert_eq!(is_timed("open"), (false, false));
    let limit = "timeout = \"15m\"";
    assert_eq!(
        changed.text().matches(limit).count(),
        3,
        "{}",
        changed.text()
    );
}

/// Nothing else says what a run of the profile lost: the usual agent has it, and the profile looks as it was
/// typed.
#[test]
fn an_agent_that_a_profile_begins_to_name_is_given_what_its_program_takes_of_the_usual_one() {
    let server = "[[run.tool_servers]]\nname = \"tracker\"\ncommand = \"./bin/tracker-tools\"\n";
    let inline = "[run.implementer_profile]\nenvironment = { LOG_LEVEL = \"debug\" } # for the tests\ntool_servers = [\"tracker\"]\n";
    let header = "[run.implementer_profile]\ntool_servers = [\"tracker\"]\n[run.implementer_profile.environment]\nLOG_LEVEL = \"debug\"\n";
    let dotted = "[run.implementer_profile]\nenvironment.LOG_LEVEL = \"debug\"\ntool_servers = [\"tracker\"]\n";
    for usual in [inline, header, dotted] {
        let text = format!("{server}{usual}{CHECK}");
        let changed = ask(&read(&text), |draft| {
            for (name, program) in [("strong", "beta"), ("apart", "delta")] {
                draft.profiles.push(ProfileDraft {
                    implementer: RoleDraft::Agent(agent(Some(program), None, None)),
                    reviewer: RoleDraft::Left,
                    ..profile(name, None)
                });
            }
        });
        let changed = changed.unwrap();
        let file = RunFile::parse(changed.text()).unwrap();
        let of = |name: &str| {
            file.with(&name.parse().unwrap())
                .unwrap()
                .implementer_profile
        };
        assert_eq!(of("strong"), file.settings.implementer_profile, "{usual}");
        let value = |profile: Option<&ProfileName>| {
            file.environment(profile, RunRole::Implementer).cloned()
        };
        assert_eq!(value(Some(&"strong".parse().unwrap())), value(None));
        // This one takes tool servers and no variables.
        let apart = of("apart");
        assert_eq!((apart.environment.len(), apart.tool_servers.len()), (0, 1));
    }

    // Nobody here can say what a program takes that yw does not know, so nothing is left out.
    let text = format!(
        "[run]\nimplementer = \"/opt/own/agent\"\n[run.implementer_profile]\n{VARIABLE}{CHECK}"
    );
    let changed = ask(&read(&text), |draft| {
        draft.profiles.push(ProfileDraft {
            implementer: RoleDraft::Agent(AgentDraft::default()),
            reviewer: RoleDraft::Left,
            ..profile("plain", None)
        });
    });
    let profile = &changed.unwrap().setup.profiles[&"plain".parse().unwrap()];
    assert!(profile.implementer.as_ref().unwrap().has_variables);
}

#[test]
fn an_agent_of_which_no_more_is_named_keeps_its_variables() {
    let text = format!(
        "[run.implementer_profile]\nmodel = \"example-1\"\nenvironment = {{ LOG_LEVEL = \"debug\" }}\n[run.profiles.careful.implementer_profile]\nmodel = \"example-1\"\nenvironment = {{ LOG_LEVEL = \"trace\" }}\n{CHECK}"
    );
    let changed = ask(&read(&text), |draft| {
        draft.implementer = Some(AgentDraft::default());
        draft.profiles[0].implementer = RoleDraft::Agent(AgentDraft::default());
    });
    assert_eq!(
        changed.unwrap().text(),
        text.replace("model = \"example-1\"\n", "")
    );
}

const VARIABLE: &str = "environment = { LOG_LEVEL = \"debug\" }\n";

#[test]
fn an_agent_with_variables_or_tool_servers_is_given_no_program_that_does_not_take_them() {
    let server = "[[run.tool_servers]]\nname = \"tracker\"\ncommand = \"./bin/tracker-tools\"\n";
    let usual = format!("[run]\nimplementer = \"alpha\"\n[run.implementer_profile]\n{VARIABLE}");
    let careful = format!("[run.profiles.careful.implementer_profile]\n{VARIABLE}");
    let served = format!(
        "{server}[run.profiles.careful.implementer_profile]\ntool_servers = [\"tracker\"]\n"
    );
    let without = format!("{usual}[run.profiles.careful.implementer_profile]\nmodel = \"one\"\n");
    let already = usual.replace("alpha", "delta");
    type Ask = fn(&mut SetupDraft);
    let usual_delta: Ask = |draft| draft.implementer = Some(agent(Some("delta"), None, None));
    let own = |program: &'static str| {
        move |draft: &mut SetupDraft| {
            draft.profiles[0].implementer = RoleDraft::Agent(agent(Some(program), None, None));
        }
    };
    let (its_program, usual_program) = ("profiles.0.implementer.program", "implementer.program");
    let mut machine = machine();
    machine.programs[1].takes.tool_servers = false;
    let on = |text: &str, ask: &dyn Fn(&mut SetupDraft)| {
        ask_on(&machine, &read(&format!("{text}{CHECK}")), ask)
    };
    for (text, ask, field) in [
        (
            &usual,
            &usual_delta as &dyn Fn(&mut SetupDraft),
            Some(usual_program),
        ),
        (&careful, &own("delta"), Some(its_program)),
        // The profile leaves its agent the program of the usual one.
        (&careful, &usual_delta, Some(its_program)),
        (&served, &own("beta"), Some(its_program)),
        (&served, &own("delta"), None),
        // What the usual agent is given is not given to that of the profile.
        (&without, &own("delta"), None),
        // The person wrote it so, and asks for something else.
        (&already, &|draft| draft.pull_request.draft = true, None),
    ] {
        let refused = refused_field(on(text, ask));
        assert_eq!(refused.as_deref(), field, "{text}");
    }
    let refused = on(&usual, &usual_delta).unwrap_err().to_string();
    assert!(refused.contains("delta"), "{refused}");
    assert!(!refused.contains("LOG_LEVEL"), "{refused}");
    // A machine that takes no commands from the browser has no form for them.
    assert!(refused.contains(".git/yw/run.toml"), "{refused}");
}

/// The reviewer works in another program than the implementer wherever another is installed.
#[test]
fn an_agent_that_names_no_program_is_judged_by_the_one_a_run_would_find_for_it() {
    let text = format!(
        "[run]\nimplementer = \"alpha\"\nreviewer = \"alpha\"\n[run.reviewer_profile]\n{VARIABLE}{CHECK}"
    );
    let file = read(&text);
    let unnamed = |draft: &mut SetupDraft| draft.reviewer = Some(AgentDraft::default());
    let refused = |installed: [bool; 2]| {
        let mut machine = machine();
        machine.programs[1].takes.environment = false;
        for (program, is_installed) in machine.programs.iter_mut().zip(installed) {
            program.is_installed = is_installed;
        }
        refused_field(ask_on(&machine, &file, unnamed))
    };
    assert_eq!(refused([true, true]).as_deref(), Some("reviewer.program"));
    assert_eq!(refused([true, false]), None);
    // No run begins there, whatever the file says.
    assert_eq!(refused([false, false]), None);
}

/// A role that a profile leaves has the usual agent, and the program of the reviewer is sought beside that
/// of the implementer.
#[test]
fn a_profile_does_not_leave_the_usual_reviewer_with_a_program_that_does_not_take_its_variables() {
    let text = format!("[run]\nimplementer = \"alpha\"\n[run.reviewer_profile]\n{VARIABLE}{CHECK}");
    let mut machine = machine();
    machine.programs[0].takes.environment = false;
    let refused = ask_on(&machine, &read(&text), |draft| {
        draft.profiles.push(ProfileDraft {
            implementer: RoleDraft::Agent(agent(Some("beta"), None, None)),
            reviewer: RoleDraft::Left,
            ..profile("swift", None)
        });
    });
    assert_eq!(
        refused_field(refused).as_deref(),
        Some("profiles.0.reviewer")
    );
}

/// Two profiles, `fast` and `slow`, that differ in nothing a page is told: in what each says of its
/// implementer beside the model, as `fast` and `slow` say it.
fn alike(fast: &str, slow: &str) -> String {
    let profile = |name: &str, says: &str| {
        format!(
            "[run.profiles.{name}]\n{says}\n[run.profiles.{name}.reviewer_profile]\nmodel = \"example-1\"\n"
        )
    };
    format!("{}{}{CHECK}", profile("fast", fast), profile("slow", slow))
}

fn swap(draft: &mut SetupDraft) {
    draft.profiles[0].name = "slow".to_owned();
    draft.profiles[1].name = "fast".to_owned();
}

#[test]
fn profiles_that_swapped_what_no_page_is_told_are_another_setup() {
    let limits = ["10m", "60m"].map(|limit| format!("implementer_profile.timeout = \"{limit}\""));
    let unknown = ["one", "two"].map(|program| format!("implementer = \"/opt/{program}\""));
    for [fast, slow] in [limits, unknown] {
        let file = read(&alike(&fast, &slow));
        let swapped = ask(&file, swap).unwrap();
        assert_eq!(swapped.setup(), file.setup());
        assert_ne!(swapped.digest(), file.digest(), "{fast}");
        assert!(!swapped.has_profiles_of(&file), "{fast}");
    }
}

#[test]
fn a_page_is_told_which_agents_have_variables_and_tool_servers_and_the_name_of_none() {
    let text = format!(
        "[[run.tool_servers]]\nname = \"tracker\"\ncommand = \"./bin/tracker-tools\"\n[run.reviewer_profile]\nenvironment = {{ LOG_LEVEL = \"debug\" }}\n[run.profiles.careful.implementer_profile]\ntool_servers = [\"tracker\"]\n{CHECK}"
    );
    let told = serde_json::to_value(read(&text).setup()).unwrap();
    for (agent, has) in [
        ("/implementer", [None, None]),
        ("/reviewer", [Some(true), None]),
        ("/profiles/careful/implementer", [None, Some(true)]),
    ] {
        let agent = told.pointer(agent).unwrap();
        let facts = ["has_variables", "has_tool_servers"].map(|fact| agent.get(fact));
        assert_eq!(facts.map(|fact| fact.and_then(|is| is.as_bool())), has);
    }
    let told = told.to_string();
    for name in ["LOG_LEVEL", "debug", "tracker"] {
        assert!(!told.contains(name), "{told}");
    }
}

/// The digest travels openly, and a name or an address could be guessed from it.
#[test]
fn the_digest_tells_the_limit_of_an_agent_and_not_what_it_is_given() {
    let digest = |agent: &str, timeout: &str, variable: &str, address: &str| {
        let text = format!(
            "[[run.tool_servers]]\nname = \"docs\"\nurl = \"https://{address}.example.com/mcp\"\n\
             [{agent}.implementer_profile]\ntimeout = \"{timeout}\"\ntool_servers = [\"docs\"]\n\
             environment = {{ {variable} = \"debug\" }}\n{CHECK}"
        );
        read(&text).digest().clone()
    };
    for agent in ["run", "run.profiles.quick"] {
        let is = digest(agent, "10m", "LOG_LEVEL", "docs");
        assert_eq!(digest(agent, "10m", "LOG_FORMAT", "docs"), is, "{agent}");
        assert_eq!(digest(agent, "10m", "LOG_LEVEL", "manuals"), is, "{agent}");
        assert_ne!(digest(agent, "60m", "LOG_LEVEL", "docs"), is, "{agent}");
    }
}

#[test]
fn a_profile_can_give_a_role_an_agent_of_which_it_names_nothing() {
    let file = read(&format!("{PROFILES}{CHECK}"));
    let changed = ask(&file, |draft| {
        draft.profiles[0].implementer = RoleDraft::Agent(AgentDraft::default());
        draft.profiles[1].implementer = RoleDraft::Agent(AgentDraft::default());
        draft.profiles.push(ProfileDraft {
            implementer: RoleDraft::Agent(agent(Some("beta"), None, None)),
            reviewer: RoleDraft::Left,
            ..profile("plain", None)
        });
    });
    let profiles = &changed.unwrap().setup;
    let unnamed = |has_tool_servers: bool| SetAgent {
        program: SetProgram::Any,
        model: None,
        effort: None,
        is_timed: false,
        has_variables: false,
        has_tool_servers,
    };
    // The second one had a tool server, which stays.
    for (name, has_tool_servers) in [("careful", false), ("quick", true)] {
        let profile = &profiles.profiles[&name.parse().unwrap()];
        let agent = profile.implementer.as_ref();
        assert_eq!(agent, Some(&unnamed(has_tool_servers)), "{name}");
    }
}

#[test]
fn a_text_that_lost_anything_else_is_no_change_of_the_setup() {
    let before = format!("{PROFILES}{CHECK}");
    let file = read(&before);
    let mut draft = as_shown(file.setup());
    draft.profiles[0].name = "thorough".to_owned();
    let wanted = draft.parse().unwrap();
    let machine = machine();
    let handed = HandedOn::by(file.setup(), &wanted, &machine);
    let after = before.replace("careful", "thorough");
    assert!(rest::is_kept(&before, &after, &wanted, &handed));
    for (had, has) in [
        ("make test", "make nothing"),
        ("timeout = \"40m\" # it reads slowly\n", ""),
        ("40m", "4m"),
        ("[run]\n", "[run]\nrounds = 9\n"),
    ] {
        let lost = after.replace(had, has);
        assert_ne!(lost, after);
        assert!(
            !rest::is_kept(&before, &lost, &wanted, &handed),
            "{had} to {has}"
        );
    }
}

#[test]
fn what_the_machine_cannot_work_by_is_refused_with_its_field() {
    let text = format!(
        "[run]\nimplementer = \"alpha\"\nbase = \"origin/main\"\n[run.profiles.careful.implementer_profile]\nreasoning_effort = \"max\"\n{CHECK}"
    );
    type Ask = fn(&mut SetupDraft);
    let asks: [(&str, Ask); 11] = [
        ("implementer.program", |draft| {
            draft.implementer = Some(agent(Some("gamma"), None, None));
        }),
        ("implementer.effort", |draft| {
            draft.implementer = Some(agent(Some("alpha"), None, Some("huge")));
        }),
        // The machine chooses the program, and one of the two has no such level.
        ("reviewer.effort", |draft| {
            draft.reviewer = Some(agent(None, None, Some("max")));
        }),
        ("reviewer.effort", |draft| {
            draft.reviewer = Some(agent(Some("delta"), None, Some("high")));
        }),
        // The profile leaves the program as it is, and the other one has no such level.
        ("profiles.0.implementer.effort", |draft| {
            draft.implementer = Some(agent(Some("beta"), None, None));
        }),
        ("profiles.0.reviewer.program", |draft| {
            draft.profiles[0].reviewer = RoleDraft::Agent(agent(Some("gamma"), None, None));
        }),
        ("profiles.1.name", |draft| {
            draft.profiles.push(profile("night", Some("gone")));
        }),
        ("pipeline", |draft| {
            draft.pipeline = Some("broken".to_owned())
        }),
        ("pipeline", |draft| {
            draft.pipeline = Some("release".to_owned())
        }),
        ("pull_request.own_template", |draft| {
            draft.pull_request.describe = true;
            draft.pull_request.template = TemplateUse::Own;
        }),
        ("base", |draft| draft.base = Some("release".to_owned())),
    ];
    let file = read(&text);
    for (field, asked) in &asks[..10] {
        match ask(&file, asked) {
            Err(ChangeRefused::Field(refused)) => assert_eq!(refused.field.as_str(), *field),
            other => panic!("{field}: {other:?}"),
        }
    }
    let by_commit = read(&text.replace("origin/main", "main~2"));
    let (field, asked) = &asks[10];
    let refused = ask(&by_commit, asked).unwrap_err();
    assert!(matches!(refused, ChangeRefused::Field(refused) if refused.field.as_str() == *field));
}

/// A profile that names a model alone was written for the program that the usual agent had.
#[test]
fn another_usual_program_waits_for_the_profiles_that_name_a_model_of_the_one_before() {
    let of = |usual: &str| {
        read(&format!(
            "{usual}[run.profiles.careful.implementer_profile]\nmodel = \"example-1\"\n{CHECK}"
        ))
    };
    let alpha = of("[run]\nimplementer = \"alpha\"\n");
    let to = |program: Option<&'static str>| {
        move |draft: &mut SetupDraft| draft.implementer = Some(agent(program, None, None))
    };
    let refused = Err("profiles.0.implementer.model".to_owned());
    for (file, program, answer) in [
        (&alpha, Some("beta"), refused.clone()),
        (&alpha, None, refused.clone()),
        (&of(""), Some("delta"), refused),
        (&of(""), Some("alpha"), Ok(())),
    ] {
        let asked = ask(file, to(program)).map(|_| ());
        let asked = asked.map_err(|refused| match refused {
            ChangeRefused::Field(refused) => refused.field.as_str().to_owned(),
            other => panic!("{program:?}: {other:?}"),
        });
        assert_eq!(asked, answer, "{program:?}");
    }
    for own in [
        agent(Some("alpha"), Some("example-1"), None),
        agent(None, Some("example-2"), None),
        agent(None, None, None),
    ] {
        let settled = ask(&alpha, |draft| {
            to(Some("beta"))(draft);
            draft.profiles[0].implementer = RoleDraft::Agent(own);
        });
        assert!(settled.is_ok(), "{settled:?}");
    }
}

/// A run works in the one that has to be named only where it is named.
#[test]
fn an_agent_without_a_program_is_judged_by_those_the_machine_chooses_from() {
    let file = read(CHECK);
    let changed = ask(&file, |draft| {
        draft.reviewer = Some(agent(None, None, Some("high")));
    });
    assert_eq!(
        changed.unwrap().setup().reviewer.effort,
        Some("high".parse().unwrap())
    );
}

#[test]
fn a_field_that_does_not_change_is_not_judged() {
    let text = format!(
        "[run]\nimplementer = \"/opt/own/agent\"\nreviewer = \"alpha\"\nbase = \"main~2\"\n[run.reviewer_profile]\nreasoning_effort = \"huge\"\n{CHECK}"
    );
    let file = read(&text);
    assert_eq!(file.setup().implementer.program, SetProgram::Unknown);
    assert_eq!(file.setup().base, SetBase::InFile);
    let changed = ask(&file, |draft| {
        draft.reviewer = Some(agent(Some("alpha"), Some("example-2"), Some("huge")));
        draft.pull_request.draft = true;
    });
    let changed = changed.unwrap();
    assert!(
        changed.text().contains("/opt/own/agent"),
        "{}",
        changed.text()
    );
    assert_eq!(changed.setup().implementer, file.setup().implementer);

    let profile = format!(
        "[run.profiles.careful]\nimplementer = \"/opt/own/agent\"\n[run.profiles.careful.implementer_profile]\nreasoning_effort = \"huge\"\n{CHECK}"
    );
    let another = |draft: &mut SetupDraft| {
        draft.implementer = Some(agent(Some("alpha"), None, None));
    };
    assert!(ask(&read(&profile), another).is_ok());

    let own = format!(
        "[run]\nimplementer = \"alpha\"\ndescribe = true\n[run.pull_request]\ntemplate = \"own\"\n{CHECK}"
    );
    let unread = SetupFile::read(own, OwnTemplate::InFile, &machine()).unwrap();
    let changed = ask(&unread, |draft| draft.pull_request.draft = true).unwrap();
    assert!(changed.setup().pull_request.draft);
}

/// The remote says where the work goes, and only the file on the machine does.
#[test]
fn another_base_is_a_branch_of_where_the_work_already_goes() {
    let to = |base: &str, branch: &str| {
        let file = read(&format!("[run]\nbase = \"{base}\"\n{CHECK}"));
        ask(&file, |draft| draft.base = Some(branch.to_owned()))
    };
    // No commit is named with a remote before it.
    for branch in ["release/2", "20261228"] {
        let changed = to("fork/main", branch).unwrap();
        assert!(
            changed
                .text()
                .contains(&format!("base = \"fork/{branch}\""))
        );
    }
    for (base, branch) in [
        ("main", "fork/main"),
        ("main", "origin/main"),
        ("main", "HEAD"),
        ("main", "refs/heads/next"),
        ("main", "20261228"),
        ("origin/main", "HEAD"),
        ("origin/main", "refs/heads/next"),
        ("origin/main", "origin/next"),
        ("origin/main", "4ead0c1b2d3e4ead0c1b2d3e4ead0c1b2d3e4ead"),
    ] {
        let refused = to(base, branch).unwrap_err();
        assert!(
            matches!(&refused, ChangeRefused::Field(refused) if refused.field.as_str() == "base"),
            "{branch} for {base}: {refused:?}"
        );
    }
}

#[test]
fn a_change_goes_onto_the_file_as_it_is_unless_what_was_shown_changed() {
    let text = format!("[run]\nimplementer = \"alpha\"\n{CHECK}");
    let shown = read(&text);
    let mut draft = as_shown(shown.setup());
    draft.implementer = Some(agent(Some("beta"), None, None));
    let wanted = draft.parse().unwrap();
    let change = |file: &SetupFile| file.changed(shown.digest(), &wanted, &machine());

    let commands = read(&text.replace("make test", "make all"));
    let changed = change(&commands).unwrap();
    assert_eq!(changed.text(), commands.text().replace("alpha", "beta"));
    let model = read(&format!(
        "{text}[run.implementer_profile]\nmodel = \"example-2\"\n"
    ));
    let own = OwnTemplate::Text(TemplateText::parse("## Why").unwrap());
    let template = SetupFile::read(text, own, &machine()).unwrap();
    // One that says what is wanted does not say whether it was made for whoever asks.
    for since in [model, template, changed] {
        assert_eq!(change(&since), Err(ChangeRefused::Changed));
    }
}

/// The models that `file` and what these programs `reported` give each program of the machine.
fn models(file: &SetupFile, reported: &[(&str, &str)]) -> Vec<(String, Vec<String>)> {
    let reported = reported.iter().map(|(program, model)| ReportedModel {
        program: program.parse().unwrap(),
        model: model.parse().unwrap(),
    });
    let programs = file.programs(&machine(), &reported.collect::<Vec<_>>());
    let told = programs.into_iter().map(|program| {
        let models = program.models.iter().map(ToString::to_string);
        (program.id.to_string(), models.collect())
    });
    told.collect()
}

#[test]
fn a_program_has_the_models_of_the_agents_that_work_in_it_and_then_those_it_reported() {
    let file = read(&format!(
        "[run]\nimplementer = \"alpha\"\n\
         [run.implementer_profile]\nmodel = \"example-usual\"\n\
         [run.reviewer_profile]\nmodel = \"example-review\"\n\
         [run.profiles.a]\nimplementer = \"beta\"\n\
         [run.profiles.a.implementer_profile]\nmodel = \"example-other\"\n\
         [run.profiles.b.implementer_profile]\nmodel = \"example-quick\"\n\
         [run.profiles.c]\nreviewer = \"/opt/some-agent\"\n\
         [run.profiles.c.reviewer_profile]\nmodel = \"example-lost\"\n\
         {CHECK}"
    ));
    let reported = [
        ("alpha", "example-newest"),
        ("beta", "example-said"),
        ("alpha", "example-quick"),
        ("some-agent", "example-gone"),
        ("alpha", "example-before"),
    ];
    let of = |id: &str, models: &[&str]| {
        let models = models.iter().map(|model| (*model).to_owned());
        (id.to_owned(), models.collect::<Vec<_>>())
    };
    assert_eq!(
        models(&file, &reported),
        [
            of(
                "alpha",
                &[
                    "example-usual",
                    "example-quick",
                    "example-newest",
                    "example-before"
                ]
            ),
            // The usual reviewer names no program, and works in another one than the implementer.
            of("beta", &["example-review", "example-other", "example-said"]),
            of("delta", &[]),
        ]
    );
}

#[test]
fn of_more_models_than_are_told_the_oldest_reported_are_left_out() {
    let file = read(&format!(
        "[run]\nimplementer = \"alpha\"\n[run.implementer_profile]\nmodel = \"example-model\"\n{CHECK}"
    ));
    let names: Vec<_> = (0..OfferedProgram::MOST_MODELS)
        .map(|age| format!("example-{age}"))
        .collect();
    let reported: Vec<_> = names.iter().map(|name| ("alpha", name.as_str())).collect();
    let told = models(&file, &reported).remove(0).1;
    assert_eq!(told[0], "example-model");
    assert_eq!(told[1..], names[..names.len() - 1]);
}
