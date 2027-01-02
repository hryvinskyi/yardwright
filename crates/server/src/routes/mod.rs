//! The handlers. Each one reads the request, calls one use case and writes its answer; none decides
//! anything the use cases decide, and none opens a transaction of its own: what an answer shows,
//! the handles of the members it names included, comes from the use case.

pub mod admin;
pub mod claims;
pub mod code;
pub mod dependencies;
pub mod documents;
pub mod edit_check;
pub mod escalations;
pub mod events;
pub mod files;
pub mod grants;
pub mod invitations;
pub mod item_batches;
pub mod item_qa;
pub mod item_work;
pub mod items;
pub mod labels;
pub mod live;
pub mod me;
pub mod members;
pub mod messages;
pub mod news;
pub mod notes;
pub mod notify;
pub mod pages;
pub mod project;
pub mod project_items;
pub mod proposals;
pub mod radar;
pub mod ready;
pub mod reports;
pub mod review;
pub mod run_asks;
pub mod run_changes;
pub mod run_listeners;
pub mod run_orders;
pub mod run_pictures;
pub mod run_questions;
pub mod run_reviewers;
pub mod run_setups;
pub mod run_steps;
pub mod run_words;
pub mod runs;
pub mod search;
pub mod sessions;
pub mod sign_in_tickets;
pub mod slots;
pub mod status;
pub mod texts;
pub mod threads;
pub mod tracker;
pub mod version;
pub mod word_pictures;
pub mod worktrees;

use axum::Json;
use serde::Serialize;

/// The answer of `GET /health`.
#[derive(Serialize)]
pub struct HealthAnswer {
    ok: bool,
}

/// `GET /health`: the process answers. It reads nothing and needs no token.
pub async fn health() -> Json<HealthAnswer> {
    Json(HealthAnswer { ok: true })
}
