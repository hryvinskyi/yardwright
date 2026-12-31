//! The seal against the sample that the page's half is held to as well, and what it refuses.

use ring::rand::SystemRandom;
use serde::Deserialize;

use super::*;

/// What both halves of the seal write and read alike. Bytes are written as hexadecimal.
#[derive(Deserialize)]
struct Sample {
    code: String,
    checkout: String,
    number: String,
    ask: Sealed,
    answer: Sealed,
    /// Sealed as an ask is, over fewer bytes than an ask's number has.
    ask_without_a_number: String,
}

#[derive(Deserialize)]
struct Sealed {
    nonce: String,
    body: String,
    sealed: String,
}

fn sample() -> Sample {
    serde_json::from_str(include_str!("../tests/data/sealing.json")).unwrap()
}

impl Sample {
    fn seal(&self) -> Seal {
        seal(&self.code, &self.checkout)
    }

    fn number(&self) -> AskNumber {
        AskNumber(array(&self.number))
    }
}

fn seal(code: &str, checkout: &str) -> Seal {
    let checkout = CheckoutToken::parse(checkout).unwrap();
    Seal::new(&Code::parse(code).unwrap(), &checkout).unwrap()
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

fn array<const N: usize>(hex: &str) -> [u8; N] {
    bytes(hex).try_into().unwrap()
}

const ANOTHER_CODE: &str = "7KQ2-M9XD-RT4H-B3WQ";
const ANOTHER_CHECKOUT: &str = "3f9a0c5de17b4826a0d4c1b7e95f2807";

#[test]
fn what_is_sealed_with_the_numbers_of_the_sample_is_the_text_of_the_sample() {
    let sample = sample();
    let (seal, number) = (sample.seal(), sample.number());
    let Sample { ask, answer, .. } = &sample;
    assert_eq!(
        seal.ask_with(&number, array(&ask.nonce), &bytes(&ask.body)),
        Ok(ask.sealed.clone())
    );
    assert_eq!(
        seal.answer_with(&number, array(&answer.nonce), &bytes(&answer.body)),
        Ok(answer.sealed.clone())
    );
}

#[test]
fn the_text_of_the_sample_opens_to_its_number_and_its_body() {
    let sample = sample();
    let (seal, number) = (sample.seal(), sample.number());
    let (heard, body) = seal.open_ask(&sample.ask.sealed).unwrap();
    assert_eq!(heard, number);
    assert_eq!(heard.to_string(), sample.number);
    assert_eq!(body, bytes(&sample.ask.body));
    assert_eq!(
        seal.open_answer(&number, &sample.answer.sealed),
        Ok(bytes(&sample.answer.body))
    );
}

#[test]
fn a_drawn_code_read_aloud_opens_both_ways_and_no_two_texts_are_alike() {
    let random = SystemRandom::new();
    let checkout = sample().checkout;
    let shown = Code::draw(&random).unwrap().grouped();
    let (page, machine) = (seal(&shown, &checkout), seal(&shown, &checkout));
    // A body of no bytes makes the shortest text there is.
    for body in [b"run the checks".as_slice(), b""] {
        let (number, ask) = page.seal_ask(body, &random).unwrap();
        assert_eq!(machine.open_ask(&ask), Ok((number, body.to_vec())));
        let answer = machine.seal_answer(&number, body, &random).unwrap();
        assert_eq!(page.open_answer(&number, &answer), Ok(body.to_vec()));

        let (another_number, _) = page.seal_ask(body, &random).unwrap();
        assert_ne!(another_number, number);
        let again = machine.seal_answer(&number, body, &random).unwrap();
        assert_ne!(again, answer, "a nonce of its own");
    }
    let another = Code::draw(&random).unwrap().grouped();
    assert_ne!(*another, *shown);
}

#[test]
fn another_code_checkout_direction_or_number_opens_nothing() {
    let sample = sample();
    let (right, number) = (sample.seal(), sample.number());
    let (ask, answer) = (&sample.ask.sealed, &sample.answer.sealed);
    assert!(right.open_ask(ask).is_ok());
    assert!(right.open_answer(&number, answer).is_ok());

    for (wrong, what) in [
        (seal(ANOTHER_CODE, &sample.checkout), "another code"),
        (seal(&sample.code, ANOTHER_CHECKOUT), "another checkout"),
    ] {
        assert_eq!(wrong.open_ask(ask), Err(NotOpened), "{what}");
        assert_eq!(wrong.open_answer(&number, answer), Err(NotOpened), "{what}");
    }
    assert_eq!(right.open_ask(answer), Err(NotOpened), "an answer");
    assert_eq!(right.open_answer(&number, ask), Err(NotOpened), "an ask");
    let another_number = AskNumber([7; 16]);
    assert_eq!(right.open_answer(&another_number, answer), Err(NotOpened));
}

#[test]
fn a_text_that_is_not_as_it_was_sealed_does_not_open() {
    let sample = sample();
    let seal = sample.seal();
    let text = &sample.ask.sealed;
    assert!(seal.open_ask(text).is_ok());

    let shorter_than_nonce_and_tag = "A".repeat(36);
    let cases = [
        (text.replacen("Vx6", "Vx7", 1), "one sign changed"),
        (String::new(), "shorter than a nonce"),
        (shorter_than_nonce_and_tag, "shorter than a nonce and a tag"),
        (text.replacen('-', "+", 1), "a sign of another alphabet"),
        (format!("{text}="), "padding"),
        (text.replacen("Zpk", "Zpl", 1), "bits after the last byte"),
        (sample.ask_without_a_number, "no whole number inside"),
    ];
    for (changed, what) in &cases {
        assert_ne!(changed, text, "{what}");
        assert_eq!(seal.open_ask(changed), Err(NotOpened), "{what}");
    }
}

#[test]
fn a_code_is_ten_bytes_written_five_bits_a_sign() {
    let ascending = array("00443214c74254b635cf");
    let descending = array("84653a56d7c675be77df");
    for (bytes, written) in [
        ([0; 10], "2222-2222-2222-2222"),
        ([0xff; 10], "ZZZZ-ZZZZ-ZZZZ-ZZZZ"),
        (ascending, "2345-6789-ABCD-EFGH"),
        (descending, "JKLM-NPQR-STUV-WXYZ"),
    ] {
        assert_eq!(*Code::of(&bytes).grouped(), written);
    }
}

#[test]
fn a_typed_code_is_read_whatever_its_spacing_and_case() {
    for typed in ["7KQ2-M9XD-RT4H-B3WP", " 7kq2m9xd rt4h--b3wp "] {
        let read = Code::parse(typed).unwrap();
        assert_eq!(*read.grouped(), "7KQ2-M9XD-RT4H-B3WP", "{typed:?}");
    }
    for typed in [
        "7KQ2-M9XD-RT4H-B3W",
        "7KQ2-M9XD-RT4H-B3WPP",
        "0KQ2-M9XD-RT4H-B3WP",
        "1KQ2-M9XD-RT4H-B3WP",
        "IKQ2-M9XD-RT4H-B3WP",
        "OKQ2-M9XD-RT4H-B3WP",
        // A letter that becomes an S of the alphabet when it is made a capital.
        "ſKQ2-M9XD-RT4H-B3WP",
    ] {
        assert_eq!(Code::parse(typed).err(), Some(NotACode), "{typed:?}");
    }
}

#[test]
fn a_code_shows_none_of_its_signs_when_it_is_debugged() {
    let code = Code::parse("7KQ2-M9XD-RT4H-B3WP").unwrap();
    assert_eq!(format!("{code:?}"), "Code(..)");
}
