use serde_json::{Value, json};

use super::*;

#[test]
fn the_server_is_told_each_fact_as_what_it_is() {
    let text = |text: &str| text.to_owned();
    let live = |names_commit| {
        Fact::Ended(End::Live {
            version: text("1.4.2"),
            names_commit,
        })
    };
    let other = "b".repeat(40);
    let failed = |fault| Fact::Ended(End::Failed(fault));
    let facts: [(Fact, Value); 8] = [
        (Fact::Absent, json!({"kind": "absent"})),
        (
            Fact::Begun {
                reason: text("one of\ntwo servers"),
            },
            json!({"kind": "begun", "why": "one of\ntwo servers"}),
        ),
        (
            Fact::Taken {
                reference: text("deploys/41"),
            },
            json!({"kind": "taken", "reference": "deploys/41"}),
        ),
        (
            live(true),
            json!({"kind": "live", "version": "1.4.2", "names_commit": true}),
        ),
        (
            live(false),
            json!({"kind": "live", "version": "1.4.2", "names_commit": false}),
        ),
        (
            failed(Fault::Said {
                reason: text("out of memory"),
            }),
            json!({"kind": "failed", "why": "out of memory"}),
        ),
        (
            failed(Fault::OtherCommit {
                version: text("1.4.1"),
                commit: Revision::parse(other.as_str()).unwrap(),
            }),
            json!({"kind": "other_commit", "version": "1.4.1", "commit": other}),
        ),
        (
            Fact::Ended(End::Refused {
                reason: text("the branch is locked"),
            }),
            json!({"kind": "refused", "why": "the branch is locked"}),
        ),
    ];
    for (fact, recorded) in facts {
        let told = serde_json::to_value(told(&fact).unwrap()).unwrap();
        assert_eq!(told, recorded, "{fact:?}");
    }
}
