//! What every command starts from: the environment as the process received it, the current
//! directory, and, for commands that talk to the server, a connection to the project the checkout
//! or the stored credential names.

mod sessions;

use std::collections::HashMap;
use std::path::PathBuf;

use time::OffsetDateTime;

pub use sessions::{AGENT, host_name, label_on};

use yw_client::api::Me;
use yw_client::checkout::Checkout;
use yw_client::credentials::{
    CredentialKey, Credentials, ReadMode, TokenLookup, TokenSource, os_credential_store,
};
use yw_client::locations::Locations;
use yw_client::state::StateDir;
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::ids::ItemId;
use yw_domain::item::ItemKey;

use crate::failure::Failure;
use crate::output::Printer;

/// What is in the way while the credential store has the token and does not answer.
pub const TOKEN_NOT_GIVEN: &str = "The token is in the credential store of this computer, which did not give it in time. It may wait for somebody to allow that there.";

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
        .map_err(Failure::from)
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
            None => credentials.sole_key().map_err(Failure::from)?.ok_or_else(|| {
                Failure::config(
                    "no_checkout",
                    "No .yw.toml was found here or above in this repository (nor the older .dibs.toml), and no single sign-in is stored; run the command inside a checkout, or sign in with yw login --server <url>.",
                )
            })?,
        };
        let (token, source) = match credentials
            .token(&key, ReadMode::Interactive)
            .map_err(Failure::from)?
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
