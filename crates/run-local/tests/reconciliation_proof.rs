#![cfg(unix)]

use std::path::Path;

use serde_json::{Value, json};
use yw_run_local::{
    LabelFacts, LabelVerifier, VerificationError, trusted_verifier, verify_label_proof,
};

fn facts() -> Value {
    json!({
        "item": 51, "repo": "acme/widgets", "number": 7, "pr": "acme/widgets#10",
        "checked_sha": "a".repeat(40), "run": "run-a", "event": "delivered"
    })
}

fn proof(facts: Value, authority: &str) -> Value {
    json!({"facts": facts, "proof": authority, "event_ref": "event-7"})
}

#[test]
fn verified_proof_binds_every_fact_to_the_run_and_item() {
    let expected: LabelFacts = serde_json::from_value(facts()).unwrap();
    assert_eq!(
        verify_label_proof(
            &expected,
            proof(facts(), "release_inclusion").to_string().as_bytes()
        )
        .unwrap()
        .as_str(),
        "event-7"
    );
    for (field, wrong) in [
        ("item", json!(53)),
        ("repo", json!("acme/api")),
        ("number", json!(8)),
        ("pr", json!("acme/widgets#11")),
        ("checked_sha", json!("b".repeat(40))),
        ("run", json!("run-b")),
        ("event", json!("closed")),
    ] {
        let mut changed = facts();
        changed[field] = wrong;
        assert!(
            matches!(
                verify_label_proof(
                    &expected,
                    proof(changed, "release_inclusion").to_string().as_bytes()
                ),
                Err(VerificationError::Unmatched)
            ),
            "{field}"
        );
    }
}

#[test]
fn closure_requires_factory_attribution_and_releases_require_inclusion() {
    let mut closing = facts();
    closing["event"] = json!("closed");
    let delivery: LabelFacts = serde_json::from_value(facts()).unwrap();
    let closure: LabelFacts = serde_json::from_value(closing.clone()).unwrap();
    assert!(matches!(
        verify_label_proof(
            &delivery,
            proof(facts(), "factory_closure").to_string().as_bytes()
        ),
        Err(VerificationError::WrongProof)
    ));
    assert!(matches!(
        verify_label_proof(
            &closure,
            proof(closing.clone(), "release_inclusion")
                .to_string()
                .as_bytes()
        ),
        Err(VerificationError::WrongProof)
    ));
    assert!(matches!(
        verify_label_proof(
            &closure,
            proof(closing.clone(), "qa_closure").to_string().as_bytes()
        ),
        Err(VerificationError::Malformed)
    ));
    assert!(
        verify_label_proof(
            &closure,
            proof(closing, "factory_closure").to_string().as_bytes()
        )
        .is_ok()
    );
}

#[test]
fn proof_must_name_an_event_and_fit_in_the_bounded_reply() {
    let expected: LabelFacts = serde_json::from_value(facts()).unwrap();
    let mut anonymous = proof(facts(), "release_inclusion");
    anonymous.as_object_mut().unwrap().remove("event_ref");
    assert!(matches!(
        verify_label_proof(&expected, anonymous.to_string().as_bytes()),
        Err(VerificationError::Malformed)
    ));
    let mut reply = proof(facts(), "release_inclusion").to_string().into_bytes();
    reply.resize(8192, b' ');
    assert!(verify_label_proof(&expected, &reply).is_ok());
    reply.push(b' ');
    assert!(matches!(
        verify_label_proof(&expected, &reply),
        Err(VerificationError::TooLong)
    ));
}

#[test]
fn a_fast_verifier_can_exit_with_more_than_one_buffer_of_unread_output() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("verify");
    // Leading JSON whitespace forces a second read even when the reply arrives in one write.
    let response = proof(facts(), "release_inclusion");
    fs::write(
        &script,
        format!("#!/bin/sh\nprintf '%1500s%s' '' '{response}'\n"),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();

    let expected = serde_json::from_value(facts()).unwrap();
    let event =
        yw_run_local::run_label_verifier(&script, &expected, Duration::from_secs(3)).unwrap();
    assert_eq!(event.as_str(), "event-7");
}

#[test]
fn a_verifier_is_trusted_as_the_file_of_the_settings_outside_the_work() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    // The digest of an empty file.
    let sha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir(&work).unwrap();
    let trusted = |program: &Path| {
        fs::write(program, "").unwrap();
        fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
        let settings = json!({ "program": program, "sha256": sha256, "timeout": "10s" });
        let verifier: LabelVerifier = serde_json::from_value(settings).unwrap();
        let work = work.clone();
        move || trusted_verifier(&verifier, [&work])
    };

    let outside = dir.path().join("verify");
    let look = trusted(&outside);
    assert_eq!(look().unwrap(), outside.canonicalize().unwrap());
    fs::write(&outside, "exit 0").unwrap();
    assert!(matches!(look(), Err(VerificationError::OtherProgram)));

    let inside = dir.path().join("work/verify");
    assert!(matches!(
        trusted(&inside)(),
        Err(VerificationError::Program(_))
    ));
}
