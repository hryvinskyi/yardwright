//! What a member says to the agent of a run of theirs, and the run asking for it.

use reqwest::{Method, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::json;

use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::run::words::{SaidToRun, WordPicture};

use super::{Client, Empty};
use crate::error::ClientError;

/// Says that the caller gives an agent the pictures too: the server keeps words with a picture back
/// from one that does not say so.
const WITH_PICTURES: [(&str, bool); 1] = [("pictures", true)];

#[derive(Deserialize)]
struct Waiting {
    words: Option<SaidToRun>,
}

impl Client {
    /// `PUT /v1/runs/{run}/words`: says something to the agent of a run of this member's, which hears
    /// it between two pieces of its work. It takes the place of the words `instead_of` names. Sent
    /// again, it changes nothing more.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no words; [`ClientError`].
    pub async fn say_to_run(
        &self,
        run: &RunKey,
        said: &SaidToRun,
        instead_of: Option<&SendingKey>,
    ) -> Result<(), ClientError> {
        #[derive(Serialize)]
        struct Said<'a> {
            #[serde(flatten)]
            said: &'a SaidToRun,
            #[serde(skip_serializing_if = "Option::is_none")]
            instead_of: Option<&'a SendingKey>,
        }
        let request = self.about_words(Method::PUT, run, "");
        self.words_changed(request.json(&Said { said, instead_of }))
            .await
    }

    /// `DELETE /v1/runs/{run}/words`: takes back what was said under `key`. Sent again, it changes
    /// nothing more.
    ///
    /// # Errors
    /// As [`Client::say_to_run`].
    pub async fn take_back_from_run(
        &self,
        run: &RunKey,
        key: &SendingKey,
    ) -> Result<(), ClientError> {
        let request = self.about_words(Method::DELETE, run, "");
        self.words_changed(request.query(&[("key", key.as_str())]))
            .await
    }

    /// `GET /v1/runs/{run}/words`: what was said to a run of this member's and it has not written
    /// down, with the pictures that go with it. Reading it leaves it theirs to change.
    ///
    /// # Errors
    /// As [`Client::say_to_run`].
    pub async fn words_waiting_for(&self, run: &RunKey) -> Result<Option<SaidToRun>, ClientError> {
        let request = self.about_words(Method::GET, run, "");
        let answer = self.send(request.query(&WITH_PICTURES)).await;
        let waiting: Waiting = self.newer_route(answer)?;
        Ok(waiting.words)
    }

    /// `POST /v1/runs/{run}/words/take`: what waits for a run of this member's, for the process at
    /// its work: the same again until [`Client::run_wrote_down`] names it.
    ///
    /// # Errors
    /// As [`Client::say_to_run`].
    pub async fn take_run_words(&self, run: &RunKey) -> Result<Option<SaidToRun>, ClientError> {
        let request = self
            .about_words(Method::POST, run, "/take")
            .query(&WITH_PICTURES);
        let answer = self.send_repeatable(request).await;
        let waiting: Waiting = self.newer_route(answer)?;
        Ok(waiting.words)
    }

    /// `GET /v1/runs/{run}/words/pictures/{key}`: what a picture holds that goes with words to a run of
    /// this member's. It may take longer than any other request:
    /// [`ClientOptions::for_files`](super::ClientOptions::for_files) holds the limits for it.
    ///
    /// # Errors
    /// `not_found` when it is there no more; [`ClientError::ServerTooOld`] from a server that keeps no
    /// pictures of words; [`ClientError::Unexpected`] for an answer of another length than the
    /// picture's; [`ClientError`].
    pub async fn run_word_picture(
        &self,
        run: &RunKey,
        picture: &WordPicture,
    ) -> Result<Vec<u8>, ClientError> {
        let rest = format!("/pictures/{}", picture.key.as_str());
        let request = self.about_words(Method::GET, run, &rest);
        self.whole_body(request, picture.size).await
    }

    /// `POST /v1/runs/{run}/words/heard`: the run has written down the words sent under `key`.
    ///
    /// # Errors
    /// As [`Client::say_to_run`].
    pub async fn run_wrote_down(&self, run: &RunKey, key: &SendingKey) -> Result<(), ClientError> {
        let request = self.about_words(Method::POST, run, "/heard");
        self.words_changed(request.json(&json!({"key": key}))).await
    }

    fn about_words(&self, method: Method, run: &RunKey, rest: &str) -> RequestBuilder {
        self.request(method, &format!("/v1/runs/{run}/words{rest}"))
    }

    async fn words_changed(&self, request: RequestBuilder) -> Result<(), ClientError> {
        let answer = self.send_repeatable::<Empty>(request).await;
        self.newer_route(answer).map(|Empty {}| ())
    }
}
