//! Why something was not done, in the language of the answer. The English sentence is the one the error
//! says itself, and another language has its own by the error: whoever adds a refusal decides there how it
//! reads, or that no page meets it.

use std::fmt::Display;

use yw_app::AppError;
use yw_domain::item::FileSize;

use crate::ui::language::{Language, ukrainian};

/// Why a request was refused.
pub fn refusal_words(error: &AppError) -> String {
    match Language::now() {
        Language::English => None,
        Language::Ukrainian => ukrainian::refusal(error),
    }
    .unwrap_or_else(|| error.to_string())
}

/// The rule that a value breaks, for a page that says it beside the field.
pub fn rule_words(rule: &str) -> String {
    match Language::now() {
        Language::English => None,
        Language::Ukrainian => ukrainian::rule(rule),
    }
    .unwrap_or_else(|| rule.to_owned())
}

/// That the value of a field breaks a rule. A person knows the field by its label on the page and not by its
/// name in the request, so a rule that is told in their language stands alone.
pub fn unfit_words(field: &str, rule: &dyn Display) -> String {
    let rule = rule.to_string();
    match Language::now() {
        Language::English => format!("the field '{field}' is not valid: {rule}"),
        Language::Ukrainian => ukrainian::rule(&rule)
            .unwrap_or_else(|| format!("поле «{field}» має непридатне значення: {rule}")),
    }
}

/// That a file is longer than the `most` bytes it may be.
pub fn too_large_words(most: u64) -> String {
    match Language::now() {
        Language::English => format!("a file holds at most {}", FileSize(most)),
        Language::Ukrainian => ukrainian::too_large(most),
    }
}

#[cfg(test)]
mod tests {
    use yw_domain::item::Title;
    use yw_domain::run::start_point::NewBranchName;

    use crate::ui::language::told_in;

    use super::*;

    #[test]
    fn a_rule_is_told_with_what_was_typed_in_its_place() {
        let of_branch = |text: &str| NewBranchName::parse(text).unwrap_err().to_string();
        let cases = [
            (
                Title::parse("").unwrap_err().to_string(),
                "назва — від 1 до 200 символів, без керівних",
            ),
            (
                of_branch("it's 'main'"),
                "«it's 'main'» — не назва гілки, яку прийме git",
            ),
            (
                of_branch("refs/heads/main"),
                "«refs/heads/main» — не назва для нової гілки: HEAD, повну назву коміту й те, що починається з refs/ чи +, git читає інакше",
            ),
            (
                "it has the shape of an order".to_owned(),
                "поле «order» має непридатне значення: it has the shape of an order",
            ),
        ];
        for (rule, ukrainian) in cases {
            let words = || unfit_words("order", &rule);
            assert_eq!(words(), format!("the field 'order' is not valid: {rule}"));
            assert_eq!(told_in(Language::Ukrainian, words), ukrainian);
        }
    }

    #[test]
    fn a_refusal_that_no_page_meets_keeps_the_words_of_its_error() {
        let error = AppError::NothingToConfirm;
        let words = || refusal_words(&error);
        assert_eq!(told_in(Language::Ukrainian, words), error.to_string());
    }
}
