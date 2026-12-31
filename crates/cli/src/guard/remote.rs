//! The connection hooks and the background sync use: signed in without asking anyone (the OS
//! credential store is read within its deadline, a prompt counts as no answer), with every call
//! bounded to two seconds, and the session a host's session is registered as.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use time::OffsetDateTime;

use yw_agent_host::ports::SessionRef;
use yw_client::api::{Me, RegisterSession};
use yw_client::checkout::Checkout;
use yw_client::credentials::{
    CredentialKey, Credentials, ReadMode, TokenLookup, os_credential_store,
};
use yw_client::locations::Locations;
use yw_client::private_file::Principal;
use yw_client::state::StateDir;
use yw_client::token::Token;
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::ids::SessionId;
use yw_domain::message::SessionLabel;
use yw_domain::session::{AgentLabel, HostName};

use crate::context::{TOKEN_NOT_GIVEN, host_name, label_on};
use crate::failure::sentence;

/// How long a call of a hook or of the background sync may take: to connect, and in all.
pub const CALL_LIMIT: Duration = Duration::from_secs(2);

/// Why the connection could not be made or a call failed.
#[derive(Debug, Clone)]
pub enum RemoteError {
    /// A call failed.
    Client(ClientError),
    /// The configuration or the credentials cannot be used; the sentence says how to fix it.
    Config(String),
}

impl From<ClientError> for RemoteError {
    fn from(error: ClientError) -> Self {
        Self::Client(error)
    }
}

/// The session that a run works under.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RunSession {
    pub(crate) id: SessionId,
    /// Whether the run is to change code. The branch of one that only answers is never pushed, so it is not
    /// named to the server, which would look at what the remote has by that name.
    pub(crate) has_work: bool,
}

/// The project of a checkout, as the hooks and the background sync reach it.
#[derive(Clone)]
pub struct Remote {
    /// The project and server.
    pub key: CredentialKey,
    /// What this machine remembers about it.
    pub state: StateDir,
    credentials_file: std::path::PathBuf,
    env: HashMap<String, String>,
    run_session: Option<RunSession>,
}

impl Remote {
    /// The project `checkout` names, with its state under `locations`.
    pub fn new(checkout: &Checkout, locations: &Locations, env: &HashMap<String, String>) -> Self {
        let key = CredentialKey {
            server: checkout.config().server.clone(),
            project: checkout.config().project.clone(),
        };
        Self {
            state: StateDir::new(locations.state_dir(), &key),
            credentials_file: locations.credentials_file(),
            key,
            env: env.clone(),
            run_session: None,
        }
    }

    /// Uses the session of a run whose local worktree binding was verified by the caller.
    pub(crate) fn for_run(mut self, session: Option<RunSession>) -> Self {
        self.run_session = session;
        self
    }

    pub(crate) const fn run_session(&self) -> Option<RunSession> {
        self.run_session
    }

    pub(crate) fn known_session(&self, session: &SessionRef) -> Option<SessionId> {
        self.run_session.map(|run| run.id).or_else(|| {
            let label = session_label(session).ok()?;
            self.state.session(&label)
        })
    }

    /// The user this machine's private files are made private to, as the environment names them.
    pub fn principal(&self) -> Principal {
        Principal::from_env(&|name| self.env.get(name).cloned())
    }

    /// A client signed in with the stored token, its calls bounded by [`CALL_LIMIT`].
    ///
    /// # Errors
    /// [`RemoteError::Config`] when no token can be read without asking.
    pub fn client(&self) -> Result<Client, RemoteError> {
        self.client_with(ClientOptions {
            connect_timeout: CALL_LIMIT,
            timeout: CALL_LIMIT,
            ..ClientOptions::default()
        })
    }

    /// A client signed in with the stored token, its calls bounded as `options` say: a caller that
    /// may wait longer than a hook's edit check asks with the client's ordinary limits.
    ///
    /// # Errors
    /// [`RemoteError::Config`] when no token can be read without asking.
    pub fn client_with(&self, options: ClientOptions) -> Result<Client, RemoteError> {
        let lookup = |name: &str| self.env.get(name).cloned();
        let credentials = Credentials::new(
            self.credentials_file.clone(),
            os_credential_store(),
            &lookup,
        )
        .map_err(|error| RemoteError::Config(sentence(&error.to_string())))?;
        let found = credentials
            .token(&self.key, ReadMode::Hook)
            .map_err(|error| RemoteError::Config(sentence(&error.to_string())))?;
        let token = token_of(found, &self.key)?;
        Ok(Client::new(self.key.server.clone(), token, options)?)
    }

    /// `GET /v1/me`, the project confirmed to be the checkout's, its settings and the member
    /// remembered.
    ///
    /// # Errors
    /// [`RemoteError`].
    pub async fn me(
        &self,
        client: &Client,
        checkout: &Checkout,
        now: OffsetDateTime,
    ) -> Result<Me, RemoteError> {
        let me = client.me().await?;
        checkout
            .verify_project(&me)
            .map_err(|mismatch| RemoteError::Config(sentence(&mismatch.to_string())))?;
        if let Err(error) = self.state.remember_settings(&me.settings, now) {
            tracing::debug!(error = %error, "the settings could not be cached");
        }
        if let Err(error) = self.state.remember_member(&me.member.handle) {
            tracing::debug!(error = %error, "the member could not be cached");
        }
        Ok(me)
    }

    /// The id of the session a host's session is registered as, registered first when this
    /// machine does not know it yet.
    ///
    /// # Errors
    /// [`RemoteError`].
    pub async fn session(
        &self,
        client: &Client,
        session: &SessionRef,
    ) -> Result<SessionId, RemoteError> {
        if let Some(run) = self.run_session {
            return Ok(run.id);
        }
        let label = session_label(session)?;
        if let Some(id) = self.state.session(&label) {
            return Ok(id);
        }
        let agent = AgentLabel::parse(session.host.as_str()).map_err(|_| {
            RemoteError::Config(format!(
                "The agent host '{}' has no name a session may report.",
                session.host
            ))
        })?;
        let host = host_name().map_err(|failure| RemoteError::Config(failure.message))?;
        let registered = client
            .register_session(&RegisterSession {
                host,
                label,
                agent,
                push: false,
            })
            .await?;
        if let Err(error) = self.state.remember_session(&registered) {
            tracing::debug!(error = %error, "the session could not be remembered");
        }
        Ok(registered.session_id)
    }
}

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

/// The checkout governing `cwd`, its configuration refused with a sentence.
///
/// # Errors
/// [`RemoteError::Config`] when the nearest `.yw.toml` cannot be read or is not valid.
pub fn checkout_of(cwd: &Path) -> Result<Option<Checkout>, RemoteError> {
    Checkout::discover(cwd).map_err(|error| RemoteError::Config(sentence(&error.to_string())))
}

/// The token that was `found` for `key`.
fn token_of(found: TokenLookup, key: &CredentialKey) -> Result<Token, RemoteError> {
    match found {
        TokenLookup::Found { token, .. } => Ok(token),
        TokenLookup::Missing => Err(RemoteError::Config(format!(
            "No token is stored for the project '{}' on {}; sign in with yw login.",
            key.project, key.server
        ))),
        TokenLookup::StoreUnavailable => Err(RemoteError::Config(TOKEN_NOT_GIVEN.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use yw_agent_host::{HostId, SessionKey};
    use yw_client::server_url::ServerUrl;
    use yw_domain::project::ProjectSlug;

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
    fn only_a_project_without_a_token_is_told_to_sign_in() {
        let key = CredentialKey {
            server: ServerUrl::parse("https://yw.example.com").unwrap(),
            project: ProjectSlug::parse("acme").unwrap(),
        };
        let told = |found| match token_of(found, &key) {
            Err(RemoteError::Config(text)) => text,
            other => panic!("{other:?}"),
        };
        assert!(told(TokenLookup::Missing).contains("yw login"));
        let silent = told(TokenLookup::StoreUnavailable);
        assert!(silent.contains("did not give it in time"), "{silent}");
        assert!(!silent.contains("yw login"), "{silent}");
    }

    #[test]
    fn a_label_takes_the_first_eight_safe_characters_of_the_session_id() {
        let label = session_label(&session("3f2a/9c-b1_e7d0ffff")).unwrap();
        assert!(label.as_str().ends_with("/3f2a9c-b"), "{label}");
        let odd = session_label(&session("::::")).unwrap();
        assert!(odd.as_str().ends_with("/session"), "{odd}");
    }
}
