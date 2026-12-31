//! What a host's session is labelled by: the machine's name and a short name made of the host's
//! id of the session.

use yw_agent_host::ports::SessionRef;
use yw_domain::message::SessionLabel;
use yw_domain::session::HostName;

use crate::context::{host_name, label_on};
use crate::guard::remote::RemoteError;

/// The label of a host's session: the machine's name, a `/` and the session's [`short_name`].
///
/// # Errors
/// [`RemoteError::Config`] when the machine's name cannot be used.
pub fn session_label(session: &SessionRef) -> Result<SessionLabel, RemoteError> {
    let machine = host_name().map_err(|failure| RemoteError::Config(failure.message))?;
    session_label_on(&machine, session)
}

/// The label of a host's session on the machine `host`, made as every label this binary
/// registers is made ([`label_on`]): the command line's own session reached through a sync is
/// then the session its commands registered, so its claims are the sync's own.
///
/// # Errors
/// [`RemoteError::Config`] when the machine's name cannot be used.
pub fn session_label_on(
    host: &HostName,
    session: &SessionRef,
) -> Result<SessionLabel, RemoteError> {
    label_on(host, &short_name(&session.key)).ok_or_else(|| {
        RemoteError::Config("This machine's name cannot label a session.".to_owned())
    })
}

/// How many characters of a host's id name its session.
const SHORT_CHARS: usize = 8;

/// The name a host's session is labelled by after the machine's: the first 8 letters, digits, `-`
/// or `_` of the host's id of it, or `session` when it has none. An id that begins with the time it
/// was made at is named by its last 8 characters instead: sessions started within a minute of each
/// other share the first ones, and one label is one session to the server.
pub fn short_name(key: &yw_agent_host::SessionKey) -> String {
    let id = key.as_str();
    if begins_with_its_time(id) {
        return id.split_at(id.len() - SHORT_CHARS).1.to_owned();
    }
    let mut short: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(SHORT_CHARS)
        .collect();
    if short.is_empty() {
        short.push_str("session");
    }
    short
}

/// Whether `id` is a UUID of version 7: `xxxxxxxx-xxxx-7xxx-xxxx-xxxxxxxxxxxx`, its first 12 digits
/// the milliseconds of its making and its last 12 random.
fn begins_with_its_time(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(at, c)| match at {
            8 | 13 | 18 | 23 => c == '-',
            14 => c == '7',
            _ => c.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use yw_agent_host::{HostId, SessionKey};

    use super::*;

    fn session(key: &str) -> SessionRef {
        SessionRef {
            host: HostId::new("neutral"),
            key: SessionKey::parse(key).unwrap(),
        }
    }

    #[test]
    fn a_sync_names_the_command_lines_session_as_its_commands_do_however_long_the_machines_name() {
        let long =
            HostName::parse("sat12-bq155-4f09aa34-7c25-4994-a100-c10c44779306-DA09624ED7EE.local")
                .unwrap();
        let command_line = SessionRef {
            host: HostId::new(crate::context::AGENT),
            key: SessionKey::parse(crate::context::AGENT).unwrap(),
        };
        let synced = session_label_on(&long, &command_line).unwrap();
        assert_eq!(
            Some(synced.clone()),
            label_on(&long, crate::context::AGENT),
            "one session under one label, or a heartbeat keeps the claims of another"
        );
        assert!(synced.as_str().ends_with("/cli"), "{synced}");
        for host in [
            "laptop",
            "a-very-long-machine-name-of-a-build-runner-that-goes-on-and-on",
        ] {
            let host = HostName::parse(host).unwrap();
            assert_eq!(
                Some(session_label_on(&host, &command_line).unwrap()),
                label_on(&host, crate::context::AGENT)
            );
        }
        let hooked = session_label_on(&long, &session("3f2a9c-b1e7d0")).unwrap();
        assert!(hooked.as_str().ends_with("/3f2a9c-b"), "{hooked}");
        assert!(hooked.as_str().chars().count() <= 64);
    }

    #[test]
    fn sessions_started_in_the_same_minute_have_labels_of_their_own() {
        let label = |id: &str| session_label(&session(id)).unwrap();
        let first = label("01a27f4a-f8af-7503-ba7c-42daffca81ce");
        let second = label("01a27f4a-ff02-75b2-b6da-7ccbc9282804");
        assert_ne!(first, second);
        assert!(first.as_str().ends_with("/ffca81ce"), "{first}");
        let random = label("5b9c0e1a-7f3d-4c2e-9a61-0d4e8f2b7c19");
        assert!(random.as_str().ends_with("/5b9c0e1a"), "{random}");
    }

    #[test]
    fn a_label_takes_the_first_eight_safe_characters_of_the_session_id() {
        let label = session_label(&session("3f2a/9c-b1_e7d0ffff")).unwrap();
        assert!(label.as_str().ends_with("/3f2a9c-b"), "{label}");
        let odd = session_label(&session("::::")).unwrap();
        assert!(odd.as_str().ends_with("/session"), "{odd}");
    }
}
