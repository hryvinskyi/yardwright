//! What a machine says of its candidates when each list is as long as it may be and each text takes the most
//! bytes.

use serde_json::{Value, json};

use yw_domain::proposal::{ProposalWords, ProposedName};
use yw_domain::run::candidates::{CandidatesHere, OutputTail, ReportedCandidate, ShortLine};
use yw_domain::run::foreign_line::ForeignLine;

/// A character of the most bytes.
const WIDE: &str = "\u{1f980}";

fn line() -> String {
    WIDE.repeat(ForeignLine::MAX_CHARS)
}

/// A short line is counted in bytes, and JSON writes a quotation mark as two.
fn short() -> String {
    "\"".repeat(ShortLine::MAX_BYTES)
}

fn first(one: &Value, most: usize) -> Value {
    json!({"first": vec![one.clone(); most], "more": u32::MAX})
}

fn id() -> String {
    "c".repeat(64)
}

/// Every change of a candidate, by its place.
fn all_places() -> Vec<usize> {
    (0..ReportedCandidate::MAX_CHANGES).collect()
}

pub fn here() -> Value {
    let variables = first(&json!("V".repeat(100)), 30);
    let words = WIDE.repeat(ProposalWords::MAX_CHARS);
    let name = WIDE.repeat(ProposedName::MAX_CHARS);
    let scenario = json!({
        "name": name, "base": {"ref": line()}, "recipient": line(), "lists_changes": false,
        "checks": first(&json!(short()), 20), "trials": u32::MAX, "minutes": u32::MAX,
        "publication": "terminal",
        "lacks": {"changes": variables, "checks": variables, "publication": variables},
    });
    let kept = json!({
        "kind": "read", "candidate": id(), "name": line(), "recipient": line(),
        "began_at": "2026-03-02T09:00:00.123456789Z", "standing": "base_fails",
        "trials": u32::MAX, "most_trials": u32::MAX, "may_be_proposed": false,
    });
    let process = json!({
        "key": "k".repeat(64), "kind": "propose", "candidate": id(), "proposal": u64::MAX,
        "began_at": "2026-03-02T09:00:00.123456789Z",
        "state": {"kind": "unsure", "said": {"code": "c".repeat(64), "words": words}},
    });
    json!({
        "place": "0".repeat(24), "scenarios": {"told": first(&scenario, 50)},
        "kept": vec![kept; CandidatesHere::MAX_KEPT], "has_more": false,
        "processes": vec![process; CandidatesHere::MAX_PROCESSES], "is_busy_in_terminal": false,
    })
}

pub fn report() -> Value {
    let commit = "a".repeat(64);
    let last = ReportedCandidate::MAX_CHANGES - 1;
    let step = json!({"kind": "step", "step": short(), "has_started": false});
    let change = json!({
        "name": short(), "revision": commit, "title": short(),
        "item": format!("{}:{}", "s".repeat(16), WIDE.repeat(200)), "adds": u32::MAX,
    });
    let trial = json!({
        "number": u32::MAX, "purpose": "whole_again", "changes": all_places(),
        "in_used_tree": false, "seconds": u32::MAX,
        "outcome": {"kind": "conflict", "change": last, "files": first(&json!(short()), 5)},
    });
    let printed = json!({
        "trial": u32::MAX, "step": short(), "how": short(),
        "tail": "\"".repeat(OutputTail::MAX_BYTES), "is_cut": false, "file": line(),
    });
    let need = json!({"change": last, "needs": last, "known_from": short()});
    let left_out = json!({
        "name": short(), "commits": u32::MAX, "still_in": u32::MAX,
        "brought_by": first(&json!(last), 20),
    });
    let unproven = json!({"without": all_places(), "trial": u32::MAX});
    json!({
        "candidate": id(), "name": line(), "recipient": line(),
        "base": {"name": line(), "commit": commit}, "commit": commit,
        "changes": vec![change; ReportedCandidate::MAX_CHANGES],
        "needs": first(&need, 100), "blockers": "no_items",
        "in_base": first(&json!(short()), 50), "left_out": first(&left_out, 50),
        "prepared_by": first(&json!(short()), 20), "checked_by": first(&json!(short()), 20),
        "most_trials": u32::MAX, "minutes": u32::MAX,
        "machine": {"name": line(), "system": line(), "git": line()},
        "began_at": "2026-03-02T09:00:00.123456789Z", "tried_at": "2026-03-02T09:00:00.123456789Z",
        "trials": vec![trial; ReportedCandidate::MAX_TRIALS], "earlier_trials": u32::MAX,
        "verdict": {
            "kind": "broken", "failure": step, "also_failed": first(&json!(short()), 20),
            "changes": all_places(), "needed": all_places(), "comes_back": false,
            "unproven": first(&unproven, 20), "without": first(&json!(all_places()), 20),
            "stopped": "no_answers",
        },
        "printed": vec![printed; ReportedCandidate::MAX_PRINTED],
        "reproduce": vec![line(); ReportedCandidate::MAX_LINES],
        "may_go_on": false, "has_items": false,
    })
}
