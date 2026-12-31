//! The routes that carry a file between a signed-in browser and the service: `POST
//! /ui/api/items/{id}/files` takes one in, `GET /ui/files/{item}/{file}` is the address the pages show
//! and save it at, and `GET /ui/runs/{run}/pictures/{sha256}` that of a picture of a run's story. `PUT
//! /ui/api/runs/{run}/words/pictures/{key}` takes a picture for the agent of a run, `DELETE` takes it
//! back, and `GET /ui/runs/{run}/words/pictures/{key}` is its address. `GET /ui/api/project/items.csv` and
//! `items.json` give every item of the project as one file.
//!
//! They stand apart from the pages' routes: a file takes longer than a page may, and it is served
//! under the headers of [`crate::file_answer`], never under a page's, whose policy lets a script of
//! this service run.

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::{Router, middleware};

use yw_domain::ids::{FileId, ItemId};
use yw_domain::run::RunKey;
use yw_domain::run::view::PictureDigest;

use crate::error::ApiError;
use crate::http::AppState;
use crate::routes::files::{attach, file_of, serve_file};
use crate::routes::project_items;
use crate::routes::run_pictures::{picture_of, serve_picture};
use crate::routes::word_pictures::{remove, send, serve_word_picture, word_picture_of};
use crate::ui::api::admit;
use crate::ui::session::FileReader;

/// The routes.
pub fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/ui/api/items/{id}/files", post(attach))
        .route(
            "/ui/api/runs/{run}/words/pictures/{key}",
            put(send).delete(remove),
        )
        .route("/ui/api/project/items.csv", get(project_items::table))
        .route("/ui/api/project/items.json", get(project_items::document))
        .route_layer(middleware::from_fn_with_state(state, admit))
        .route("/ui/files/{item}/{file}", get(open))
        .route("/ui/runs/{run}/pictures/{sha256}", get(open_picture))
        .route(
            "/ui/runs/{run}/words/pictures/{key}",
            get(open_word_picture),
        )
}

/// The address of a file.
pub(in crate::ui) fn file_href(item: ItemId, file: FileId) -> String {
    format!("/ui/files/{item}/{file}")
}

/// The address of a picture that the story of a run names.
pub(in crate::ui) fn picture_href(run: &RunKey, sha256: &PictureDigest) -> String {
    format!("/ui/runs/{run}/pictures/{sha256}")
}

async fn open(
    State(state): State<AppState>,
    FileReader(actor): FileReader,
    path: Result<Path<(String, String)>, PathRejection>,
    asked: HeaderMap,
) -> Result<Response, ApiError> {
    serve_file(&state, &actor, file_of(path)?, &asked).await
}

async fn open_picture(
    State(state): State<AppState>,
    FileReader(actor): FileReader,
    path: Result<Path<(String, String)>, PathRejection>,
    asked: HeaderMap,
) -> Result<Response, ApiError> {
    serve_picture(&state, &actor, picture_of(path)?, &asked).await
}

async fn open_word_picture(
    State(state): State<AppState>,
    FileReader(actor): FileReader,
    path: Result<Path<(String, String)>, PathRejection>,
    asked: HeaderMap,
) -> Result<Response, ApiError> {
    serve_word_picture(&state, &actor, word_picture_of(path)?, &asked).await
}
