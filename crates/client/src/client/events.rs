//! The project's log, read page by page.

use reqwest::Method;
use serde::Serialize;

use yw_domain::ids::EventId;

use super::Client;
use crate::api::EventPage;
use crate::error::ClientError;

#[derive(Serialize)]
struct EventsQuery {
    after: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
}

impl Client {
    /// `GET /v1/events`: one page of the log after `after` (from the start when `None`), at most
    /// `limit` events (the server's page when `None`).
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn events(
        &self,
        after: Option<EventId>,
        limit: Option<usize>,
    ) -> Result<EventPage, ClientError> {
        let query = EventsQuery {
            after: after.map_or(0, EventId::get),
            limit,
        };
        self.send(self.request(Method::GET, "/v1/events").query(&query))
            .await
    }
}
