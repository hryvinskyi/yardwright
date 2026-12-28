//! The labels a project's members mark its items with.

use reqwest::Method;

use yw_domain::label::LabelName;

use super::{Client, Empty};
use crate::api::{LabelDeleted, Labels, SaveLabelRequest};
use crate::error::ClientError;

/// The labels of the project the token is for.
const LABELS: &str = "/v1/labels";

impl Client {
    /// `GET /v1/labels`: the project's labels, by name.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no labels; [`ClientError`].
    pub async fn labels(&self) -> Result<Labels, ClientError> {
        self.newer_route(self.send(self.request(Method::GET, LABELS)).await)
    }

    /// `PUT /v1/labels`: makes a label, or changes the one it takes the place of on every item
    /// that has it.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no labels; `label_name_taken` for a
    /// name another label has; `not_found` when the label to change is not there; [`ClientError`].
    pub async fn save_label(&self, label: &SaveLabelRequest) -> Result<(), ClientError> {
        let request = self.request(Method::PUT, LABELS).json(label);
        let answer = self.send::<Empty>(request).await;
        self.newer_route(answer).map(|Empty {}| ())
    }

    /// `DELETE /v1/labels`: deletes a label, and takes it off every item that has it.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no labels; [`ClientError`].
    pub async fn delete_label(&self, name: &LabelName) -> Result<LabelDeleted, ClientError> {
        let request = self.request(Method::DELETE, LABELS);
        let request = request.query(&[("name", name.as_str())]);
        self.newer_route(self.send(request).await)
    }
}
