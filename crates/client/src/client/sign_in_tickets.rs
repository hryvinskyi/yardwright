//! Signing a browser in as the caller.

use reqwest::Method;
use url::form_urlencoded;

use super::Client;
use crate::api::SignInTicket;
use crate::error::ClientError;

impl Client {
    /// `POST /v1/sign-in-tickets`: a ticket that signs a browser in as the caller, once.
    ///
    /// # Errors
    /// `forbidden` for an integration; [`ClientError::ServerTooOld`] from a server that issues none;
    /// [`ClientError`].
    pub async fn sign_in_ticket(&self) -> Result<SignInTicket, ClientError> {
        let request = self.request(Method::POST, "/v1/sign-in-tickets");
        self.newer_route(self.send(request).await)
    }

    /// The link a browser is signed in by with a ticket; it leads to `page`, a path of this server such
    /// as `/ui/kanban`. What follows the `#` stays in the browser.
    pub fn sign_in_link(&self, ticket: &SignInTicket, page: &str) -> String {
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("next", page)
            .finish();
        let secret = ticket.ticket.expose();
        self.server.route(&format!("/ui/enter?{query}#{secret}"))
    }
}
