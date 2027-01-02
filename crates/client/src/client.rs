//! The typed HTTP client of the yw API: one method per route, each answering the route's typed
//! answer or a [`ClientError`].
//!
//! Every request carries the member's bearer token and `User-Agent: yw/<version>`, connects
//! within 2 s and is answered within 5 s unless [`ClientOptions`] say otherwise, each sending with
//! limits of its own. Only what the options allow is sent once more: a `GET`, something new, or a
//! request whose repeat changes nothing the first did not, when its connection could not be opened in
//! time or the store was busy and so nothing was changed; and a `GET`, or what names itself by a key,
//! also when its connection was reset, since only those are answered the same however often the server
//! saw them. A caller decides what any other failure means for it. The event stream is the one
//! long-lived request; it has no total limit, notices a silent connection by its read limit, and
//! reconnects where it left off.
//!
//! This file holds how a request is sent and answered; the routes of one subject stand in a file of
//! their own.

mod claims;
mod code;
mod documents;
mod escalations;
mod event_stream;
mod events;
mod files;
mod grants;
mod health;
mod invitations;
mod items;
mod labels;
mod members;
mod news;
mod notes;
mod notify;
mod project;
mod proposals;
mod repeat;
mod run_asks;
mod run_changes;
mod run_orders;
mod run_pictures;
mod run_words;
mod runs;
mod sessions;
mod settings;
mod sign_in_tickets;
mod slots;
mod threads;
mod tracker;
mod worktrees;

use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderValue};
use reqwest::{ClientBuilder, Method, RequestBuilder};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;

use yw_domain::ids::SessionId;
use yw_domain::item::SendingKey;

use crate::api::Versions;
use crate::error::{ClientError, Response, decode};
use crate::server_url::ServerUrl;
use crate::token::Token;
use time::OffsetDateTime;

pub use code::PackedPack;
pub use event_stream::Followed;
pub use health::is_serving;
pub use project::ItemsTable;
use repeat::{Again, Repeat, again, lost};

/// The `User-Agent` of every request.
pub const USER_AGENT: &str = concat!("yw/", env!("CARGO_PKG_VERSION"));

/// The time limits of the client's requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientOptions {
    /// How long a connection may take to open.
    pub connect_timeout: Duration,
    /// How long a request may take in all, its answer read.
    pub timeout: Duration,
    /// How long the event stream may stay silent before it is reopened; the server sends a
    /// keep-alive comment well within it.
    pub stream_silence: Duration,
    /// The first wait before the event stream reconnects; it doubles up to `stream_backoff_max`.
    pub stream_backoff: Duration,
    /// The longest wait before the event stream reconnects.
    pub stream_backoff_max: Duration,
    /// Whether a request is sent once more: a `GET`, something new, a change that names itself by a
    /// key, or a route documented as one whose repeat changes nothing, when its connection could not be
    /// opened in time or the server's store was busy; all but the last also when their connection was
    /// reset.
    pub sends_once_more: bool,
}

impl Default for ClientOptions {
    /// The limits of a caller someone waits on: an agent's tool call or git's hook. Nothing is
    /// retried.
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(2),
            timeout: Duration::from_secs(5),
            stream_silence: Duration::from_secs(60),
            stream_backoff: Duration::from_secs(1),
            stream_backoff_max: Duration::from_secs(30),
            sends_once_more: false,
        }
    }
}

impl ClientOptions {
    /// The limits of a command a person runs and watches: 5 s to connect and 20 s in all for each
    /// sending, longer than the server's own 10 s limit on a request, and a request sent once more
    /// as [`ClientOptions::sends_once_more`] says, so that one request may take up to 40 s.
    pub fn for_person() -> Self {
        Self {
            connect_timeout: Duration::from_secs(5),
            timeout: Duration::from_secs(20),
            sends_once_more: true,
            ..Self::default()
        }
    }

    /// The limits of a client that sends or reads files: a person's, and 130 s in all for each
    /// sending, longer than the server's own 120 s limit on a request that carries one.
    pub fn for_files() -> Self {
        Self {
            timeout: Duration::from_secs(130),
            ..Self::for_person()
        }
    }
}

/// What a request was answered with, before it is decoded.
struct Answer {
    status: u16,
    content_type: Option<String>,
    body: Vec<u8>,
}

/// A member's connection to one server.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    stream_http: reqwest::Client,
    server: ServerUrl,
    token: Token,
    options: ClientOptions,
}

#[derive(Serialize, Deserialize)]
struct Empty {}

/// Something new with the key of its sending.
#[derive(Serialize)]
struct UnderKey<'a, B> {
    key: &'a SendingKey,
    #[serde(flatten)]
    new: &'a B,
}

#[derive(Serialize)]
struct DeliverBody {
    session_id: SessionId,
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    until: Option<OffsetDateTime>,
}

impl Client {
    /// A client of `server` that signs in with `token`.
    ///
    /// # Errors
    /// [`ClientError::Network`] when the TLS stack cannot be set up on this machine.
    pub fn new(
        server: ServerUrl,
        token: Token,
        options: ClientOptions,
    ) -> Result<Self, ClientError> {
        let setup_failed = |error: reqwest::Error| {
            tracing::debug!(error = %error, "the HTTP client could not be built");
            ClientError::Network {
                server: server.to_string(),
            }
        };
        let http = connecting_to(&server)
            .connect_timeout(options.connect_timeout)
            .timeout(options.timeout)
            .build()
            .map_err(setup_failed)?;
        let stream_http = connecting_to(&server)
            .connect_timeout(options.connect_timeout)
            .read_timeout(options.stream_silence)
            .build()
            .map_err(setup_failed)?;
        Ok(Self {
            http,
            stream_http,
            server,
            token,
            options,
        })
    }

    /// Connects as the same member through independent HTTP pools, for use on another runtime.
    ///
    /// # Errors
    /// [ClientError::Network] when the TLS stack cannot be set up on this machine.
    pub fn separate(&self, options: ClientOptions) -> Result<Self, ClientError> {
        Self::new(self.server.clone(), self.token.clone(), options)
    }

    /// The server this client talks to.
    pub fn server(&self) -> &ServerUrl {
        &self.server
    }

    /// `GET /v1/version`: the versions the server serves and recommends. The server answers it to a
    /// client of any version.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn versions(&self) -> Result<Versions, ClientError> {
        self.send(self.request(Method::GET, "/v1/version")).await
    }

    /// The answer of a route newer servers added, a server without it named too old.
    fn newer_route<T>(&self, answer: Result<T, ClientError>) -> Result<T, ClientError> {
        answer.map_err(|error| error.of_newer_route(self.server.as_str()))
    }

    /// The answer to a body that, when `holds_newer`, holds a field newer servers added: a server
    /// that cannot read it named too old.
    fn newer_field<T>(
        &self,
        holds_newer: bool,
        answer: Result<T, ClientError>,
    ) -> Result<T, ClientError> {
        answer.map_err(|error| {
            if holds_newer {
                error.of_newer_field(self.server.as_str())
            } else {
                error
            }
        })
    }

    fn too_old(&self) -> ClientError {
        ClientError::ServerTooOld {
            server: self.server.as_str().to_owned(),
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, self.server.route(path))
            .bearer_auth(self.token.expose())
            .header(ACCEPT, HeaderValue::from_static("application/json"))
    }

    /// Sends a request: a `GET` as a read, anything else once.
    async fn send<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, ClientError> {
        self.exchange(request, Repeat::Once).await
    }

    /// Sends a request whose repeat changes nothing the first did not.
    async fn send_repeatable<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, ClientError> {
        self.exchange(request, Repeat::Repeatable).await
    }

    /// Has the server make something new, under a key of its own when it may be sent once more. Whatever
    /// the answer says was there before was then made by the first of the two sendings.
    async fn make<T: DeserializeOwned>(
        &self,
        path: &str,
        new: &impl Serialize,
    ) -> Result<T, ClientError> {
        let unnamed = self.request(Method::POST, path).json(new);
        let mut bytes = [0; 32];
        if !self.options.sends_once_more || SystemRandom::new().fill(&mut bytes).is_err() {
            return self.send(unnamed).await;
        }
        let key = &SendingKey::from_bytes(bytes);
        let named = self
            .request(Method::POST, path)
            .json(&UnderKey { key, new });
        let made = self.exchange(named, Repeat::Made).await;
        // A server that does not know the field refuses the body as a whole, and makes nothing.
        if made.as_ref().is_err_and(ClientError::is_unread_body) {
            return self.send(unnamed).await;
        }
        made
    }

    async fn exchange<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        repeat: Repeat,
    ) -> Result<T, ClientError> {
        self.decoded(&self.answered(request, repeat).await?)
    }

    /// What an answer in JSON says: `T`, or why the server refused.
    fn decoded<T: DeserializeOwned>(&self, answer: &Answer) -> Result<T, ClientError> {
        decode(Response {
            server: self.server.as_str(),
            status: answer.status,
            content_type: answer.content_type.as_deref(),
            body: &answer.body,
        })
    }

    /// The answer to a request, which is sent once more when its connection is lost or the server's
    /// store was busy, and `repeat` lets it.
    async fn answered(
        &self,
        request: RequestBuilder,
        repeat: Repeat,
    ) -> Result<Answer, ClientError> {
        let request = request.build().map_err(|error| self.failed(&error))?;
        let repeat = if request.method() == Method::GET {
            Repeat::Read
        } else {
            repeat
        };
        let spare = if self.options.sends_once_more {
            request.try_clone()
        } else {
            None
        };
        let sent = self.attempt(request).await;
        let lost = lost(&sent);
        if let (Some(lost), Some(spare)) = (lost, spare)
            && match again(lost, repeat) {
                Again::Yes => true,
                Again::WithKeys => self.looks_at_keys().await,
                Again::No => false,
            }
        {
            tracing::debug!(?lost, "sending the request once more");
            return self
                .attempt(spare)
                .await
                .map_err(|error| self.failed(&error));
        }
        sent.map_err(|error| self.failed(&error))
    }

    /// Whether the server says that it looks at the key of whatever is made under one.
    async fn looks_at_keys(&self) -> bool {
        let Ok(request) = self.request(Method::GET, "/v1/version").build() else {
            return false;
        };
        let answer = self.attempt(request).await;
        answer.is_ok_and(|answer| {
            self.decoded::<Versions>(&answer)
                .is_ok_and(|versions| versions.sending_keys)
        })
    }

    /// One sending of `request`, its answer read whole.
    async fn attempt(&self, request: reqwest::Request) -> Result<Answer, reqwest::Error> {
        let response = self.http.execute(request).await?;
        let status = response.status().as_u16();
        let content_type = content_type(&response);
        let body = response.bytes().await?.to_vec();
        Ok(Answer {
            status,
            content_type,
            body,
        })
    }

    fn failed(&self, error: &reqwest::Error) -> ClientError {
        tracing::debug!(error = %error, "a request to the server failed");
        let server = self.server.to_string();
        if error.is_timeout() {
            ClientError::Timeout { server }
        } else {
            ClientError::Network { server }
        }
    }
}

fn content_type(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// Encodes a path segment so it stays one segment, whatever it holds.
fn percent_encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// How every request to `server` goes out. One to a server on this computer goes there itself, whatever
/// proxy the environment names: a proxy elsewhere would look for the server on its own machine, and see
/// the token on the way.
fn connecting_to(server: &ServerUrl) -> ClientBuilder {
    install_crypto_provider();
    let builder = reqwest::Client::builder().user_agent(USER_AGENT);
    if server.is_on_this_computer() {
        builder.no_proxy()
    } else {
        builder
    }
}

/// Makes rustls use the `ring` provider for every TLS connection of this process, unless one is
/// already chosen.
pub(crate) fn install_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_two_seconds_to_connect_and_five_in_all() {
        let options = ClientOptions::default();
        assert_eq!(options.connect_timeout, Duration::from_secs(2));
        assert_eq!(options.timeout, Duration::from_secs(5));
        assert!(!options.sends_once_more);
        assert!(USER_AGENT.starts_with("yw/"));
        assert_eq!(USER_AGENT, format!("yw/{}", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn a_person_waits_longer_than_the_server_answers_and_a_lost_connection_is_tried_again() {
        let person = ClientOptions::for_person();
        assert_eq!(person.connect_timeout, Duration::from_secs(5));
        assert_eq!(person.timeout, Duration::from_secs(20));
        assert!(person.sends_once_more);
        let machine = ClientOptions::default();
        assert_eq!(person.stream_silence, machine.stream_silence);
        assert_eq!(person.stream_backoff, machine.stream_backoff);
        assert_eq!(person.stream_backoff_max, machine.stream_backoff_max);
    }

    #[test]
    fn a_path_segment_stays_one_segment() {
        assert_eq!(percent_encode_segment("abcd1234"), "abcd1234");
        assert_eq!(percent_encode_segment("a/b?c#d"), "a%2Fb%3Fc%23d");
    }
}
