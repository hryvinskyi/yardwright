use super::*;
use crate::statement::{CheckLevel, ProofRules};

fn digest(number: u8) -> ContentDigest {
    ContentDigest::from_bytes([number; 32])
}

fn proof(level: CheckLevel, code: u8, files: Option<u8>, rules: &str) -> CodeProof {
    CodeProof {
        level,
        digest: digest(code),
        files: files.map(digest),
        rules: ProofRules::parse(rules).unwrap(),
    }
}

#[test]
fn code_is_the_same_by_its_files_or_else_by_a_digest_of_the_same_rules() {
    use AddressVerdict::{Broken, Changed, Held, Uncertain};
    use CheckLevel::{Behaviour, Definition, Signature};
    let of = |level, code, files, rules| CodeNow::There(proof(level, code, files, rules));
    let checked = proof(Definition, 1, Some(7), "rules 1");
    for (now, expected) in [
        (of(Definition, 1, Some(7), "rules 1"), Held),
        (of(Definition, 1, Some(8), "rules 1"), Held),
        (
            of(Definition, 2, Some(8), "rules 1"),
            Changed(ChangeReason::OtherCode),
        ),
        // Other rules give another digest of the same file.
        (of(Definition, 2, Some(7), "rules 2"), Held),
        (
            of(Definition, 1, Some(8), "rules 2"),
            Uncertain(DoubtReason::RulesChanged),
        ),
        (
            of(Signature, 1, Some(7), "rules 1"),
            Uncertain(DoubtReason::NoSuchLevel),
        ),
        (CodeNow::FileOnly(digest(7)), Held),
        (
            CodeNow::FileOnly(digest(8)),
            Uncertain(DoubtReason::SeenOnAMachineOnly),
        ),
        (CodeNow::NoCall, Changed(ChangeReason::NoCall)),
        (
            CodeNow::Gone(GoneReason::NoFile),
            Broken(GoneReason::NoFile),
        ),
        (
            CodeNow::Unknown(DoubtReason::Unread),
            Uncertain(DoubtReason::Unread),
        ),
    ] {
        assert_eq!(checked.against(&now), expected, "{now:?}");
    }
    // No file says by itself that a call leads where it led.
    let called = proof(Behaviour, 1, None, "rules 1");
    let now = of(Behaviour, 1, None, "rules 2");
    assert_eq!(called.against(&now), Uncertain(DoubtReason::RulesChanged));
}
