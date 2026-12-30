//! How a person writes a place in the code.

use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;

/// The file and the place that `path:line:column` names; none for any other text. Lines and columns
/// count from one, and columns count bytes.
pub fn place_in(text: &str) -> Option<(RelativePath, Place)> {
    let mut parts = text.rsplitn(3, ':');
    let mut number = || {
        parts
            .next()?
            .parse()
            .ok()
            .filter(|number: &u32| *number > 0)
    };
    let (column, line) = (number()?, number()?);
    let path = RelativePath::parse(parts.next()?).ok()?;
    Some((path, Place { line, column }))
}
