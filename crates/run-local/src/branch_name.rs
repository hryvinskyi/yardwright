//! What the branch of a run is called.

use yw_domain::handle::Handle;
use yw_domain::radar::{BranchName, BranchNameError};
use yw_domain::run::setup::BranchPrefix;

/// How much of an item's title its branch keeps.
const TITLE_CHARS: usize = 40;

/// The branch of `member`'s work on the item `item`, with as much of its title as reads well: its
/// words in the letters and digits of ASCII, an apostrophe dropped rather than splitting a word, and
/// nothing of a title that has none. It begins with `prefix` where there is one, else with their
/// handle.
///
/// # Errors
/// [`BranchNameError`] when that is no branch name.
pub fn branch_for(
    member: &Handle,
    prefix: Option<&BranchPrefix>,
    item: &str,
    title: &str,
) -> Result<BranchName, BranchNameError> {
    let mut slug = String::new();
    let title = title.replace(['\'', '\u{2019}'], "");
    for word in title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        if slug.len() + 1 + word.len() > TITLE_CHARS {
            break;
        }
        slug.push('-');
        slug.push_str(&word.to_ascii_lowercase());
    }
    let begins = prefix.map_or_else(|| member.as_str(), BranchPrefix::as_str);
    BranchName::parse(&format!("{begins}/{item}{slug}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(title: &str) -> String {
        let member = Handle::parse("alice").unwrap();
        branch_for(&member, None, "42", title).unwrap().to_string()
    }

    #[test]
    fn a_branch_is_named_by_member_item_and_as_much_title_as_reads_well() {
        assert_eq!(branch("Refund: charge 0 €!"), "alice/42-refund-charge-0");
        assert_eq!(branch("Повернення"), "alice/42");
        assert_eq!(
            branch("Round every refund to the currency's own smallest coin"),
            "alice/42-round-every-refund-to-the-currencys-own"
        );
    }

    #[test]
    fn a_prefix_takes_the_place_of_the_members_handle() {
        let member = Handle::parse("alice").unwrap();
        let prefix = BranchPrefix::parse("team/agents").unwrap();
        let named = branch_for(&member, Some(&prefix), "42", "work").unwrap();
        assert_eq!(named.as_str(), "team/agents/42-work");
    }
}
