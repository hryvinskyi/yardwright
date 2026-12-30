//! The sessions of agents and people on their machines.

use time::OffsetDateTime;

use yw_domain::ids::{MemberId, SessionId};
use yw_domain::message::SessionLabel;
use yw_domain::session::{AgentLabel, HostName};

/// One running agent process, MCP server or browser of a member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRecord {
    /// Its id.
    pub id: SessionId,
    /// Its member.
    pub member: MemberId,
    /// The machine it runs on.
    pub host: HostName,
    /// Its label; unique per member.
    pub label: SessionLabel,
    /// The kind of agent it runs, as reported.
    pub agent: AgentLabel,
    /// Whether it can be woken while idle.
    pub push: bool,
    /// When it last registered or sent a heartbeat.
    pub last_seen: OffsetDateTime,
    /// When it was ended; `None` while it is open. An ended session stays registered, so that its
    /// label keeps its id, and does not count as at work.
    pub ended_at: Option<OffsetDateTime>,
}

impl SessionRecord {
    /// Whether the session is open: never ended, or registered or seen since it last was.
    pub fn is_open(&self) -> bool {
        self.ended_at.is_none()
    }

    /// The session registered again or sent a heartbeat at `at`: it is seen then, and open again
    /// if it was ended.
    pub fn seen(&mut self, at: OffsetDateTime) {
        self.last_seen = at;
        self.ended_at = None;
    }

    /// The session ended at `at`.
    pub fn end(&mut self, at: OffsetDateTime) {
        self.ended_at = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;
    use yw_domain::ids::{MemberId, SessionId};

    use super::*;

    fn session() -> SessionRecord {
        SessionRecord {
            id: SessionId(31),
            member: MemberId(11),
            host: HostName::parse("laptop").unwrap(),
            label: SessionLabel::parse("laptop/mcp").unwrap(),
            agent: AgentLabel::parse("agent").unwrap(),
            push: false,
            last_seen: OffsetDateTime::UNIX_EPOCH,
            ended_at: None,
        }
    }

    #[test]
    fn a_session_ends_and_is_opened_again_by_being_seen() {
        let start = OffsetDateTime::UNIX_EPOCH;
        let mut session = session();
        assert!(session.is_open(), "a registered session starts open");
        session.end(start + Duration::minutes(5));
        assert!(!session.is_open());
        assert_eq!(session.ended_at, Some(start + Duration::minutes(5)));
        assert_eq!(session.last_seen, start, "ending is no sign of life");
        session.seen(start + Duration::minutes(9));
        assert!(session.is_open());
        assert_eq!(session.last_seen, start + Duration::minutes(9));
    }
}
