use std::time::{Duration, SystemTime, UNIX_EPOCH};

use yw_run::PrState;

use super::pulls::Pull;
use super::transport::{Response, query_value};

fn response(headers: &str, body: &str) -> String {
    format!("HTTP/2.0 {headers}\r\n\r\n{body}")
}

#[test]
fn temporary_reads_respect_rate_and_server_delays() {
    let now = UNIX_EPOCH + Duration::from_secs(100);
    for (headers, message, seconds) in [
        ("502 Bad Gateway", "", Some(1)),
        ("503 Service Unavailable\r\nRetry-After: 6", "", Some(6)),
        ("429 Too Many Requests\r\nretry-after: 13", "", Some(13)),
        (
            "429 Too Many Requests\r\nRetry-After: Thu, 01 Jan 1970 00:01:47 GMT",
            "",
            Some(7),
        ),
        (
            "403 Forbidden\r\nX-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 111",
            "",
            Some(11),
        ),
        (
            "403 Forbidden\r\nX-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 111\r\nRetry-After: 2",
            "",
            Some(11),
        ),
        (
            "403 Forbidden",
            "You have exceeded a secondary rate limit",
            Some(60),
        ),
        (
            "403 Forbidden\r\nX-RateLimit-Reset: 111",
            "Permission denied",
            None,
        ),
        ("401 Unauthorized", "", None),
    ] {
        let body = serde_json::json!({"message": message});
        let wire = response(headers, &body.to_string());
        let reply = Response::parse(wire.as_bytes()).unwrap();
        assert_eq!(
            reply.retry_delay(1, now),
            seconds.map(Duration::from_secs),
            "{headers}",
        );
    }
}

#[test]
fn status_distinguishes_a_merge_timestamp_from_an_unmerged_closure() {
    for (state, merged_at, expected) in [
        ("open", None, Some(PrState::Open)),
        ("closed", None, Some(PrState::Closed)),
        (
            "closed",
            Some("2025-01-02T03:04:05Z"),
            Some(PrState::Merged),
        ),
        ("open", Some("2025-01-02T03:04:05Z"), None),
        ("closed", Some(""), None),
        ("draft", None, None),
    ] {
        let reply: Pull = serde_json::from_value(serde_json::json!({
            "number": 7,
            "state": state,
            "merged_at": merged_at,
            "base": {"ref": "main", "repo": {"full_name": "acme/widgets"}},
            "head": {"ref": "work", "repo": {"full_name": "acme/widgets"}}
        }))
        .unwrap();
        assert_eq!(reply.state(), expected, "{state} {merged_at:?}");
    }
}

#[test]
fn matching_requires_both_repositories_and_both_exact_refs() {
    for (base_repo, base, head_repo, head, matches) in [
        ("Acme/Widgets", "main", Some("acme/widgets"), "work", true),
        ("other/widgets", "main", Some("acme/widgets"), "work", false),
        (
            "acme/widgets",
            "release",
            Some("acme/widgets"),
            "work",
            false,
        ),
        (
            "acme/widgets",
            "main",
            Some("another/widgets"),
            "work",
            false,
        ),
        ("acme/widgets", "main", None, "work", false),
        ("acme/widgets", "main", Some("acme/widgets"), "Work", false),
    ] {
        let reply: Pull = serde_json::from_value(serde_json::json!({
            "number": 7,
            "state": "open",
            "merged_at": null,
            "base": {"ref": base, "repo": {"full_name": base_repo}},
            "head": {"ref": head, "repo": head_repo.map(|name| serde_json::json!({"full_name": name}))}
        })).unwrap();
        assert_eq!(reply.matches("acme/widgets", "main", "work"), matches);
    }
}

#[test]
fn head_and_base_filters_escape_a_query_value_bytewise() {
    assert_eq!(
        query_value("acme:feat/x&y+%#{}Ü="),
        "acme%3Afeat%2Fx%26y%2B%25%23%7B%7D%C3%9C%3D",
    );
}

#[test]
fn a_rate_reset_uses_the_supplied_clock_without_reducing_the_minimum_delay() {
    let wire = response(
        "429 Too Many Requests\r\nX-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 1",
        "",
    );
    let reply = Response::parse(wire.as_bytes()).unwrap();
    assert_eq!(
        reply.retry_delay(2, SystemTime::UNIX_EPOCH + Duration::from_secs(2)),
        Some(Duration::from_secs(2))
    );
}
