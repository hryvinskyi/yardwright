//! What a person reads of a finding that stops a run.

use super::*;
use crate::commands::run::diagnostics::Finding;
use crate::failure::Failure;

#[test]
fn an_example_among_the_reasons_keeps_its_lines_under_the_finding() {
    let why = Failure::config("none", "Name a check:\n\n[[run.checks]]\nname = \"tests\"");
    let mut out = String::new();
    write_why(&mut out, "  ", &Finding::stopped("none", &why));
    assert_eq!(
        out,
        "      Name a check:\n\n      [[run.checks]]\n      name = \"tests\"\n"
    );
}
