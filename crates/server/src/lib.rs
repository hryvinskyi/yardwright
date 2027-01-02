//! HTTP API and composition root of the server.
//!
//! The routes translate HTTP to the use cases of `yw-app` and back: they parse what a request
//! carries into the values the use cases take, call one use case, and write its answer or refusal
//! as JSON. They decide nothing the use cases decide.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

pub mod adapters;
pub mod auth;
pub mod cli;
pub mod client_ip;
pub mod code_answer;
pub mod code_graphs;
pub mod commands;
pub mod config;
pub mod csv;
pub mod database_file;
pub mod deadline;
pub mod error;
pub mod fields;
pub mod file_answer;
pub mod file_traffic;
pub mod gathering;
pub mod gzip;
#[cfg(test)]
mod gzip_tests;
pub mod hold;
pub mod http;
pub mod incoming;
pub mod indexing;
pub mod joint_texts;
pub mod knowledge;
pub mod live;
pub mod meaning;
pub mod notifier;
pub mod notify;
pub mod percent;
pub mod pieces;
pub mod rate_limit;
pub mod relinking;
pub mod restore;
pub mod retention;
pub mod routes;
pub mod serve;
pub mod snapshot;
mod state;
pub mod stream;
pub mod sweep;
pub mod token_key;
pub mod tracker_reading;
pub mod tracker_worker;
pub mod ui;
pub mod versions;
pub mod views;
