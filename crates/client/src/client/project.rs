//! The caller's project as a whole: how it looks, whether it stays, all of its items as one file, and
//! another project beside it.

use reqwest::Method;
use reqwest::header::{ACCEPT, HeaderValue};
use serde::Deserialize;
use serde::de::IgnoredAny;

use yw_domain::colour::Colour;
use yw_domain::project::ProjectName;

use super::{Answer, Client, Repeat, content_type};
use crate::api::{ChangeLook, KeptProject, Look, MadeProject, NewProject};
use crate::error::ClientError;

/// The media type of the table of a project's items.
const CSV: &str = "text/csv";

/// What of `GET /v1/me` tells how the project looks. An older server gives projects no colour.
#[derive(Deserialize)]
struct LooksAnswer {
    project: LooksNow,
}

#[derive(Deserialize)]
struct LooksNow {
    #[serde(default)]
    name: Option<ProjectName>,
    #[serde(default)]
    colour: Option<Colour>,
}

impl Client {
    /// `GET /v1/me`: how the caller's project looks now.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server whose projects have no look; [`ClientError`].
    pub async fn project_look(&self) -> Result<Look, ClientError> {
        let answer: LooksAnswer = self.send(self.request(Method::GET, "/v1/me")).await?;
        let LooksNow { name, colour } = answer.project;
        Ok(Look {
            name,
            colour: colour.ok_or_else(|| self.too_old())?,
        })
    }

    /// `PATCH /v1/admin/project`: gives the project another look, and answers the one it has then.
    ///
    /// # Errors
    /// `forbidden` unless the caller is an admin; `project_changed_meanwhile` when it does not look as
    /// the change says it did; [`ClientError::ServerTooOld`] from a server whose projects have no look;
    /// [`ClientError`].
    pub async fn change_look(&self, change: &ChangeLook) -> Result<Look, ClientError> {
        let request = self.request(Method::PATCH, "/v1/admin/project");
        self.newer_route(self.send_repeatable(request.json(change)).await)
    }

    /// `POST /v1/admin/project/keep`: takes the deletion of the project back.
    ///
    /// # Errors
    /// `forbidden` unless the caller is an admin; `project_being_erased` when it is too late;
    /// [`ClientError::ServerTooOld`] from a server that deletes no project; [`ClientError`].
    pub async fn keep_project(&self) -> Result<KeptProject, ClientError> {
        let request = self.request(Method::POST, "/v1/admin/project/keep");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/projects`: makes another project on the server, whose first admin the caller is. A lost
    /// sending is sent again, and its token then stands in for the one of the first.
    ///
    /// # Errors
    /// `forbidden` unless the caller is an admin, and on a server where only its operator makes
    /// projects; `project_exists`; [`ClientError::ServerTooOld`] from a server without the route;
    /// [`ClientError`].
    pub async fn make_project(&self, new: &NewProject) -> Result<MadeProject, ClientError> {
        let request = self.request(Method::POST, "/v1/projects").json(new);
        self.newer_route(self.exchange(request, Repeat::Keyed).await)
    }

    /// `GET /v1/project/items.csv`: every item of the project as a table, which the server sends while it
    /// reads. It may take as long as it needs, but may not fall silent.
    ///
    /// # Errors
    /// `forbidden` for an integration; `too_many_downloads` from a busy server;
    /// [`ClientError::ServerTooOld`] from a server without the route; [`ClientError`].
    pub async fn items_table(&self) -> Result<ItemsTable, ClientError> {
        let request = self
            .stream_http
            .get(self.server.route("/v1/project/items.csv"))
            .bearer_auth(self.token.expose())
            .header(ACCEPT, HeaderValue::from_static(CSV));
        let sent = request.send().await;
        let response = sent.map_err(|error| self.failed(&error))?;
        let status = response.status().as_u16();
        let content_type = content_type(&response);
        if status == 200 && content_type.as_deref().is_some_and(is_csv) {
            return Ok(ItemsTable {
                client: self.clone(),
                response,
            });
        }
        let body = response.bytes().await;
        let answer = Answer {
            status,
            content_type,
            body: body.map_err(|error| self.failed(&error))?.to_vec(),
        };
        let refused = self.newer_route(self.decoded::<IgnoredAny>(&answer)).err();
        Err(refused.unwrap_or_else(|| ClientError::Unexpected {
            server: self.server.to_string(),
            status,
        }))
    }
}

fn is_csv(content_type: &str) -> bool {
    let media_type = content_type.split(';').next().unwrap_or_default();
    media_type.trim().eq_ignore_ascii_case(CSV)
}

/// The table of a project's items, on its way.
#[derive(Debug)]
pub struct ItemsTable {
    client: Client,
    response: reqwest::Response,
}

impl ItemsTable {
    /// The next part of it; `None` once all of it came.
    ///
    /// # Errors
    /// [`ClientError`] when the connection broke off or fell silent: what came is not the whole table.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, ClientError> {
        let part = self.response.chunk().await;
        let part = part.map_err(|error| self.client.failed(&error))?;
        Ok(part.map(|bytes| bytes.to_vec()))
    }
}
