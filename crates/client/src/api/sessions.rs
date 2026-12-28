//! The sessions of the caller and their heartbeat.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::ids::{ItemId, SessionId};
use yw_domain::message::SessionLabel;
use yw_domain::report::ReportDay;
use yw_domain::session::{AgentLabel, HostName};

/// A session of the caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Its id.
    pub session_id: SessionId,
    /// Its machine.
    pub host: HostName,
    /// Its label.
    pub label: SessionLabel,
    /// The kind of agent it runs.
    pub agent: AgentLabel,
    /// Whether it can be woken while idle.
    pub push: bool,
    /// When it was last seen.
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen: OffsetDateTime,
}

/// `POST /v1/sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegisterSession {
    /// The machine.
    pub host: HostName,
    /// The label, unique per member; registering a label again keeps its id.
    pub label: SessionLabel,
    /// The kind of agent.
    pub agent: AgentLabel,
    /// Whether the session can be woken while idle.
    pub push: bool,
}

/// `POST /v1/heartbeat`'s answer: the claims the edits the heartbeat reported refreshed, the days
/// whose report it carried changed what the server kept, and the days it accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heartbeat {
    /// The items of the claims refreshed; empty when the server leaves it out.
    #[serde(default)]
    pub refreshed: Vec<ItemId>,
    /// The days.
    #[serde(default)]
    pub reported: Vec<ReportDay>,
    /// The days whose report the server read and keeps; the others are to be sent again.
    #[serde(default)]
    pub reports_accepted: Vec<ReportDay>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_heartbeat_answer_that_leaves_out_the_refreshed_claims_names_none() {
        let answer: Heartbeat =
            serde_json::from_value(json!({"reports_accepted": ["2026-03-02"]})).unwrap();
        assert!(answer.refreshed.is_empty());
        assert_eq!(answer.reports_accepted.len(), 1);
    }
}
