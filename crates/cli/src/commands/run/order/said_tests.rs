use super::*;

fn hidden() -> Vec<PathBuf> {
    [
        "/Users/alice/My Work/web",
        "/Users/alice/My Work",
        "/Users/alice",
    ]
    .map(PathBuf::from)
    .to_vec()
}

#[test]
fn a_refusal_leaves_the_machine_as_one_sentence_that_names_no_place_on_it() {
    let said =
        |code: &str, message: &str| for_the_server(&Failure::config(code, message), &hidden());
    for (what, message, sentence) in [
        (
            "nothing to hide",
            "bob holds web:orders. Ask bob.",
            "bob holds web:orders. Ask bob.",
        ),
        (
            "a file, and lines of advice",
            "/Users/alice/My Work/web/.git/yw/run.toml does not exist. Name a check:\n\n[[run.checks]]",
            "The file run.toml does not exist.",
        ),
        (
            "a directory itself",
            "The checkout of run r-1, /Users/alice/My Work/web, is gone.",
            "The checkout of run r-1, web, is gone.",
        ),
        (
            "a place no one named",
            "The agent '/opt/tools/bin/worker' (from /etc/agents.toml) is missing.",
            "The agent 'worker' (from agents.toml) is missing.",
        ),
        (
            "an address",
            "See https://yw.example.com/docs/run or 3 / 4.",
            "See https://yw.example.com/docs/run or 3 / 4.",
        ),
        (
            "one line of several, with no full stop",
            "/Users/alice/run.toml is not valid: line 3\n  |\n3 | command = 'x'",
            "The file run.toml is not valid: line 3.",
        ),
    ] {
        assert_eq!(said("some_code", message), sentence, "{what}");
    }
}

#[test]
fn what_a_program_printed_stays_on_the_machine() {
    let failure = Failure::refused("forge_publication", "Gh refused: token abc123");
    assert_eq!(
        for_the_server(&failure, &hidden()),
        "The forge did not do what the run asked of it."
    );
}
