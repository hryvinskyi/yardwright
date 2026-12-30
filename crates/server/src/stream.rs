//! The event stream: a project's log sent to one follower as server-sent events.
//!
//! The stream reads the log from the store by cursor, one page at a time, through the follower's
//! own use case, so each page holds only what that follower may see and no transaction stays open
//! between pages. The notifier only wakes it: a wake-up for the follower's project with an event
//! past its cursor makes it read again, a lost or lagged wake-up costs nothing but a read. It reads
//! a page only when the connection has taken every frame of the one before, so a slow reader holds
//! one page of frames at most; a member may hold a few streams open and the service a bounded
//! number in all. While there is nothing to send it says at a fixed interval that it is open, so idle
//! proxies keep the connection: in a comment line, and to a browser in an event, since a script is
//! told of no comment. It ends when the server shuts down, when the follower's token
//! stops working, when the browser session a browser's stream was opened with ends, or when the
//! store fails.

mod places;
mod shutdown;

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, broadcast};
use tokio::time::{Interval, MissedTickBehavior};

use yw_app::use_cases::{EventCursor, FollowPage, UseCases};
use yw_app::{Actor, AppError};
use yw_domain::ids::EventId;

use crate::adapters::{BroadcastNotifier, Wakeup};
use crate::error::ApiError;
use crate::views::EventView;

pub use places::{MemberSlot, OpenPerMember};
pub use shutdown::{Shutdown, StopSignal};

/// The comment a stream sends while there is nothing to send.
pub const HEARTBEAT: &str = ": keep-alive\n\n";

/// What a browser's stream sends in its place, and as soon as it is open: an event of its own name, which
/// a script hears. It has no id, so the browser goes on from the last event of the log it saw.
pub const ALIVE: &str = "event: alive\ndata: 1\n\n";

/// How often an idle stream of a browser sends [`ALIVE`]. The pages open a stream anew that brought nothing
/// for longer than this (`SILENCE_MS` in `web/src/connection.js`).
const BROWSER_HEARTBEAT: Duration = Duration::from_secs(10);

/// How a stream paces itself and how many may be open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamOptions {
    /// How often an idle stream sends [`HEARTBEAT`].
    pub heartbeat: Duration,
    /// How often an idle stream of a browser sends [`ALIVE`].
    pub browser_heartbeat: Duration,
    /// How many streams may be open at once; one more is refused until another closes.
    pub max_open: usize,
    /// How many of them one member may hold open.
    pub max_per_member: usize,
    /// How many events one read of the log takes at most.
    pub page: usize,
}

impl Default for StreamOptions {
    fn default() -> Self {
        Self {
            heartbeat: Duration::from_secs(25),
            browser_heartbeat: BROWSER_HEARTBEAT,
            max_open: 128,
            max_per_member: 8,
            page: 25,
        }
    }
}

/// What the routes of the event stream share: the wake-ups, the shutdown, the pace, and the count
/// of open streams, in all and per member.
#[derive(Debug, Clone)]
pub struct EventStreams {
    notifier: Arc<BroadcastNotifier>,
    stop: StopSignal,
    options: StreamOptions,
    open: Arc<Semaphore>,
    per_member: Arc<OpenPerMember>,
}

impl EventStreams {
    /// Streams woken by this notifier and ended by this signal.
    pub fn new(notifier: Arc<BroadcastNotifier>, stop: StopSignal, options: StreamOptions) -> Self {
        Self {
            notifier,
            stop,
            options,
            open: Arc::new(Semaphore::new(options.max_open.max(1))),
            per_member: Arc::new(OpenPerMember::default()),
        }
    }

    /// Opens a stream for the actor from `from`. The stream is subscribed to wake-ups before its
    /// first read, so nothing appended after that read goes unnoticed.
    ///
    /// # Errors
    /// `too_many_streams` when the member holds as many streams open as one member may, or the
    /// service as many as it allows; the answer for the use case's refusal of the first read
    /// (`forbidden` for an integration).
    pub async fn open(
        &self,
        app: Arc<UseCases>,
        actor: Actor,
        from: EventCursor,
    ) -> Result<Response, ApiError> {
        self.open_with(app, actor, from, None).await
    }

    /// Opens a stream for the browser signed in with the session of this secret. Before every read
    /// after the first, the session is resolved again, so the stream ends at its next read once the
    /// browser signed out or its session ended.
    ///
    /// # Errors
    /// As [`EventStreams::open`].
    pub async fn open_for_browser(
        &self,
        app: Arc<UseCases>,
        actor: Actor,
        from: EventCursor,
        session_secret: String,
    ) -> Result<Response, ApiError> {
        self.open_with(app, actor, from, Some(session_secret)).await
    }

    async fn open_with(
        &self,
        app: Arc<UseCases>,
        actor: Actor,
        from: EventCursor,
        browser: Option<String>,
    ) -> Result<Response, ApiError> {
        let slot = self
            .per_member
            .take(actor.project, actor.member, self.options.max_per_member)
            .ok_or_else(|| ApiError::too_many_member_streams(self.options.max_per_member))?;
        let permit = self
            .open
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError::too_many_streams())?;
        let wakeups = self.notifier.subscribe();
        let first = app
            .follow_events
            .execute(&actor, from, self.options.page)
            .await?;
        let opened = tokio::time::Instant::now();
        let mut heartbeat = if browser.is_some() {
            tokio::time::interval_at(opened, self.options.browser_heartbeat)
        } else {
            tokio::time::interval_at(opened + self.options.heartbeat, self.options.heartbeat)
        };
        heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut follower = Follower {
            app,
            actor,
            cursor: EventCursor::Start,
            pending: VecDeque::new(),
            more: false,
            wakeups,
            stop: self.stop.clone(),
            heartbeat,
            page: self.options.page,
            browser,
            _permit: permit,
            _slot: slot,
        };
        follower.take(first);
        let body = Body::from_stream(futures_util::stream::unfold(follower, Follower::next));
        Ok(response(body))
    }
}

/// The answer that carries a stream: `text/event-stream`, never cached or transformed on the way.
fn response(body: Body) -> Response {
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/event-stream"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache, no-transform"),
            ),
            (
                header::HeaderName::from_static("x-accel-buffering"),
                HeaderValue::from_static("no"),
            ),
        ],
        body,
    )
        .into_response()
}

/// One event as a server-sent event: its id, then its JSON as `data` lines, then a blank line.
/// A line break inside the data starts another `data` line, so no text can end the event early.
pub fn frame(id: EventId, data: &str) -> String {
    let mut text = format!("id: {id}\n");
    for line in data.split(['\n', '\r']) {
        text.push_str("data: ");
        text.push_str(line);
        text.push('\n');
    }
    text.push('\n');
    text
}

/// Whether a wake-up says something the follower has not read yet was appended to its log.
pub fn is_news(wakeup: Wakeup, actor: &Actor, read_up_to: Option<EventId>) -> bool {
    wakeup.project == actor.project && read_up_to < Some(wakeup.last)
}

/// One open stream.
struct Follower {
    app: Arc<UseCases>,
    actor: Actor,
    cursor: EventCursor,
    pending: VecDeque<Bytes>,
    more: bool,
    wakeups: broadcast::Receiver<Wakeup>,
    stop: StopSignal,
    heartbeat: Interval,
    page: usize,
    /// The secret of the browser session the stream was opened with, re-checked before each read.
    browser: Option<String>,
    _permit: OwnedSemaphorePermit,
    _slot: MemberSlot,
}

impl Follower {
    /// The next frame to send, or `None` when the stream ends.
    async fn next(mut self) -> Option<(Result<Bytes, Infallible>, Self)> {
        loop {
            if let Some(frame) = self.pending.pop_front() {
                return Some((Ok(frame), self));
            }
            if self.more {
                self.read().await.ok()?;
                continue;
            }
            tokio::select! {
                biased;
                () = self.stop.stopped() => return None,
                woken = self.wakeups.recv() => match woken {
                    Ok(wakeup) => {
                        self.more = is_news(wakeup, &self.actor, self.read_up_to());
                    }
                    Err(RecvError::Lagged(_)) => self.more = true,
                    Err(RecvError::Closed) => return None,
                },
                _ = self.heartbeat.tick() => {
                    let word = if self.browser.is_some() { ALIVE } else { HEARTBEAT };
                    return Some((Ok(Bytes::from_static(word.as_bytes())), self));
                }
            }
        }
    }

    /// The id of the last event read, if any was.
    fn read_up_to(&self) -> Option<EventId> {
        match self.cursor {
            EventCursor::After(id) => Some(id),
            EventCursor::Start | EventCursor::Latest => None,
        }
    }

    /// Reads the next page into the frames to send, once the browser session it was opened with,
    /// if any, still resolves.
    async fn read(&mut self) -> Result<(), AppError> {
        if let Some(secret) = &self.browser
            && let Err(error) = self.app.resolve_ui_session.execute(secret).await
        {
            if matches!(error, AppError::Unauthorized) {
                tracing::info!("an event stream ended: its browser session ended");
            } else {
                tracing::error!(code = error.code(), error = ?error, "an event stream failed");
            }
            return Err(error);
        }
        match self
            .app
            .follow_events
            .execute(&self.actor, self.cursor, self.page)
            .await
        {
            Ok(page) => {
                self.take(page);
                Ok(())
            }
            Err(error) => {
                if matches!(error, AppError::Unauthorized | AppError::Forbidden) {
                    tracing::info!(
                        code = error.code(),
                        "an event stream ended: its member may no longer read it as they opened it"
                    );
                } else {
                    tracing::error!(code = error.code(), error = ?error, "an event stream failed");
                }
                Err(error)
            }
        }
    }

    /// Queues a page's events as frames and moves the cursor past it.
    fn take(&mut self, page: FollowPage) {
        for followed in page.events {
            let id = followed.event.event.id;
            match serde_json::to_string(&EventView::followed(followed)) {
                Ok(data) => self.pending.push_back(Bytes::from(frame(id, &data))),
                Err(error) => {
                    tracing::error!(event = %id, error = %error, "an event could not be written");
                }
            }
        }
        self.cursor = page.next.map_or(EventCursor::Start, EventCursor::After);
        self.more = page.more;
    }
}

#[cfg(test)]
mod tests {
    use yw_app::token::TokenHash;
    use yw_domain::ids::{MemberId, ProjectId};
    use yw_domain::member::Role;

    use super::*;

    #[test]
    fn an_event_is_its_id_then_its_data_then_a_blank_line() {
        assert_eq!(
            frame(EventId(42), r#"{"kind":"claimed"}"#),
            "id: 42\ndata: {\"kind\":\"claimed\"}\n\n"
        );
    }

    #[test]
    fn a_line_break_in_the_data_cannot_end_the_event() {
        let framed = frame(EventId(7), "first\n\nid: 99\r\nlast");
        assert_eq!(
            framed,
            "id: 7\ndata: first\ndata: \ndata: id: 99\ndata: \ndata: last\n\n"
        );
        assert_eq!(framed.matches("\n\n").count(), 1);
        assert!(framed.ends_with("\n\n"));
    }

    #[test]
    fn the_heartbeat_is_a_comment() {
        assert!(HEARTBEAT.starts_with(':'));
        assert!(HEARTBEAT.ends_with("\n\n"));
        assert_eq!(HEARTBEAT.matches('\n').count(), 2);
    }

    #[test]
    fn only_a_wake_up_past_the_cursor_in_the_own_project_is_news() {
        let actor = Actor {
            project: ProjectId(1),
            member: MemberId(2),
            role: Role::Member,
            token: TokenHash::new("h".to_owned()),
        };
        let wakeup = |project, last| Wakeup {
            project: ProjectId(project),
            last: EventId(last),
        };
        assert!(is_news(wakeup(1, 5), &actor, None));
        assert!(is_news(wakeup(1, 5), &actor, Some(EventId(4))));
        assert!(!is_news(wakeup(1, 5), &actor, Some(EventId(5))));
        assert!(!is_news(wakeup(1, 5), &actor, Some(EventId(9))));
        assert!(!is_news(wakeup(2, 50), &actor, Some(EventId(4))));
    }

    #[test]
    fn a_member_holds_up_to_the_limit_and_a_closed_stream_frees_a_place() {
        let open = Arc::new(OpenPerMember::default());
        let (project, alice, bob) = (ProjectId(1), MemberId(2), MemberId(3));
        let mut held: Vec<MemberSlot> = (0..3)
            .map(|_| open.take(project, alice, 3).unwrap())
            .collect();
        assert!(open.take(project, alice, 3).is_none());
        assert_eq!(open.count(project, alice), 3);
        let bobs = open.take(project, bob, 3).unwrap();
        assert!(open.take(ProjectId(9), alice, 3).is_some());
        held.pop();
        assert_eq!(open.count(project, alice), 2);
        held.push(open.take(project, alice, 3).unwrap());
        drop(held);
        drop(bobs);
        assert_eq!(open.members(), 0);
        assert!(open.take(project, alice, 0).is_none());
        assert_eq!(open.members(), 0);
    }

    #[tokio::test]
    async fn a_stop_signal_resolves_once_given_and_for_late_waiters_too() {
        let shutdown = Shutdown::new();
        let mut early = shutdown.signal();
        let waiting = tokio::spawn(async move { early.stopped().await });
        shutdown.stop();
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .unwrap()
            .unwrap();
        let mut late = shutdown.signal();
        tokio::time::timeout(Duration::from_secs(5), late.stopped())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_dropped_shutdown_stops_nothing() {
        let shutdown = Shutdown::new();
        let mut signal = shutdown.signal();
        drop(shutdown);
        let waited = tokio::time::timeout(Duration::from_millis(50), signal.stopped()).await;
        assert!(waited.is_err());
    }
}
