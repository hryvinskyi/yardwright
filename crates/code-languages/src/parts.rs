//! What an adapter is built of, whatever its language.
//!
//! - [`source`] is the text of a file with the place of each of its nodes.
//! - [`trees`] parses a text, or one part of it, as long as a budget allows.
//! - [`walk`] goes through a tree with a stack of its own, so that no text is nested too deep for it.
//! - [`digests`] tells what of a declaration its users depend on, apart from the rest of it.
//! - [`terms`] puts types together from types.
//! - [`scopes`] knows the type of each local variable at the place that was reached.
//! - [`checks`] is what a condition says of the variables in it.
//! - [`comments`] finds the tags of a comment and reads what stands behind them.
//! - [`paths`] collects the places that a name may lead to.
//! - [`gathering`] takes the facts in, up to as many as are kept of one file.
//! - [`limits`] holds how large the pieces of facts may be, and shortens what is larger.
//! - [`test_files`] tells by a path that a file is there for tests.

pub mod checks;
pub mod comments;
pub mod digests;
pub mod gathering;
pub mod limits;
pub mod paths;
pub mod scopes;
pub mod source;
pub mod terms;
pub mod test_files;
pub mod trees;
pub mod walk;
