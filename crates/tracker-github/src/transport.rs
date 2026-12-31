//! The one place a call to GitHub is sent: the token as a bearer whose header never prints, the
//! allowance and the version tag read off every answer, a next page followed only on GitHub's own
//! host, and every failure turned into what the caller is told. A call that got no answer is a
//! fault of the moment when it only read, and a write that may have landed when it wrote. No
//! failure carries a header, an address or the client's own error, and GitHub's words are
//! stripped of the token before they are kept.

use std::sync::Arc;

use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, IF_NONE_MATCH};
use reqwest::redirect::Policy;
use reqwest::{Method, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use time::{Duration, OffsetDateTime};

use yw_app::ports::{Allowance, Clock, Etag, TrackerError};
use yw_app::tracker_token::TrackerToken;
use yw_domain::tracker::AllowanceLeft;

use crate::classify::{GraphError, Refusal, classify};
use crate::{GitHubError, GitHubSettings};

/// What the client says it is.
const USER_AGENT: &str = concat!("yw/", env!("CARGO_PKG_VERSION"));

/// The version of GitHub's REST interface the calls are written for.
const REST_VERSION: &str = "2022-11-28";

/// The status of an answer to a conditional read whose tag still holds.
const NOT_MODIFIED: u16 = 304;

/// Whether a call writes, so that one whose answer never came may have landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Effect {
    /// It only reads.
    Read,
    /// It writes.
    Write,
}

/// Which of GitHub's interfaces a call spends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Interface {
    Rest,
    Graph,
}

/// A successful answer.
#[derive(Debug)]
pub(crate) struct Answer {
    /// The body.
    pub body: String,
    /// Its version tag.
    pub etag: Option<Etag>,
    /// The next page, on GitHub's own host.
    pub next: Option<Url>,
    /// What was left of the allowance.
    pub allowance: Allowance,
    /// The scopes the token carries, as a classic token's answer names them.
    pub oauth_scopes: Option<String>,
}

/// The answer to a read sent with a version tag.
#[derive(Debug)]
pub(crate) enum Fetched {
    /// What it reads now.
    Changed(Answer),
    /// Nothing changed since the tag; what was left of the allowance.
    Unchanged(Allowance),
}

/// The answer to a read that may find nothing there.
#[derive(Debug)]
pub(crate) enum Found {
    /// What it reads.
    There(Fetched),
    /// GitHub said it is not there; what was left of the allowance.
    Absent(Allowance),
}

/// Whether a listing reads on past the page it handed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    /// The next page, when there is one.
    More,
    /// No further page.
    Stop,
}

/// What a listing read.
#[derive(Debug)]
pub(crate) enum Listed {
    /// Its pages: the first one's version tag, and what was left of the allowance after the last.
    Read {
        etag: Option<Etag>,
        allowance: Allowance,
    },
    /// Nothing changed since the tag its first page was sent with.
    Unchanged(Allowance),
}

/// The most pages a listing reads: far more than any listing yw makes holds, so that a host that
/// names a next page for ever cannot hold the caller.
const MOST_PAGES: usize = 1_000;

/// A call to GitHub's REST interface.
pub(crate) struct Call<'a> {
    pub method: Method,
    pub url: Url,
    pub body: Option<Value>,
    pub effect: Effect,
    pub etag: Option<&'a Etag>,
    pub deadline: Option<std::time::Duration>,
}

impl Call<'_> {
    /// A read of `url`.
    pub fn read(url: Url) -> Self {
        Call {
            method: Method::GET,
            url,
            body: None,
            effect: Effect::Read,
            etag: None,
            deadline: None,
        }
    }

    /// A write of `body` to `url` by `method`.
    pub fn write(method: Method, url: Url, body: Value) -> Self {
        Call {
            method,
            url,
            body: Some(body),
            effect: Effect::Write,
            etag: None,
            deadline: None,
        }
    }
}

/// An answer of the graph interface, before its errors are looked at.
#[derive(Debug, Deserialize)]
struct Envelope {
    data: Option<Value>,
    #[serde(default)]
    errors: Vec<WireGraphError>,
}

#[derive(Debug, Deserialize)]
struct WireGraphError {
    #[serde(rename = "type")]
    kind: Option<String>,
    message: Option<String>,
}

/// The body of a REST refusal.
#[derive(Debug, Deserialize)]
struct RestMessage {
    message: Option<String>,
}

/// The HTTP client, GitHub's address and the clock the limits are counted by.
pub(crate) struct Transport {
    http: reqwest::Client,
    base: Url,
    graphql: Url,
    clock: Arc<dyn Clock>,
}

impl Transport {
    /// A transport to GitHub at `settings.api`.
    ///
    /// # Errors
    /// [`GitHubError::Api`] when the address is not an `http://` or `https://` URL;
    /// [`GitHubError::HttpClient`] when the client cannot be set up.
    pub fn new(settings: &GitHubSettings, clock: Arc<dyn Clock>) -> Result<Self, GitHubError> {
        let base = Url::parse(settings.api.trim_end_matches('/')).map_err(|_| GitHubError::Api)?;
        if !matches!(base.scheme(), "http" | "https") || base.cannot_be_a_base() {
            return Err(GitHubError::Api);
        }
        let graphql = Url::parse(&format!("{}/graphql", base.as_str().trim_end_matches('/')))
            .map_err(|_| GitHubError::Api)?;
        install_crypto_provider();
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(settings.connect_timeout)
            .timeout(settings.total_timeout)
            .redirect(Policy::none())
            .build()
            .map_err(|_| GitHubError::HttpClient)?;
        Ok(Self {
            http,
            base,
            graphql,
            clock,
        })
    }

    /// The address of `path` (such as `/repos/acme/widgets/issues`) with `query`.
    pub fn url(&self, path: &str, query: &[(&str, String)]) -> Url {
        let mut url = self.base.clone();
        let joined = format!("{}{path}", self.base.path().trim_end_matches('/'));
        url.set_path(&joined);
        if !query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(query.iter().map(|(key, value)| (*key, value.as_str())));
        }
        url
    }

    /// Sends `call` and answers its success, or the failure it met.
    pub async fn rest(&self, token: &TrackerToken, call: Call<'_>) -> Result<Answer, TrackerError> {
        match self.fetch(token, call).await? {
            Fetched::Changed(answer) => Ok(answer),
            Fetched::Unchanged(_) => Err(TrackerError::Transient {
                reason: "GitHub answered unchanged to a read that sent no version tag".to_owned(),
            }),
        }
    }

    /// Sends `call`, which may carry a version tag, and answers what it reads or that nothing
    /// changed.
    pub async fn fetch(
        &self,
        token: &TrackerToken,
        call: Call<'_>,
    ) -> Result<Fetched, TrackerError> {
        match self.fetch_or_absent(token, call, &[]).await? {
            Found::There(fetched) => Ok(fetched),
            Found::Absent(_) => Err(TrackerError::Transient {
                reason: "GitHub answered that nothing is there".to_owned(),
            }),
        }
    }

    /// Sends `call` as [`Transport::fetch`] does, and answers [`Found::Absent`] when GitHub
    /// answers with one of the statuses in `absent`, which say for this call that what it reads
    /// is not there.
    pub async fn fetch_or_absent(
        &self,
        token: &TrackerToken,
        call: Call<'_>,
        absent: &[u16],
    ) -> Result<Found, TrackerError> {
        let conditional = call.etag.is_some();
        let effect = call.effect;
        let mut request = self
            .http
            .request(call.method, call.url)
            .headers(headers(token)?)
            .header("x-github-api-version", REST_VERSION);
        if let Some(etag) = call.etag {
            let value =
                HeaderValue::from_str(etag.as_str()).map_err(|_| TrackerError::Transient {
                    reason: "a stored version tag cannot be sent".to_owned(),
                })?;
            request = request.header(IF_NONE_MATCH, value);
        }
        if let Some(body) = call.body {
            request = request.json(&body);
        }
        if let Some(deadline) = call.deadline {
            request = request.timeout(deadline);
        }
        let (status, headers, body) = self.exchange(request, effect).await?;
        let allowance = self.allowance(&headers, Interface::Rest);
        if conditional && status == NOT_MODIFIED {
            return Ok(Found::There(Fetched::Unchanged(allowance)));
        }
        if absent.contains(&status) {
            return Ok(Found::Absent(allowance));
        }
        if !(200..300).contains(&status) {
            let message = serde_json::from_str::<RestMessage>(&body)
                .ok()
                .and_then(|said| said.message);
            return Err(self.refused(token, &headers, status, message, Vec::new()));
        }
        Ok(Found::There(Fetched::Changed(Answer {
            etag: header_text(&headers, "etag").and_then(|tag| Etag::parse(&tag).ok()),
            oauth_scopes: header_text(&headers, "x-oauth-scopes"),
            next: self.next_page(&headers)?,
            body,
            allowance,
        })))
    }

    /// Reads the listing that starts at `first`, page after page, handing each page's body to
    /// `visit` until a page names no next one or `visit` stops; only the first page carries the
    /// version tag.
    pub async fn listing(
        &self,
        token: &TrackerToken,
        first: Call<'_>,
        mut visit: impl FnMut(&str) -> Result<Flow, TrackerError> + Send,
    ) -> Result<Listed, TrackerError> {
        let answer = match self.fetch(token, first).await? {
            Fetched::Unchanged(allowance) => return Ok(Listed::Unchanged(allowance)),
            Fetched::Changed(answer) => answer,
        };
        let etag = answer.etag.clone();
        let mut allowance = answer.allowance;
        let mut next = match visit(&answer.body)? {
            Flow::More => answer.next,
            Flow::Stop => None,
        };
        let mut pages = 1;
        while let Some(url) = next.take() {
            pages += 1;
            if pages > MOST_PAGES {
                return Err(TrackerError::Transient {
                    reason: format!("GitHub's listing ran past {MOST_PAGES} pages"),
                });
            }
            let answer = self.rest(token, Call::read(url)).await?;
            allowance = answer.allowance;
            if visit(&answer.body)? == Flow::More {
                next = answer.next;
            }
        }
        Ok(Listed::Read { etag, allowance })
    }

    /// Sends `query` with `variables` to the graph interface, and answers its data and the
    /// allowance left.
    pub async fn graph(
        &self,
        token: &TrackerToken,
        query: &str,
        variables: Value,
        effect: Effect,
    ) -> Result<(Value, Allowance), TrackerError> {
        self.graph_within(token, query, variables, effect, None)
            .await
    }

    /// Sends `query` as [`Transport::graph`] does, and waits for the answer no longer than
    /// `deadline`, when there is one.
    pub async fn graph_within(
        &self,
        token: &TrackerToken,
        query: &str,
        variables: Value,
        effect: Effect,
        deadline: Option<std::time::Duration>,
    ) -> Result<(Value, Allowance), TrackerError> {
        let mut request = self
            .http
            .post(self.graphql.clone())
            .headers(headers(token)?)
            .json(&serde_json::json!({ "query": query, "variables": variables }));
        if let Some(deadline) = deadline {
            request = request.timeout(deadline);
        }
        let (status, headers, body) = self.exchange(request, effect).await?;
        let allowance = self.allowance(&headers, Interface::Graph);
        let envelope = serde_json::from_str::<Envelope>(&body).ok();
        let errors: Vec<GraphError> = envelope
            .as_ref()
            .map(|envelope| {
                envelope
                    .errors
                    .iter()
                    .map(|error| GraphError {
                        kind: error.kind.clone(),
                        message: error.message.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !(200..300).contains(&status) || !errors.is_empty() {
            let message = serde_json::from_str::<RestMessage>(&body)
                .ok()
                .and_then(|said| said.message);
            return Err(self.refused(token, &headers, status, message, errors));
        }
        match envelope.and_then(|envelope| envelope.data) {
            Some(data) => Ok((data, allowance)),
            None => Err(unexpected("a query")),
        }
    }

    /// Sends `request` and reads its whole answer.
    async fn exchange(
        &self,
        request: reqwest::RequestBuilder,
        effect: Effect,
    ) -> Result<(u16, HeaderMap, String), TrackerError> {
        let response = request
            .send()
            .await
            .map_err(|error| no_answer(&error, effect))?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let body = response
            .text()
            .await
            .map_err(|error| no_answer(&error, effect))?;
        Ok((status, headers, body))
    }

    /// What the answer's headers say was left of the allowance of `interface`.
    fn allowance(&self, headers: &HeaderMap, interface: Interface) -> Allowance {
        let remaining =
            header_text(headers, "x-ratelimit-remaining").and_then(|text| text.parse().ok());
        let reset_at = header_text(headers, "x-ratelimit-reset")
            .and_then(|text| text.parse::<i64>().ok())
            .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok());
        let left = AllowanceLeft {
            remaining,
            reset_at,
        };
        match interface {
            Interface::Rest => Allowance {
                rest: left,
                graphql: AllowanceLeft::UNSAID,
            },
            Interface::Graph => Allowance {
                rest: AllowanceLeft::UNSAID,
                graphql: left,
            },
        }
    }

    /// What GitHub's refusal means, its words stripped of the token.
    fn refused(
        &self,
        token: &TrackerToken,
        headers: &HeaderMap,
        status: u16,
        message: Option<String>,
        errors: Vec<GraphError>,
    ) -> TrackerError {
        let reset_in = header_text(headers, "x-ratelimit-reset")
            .and_then(|text| text.parse::<i64>().ok())
            .map(|reset| Duration::seconds(reset - self.clock.now().unix_timestamp()));
        let refusal = Refusal {
            status,
            message,
            errors,
            retry_after: header_text(headers, "retry-after")
                .and_then(|text| text.trim().parse::<i64>().ok())
                .map(Duration::seconds),
            remaining: header_text(headers, "x-ratelimit-remaining")
                .and_then(|text| text.trim().parse().ok()),
            reset_in,
        };
        without_token(classify(&refusal), token)
    }

    /// The next page the answer names, when it names one on GitHub's own host.
    ///
    /// # Errors
    /// [`TrackerError::Transient`] for a next page on another host: the token is never sent
    /// there, whoever named it.
    fn next_page(&self, headers: &HeaderMap) -> Result<Option<Url>, TrackerError> {
        let Some(link) = header_text(headers, "link") else {
            return Ok(None);
        };
        let Some(next) = link.split(',').find_map(|part| {
            let (target, params) = part.split_once(';')?;
            params.contains("rel=\"next\"").then(|| {
                target
                    .trim()
                    .trim_start_matches('<')
                    .trim_end_matches('>')
                    .to_owned()
            })
        }) else {
            return Ok(None);
        };
        let url = Url::parse(&next).map_err(|_| unexpected("a listing's next page"))?;
        if url.origin() == self.base.origin() {
            Ok(Some(url))
        } else {
            Err(TrackerError::Transient {
                reason:
                    "GitHub named a next page on another host, which the token is never sent to"
                        .to_owned(),
            })
        }
    }
}

/// The headers every call carries: the token as a bearer whose value never prints, and the type
/// of answer asked for.
fn headers(token: &TrackerToken) -> Result<HeaderMap, TrackerError> {
    let mut bearer =
        HeaderValue::from_str(&format!("Bearer {}", token.expose())).map_err(|_| {
            TrackerError::Transient {
                reason: "the token cannot be sent in a header".to_owned(),
            }
        })?;
    bearer.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(AUTHORIZATION, bearer);
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.github+json"),
    );
    Ok(headers)
}

fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// The failure of a call that got no whole answer. The client's own error is dropped, as its
/// text may hold the request's address.
fn no_answer(error: &reqwest::Error, effect: Effect) -> TrackerError {
    if error.is_connect() {
        return TrackerError::Transient {
            reason: "GitHub could not be reached".to_owned(),
        };
    }
    match effect {
        Effect::Write => TrackerError::TimedOut,
        Effect::Read if error.is_timeout() => TrackerError::Transient {
            reason: "GitHub did not answer in time".to_owned(),
        },
        Effect::Read => TrackerError::Transient {
            reason: "GitHub's answer could not be read".to_owned(),
        },
    }
}

/// The failure of an answer whose shape is not the one asked for.
pub(crate) fn unexpected(what: &str) -> TrackerError {
    TrackerError::Transient {
        reason: format!("GitHub answered {what} in a shape yw does not read"),
    }
}

/// `body` read as `T`.
///
/// # Errors
/// [`TrackerError::Transient`] naming `what` when it is not.
pub(crate) fn decode<T: DeserializeOwned>(body: &str, what: &str) -> Result<T, TrackerError> {
    serde_json::from_str(body).map_err(|_| unexpected(what))
}

/// `value` read as `T`.
///
/// # Errors
/// [`TrackerError::Transient`] naming `what` when it is not.
pub(crate) fn decode_value<T: DeserializeOwned>(
    value: Value,
    what: &str,
) -> Result<T, TrackerError> {
    serde_json::from_value(value).map_err(|_| unexpected(what))
}

/// `failure` with every copy of the token taken out of its words.
fn without_token(failure: TrackerError, token: &TrackerToken) -> TrackerError {
    let scrub = |reason: String| reason.replace(token.expose(), "***");
    match failure {
        TrackerError::Refused { reason } => TrackerError::Refused {
            reason: scrub(reason),
        },
        TrackerError::Transient { reason } => TrackerError::Transient {
            reason: scrub(reason),
        },
        other @ (TrackerError::TokenRefused(_)
        | TrackerError::RateLimited { .. }
        | TrackerError::TimedOut) => other,
    }
}

/// Makes `ring` the process's TLS provider when none is installed yet.
fn install_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}
