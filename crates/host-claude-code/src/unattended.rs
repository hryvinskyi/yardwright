//! Claude Code started by a program, with no person at it: an order as its command line, and the
//! last line of what it prints as an answer. The lines before it tell of the work while it goes on.
//!
//! The person's own settings stay in force, since they hold the plugin whose hooks guard the run. What
//! those settings allow is narrowed on the command line, where a refusal wins over any permission:
//! nothing is asked of a person, no tool server of theirs is started, and an agent is refused a push
//! and GitHub's own program. The agent that does the work is given the tool servers of its order and
//! no other, and may use every tool of theirs: what such a tool does is held to none of these limits.
//! A reviewer is given no tool that writes or runs anything and no tool server, and neither is an
//! agent that only answers.
//!
//! An error is told by `is_error`; `subtype` says `success` for a request the provider refused. The
//! cost printed is the whole session's, so what an order cost is what it adds to it.

use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use yw_run::tools::{ServerIs, ToolServer};
use yw_run::{
    AgentKind, AgentProgram, AgentSession, Answer, Argument, Exit, IMPLEMENT_SCHEMA, Invocation,
    Money, Order, REVIEW_SCHEMA, Said, StepReader, Takes, Work, read_report, read_review,
};

use crate::ClaudeCode;
use crate::steps::{Steps, tools_of};

/// What an agent is never allowed, whatever the person's settings allow.
const REFUSED: [&str; 4] = [
    "Bash(git push)",
    "Bash(git push *)",
    "Bash(git * push *)",
    "Bash(gh *)",
];

/// The options that say more of the work: without the first, what a helper says is not printed.
const OPTIONAL: [&str; 1] = ["--forward-subagent-text"];

/// The kind of the line that closes the work.
const CLOSED: &str = "result";

/// The line Claude Code prints at its end. Fields nothing here reads are ignored.
#[derive(Deserialize)]
struct Printed {
    is_error: bool,
    session_id: Option<String>,
    total_cost_usd: Option<f64>,
    usage: Option<Value>,
    terminal_reason: Option<String>,
    result: Option<String>,
    structured_output: Option<Value>,
    #[serde(default)]
    errors: Vec<String>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_input_tokens: u64,
    output_tokens: u64,
}

impl Usage {
    fn total(&self) -> Option<u64> {
        self.input_tokens
            .checked_add(self.cache_creation_input_tokens)?
            .checked_add(self.cache_read_input_tokens)?
            .checked_add(self.output_tokens)
    }
}

impl AgentKind for ClaudeCode {
    fn name(&self) -> &'static str {
        "Claude Code"
    }

    fn command(&self) -> &'static str {
        "claude"
    }

    fn efforts(&self) -> &'static [&'static str] {
        &["low", "medium", "high", "xhigh", "max"]
    }

    fn takes(&self) -> Takes {
        Takes {
            environment: true,
            tool_servers: true,
        }
    }
}

impl AgentProgram for ClaudeCode {
    fn variables(&self) -> &'static [&'static str] {
        &[
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_BASE_URL",
            "ANTHROPIC_MODEL",
        ]
    }

    fn optional(&self) -> &'static [&'static str] {
        &OPTIONAL
    }

    fn invocation(&self, order: &Order<'_>, options: &[&'static str]) -> Invocation {
        // Without `--verbose` the program refuses to print its work line by line.
        let mut arguments = [
            "--print",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-prompts",
            "none",
            "--strict-mcp-config",
        ]
        .map(Argument::from)
        .to_vec();
        // The option takes every argument up to the next option, and one always comes after it.
        if !order.work.tool_servers().is_empty() {
            arguments.extend([
                "--mcp-config".into(),
                Argument::File {
                    name: "tool-servers.json",
                    content: described(order.work.tool_servers()).to_string(),
                },
            ]);
        }
        let mut add = |more: &[&str]| arguments.extend(more.iter().map(|&text| text.into()));
        add(options);
        if let Some(model) = &order.profile.model {
            add(&["--model", model]);
        }
        if let Some(effort) = &order.profile.reasoning_effort {
            add(&["--effort", effort]);
        }
        if let Some(budget) = order.budget {
            add(&["--max-budget-usd", &dollars(budget)]);
        }
        let schema = match order.work {
            Work::Implement { .. } | Work::Answer { .. } => IMPLEMENT_SCHEMA,
            Work::Review => REVIEW_SCHEMA,
        };
        if let Some(session) = order.work.session() {
            add(&["--resume", &session.id]);
        }
        match order.work {
            Work::Implement { .. } => {
                add(&["--permission-mode", "acceptEdits", "--json-schema", schema]);
                add(&["--disallowedTools"]);
                add(&REFUSED);
            }
            Work::Answer { .. } | Work::Review => add(&[
                "--permission-mode",
                "dontAsk",
                "--tools",
                "Read,Grep,Glob",
                "--json-schema",
                schema,
            ]),
        }
        let allowed = allowed(order);
        if !allowed.is_empty() {
            add(&["--allowedTools"]);
            for rule in &allowed {
                add(&[rule]);
            }
        }
        Invocation {
            program: self.command().to_owned(),
            arguments,
            input: order.prompt.to_owned(),
        }
    }

    fn steps(&self, tree: &Path, tool_servers: &[ToolServer]) -> Box<dyn StepReader> {
        Box::new(Steps::in_tree(tree, tool_servers))
    }

    fn without_hooks(&self) -> &'static str {
        "Install yw's plugin for Claude Code (claude plugin install yw), and run the item again."
    }

    fn reported_model(&self, exit: &Exit) -> Option<String> {
        let closing = closing(&exit.stdout)?;
        let models = closing.get("modelUsage")?.as_object()?;
        if models.len() != 1 {
            return None;
        }
        models.keys().next().cloned()
    }

    fn read(&self, order: &Order<'_>, exit: &Exit) -> Answer {
        let printed = closing(&exit.stdout).and_then(|line| serde_json::from_value(line).ok());
        let Some::<Printed>(mut printed) = printed else {
            return Answer {
                session: None,
                cost: None,
                tokens: None,
                said: Said::Broken(match first_line(&exit.stderr) {
                    Some(line) => format!("Claude Code ended without an answer: {line}"),
                    None => "Claude Code ended without an answer".to_owned(),
                }),
            };
        };
        let tokens = printed
            .usage
            .take()
            .and_then(|usage| serde_json::from_value::<Usage>(usage).ok())
            .and_then(|usage| usage.total());
        let whole = printed.total_cost_usd.map(Money::from_dollars);
        let before = order
            .work
            .session()
            .and_then(|session| session.cost)
            .unwrap_or_default();
        Answer {
            session: printed
                .session_id
                .clone()
                .map(|id| AgentSession { id, cost: whole }),
            cost: whole.map(|whole| whole.less(before)),
            tokens,
            said: said(order, exit, printed),
        }
    }
}

/// What the printed object says of the work.
fn said(order: &Order<'_>, exit: &Exit, printed: Printed) -> Said {
    if printed.terminal_reason.as_deref() == Some("budget_exhausted") {
        return Said::OutOfBudget;
    }
    if printed.is_error || !exit.success {
        let why = printed
            .result
            .or_else(|| printed.errors.into_iter().next())
            .unwrap_or_else(|| "it gave no reason".to_owned());
        return Said::Broken(format!("Claude Code stopped with an error: {why}"));
    }
    match order.work {
        Work::Implement { .. } | Work::Answer { .. } => match printed.structured_output {
            None => {
                Said::Broken("Claude Code ended its work without the closing answer".to_owned())
            }
            Some(answer) => match read_report(&answer.to_string()) {
                Ok(said) => said,
                Err(error) => Said::Broken(error.to_string()),
            },
        },
        Work::Review => match printed.structured_output {
            None => Said::Broken("Claude Code ended its review without a verdict".to_owned()),
            Some(answer) => match read_review(&answer.to_string()) {
                Ok(review) => Said::Reviewed(review),
                Err(error) => Said::Broken(error.to_string()),
            },
        },
    }
}

/// The rules for what the agent of `order` may do without a question: its commands, every tool of its
/// tool servers, and reading the folders it is given.
fn allowed(order: &Order<'_>) -> Vec<String> {
    let commands = match order.work {
        Work::Implement { commands, .. } => commands,
        Work::Answer { .. } | Work::Review => &[],
    };
    let commands = commands.iter();
    let commands =
        commands.flat_map(|command| [format!("Bash({command})"), format!("Bash({command} *)")]);
    let servers = order.work.tool_servers().iter();
    let servers = servers.map(|server| tools_of(&server.name));
    let readable = order.readable.iter().map(|folder| may_read(folder));
    commands.chain(servers).chain(readable).collect()
}

/// What `servers` are, as the program reads it from a file. It has the names of variables and never
/// what they hold: the program puts that in the place of `${NAME}`.
fn described(servers: &[ToolServer]) -> Value {
    let servers = servers.iter().map(|server| {
        let is = match &server.is {
            ServerIs::Program(program) => {
                json!({ "command": program.command(), "args": program.arguments() })
            }
            ServerIs::Address(address) => {
                let headers = address.headers().iter();
                let headers = headers.map(|header| {
                    let value = format!("${{{}}}", header.variable());
                    (header.name().to_owned(), Value::from(value))
                });
                let headers: Map<_, _> = headers.collect();
                json!({ "type": "http", "url": address.url(), "headers": headers })
            }
        };
        (server.name.to_string(), is)
    });
    let servers: Map<_, _> = servers.collect();
    json!({ "mcpServers": servers })
}

/// The rule that allows reading below `folder`, an absolute path, and nothing else there: a folder
/// given with `--add-dir` could be changed too. A path from the root of the disk starts with a second
/// slash in a rule.
fn may_read(folder: &Path) -> String {
    format!("Read(/{}/**)", folder.display())
}

/// The line that closes the work, the last one of its kind.
fn closing(stdout: &str) -> Option<Value> {
    stdout
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line.get("type").and_then(Value::as_str) == Some(CLOSED))
}

/// The first line of `text` that says something.
fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|line| !line.is_empty())
}

/// An amount of dollars as the command line takes it.
fn dollars(money: Money) -> String {
    format!(
        "{}.{:06}",
        money.micros() / 1_000_000,
        money.micros() % 1_000_000
    )
}

#[cfg(test)]
mod tests {
    use yw_run::Decision;

    use super::*;
    use yw_run::AgentProfile;

    #[path = "profile_tests.rs"]
    mod profile_tests;

    /// The first line of the work, which names the session too.
    const STARTED: &str = r#"{"type":"system","subtype":"init","session_id":"s-0"}"#;

    const IMPLEMENT: Work<'_> = Work::Implement {
        session: None,
        commands: &[],
        tool_servers: &[],
    };

    static NO_OPTIONS: AgentProfile = AgentProfile::DEFAULT;

    fn order(work: Work<'_>) -> Order<'_> {
        Order {
            prompt: "Fix the refund",
            work,
            budget: None,
            profile: &NO_OPTIONS,
            readable: &[],
        }
    }

    /// What the program answers when it closes its work with the object `closing`, after lines that
    /// tell of the work.
    fn read(work: Work<'_>, success: bool, closing: &str) -> Answer {
        let closing = serde_json::from_str::<Value>(closing)
            .map_or_else(|_| String::new(), |closing| format!("{closing}\n"));
        read_lines(work, success, &format!("{STARTED}\n{closing}"))
    }

    fn read_lines(work: Work<'_>, success: bool, stdout: &str) -> Answer {
        ClaudeCode.read(
            &order(work),
            &Exit {
                success,
                stdout: stdout.to_owned(),
                stderr: "\nerror: unknown option '--no'\n".to_owned(),
            },
        )
    }

    #[test]
    fn finished_work_is_its_closing_answer_with_its_session_and_cost() {
        let answer = read(IMPLEMENT, true, include_str!("../unattended/report.json"));
        let Said::Done(report) = answer.said else {
            panic!("{:?}", answer.said)
        };
        assert!(
            report.summary.starts_with("Fixed add()"),
            "{}",
            report.summary
        );
        assert_eq!(report.assumptions.len(), 2);
        assert_eq!(answer.cost, Some(Money::from_micros(5327)));
        assert_eq!(answer.session.unwrap().cost, answer.cost);
    }

    #[test]
    fn work_that_asks_is_its_questions() {
        let answer = read(IMPLEMENT, true, include_str!("../unattended/asked.json"));
        let Said::Asked(questions) = answer.said else {
            panic!("{:?}", answer.said)
        };
        assert_eq!(questions.all().len(), 5);
        assert!(questions.all()[0].text().starts_with("Which rounding mode"));
    }

    #[test]
    fn work_without_its_closing_answer_is_not_done() {
        let answer = read(IMPLEMENT, true, include_str!("../unattended/success.json"));
        assert!(matches!(answer.said, Said::Broken(why) if why.contains("closing answer")));
    }

    #[test]
    fn a_session_gone_on_with_costs_what_it_adds() {
        let session = AgentSession {
            id: "s-1".to_owned(),
            cost: Some(Money::from_micros(3298)),
        };
        let on = Work::Implement {
            session: Some(&session),
            commands: &[],
            tool_servers: &[],
        };
        let answer = read(on, true, include_str!("../unattended/resume.json"));
        assert_eq!(answer.cost, Some(Money::from_micros(595)));
        assert_eq!(answer.session.unwrap().cost, Some(Money::from_micros(3893)));
    }

    #[test]
    fn a_refused_tool_does_not_end_the_work() {
        let answer = read(IMPLEMENT, true, include_str!("../unattended/refused.json"));
        assert!(matches!(answer.said, Said::Done(_)));
    }

    #[test]
    fn the_budget_reached_is_told_from_an_error_and_still_costs() {
        let answer = read(IMPLEMENT, false, include_str!("../unattended/budget.json"));
        assert_eq!(answer.said, Said::OutOfBudget);
        assert_eq!(answer.cost, Some(Money::from_micros(2403)));
    }

    #[test]
    fn an_error_is_one_although_its_subtype_says_success() {
        let answer = read(
            IMPLEMENT,
            false,
            include_str!("../unattended/no-model.json"),
        );
        assert!(matches!(answer.said, Said::Broken(why) if why.contains("no-such-model")));
    }

    #[test]
    fn a_review_is_its_verdict_and_its_absence_is_no_approval() {
        let review = read(
            Work::Review,
            true,
            include_str!("../unattended/review.json"),
        );
        let Said::Reviewed(review) = review.said else {
            panic!("no review: {:?}", review.said);
        };
        assert_eq!(review.decision(), Decision::Revise);
        assert_eq!(review.findings()[0].file.as_str(), "calc.py");

        let none = read(
            Work::Review,
            true,
            include_str!("../unattended/bad-answer.json"),
        );
        assert!(matches!(none.said, Said::Broken(_)));
    }

    #[test]
    fn no_answer_is_told_with_what_the_program_complained_of() {
        let answer = read(IMPLEMENT, false, "");
        assert_eq!(
            answer.said,
            Said::Broken(
                "Claude Code ended without an answer: error: unknown option '--no'".to_owned()
            )
        );
        assert_eq!((answer.cost, answer.session), (None, None));
    }

    #[test]
    fn the_last_closing_line_is_the_answer() {
        let line = |cost: f64| {
            format!(
                r#"{{"type":"result","is_error":false,"session_id":"s-1","total_cost_usd":{cost}}}"#
            )
        };
        let stdout = format!("{}\n{STARTED}\n{}\n{STARTED}\n", line(0.01), line(0.02));
        let answer = read_lines(IMPLEMENT, true, &stdout);
        assert_eq!(answer.cost, Some(Money::from_micros(20_000)));
    }

    /// The whole of a recorded work, with the helper it started.
    #[test]
    fn recorded_work_is_answered_by_its_last_line() {
        let exit = Exit {
            success: true,
            stdout: include_str!("../unattended/steps.jsonl").to_owned(),
            stderr: String::new(),
        };
        assert_eq!(
            ClaudeCode.reported_model(&exit).as_deref(),
            Some("claude-haiku-5-5")
        );
        let answer = ClaudeCode.read(&order(Work::Review), &exit);
        assert_eq!(answer.cost, Some(Money::from_dollars(0.015834275)));
    }

    /// The values that follow `option` on the command line, up to the next option.
    fn values<'a>(invocation: &'a Invocation, option: &str) -> Vec<&'a str> {
        invocation
            .arguments
            .iter()
            .skip_while(|argument| **argument != Argument::from(option))
            .skip(1)
            .map_while(|argument| match argument {
                Argument::Text(text) if !text.starts_with("--") => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_agent_may_run_its_commands_and_never_push() {
        let session = AgentSession {
            id: "s-1".to_owned(),
            cost: None,
        };
        let commands = ["cargo test".to_owned()];
        let invocation = ClaudeCode.invocation(
            &Order {
                budget: Some(Money::from_micros(1_500_000)),
                ..order(Work::Implement {
                    session: Some(&session),
                    commands: &commands,
                    tool_servers: &[],
                })
            },
            &[],
        );
        assert_eq!(
            values(&invocation, "--allowedTools"),
            ["Bash(cargo test)", "Bash(cargo test *)"]
        );
        assert!(values(&invocation, "--disallowedTools").contains(&"Bash(git push *)"));
        assert_eq!(values(&invocation, "--permission-mode"), ["acceptEdits"]);
        assert_eq!(values(&invocation, "--json-schema"), [IMPLEMENT_SCHEMA]);
        assert_eq!(values(&invocation, "--resume"), ["s-1"]);
        assert_eq!(values(&invocation, "--max-budget-usd"), ["1.500000"]);
        assert_eq!(invocation.input, "Fix the refund");
        assert!(
            !invocation
                .arguments
                .contains(&Argument::from(invocation.input.as_str()))
        );
    }

    #[test]
    fn both_roles_may_read_the_folders_they_are_given_and_no_other() {
        let commands = ["cargo test".to_owned()];
        let session = AgentSession {
            id: "s-1".to_owned(),
            cost: None,
        };
        let on = |commands| Work::Implement {
            session: Some(&session),
            commands,
            tool_servers: &[],
        };
        let allowed = |work, readable: &[&Path]| {
            let order = Order {
                readable,
                ..order(work)
            };
            let invocation = ClaudeCode.invocation(&order, &[]);
            assert!(!invocation.arguments.contains(&Argument::from("--add-dir")));
            let rules = values(&invocation, "--allowedTools");
            rules.into_iter().map(str::to_owned).collect::<Vec<_>>()
        };
        let folders = ["/state dir/r-1/item-files", "/state dir/r-1/views"].map(Path::new);
        let files = "Read(//state dir/r-1/item-files/**)";
        let views = "Read(//state dir/r-1/views/**)";
        assert_eq!(allowed(Work::Review, &folders), [files, views]);
        assert_eq!(allowed(on(&[]), &folders), [files, views]);
        assert_eq!(
            allowed(on(&commands), &folders),
            ["Bash(cargo test)", "Bash(cargo test *)", files, views]
        );
        assert!(allowed(Work::Review, &[]).is_empty());
        assert!(allowed(on(&[]), &[]).is_empty());
    }

    #[test]
    fn a_reviewer_is_given_tools_that_only_read() {
        let invocation = ClaudeCode.invocation(&order(Work::Review), &[]);
        assert_eq!(values(&invocation, "--tools"), ["Read,Grep,Glob"]);
        assert_eq!(values(&invocation, "--permission-mode"), ["dontAsk"]);
    }

    #[test]
    fn an_agent_that_only_answers_goes_on_in_its_session_with_tools_that_only_read() {
        let session = AgentSession {
            id: "s-1".to_owned(),
            cost: Some(Money::from_micros(3298)),
        };
        let rule = "Read(//state/r-1/item-files/**)";
        for (session, resumes) in [(None, &[][..]), (Some(&session), &["s-1"][..])] {
            let invocation = ClaudeCode.invocation(
                &Order {
                    readable: &[Path::new("/state/r-1/item-files")],
                    ..order(Work::Answer { session })
                },
                &[],
            );
            assert_eq!(values(&invocation, "--resume"), resumes);
            assert_eq!(values(&invocation, "--tools"), ["Read,Grep,Glob"]);
            assert_eq!(values(&invocation, "--permission-mode"), ["dontAsk"]);
            assert_eq!(values(&invocation, "--allowedTools"), [rule]);
            assert_eq!(values(&invocation, "--json-schema"), [IMPLEMENT_SCHEMA]);
        }
        let on = Work::Answer {
            session: Some(&session),
        };
        let answer = read(on, true, include_str!("../unattended/resume.json"));
        assert_eq!(answer.cost, Some(Money::from_micros(595)));
        let answer = read(on, true, include_str!("../unattended/report.json"));
        assert!(matches!(answer.said, Said::Done(_)), "{:?}", answer.said);
    }
}
