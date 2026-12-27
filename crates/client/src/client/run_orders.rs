//! What a machine that listens for its member says to the server and asks of it.

use reqwest::Method;

use yw_domain::ids::RunOrderId;
use yw_domain::session::CheckoutToken;

use super::{Client, Empty};
use crate::api::{EndRunOrder, ListenRequest, RunOrdersGiven, TakeRunOrder};
use crate::error::ClientError;

impl Client {
    /// `PUT /v1/run-listeners/{checkout}`: says that a checkout on this machine listens for its
    /// member, and hears what the member asked of it. Said again, it changes nothing more.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that takes no orders; [`ClientError`].
    pub async fn listen_for_runs(
        &self,
        checkout: &CheckoutToken,
        listening: &ListenRequest,
    ) -> Result<RunOrdersGiven, ClientError> {
        let path = format!("/v1/run-listeners/{checkout}");
        let request = self.request(Method::PUT, &path).json(listening);
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `DELETE /v1/run-listeners/{checkout}`: says that a checkout listens no more. Said again, it
    /// changes nothing.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that takes no orders; [`ClientError`].
    pub async fn leave_run_listener(&self, checkout: &CheckoutToken) -> Result<(), ClientError> {
        let path = format!("/v1/run-listeners/{checkout}");
        let request = self.request(Method::DELETE, &path);
        let answer = self.send_repeatable::<Empty>(request).await;
        self.newer_route(answer).map(|Empty {}| ())
    }

    /// `POST /v1/run-orders/{id}/take`: a checkout takes an order before it carries it out. Taken
    /// again the same way, it changes nothing.
    ///
    /// # Errors
    /// [`ClientError::Conflict`] when the order is not this checkout's to take any more, or the run
    /// cannot begin; [`ClientError::Refused`] with status 404 when there is no such order;
    /// [`ClientError::ServerTooOld`] from a server that takes no orders; [`ClientError`].
    pub async fn take_run_order(
        &self,
        id: RunOrderId,
        take: &TakeRunOrder,
    ) -> Result<(), ClientError> {
        let path = format!("/v1/run-orders/{id}/take");
        let request = self.request(Method::POST, &path).json(take);
        let answer = self.send_repeatable::<Empty>(request).await;
        self.newer_route(answer).map(|Empty {}| ())
    }

    /// `POST /v1/run-orders/{id}/end`: a checkout says how an order ended. One that was carried out
    /// is gone, and said again it is [`ClientError::Refused`] with status 404.
    ///
    /// # Errors
    /// [`ClientError::Conflict`] for an order of another checkout; [`ClientError::Refused`] with
    /// status 404 when there is no such order; [`ClientError::ServerTooOld`] from a server that
    /// takes no orders; [`ClientError`].
    pub async fn end_run_order(
        &self,
        id: RunOrderId,
        end: &EndRunOrder,
    ) -> Result<(), ClientError> {
        let path = format!("/v1/run-orders/{id}/end");
        let request = self.request(Method::POST, &path).json(end);
        let answer = self.send_repeatable::<Empty>(request).await;
        self.newer_route(answer).map(|Empty {}| ())
    }
}
