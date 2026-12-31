use clap::Parser;

use super::*;
use crate::cli::{Cli, Command, Invocation};

#[test]
fn the_command_that_answers_similar_items_says_all_that_was_said_of_the_new_one() {
    let said = [
        "yw",
        "new",
        "Refund rounding",
        "--summary",
        "Totals don't match",
        "--severity",
        "S2",
        "--module",
        "billing",
        "--environment",
        "staging",
        "--work-type",
        "bug",
        "--priority",
        "1",
        "--repo",
        "api",
        "--parent",
        "7",
        "--label",
        "bug",
        "--label",
        "needs design",
        "--publish",
        "--twin",
        "3",
    ];
    let Invocation::Service(Command::New(args)) = Cli::try_parse_from(said).unwrap().command else {
        panic!("another command");
    };
    assert_eq!(
        retry_command(&args, &["12".to_owned(), "13".to_owned()]),
        "yw new 'Refund rounding' --summary 'Totals don'\\''t match' --severity S2 \
         --module billing --environment staging --work-type bug --priority 1 --repo api --parent 7 \
         --label bug --label 'needs design' --publish --twin 3 --differs 12 --differs 13"
    );
}
