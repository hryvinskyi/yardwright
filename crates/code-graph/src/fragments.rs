//! The beginnings of definitions, as the files of a view have them.

#[cfg(test)]
#[path = "fragments_tests.rs"]
mod tests;

use yw_code_model::answer::{Fragment, Node, TextOrigin};
use yw_code_model::digest::Digest;

pub(crate) use yw_code_model::answer::beginning;

use crate::local::{WorkingTree, part};
use crate::source::Files;

/// The most definitions of one answer whose texts are given.
const MOST: usize = 8;

/// The texts of the first definitions, each with what the working tree has instead when the view is
/// another one.
pub(crate) fn of<'a>(
    definitions: impl IntoIterator<Item = &'a Node>,
    files: &Files<'_>,
) -> Vec<Fragment> {
    let mut working = files.working_tree();
    let definitions = definitions.into_iter().take(MOST);
    definitions
        .map(|one| fragment(one, files, working.as_mut()))
        .collect()
}

/// The text of one definition. There is none when the file is no longer the one that was read.
fn fragment(of: &Node, files: &Files<'_>, working: Option<&mut WorkingTree<'_>>) -> Fragment {
    let address = &of.address;
    let file = files.text(&address.path).ok();
    let file = file.filter(|bytes| Digest::of(bytes) == address.digest);
    let file = file.and_then(|bytes| String::from_utf8(bytes).ok());
    let text = file.as_deref().and_then(|text| part(text, address.extent));
    Fragment {
        address: address.clone(),
        origin: match text {
            Some(_) => files.origin(&address.path),
            None => TextOrigin::None,
        },
        local: text.and_then(|text| working?.difference(of, text)),
        text: text.map(beginning),
    }
}
