//! What an agent is refused, and whether the person who runs it can allow it.

use serde::Deserialize;

use yw_run::step::Refusal;

/// The tool that runs the commands an agent is allowed or refused.
const SHELL: &str = "Bash";

/// The commands an agent is never allowed, whatever the person's settings allow. A `*` stands for any
/// words.
const NEVER: [&str; 4] = ["git push", "git push *", "git * push *", "gh *"];

/// Why the program refused a call, as it names the reason.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(from = "String")]
pub enum Reason {
    /// The call needed a permission, and there was nobody to ask for it.
    NobodyToAsk,
    /// A rule forbids it: one of yw's or one of the person's.
    Rule,
    /// Another one.
    Other,
}

impl From<String> for Reason {
    fn from(name: String) -> Self {
        match name.as_str() {
            "asyncAgent" => Self::NobodyToAsk,
            // The second is told of a command of more than one part, also when it has only one.
            "rule" | "subcommandResults" => Self::Rule,
            _ => Self::Other,
        }
    }
}

/// The rule that names `command`, as the program's options take it.
pub fn rule_for(command: &str) -> String {
    format!("{SHELL}({command})")
}

/// The rules that refuse what is never allowed.
pub fn never_allowed() -> impl Iterator<Item = String> {
    NEVER.into_iter().map(rule_for)
}

/// What is known of the refusal of a call of `tool`, with the `command` it was to run when it is one
/// of a shell.
pub fn refusal(reason: Reason, tool: &str, command: Option<&str>) -> Refusal {
    let Some(command) = command.filter(|_| tool == SHELL) else {
        return Refusal::Unknown;
    };
    match (reason, is_never_allowed(command)) {
        (Reason::NobodyToAsk, false) => Refusal::CanAllow,
        (Reason::Rule, true) => Refusal::Never,
        (Reason::NobodyToAsk, true) | (Reason::Rule, false) | (Reason::Other, _) => {
            Refusal::Unknown
        }
    }
}

/// Whether one of the parts of `command` is never allowed. A part inside a quotation or a substitution
/// is not looked for.
fn is_never_allowed(command: &str) -> bool {
    command.split([';', '&', '|', '\n']).any(|part| {
        let words: Vec<&str> = part
            .trim_matches(|c: char| c.is_whitespace() || "(){}".contains(c))
            .split_whitespace()
            .collect();
        NEVER.iter().any(|rule| {
            let rule: Vec<&str> = rule.split(' ').collect();
            fits(&rule, &words)
        })
    })
}

/// Whether `words` are what `rule` says, where a `*` in it stands for any number of them.
fn fits(rule: &[&str], words: &[&str]) -> bool {
    match rule.split_first() {
        None => words.is_empty(),
        Some((&"*", rest)) => (0..=words.len()).any(|taken| fits(rest, &words[taken..])),
        Some((first, rest)) => words
            .split_first()
            .is_some_and(|(word, words)| word == first && fits(rest, words)),
    }
}
