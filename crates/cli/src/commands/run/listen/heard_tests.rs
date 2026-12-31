use ring::rand::SystemRandom;

use yw_client::sealing::{Code, Seal};
use yw_domain::session::CheckoutToken;

use super::*;

/// As many asks, each with a number of its own.
fn numbers(count: usize) -> Vec<AskNumber> {
    let random = SystemRandom::new();
    let checkout = CheckoutToken::parse(&"a".repeat(32)).unwrap();
    let page = Seal::new(&Code::draw(&random).unwrap(), &checkout).unwrap();
    let asks = 0..count;
    asks.map(|_| page.seal_ask(b"", &random).unwrap().0)
        .collect()
}

#[test]
fn an_ask_is_new_once_and_the_answers_to_the_last_sixteen_are_known() {
    let asks = numbers(17);
    let mut heard = Heard::default();
    for (at, ask) in asks.iter().enumerate() {
        assert_eq!(heard.before(ask), Before::Never);
        heard.keep(*ask, vec![at.try_into().unwrap()]);
        let first = heard.before(&asks[0]);
        let kept = if at < 16 {
            Before::Answered(&[0])
        } else {
            Before::Forgotten
        };
        assert_eq!(first, kept, "after {at} more");
    }
    assert_eq!(heard.before(&asks[1]), Before::Answered(&[1]));
    assert_eq!(heard.before(&asks[16]), Before::Answered(&[16]));
}

#[test]
fn what_does_not_open_is_told_once_a_minute_at_most() {
    let from = Instant::now();
    let at = |seconds| from + Duration::from_secs(seconds);
    let mut heard = Heard::default();
    let told = [0, 59, 60, 119, 120].map(|seconds| heard.is_to_tell(at(seconds)));
    assert_eq!(told, [true, false, true, false, true]);
}
