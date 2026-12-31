//! The variables of the terminal that a program which is plugged in gets.

use std::ffi::OsString;

use yw_domain::run::tools::VariableName;
use yw_extension_host::Installed;

/// Why a program does not get them, with the first variable that is in the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VariableRefused {
    /// It asks for one that the person does not give it.
    Withheld(String),
    /// The person gives it one that it does not ask for.
    Unasked(String),
    /// The terminal has nothing to give.
    Missing(String),
}

/// The names of the variables that `program` asks for, in one order, when the person gives it those and no
/// other, and the `terminal` has them.
pub(crate) fn variables_of(
    program: &Installed,
    given: &[VariableName],
    terminal: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Vec<String>, VariableRefused> {
    let asked = program.manifest().variables();
    let mut names = given.iter().map(VariableName::as_str);
    if let Some(beside) = names.find(|name| !asked.contains(*name)) {
        return Err(VariableRefused::Unasked(beside.to_owned()));
    }
    let passed_on = asked.iter().map(|name| {
        if !given.iter().any(|given| given.as_str() == name) {
            return Err(VariableRefused::Withheld(name.clone()));
        }
        if terminal(name).is_none_or(|value| value.is_empty()) {
            return Err(VariableRefused::Missing(name.clone()));
        }
        Ok(name.clone())
    });
    passed_on.collect()
}
