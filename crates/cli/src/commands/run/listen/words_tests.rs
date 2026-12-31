use super::*;

#[test]
fn the_last_line_names_the_runs_and_behind_them_what_else_goes_on() {
    let run = |name: &str, item| (RunKey::parse(name).unwrap(), item);
    let runs = [run("r-1", Some(ItemId(12))), run("r-2", None)];
    let others = ["a check of production".to_owned()];
    for (runs, others, line) in [
        (&[][..], &[][..], "No longer listening."),
        (
            &[],
            &others,
            "No longer listening. Still running here: a check of production.",
        ),
        (
            &runs,
            &others,
            "No longer listening. Still running here: r-1 of #12, r-2, a check of production.",
        ),
    ] {
        assert_eq!(farewell(runs, others), line);
    }
}
