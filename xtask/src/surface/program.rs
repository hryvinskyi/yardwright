//! What the program `yw` offers to other programs: the tools of agents and its exit statuses.

use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{Arm, FnArg, Pat, Type};

use super::SurfaceError;
use super::keys::{keys_of, last_argument};
use super::said::snake;
use super::source::{Source, name_of, number};

/// A line for each tool among the methods of the type `of`, and for each key of what it takes.
///
/// # Errors
/// [`SurfaceError`] when a tool takes something in a way that is not read here.
pub fn tools(source: &Source, of: &str) -> Result<BTreeSet<String>, SurfaceError> {
    let mut lines = BTreeSet::new();
    for (place, method) in source.methods(of) {
        if !method.attrs.iter().any(|attr| attr.path().is_ident("tool")) {
            continue;
        }
        let tool = method.sig.ident.to_string();
        for input in &method.sig.inputs {
            if let FnArg::Typed(input) = input
                && let Some(taken) = parameters(&input.ty)
            {
                let missing = || SurfaceError::Missing(format!("type {taken}"));
                let taken = source.declared(&taken, Some(place))?.ok_or_else(missing)?;
                lines.extend(keys_of(source, &format!("{tool} "), taken)?);
            }
        }
        lines.insert(tool);
    }
    if lines.is_empty() {
        return Err(SurfaceError::Missing(format!("tool of {of}")));
    }
    Ok(lines)
}

/// The name of the type that a tool's `Parameters` are read into.
fn parameters(ty: &Type) -> Option<String> {
    (name_of(ty)? == "Parameters").then(|| name_of(last_argument(ty)?))?
}

/// A line for each exit status that the method `method` of the type `of` answers by the class of a
/// failure.
///
/// # Errors
/// [`SurfaceError::Missing`] when there is no such method or it answers no status.
pub fn statuses(source: &Source, of: &str, method: &str) -> Result<BTreeSet<String>, SurfaceError> {
    let missing = || SurfaceError::Missing(format!("exit status in {of}::{method}"));
    let mut statuses = Statuses(BTreeSet::new());
    statuses.visit_block(source.method(of, method)?.ok_or_else(missing)?);
    if statuses.0.is_empty() {
        return Err(missing());
    }
    Ok(statuses.0)
}

struct Statuses(BTreeSet<String>);

impl<'ast> Visit<'ast> for Statuses {
    fn visit_arm(&mut self, arm: &'ast Arm) {
        let class = if let Pat::Path(path) = &arm.pat {
            path.path.segments.last()
        } else if let Pat::TupleStruct(held) = &arm.pat {
            held.path.segments.last()
        } else {
            None
        };
        if let Some(class) = class {
            let class = snake(&class.ident.to_string());
            self.0.insert(match number(&arm.body) {
                Some(status) => format!("{status} {class}"),
                None => format!("any {class}"),
            });
        }
        visit::visit_arm(self, arm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_has_the_keys_of_what_it_takes_and_the_other_names_of_each() {
        let text = r#"
            impl Tools {
                #[tool(description = "")]
                async fn yw_read(&self, Parameters(input): Parameters<ReadInput>) -> Answer {}
                #[tool(description = "")] async fn yw_slots(&self) -> Answer {}
                fn helper(&self, input: Parameters<ReadInput>) {}
            }
            #[derive(Deserialize)] struct ReadInput {
                thread: u64, #[serde(alias = "all")] every: Option<bool>,
            }
        "#;
        let found = tools(&Source::of(text), "Tools").unwrap();
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            [
                "yw_read",
                "yw_read all (as every)",
                "yw_read every",
                "yw_read thread (required)",
                "yw_slots",
            ]
        );
    }

    #[test]
    fn an_exit_status_goes_with_the_class_of_the_failure() {
        let text = "
            impl Failure {
                fn exit_code(&self) -> ExitCode {
                    ExitCode::from(match self.kind {
                        Kind::Refused => 1,
                        Kind::NotSetUp => 2,
                        Kind::Passed(status) => status,
                    })
                }
            }
        ";
        let found = statuses(&Source::of(text), "Failure", "exit_code").unwrap();
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            ["1 refused", "2 not_set_up", "any passed"]
        );
    }
}
