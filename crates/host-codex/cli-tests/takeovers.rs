//! A run whose person has an agent in another program go on with its work.

use yw_domain::ids::ItemId;
use yw_domain::run::RunState;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::step::RunStepBody;

use super::*;

/// The program the run begins with. It implements, approves what it reviews, and adds a line for each
/// to `claude-calls`.
const FIRST: Program<'static> = Program {
    name: "claude-code",
    command: "claude",
    script: r#"#!/bin/sh
if [ "$1" = --help ]; then exit 0; fi
here=$(cd "$(dirname "$0")" && pwd)
cat > /dev/null
case " $* " in *" --tools "*) what=review ;; *) what=implement ;; esac
echo $what >> "$here/claude-calls"
printf '{"session_id":"s-%s","transcript_path":"/home/alice/s.jsonl","cwd":"%s","permission_mode":"default","hook_event_name":"SessionStart","source":"startup"}' $what "$PWD" | "@YW@" hook claude-code session-start > /dev/null 2>&1
if [ $what = implement ]; then
  echo 'fn refund() { skip_zero(); drop_button() }' > refund.rs
  said='{"summary":"Skipped refunds of zero.","assumptions":[],"questions":[]}'
else
  said='{"verdict":"approve","findings":[]}'
fi
echo '{"type":"result","subtype":"success","is_error":false,"session_id":"s-1","total_cost_usd":0.01,"result":"","structured_output":'"$said"',"terminal_reason":"completed"}'
"#,
};

#[test]
fn an_agent_in_another_program_goes_on_in_a_new_session_and_the_reviewer_of_the_run_judges_its_work()
 {
    let lab = Lab::new(&[FIRST, PROGRAM], true);
    let root = profile(&lab);
    let settings = lab.api.join(".git/yw/run.toml");
    let begins = fs::read_to_string(&settings).unwrap();
    let careful = "[run.profiles.careful]\nimplementer = 'codex'\n[[run.checks]]";
    fs::write(&settings, begins.replacen("[[run.checks]]", careful, 1)).unwrap();
    let yw = |args: &[&str]| {
        let mut command = lab.process(args);
        let done = command.env("YW_CODEX_ROOT", &root).output().unwrap();
        assert!(done.status.success(), "{args:?}: {}", text(&done.stderr));
        done
    };
    let item = lab.item(8, "Skip refunds of zero");
    let key = Lab::key(&yw(&["run", &item]));
    assert_eq!(lab.calls_of("claude"), "implement\nreview\n");
    let words = [
        "run",
        "tell",
        &key,
        "Keep the old button.",
        "--profile",
        "careful",
    ];
    yw(&words);
    let went = text(&yw(&["run", "resume", &key]).stdout);

    assert_eq!(lab.calls_of("codex"), "implement\n", "{went}");
    assert_eq!(
        lab.calls_of("claude"),
        "implement\nreview\nreview\n",
        "{went}"
    );
    let shown = format!("{}:refund.rs", lab.branch(&item));
    let shown = git(&lab.remote(), &["show", &shown]);
    assert_eq!(shown, "fn refund() { skip_zero() }\n", "it is published");
    assert_eq!(lab.creates(), 1);

    let id: ItemId = serde_json::from_value(lab.item_json(&item)["item"]["id"].clone()).unwrap();
    let report = lab.server.reported_run(&lab.alice, id.0, &key).unwrap();
    assert_eq!(report.standing.state, RunState::WaitingForPerson);
    let sessions = report.sessions.unwrap();
    let led: Vec<_> = sessions
        .all()
        .iter()
        .map(|session| {
            let agents = session.agents.as_ref().map(ProfileName::as_str);
            (agents, session.agent.program.as_str())
        })
        .collect();
    assert_eq!(led, [(None, "Claude Code"), (Some("careful"), "Codex")]);
    let steps = lab.server.run_steps(&lab.alice, &key).unwrap();
    let at_work: Vec<_> = steps
        .iter()
        .filter_map(|step| {
            let RunStepBody::Entered { program, .. } = &step.body else {
                return None;
            };
            program.as_ref().map(ToString::to_string)
        })
        .collect();
    let (first, second) = ("Claude Code", "Codex");
    assert_eq!(at_work, [first, first, second, first]);
}
