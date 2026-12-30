//! Why yw decided something, as a clause of a sentence, in the language of the answer.

use yw_domain::grant::GrantDecision;
use yw_domain::radar::OrderRule;

use crate::ui::language::Language;

/// Why the claim that lands first does.
pub fn lands_first_because(rule: OrderRule) -> &'static str {
    match Language::now() {
        Language::English => rule.why(),
        Language::Ukrainian => match rule {
            OrderRule::InReview => "вона на рев’ю",
            OrderRule::Priority => "її робота має вищий пріоритет",
            OrderRule::Older => "її взято раніше",
        },
    }
}

/// Why yw granted an area; none for the holder's own grant.
pub fn granted_because(decision: GrantDecision) -> Option<&'static str> {
    match Language::now() {
        Language::English => decision.why(),
        Language::Ukrainian => match decision {
            GrantDecision::Holder => None,
            GrantDecision::Untouched => {
                Some("гілка взятої задачі, яка тримає ділянку, нічого в ній не змінює")
            }
            GrantDecision::InReview => Some("взята задача, яка тримає ділянку, на рев’ю"),
            GrantDecision::Idle => Some(
                "протягом затримки, яку задає проєкт, у ділянці не з’явилося роботи взятої задачі, що її тримає",
            ),
            GrantDecision::Waited => Some("минув час очікування, який задає проєкт (grant_after)"),
        },
    }
}
