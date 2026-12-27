//! The project's log followed as it grows, over a connection that is reopened where it left off.

use std::collections::VecDeque;
use std::time::Duration;

use futures_util::stream::{self, BoxStream, Stream, StreamExt};
use reqwest::header::{ACCEPT, HeaderValue};
use serde::Deserialize;

use yw_domain::ids::EventId;

use super::{Client, content_type};
use crate::api::Event;
use crate::error::{ClientError, Response, decode};
use crate::sse::{Frame, FrameReader};

/// The header a reconnecting stream sends with the id of the last event it received.
const LAST_EVENT_ID: &str = "last-event-id";

/// What following the log tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed {
    /// The stream was opened with no event to go on from: it tells what happens from here on, and
    /// nothing of what happened before.
    FromHere,
    /// The next event.
    Event(Box<Event>),
}

impl Client {
    /// `GET /v1/events/stream`: the log as it grows, after `after` (from the newest event on when
    /// `None`). A dropped or silent connection is reopened after a growing pause, with the id of
    /// the last event received, so nothing is missed or repeated. Each time it is opened with no
    /// event to go on from, it yields [`Followed::FromHere`] first: whoever reads the state after
    /// that misses nothing. The stream ends after yielding a refusal: a revoked token, a forbidden
    /// caller.
    pub fn events_stream(
        &self,
        after: Option<EventId>,
    ) -> impl Stream<Item = Result<Followed, ClientError>> + Send + 'static {
        let follow = Follow {
            client: self.clone(),
            last: after,
            body: None,
            reader: FrameReader::default(),
            frames: VecDeque::new(),
            pause: self.options.stream_backoff,
            ended: false,
        };
        stream::unfold(follow, Follow::next)
    }
}

/// The state of an event stream between two events.
struct Follow {
    client: Client,
    last: Option<EventId>,
    body: Option<BoxStream<'static, Result<Vec<u8>, reqwest::Error>>>,
    reader: FrameReader,
    frames: VecDeque<Frame>,
    pause: Duration,
    ended: bool,
}

/// What opening the stream came to.
enum Opened {
    Body(BoxStream<'static, Result<Vec<u8>, reqwest::Error>>),
    Retry,
    Refused(ClientError),
}

impl Follow {
    async fn next(mut self) -> Option<(Result<Followed, ClientError>, Self)> {
        if self.ended {
            return None;
        }
        loop {
            if let Some(frame) = self.frames.pop_front() {
                match serde_json::from_str::<Event>(&frame.data) {
                    Ok(event) => {
                        self.last = Some(event.id);
                        return Some((Ok(Followed::Event(Box::new(event))), self));
                    }
                    Err(error) => {
                        tracing::debug!(error = %error, "an event of the stream is not in a shape this client reads");
                        continue;
                    }
                }
            }
            let Some(body) = self.body.as_mut() else {
                match Self::open(&self.client, self.last).await {
                    Opened::Body(body) => {
                        self.body = Some(body);
                        self.pause = self.client.options.stream_backoff;
                        if self.last.is_none() {
                            return Some((Ok(Followed::FromHere), self));
                        }
                    }
                    Opened::Retry => self.wait().await,
                    Opened::Refused(error) => {
                        self.ended = true;
                        return Some((Err(error), self));
                    }
                }
                continue;
            };
            match body.next().await {
                Some(Ok(bytes)) => {
                    let frames = self.reader.push(&bytes);
                    self.frames.extend(frames);
                }
                Some(Err(error)) => {
                    tracing::debug!(error = %error, "the event stream broke; reopening it");
                    self.drop_connection();
                    self.wait().await;
                }
                None => {
                    self.drop_connection();
                    self.wait().await;
                }
            }
        }
    }

    fn drop_connection(&mut self) {
        self.body = None;
        self.reader = FrameReader::default();
    }

    async fn wait(&mut self) {
        tokio::time::sleep(self.pause).await;
        self.pause = (self.pause * 2).min(self.client.options.stream_backoff_max);
    }

    async fn open(client: &Client, last: Option<EventId>) -> Opened {
        let mut request = client
            .stream_http
            .get(client.server.route("/v1/events/stream"))
            .bearer_auth(client.token.expose())
            .header(ACCEPT, HeaderValue::from_static("text/event-stream"));
        if let Some(last) = last {
            request = request.header(LAST_EVENT_ID, last.get().to_string());
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                tracing::debug!(error = %error, "the event stream could not be opened");
                return Opened::Retry;
            }
        };
        let content_type = content_type(&response);
        let streaming = content_type
            .as_deref()
            .is_some_and(|value| value.starts_with("text/event-stream"));
        if response.status().is_success() && streaming {
            let body = response
                .bytes_stream()
                .map(|chunk| chunk.map(|bytes| bytes.to_vec()))
                .boxed();
            return Opened::Body(body);
        }
        let status = response.status().as_u16();
        let body = response.bytes().await.unwrap_or_default();
        let error = match decode::<AnyAnswer>(Response {
            server: client.server.as_str(),
            status,
            content_type: content_type.as_deref(),
            body: &body,
        }) {
            Ok(_) => ClientError::Unexpected {
                server: client.server.to_string(),
                status,
            },
            Err(error) => error,
        };
        if error.is_unavailable() && !matches!(error, ClientError::Outdated { .. }) {
            Opened::Retry
        } else {
            Opened::Refused(error)
        }
    }
}

/// Any JSON object: what a stream request answered instead of events.
#[derive(Deserialize)]
struct AnyAnswer {}
