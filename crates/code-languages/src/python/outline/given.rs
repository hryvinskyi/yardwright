//! Which names a run of statements gives a value on every way through it.

use std::collections::HashSet;

use tree_sitter::Node;

use super::super::written::{only, parts};

/// How many statements that lie inside each other are taken apart. What is given deeper is not
/// counted.
const DEEPEST_BRANCH: usize = 16;

/// What the text says of the nodes of the statements.
pub(super) struct Asked<'n, 't> {
    /// The name that a target of an assignment gives a value, if it is one that is asked about.
    pub(super) name_of: &'n dyn Fn(Node<'t>) -> Option<&'t str>,
    /// The text of a node.
    pub(super) text_of: &'n dyn Fn(Node<'t>) -> &'t str,
}

/// The names that are given a value whichever way a block of statements is gone through: to its
/// end, or to a `return` inside it.
pub(super) fn given_on_every_way<'t>(
    block: Option<Node<'t>>,
    asked: &Asked<'_, 't>,
) -> HashSet<&'t str> {
    of_block(block, asked, 0)
}

fn of_block<'t>(block: Option<Node<'t>>, asked: &Asked<'_, 't>, depth: usize) -> HashSet<&'t str> {
    let mut given = HashSet::new();
    if depth >= DEEPEST_BRANCH {
        return given;
    }
    for statement in block.map(parts).unwrap_or_default() {
        given.extend(of_statement(statement, asked, depth + 1));
        // What comes behind is not reached on the way that returns.
        if may_return(statement) {
            break;
        }
    }
    given
}

fn of_statement<'t>(statement: Node<'t>, asked: &Asked<'_, 't>, depth: usize) -> HashSet<&'t str> {
    let run = |holder: Node<'t>| of_block(block_of(holder), asked, depth);
    match statement.kind() {
        "expression_statement" => assigned(statement, asked),
        "with_statement" if !puts_errors_down(statement, asked) => run(statement),
        "if_statement" => {
            let others = parts(statement).into_iter();
            let others: Vec<Node<'t>> = others
                .filter(|part| matches!(part.kind(), "elif_clause" | "else_clause"))
                .collect();
            // Without an `else` there is a way that takes none of the branches.
            if others
                .last()
                .is_none_or(|last| last.kind() != "else_clause")
            {
                return HashSet::new();
            }
            in_each(run(statement), others.into_iter().map(run))
        }
        "try_statement" => {
            let clauses = parts(statement);
            let of_kind = |kind| {
                clauses
                    .iter()
                    .copied()
                    .filter(move |one| one.kind() == kind)
            };
            let mut unbroken = run(statement);
            unbroken.extend(of_kind("else_clause").flat_map(run));
            let mut given = in_each(unbroken, of_kind("except_clause").map(run));
            given.extend(of_kind("finally_clause").flat_map(run));
            given
        }
        _ => HashSet::new(),
    }
}

/// Whether a `with` statement may go on behind an error of its body, which `suppress` is for.
fn puts_errors_down<'t>(statement: Node<'t>, asked: &Asked<'_, 't>) -> bool {
    let clauses = parts(statement).into_iter();
    let clauses = clauses.filter(|part| part.kind() == "with_clause");
    let mut values = clauses
        .flat_map(parts)
        .filter_map(|item| item.child_by_field_name("value"));
    values.any(|value| {
        // `suppress(Error) as name` holds the call one level down.
        let call = Some(value)
            .filter(|value| value.kind() != "as_pattern")
            .or_else(|| only(value));
        let function = call.and_then(|call| call.child_by_field_name("function"));
        function.is_some_and(|one| (asked.text_of)(one).rsplit('.').next() == Some("suppress"))
    })
}

/// What every one of several ways gives.
fn in_each<'t>(
    mut first: HashSet<&'t str>,
    others: impl Iterator<Item = HashSet<&'t str>>,
) -> HashSet<&'t str> {
    for other in others {
        first.retain(|name| other.contains(name));
    }
    first
}

fn block_of(holder: Node<'_>) -> Option<Node<'_>> {
    parts(holder)
        .into_iter()
        .find(|part| part.kind() == "block")
}

/// What an assignment gives, or a chain of them.
fn assigned<'t>(statement: Node<'t>, asked: &Asked<'_, 't>) -> HashSet<&'t str> {
    let mut given = HashSet::new();
    let mut next = only(statement);
    while let Some(assignment) = next.filter(|one| one.kind() == "assignment") {
        next = assignment.child_by_field_name("right");
        // An annotation alone gives no value.
        let left = assignment.child_by_field_name("left");
        let mut targets: Vec<Node<'t>> = left.filter(|_| next.is_some()).into_iter().collect();
        while let Some(target) = targets.pop() {
            match target.kind() {
                "pattern_list" | "tuple_pattern" | "list_pattern" | "tuple" | "list"
                | "list_splat_pattern" => targets.extend(parts(target)),
                _ => given.extend((asked.name_of)(target)),
            }
        }
    }
    given
}

/// Whether a `return` of the present function stands in a statement.
fn may_return(statement: Node<'_>) -> bool {
    let mut waiting = vec![statement];
    while let Some(node) = waiting.pop() {
        match node.kind() {
            "return_statement" => return true,
            "function_definition" | "class_definition" | "lambda" => {}
            _ => waiting.extend(parts(node)),
        }
    }
    false
}
