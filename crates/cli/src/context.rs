//! What every command starts from: the environment as the process received it, the current
//! directory, and, for commands that talk to the server, a connection to the project the checkout
//! or the stored credential names.

use std::collections::HashMap;
use std::path::PathBuf;

use time::OffsetDateTime;

use yw_client::api::{Me, RegisterSession, Session};
use yw_client::checkout::Checkout;
use yw_client::credentials::{
    CredentialKey, Credentials, ReadMode, TokenLookup, TokenSource, os_credential_store,
};
use yw_client::locations::Locations;
use yw_client::state::StateDir;
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::item::ItemKey;
use yw_domain::message::SessionLabel;
use yw_domain::run::listener::RunMachine;
use yw_domain::session::{AgentLabel, HostName};

use crate::failure::Failure;
use crate::guard::machine::machine_id;
use crate::hosts::HostSession;
use crate::output::Printer;

/// The agent label of the sessions the command line registers.
pub const AGENT: &str = "cli";

/// The longest session label.
const MAX_LABEL: usize = 64;

/// The environment, the current directory, the output form and the time limits of the command's
/// requests.
#[derive(Clone)]
pub struct Context {
    env: HashMap<String, String>,
    /// The current directory.
    pub cwd: PathBuf,
    /// The output form.
    pub printer: Printer,
    options: ClientOptions,
}

/// A signed-in connection to one project.
pub struct Connection {
    /// The client.
    pub client: Client,
    /// Who the token signs in as.
    pub me: Me,
    /// The checkout the command runs in, when there is one.
    pub checkout: Option<Checkout>,
    /// The project and server.
    pub key: CredentialKey,
    /// Where the token came from.
    pub source: TokenSource,
    /// What the client remembers for this project.
    pub state: StateDir,
    /// The state directory of every project.
    state_base: PathBuf,
    /// Whether [`Connection::failed`] remembers that the server could not be reached.
    remembers: bool,
}

impl Context {
    /// A context over this environment and directory, its requests bounded by `options`.
    pub fn new(
        env: HashMap<String, String>,
        cwd: PathBuf,
        printer: Printer,
        options: ClientOptions,
    ) -> Self {
        Self {
            env,
            cwd,
            printer,
            options,
        }
    }

    /// The time limits of the command's requests.
    pub fn client_options(&self) -> ClientOptions {
        self.options
    }

    /// A variable of the environment.
    pub fn var(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    /// The environment.
    pub fn env(&self) -> &HashMap<String, String> {
        &self.env
    }

    /// The client's directories.
    ///
    /// # Errors
    /// A configuration [`Failure`] when the machine names none.
    pub fn locations(&self) -> Result<Locations, Failure> {
        Locations::from_env(&|name| self.var(name)).map_err(|error| {
            Failure::config("no_directory", crate::failure::sentence(&error.to_string()))
        })
    }

    /// The member's credentials on this machine.
    ///
    /// # Errors
    /// A configuration [`Failure`].
    pub fn credentials(&self) -> Result<Credentials, Failure> {
        let locations = self.locations()?;
        Credentials::new(
            locations.credentials_file(),
            os_credential_store(),
            &|name| self.var(name),
        )
        .map_err(credential_failure)
    }

    /// The checkout whose `.yw.toml` is nearest to the current directory.
    ///
    /// # Errors
    /// A configuration [`Failure`] when that file cannot be read or is not valid.
    pub fn checkout(&self) -> Result<Option<Checkout>, Failure> {
        Checkout::discover(&self.cwd).map_err(|error| {
            Failure::config(
                "invalid_checkout",
                crate::failure::sentence(&error.to_string()),
            )
        })
    }

    /// Signs in to the project the checkout names, or the one stored credential when the command
    /// runs outside any checkout, and refuses a token of another project than the checkout's.
    ///
    /// # Errors
    /// A [`Failure`] of the configuration, the credentials, or the first call.
    pub async fn connect(&self) -> Result<Connection, Failure> {
        self.connect_from(self.checkout()?).await
    }

    /// Signs in to the project `checkout` names.
    ///
    /// # Errors
    /// Those of [`Context::connect`].
    pub async fn connect_to(&self, checkout: &Checkout) -> Result<Connection, Failure> {
        self.connect_from(Some(checkout.clone())).await
    }

    async fn connect_from(&self, checkout: Option<Checkout>) -> Result<Connection, Failure> {
        let credentials = self.credentials()?;
        let key = match &checkout {
            Some(checkout) => CredentialKey {
                server: checkout.config().server.clone(),
                project: checkout.config().project.clone(),
            },
            None => credentials.sole_key().map_err(credential_failure)?.ok_or_else(|| {
                Failure::config(
                    "no_checkout",
                    "No .yw.toml was found here or above in this repository (nor the older .dibs.toml), and no single sign-in is stored; run the command inside a checkout, or sign in with yw login --server <url>.",
                )
            })?,
        };
        let (token, source) = match credentials
            .token(&key, ReadMode::Interactive)
            .map_err(credential_failure)?
        {
            TokenLookup::Found { token, source } => (token, source),
            TokenLookup::Missing | TokenLookup::StoreUnavailable => {
                return Err(Failure::config(
                    "no_token",
                    format!(
                        "No token is stored for the project '{}' on {}; sign in with yw login.",
                        key.project, key.server
                    ),
                ));
            }
        };
        let client = Client::new(key.server.clone(), token, self.options)?;
        let state_base = self.locations()?.state_dir().to_owned();
        let state = StateDir::new(&state_base, &key);
        let me = match client.me().await {
            Ok(me) => me,
            Err(error) => return Err(record(&state, error)),
        };
        let _ = state.clear_unreachable();
        if let Some(checkout) = &checkout {
            checkout.verify_project(&me).map_err(|mismatch| {
                Failure::config(
                    "project_mismatch",
                    crate::failure::sentence(&mismatch.to_string()),
                )
            })?;
        }
        if let Err(error) = state.remember_settings(&me.settings, OffsetDateTime::now_utc()) {
            tracing::debug!(error = %error, "the settings could not be cached");
        }
        Ok(Connection {
            client,
            me,
            checkout,
            key,
            source,
            state,
            state_base,
            remembers: true,
        })
    }
}

impl AsRef<Self> for Connection {
    fn as_ref(&self) -> &Self {
        self
    }
}

impl Connection {
    /// The failure a client error stands for; an unreachable server is remembered as such, and the
    /// hooks of this project let edits pass without asking it for a while.
    pub fn failed(&self, error: ClientError) -> Failure {
        if self.remembers {
            record(&self.state, error)
        } else {
            Failure::from(error)
        }
    }

    /// The same connection for a command that asks again and again: one route that keeps failing
    /// would otherwise keep the hooks of every session from asking the server.
    #[must_use]
    pub fn forgetful(mut self) -> Self {
        self.remembers = false;
        self
    }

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

    /// The local id of the item a key names.
    ///
    /// # Errors
    /// The [`Failure`] of the lookup.
    pub async fn resolve(&self, key: &ItemKey) -> Result<ItemId, Failure> {
        self.client
            .resolve(key)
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
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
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

fn record(state: &StateDir, error: ClientError) -> Failure {
    let reached = matches!(error, ClientError::ServerTooOld { .. });
    if error.is_unavailable()
        && !reached
        && let Err(io) = state.mark_unreachable(OffsetDateTime::now_utc())
    {
        tracing::debug!(error = %io, "the unreachable mark could not be written");
    }
    Failure::from(error)
}

fn credential_failure(error: yw_client::credentials::CredentialError) -> Failure {
    Failure::config("credentials", crate::failure::sentence(&error.to_string()))
}
