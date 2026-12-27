//! Conversations: their messages, and who read and acknowledged them.

use reqwest::Method;
use serde::Serialize;

use yw_domain::ids::{ItemId, MessageId, SessionId, ThreadId};

use super::{Client, DeliverBody, Empty};
use crate::api::{
    Acked, Delivered, Inbox, InboxRequest, MarkedRead, MessageStatus, PostMessage, Posted,
    ReadTogether, ReadTogetherBody, StartThread, StartThreadBody, Started, ThreadDeleted,
    ThreadDetail, Threads,
};
use crate::error::ClientError;

#[derive(Serialize)]
struct ThreadsQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<ItemId>,
}

impl Client {
    /// `POST /v1/threads`: starts a thread with its first message.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn start_thread(&self, start: &StartThread) -> Result<Started, ClientError> {
        self.send(
            self.request(Method::POST, "/v1/threads")
                .json(&StartThreadBody::of(start)),
        )
        .await
    }

    /// `POST /v1/threads/{id}/messages`: posts to a thread.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn post_message(
        &self,
        thread: ThreadId,
        message: &PostMessage,
    ) -> Result<Posted, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/threads/{thread}/messages"))
                .json(message),
        )
        .await
    }

    /// `GET /v1/threads`: the threads the caller may read, newest activity first; only those about
    /// `item`, when given.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn threads(&self, item: Option<ItemId>) -> Result<Threads, ClientError> {
        self.send(
            self.request(Method::GET, "/v1/threads")
                .query(&ThreadsQuery { item }),
        )
        .await
    }

    /// `GET /v1/inbox`: the threads waiting for the caller — only those with unread messages when
    /// asked — and, when asked, the messages awaiting their acknowledgement.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn inbox(&self, asked: InboxRequest) -> Result<Inbox, ClientError> {
        self.send(self.request(Method::GET, "/v1/inbox").query(&asked))
            .await
    }

    /// `POST /v1/messages/{id}/ack`: acknowledges a message the caller was sent.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn ack(&self, message: MessageId) -> Result<Acked, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/messages/{message}/ack"))
                .json(&Empty {}),
        )
        .await
    }

    /// `POST /v1/messages/{id}/deliver`: claims the delivery of a message to the agent of the
    /// caller's session `session`; the first of their sessions to claim it wins.
    ///
    /// # Errors
    /// A `delivered` refusal when one of the caller's sessions claimed it before; [`ClientError`].
    pub async fn deliver_message(
        &self,
        message: MessageId,
        session: SessionId,
    ) -> Result<Delivered, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/messages/{message}/deliver"))
                .json(&DeliverBody {
                    session_id: session,
                    until: None,
                }),
        )
        .await
    }

    /// `GET /v1/messages/{id}/status`: who read and acknowledged a message the caller wrote.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn message_status(&self, message: MessageId) -> Result<MessageStatus, ClientError> {
        self.send(self.request(Method::GET, &format!("/v1/messages/{message}/status")))
            .await
    }

    /// `GET /v1/threads/{id}`: a thread with its messages. Reading does not mark it read.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn thread(&self, thread: ThreadId) -> Result<ThreadDetail, ClientError> {
        self.send(self.request(Method::GET, &format!("/v1/threads/{thread}")))
            .await
    }

    /// `POST /v1/threads/{id}/read`: marks a thread read.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn mark_read(&self, thread: ThreadId) -> Result<MarkedRead, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/threads/{thread}/read"))
                .json(&Empty {}),
        )
        .await
    }

    /// `POST /v1/threads/read`: marks read together every message yw wrote, or every message
    /// about a work item, that the caller may read.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn mark_read_together(&self, which: ReadTogether) -> Result<MarkedRead, ClientError> {
        self.send(
            self.request(Method::POST, "/v1/threads/read")
                .json(&ReadTogetherBody::of(which)),
        )
        .await
    }

    /// `DELETE /v1/admin/threads/{id}`: deletes a conversation with every message in it.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn delete_thread(&self, thread: ThreadId) -> Result<ThreadDeleted, ClientError> {
        self.send(self.request(Method::DELETE, &format!("/v1/admin/threads/{thread}")))
            .await
    }
}
