//! What a member says to the agent of a run of theirs, and the run asking for it.

use reqwest::header::CONTENT_TYPE;
use reqwest::{Method, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::json;

use yw_domain::item::{FileName, SendingKey};
use yw_domain::run::RunKey;
use yw_domain::run::wishes::{TakesWithWords, WordsWish};
use yw_domain::run::words::{PictureKeys, RunWords, SaidToRun, WordPicture};

use super::{Client, Empty, Repeat};
use crate::api::{FileRemoved, NewRunWords};
use crate::error::ClientError;

/// How whoever `takes` so much with words says so: the server keeps words back from one that does not
/// take all that goes with them.
fn asking(takes: &TakesWithWords) -> Vec<(&'static str, String)> {
    let pictures = takes.pictures.then(|| ("pictures", true.to_string()));
    let wishes = (!takes.wishes.is_empty()).then(|| ("wishes", takes.wishes.to_string()));
    pictures.into_iter().chain(wishes).collect()
}

#[derive(Deserialize)]
struct Waiting {
    words: Option<SaidToRun>,
}

#[derive(Deserialize)]
struct SentPicture {
    picture: WordPicture,
}

impl Client {
    /// `PUT /v1/runs/{run}/words`: says something to the agent of a run of this member's, which hears
    /// it between two pieces of its work. Sent again, it changes nothing more.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no words; `picture_gone` for pictures
    /// that are not there or went with others; `run_words_not_understood`, `run_not_waiting`,
    /// `too_many_sessions`, `run_turn_unknown` and `run_files_moved` for a wish the run cannot do, or not
    /// now; [`ClientError`]. A server that
    /// knows no sessions of runs drops the wish without a word: ask [`Client::run_sessions_supported`]
    /// before.
    pub async fn say_to_run(&self, run: &RunKey, words: &NewRunWords) -> Result<(), ClientError> {
        #[derive(Serialize)]
        struct Said<'a> {
            key: &'a SendingKey,
            text: &'a RunWords,
            #[serde(skip_serializing_if = "Option::is_none")]
            instead_of: Option<&'a SendingKey>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pictures: Option<&'a [SendingKey]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            wish: Option<Option<&'a WordsWish>>,
        }
        let said = Said {
            key: &words.key,
            text: &words.text,
            instead_of: words.instead_of.as_ref(),
            pictures: words.pictures.as_ref().map(PictureKeys::all),
            wish: words.wish.as_ref().map(Option::as_ref),
        };
        let request = self.about_words(Method::PUT, run, "");
        self.words_changed(request.json(&said)).await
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
    /// down, for a caller that `takes` so much with it. Reading it leaves it theirs to change. Words
    /// that go with more than the caller takes do not wait for it.
    ///
    /// # Errors
    /// As [`Client::say_to_run`].
    pub async fn words_waiting_for(
        &self,
        run: &RunKey,
        takes: &TakesWithWords,
    ) -> Result<Option<SaidToRun>, ClientError> {
        let request = self.about_words(Method::GET, run, "");
        let answer = self.send(request.query(&asking(takes))).await;
        let waiting: Waiting = self.newer_route(answer)?;
        Ok(waiting.words)
    }

    /// `POST /v1/runs/{run}/words/take`: what waits for a run of this member's, for the process at
    /// its work, which `takes` so much with it: the same again until [`Client::run_wrote_down`] names it.
    /// Where it names the words it has `seen`, others that wait by now are not taken; a server that
    /// knows no sessions of runs answers with those all the same.
    ///
    /// # Errors
    /// As [`Client::say_to_run`].
    pub async fn take_run_words(
        &self,
        run: &RunKey,
        takes: &TakesWithWords,
        seen: Option<&SendingKey>,
    ) -> Result<Option<SaidToRun>, ClientError> {
        let request = self
            .about_words(Method::POST, run, "/take")
            .query(&asking(takes))
            .query(&seen.map(|key| [("key", key.as_str())]));
        let answer = self.send_repeatable(request).await;
        let waiting: Waiting = self.newer_route(answer)?;
        Ok(waiting.words)
    }

    /// `PUT /v1/runs/{run}/words/pictures/{key}`: sends a picture ahead of the words to a run of this
    /// member's that will name it. Sent again under its key, it is the one already kept. It may take
    /// longer than any other request:
    /// [`ClientOptions::for_files`](super::ClientOptions::for_files) holds the limits for it.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no pictures of words; `run_over`;
    /// `too_many_pictures`, `file_too_large` and `files_full`; `not_a_picture` for what it holds;
    /// `too_many_uploads` from a busy server; [`ClientError`].
    pub async fn send_word_picture(
        &self,
        run: &RunKey,
        key: &SendingKey,
        name: &FileName,
        content: Vec<u8>,
    ) -> Result<WordPicture, ClientError> {
        let request = self
            .about_picture(Method::PUT, run, key)
            .query(&[("name", name.as_str())])
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(content);
        let answer = self.exchange(request, Repeat::Keyed).await;
        let sent: SentPicture = self.newer_route(answer)?;
        Ok(sent.picture)
    }

    /// `DELETE /v1/runs/{run}/words/pictures/{key}`: takes back a picture that no words name, and
    /// answers whether there was one. One that words name stays.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no pictures of words; [`ClientError`].
    pub async fn take_back_word_picture(
        &self,
        run: &RunKey,
        key: &SendingKey,
    ) -> Result<bool, ClientError> {
        let request = self.about_picture(Method::DELETE, run, key);
        let answer = self.send_repeatable(request).await;
        let taken_back: FileRemoved = self.newer_route(answer)?;
        Ok(taken_back.removed)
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
        let request = self.about_picture(Method::GET, run, &picture.key);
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

    fn about_picture(&self, method: Method, run: &RunKey, key: &SendingKey) -> RequestBuilder {
        self.about_words(method, run, &format!("/pictures/{key}"))
    }

    async fn words_changed(&self, request: RequestBuilder) -> Result<(), ClientError> {
        let answer = self.send_repeatable::<Empty>(request).await;
        self.newer_route(answer).map(|Empty {}| ())
    }
}
