//! How this machine is named, and how its sessions are labelled and registered.

use yw_client::api::{RegisterSession, Session};
use yw_domain::ids::SessionId;
use yw_domain::message::SessionLabel;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::story::seen_text;
use yw_domain::session::{AgentLabel, HostName};

use super::Connection;
use crate::failure::Failure;
use crate::guard::machine::machine_id;
use crate::hosts::HostSession;

/// The agent label of the sessions the command line registers.
pub const AGENT: &str = "cli";

/// The longest session label.
const MAX_LABEL: usize = 64;

impl Connection {
    /// This machine as its member tells it from their others; `None` when it can keep no id or has
    /// no name to be known by.
    pub fn machine(&self) -> Option<RunMachine> {
        Some(RunMachine {
            id: machine_id(&self.state_base)?,
            host: host_name().ok()?,
        })
    }

    /// The label of this machine's command-line session: `<host>/cli`.
    ///
    /// # Errors
    /// A [`Failure`] when no label can be made of the machine's name.
    pub fn label(&self) -> Result<SessionLabel, Failure> {
        label_named(AGENT)
    }

    /// Registers this machine's command-line session (registering again keeps its id) and
    /// remembers it.
    ///
    /// # Errors
    /// The [`Failure`] of the call.
    pub async fn session(&self) -> Result<SessionId, Failure> {
        let session = self.register(AGENT, AGENT, false).await?;
        if let Err(error) = self.state.remember_session(&session) {
            tracing::debug!(error = %error, "the session could not be remembered");
        }
        Ok(session.session_id)
    }

    /// Registers the session a command acts as, and remembers it: the agent host session `host`
    /// names, under the label its hooks register, so that what the command takes or lets go of is
    /// that session's; this machine's command-line session without one.
    ///
    /// # Errors
    /// The [`Failure`] of the call.
    pub async fn session_as(&self, host: Option<&HostSession>) -> Result<SessionId, Failure> {
        let Some(host) = host else {
            return self.session().await;
        };
        let session = self.register(host.agent(), &host.name(), false).await?;
        if let Err(error) = self.state.remember_session(&session) {
            tracing::debug!(error = %error, "the session could not be remembered");
        }
        Ok(session.session_id)
    }

    /// Registers a session of the given kind of agent, labelled `<host>/<name>` (registering the
    /// same label again keeps its id and counts as its sign of life), saying whether it can be
    /// woken while idle.
    ///
    /// # Errors
    /// The [`Failure`] of the call, or a configuration one when the agent kind or the machine's
    /// name cannot make a valid label.
    pub async fn register(&self, agent: &str, name: &str, push: bool) -> Result<Session, Failure> {
        let request = RegisterSession {
            host: host_name()?,
            label: label_named(name)?,
            agent: AgentLabel::parse(agent).map_err(|_| unnamed_machine())?,
            push,
        };
        self.client
            .register_session(&request)
            .await
            .map_err(|error| self.failed(error))
    }
}

/// The machine's name as a session reports it, `unknown-host` when it has none a session may
/// report.
///
/// # Errors
/// A [`Failure`] when not even that can be made into a host name.
pub fn host_name() -> Result<HostName, Failure> {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    let cleaned: String = seen_text(&name)
        .chars()
        .filter(|c| !c.is_whitespace())
        .take(255)
        .collect();
    HostName::parse(&cleaned)
        .or_else(|_| HostName::parse("unknown-host"))
        .map_err(|_| unnamed_machine())
}

/// The label `<host>/<name>` of this machine, the host cut short enough for the whole to be a
/// valid label.
fn label_named(name: &str) -> Result<SessionLabel, Failure> {
    label_on(&host_name()?, name).ok_or_else(unnamed_machine)
}

/// The label `<host>/<name>`, the host cut short enough for the whole to be a valid label. Every
/// session this binary registers is labelled by it, so that one session of a machine — the
/// command line's, say — is found under one label whichever command registers it, however long
/// the machine's name.
pub fn label_on(host: &HostName, name: &str) -> Option<SessionLabel> {
    let room = MAX_LABEL.saturating_sub(name.chars().count() + 1);
    let host: String = host.as_str().chars().take(room).collect();
    SessionLabel::parse(&format!("{host}/{name}")).ok()
}

fn unnamed_machine() -> Failure {
    Failure::config(
        "no_host_name",
        "This machine's name cannot be used to label a session.",
    )
}
