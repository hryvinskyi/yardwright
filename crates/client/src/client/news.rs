//! Which items a member follows, and the news of them.

use std::collections::BTreeSet;

use reqwest::Method;
use serde_json::{Value, json};

use yw_domain::ids::{EventId, ItemId};

use super::{Client, Empty};
use crate::api::{Following, News};
use crate::error::ClientError;

impl Client {
    /// `PUT` or `DELETE /v1/items/{id}/follow`: makes the member follow the item, or no longer.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server where nobody follows an item; [`ClientError`].
    pub async fn follow(&self, item: ItemId, following: bool) -> Result<Following, ClientError> {
        let method = if following {
            Method::PUT
        } else {
            Method::DELETE
        };
        let request = self.request(method, &format!("/v1/items/{item}/follow"));
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `GET /v1/news`: what others did to the items the member follows, newest first; when `unread`,
    /// only what they have not read.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no news; [`ClientError`].
    pub async fn news(&self, unread: bool) -> Result<News, ClientError> {
        let request = self.request(Method::GET, "/v1/news");
        let request = request.query(&[("unread", unread)]);
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/news/read`: marks the news up to the event `through` as read.
    ///
    /// # Errors
    /// As [`Client::news`].
    pub async fn read_news_through(&self, through: EventId) -> Result<(), ClientError> {
        self.mark_news(&json!({"through": through})).await
    }

    /// `POST /v1/news/read`: marks these pieces of news as read, no more than a list holds.
    ///
    /// # Errors
    /// As [`Client::news`].
    pub async fn read_news(&self, events: &BTreeSet<EventId>) -> Result<(), ClientError> {
        self.mark_news(&json!({"events": events})).await
    }

    async fn mark_news(&self, which: &Value) -> Result<(), ClientError> {
        let request = self.request(Method::POST, "/v1/news/read");
        let request = request.json(which);
        let answer = self.send_repeatable::<Empty>(request).await;
        self.newer_route(answer).map(|Empty {}| ())
    }
}
