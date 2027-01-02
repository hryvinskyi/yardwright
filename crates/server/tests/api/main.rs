//! The HTTP API through the real router over a real SQLite file: every route's answer and its
//! refusals, sign-in and its limit, tenancy, the error shape, and the event stream over a real
//! connection.

#[cfg(test)]
mod captured;
#[cfg(test)]
mod publisher;
#[cfg(test)]
mod support;

#[cfg(test)]
mod acks;
#[cfg(test)]
mod admin;
#[cfg(test)]
mod auth;
#[cfg(test)]
mod claims;
#[cfg(test)]
mod code_meaning;
#[cfg(test)]
mod code_publish;
#[cfg(test)]
mod code_read;
#[cfg(test)]
mod deliveries;
#[cfg(test)]
mod documents;
#[cfg(test)]
mod edit_check;
#[cfg(test)]
mod enter;
#[cfg(test)]
mod events;
#[cfg(test)]
mod files;
#[cfg(test)]
mod grants;
#[cfg(test)]
mod handover;
#[cfg(test)]
mod invitations;
#[cfg(test)]
mod item_contract;
#[cfg(test)]
mod item_qa;
#[cfg(test)]
mod items;
#[cfg(test)]
mod join;
#[cfg(test)]
mod knowledge_search;
#[cfg(test)]
mod labels;
#[cfg(test)]
mod live;
#[cfg(test)]
mod mail_sign_in;
#[cfg(test)]
mod moved_projects;
#[cfg(test)]
mod news;
#[cfg(test)]
mod notes;
#[cfg(test)]
mod notify;
#[cfg(test)]
mod older_callers;
#[cfg(test)]
mod people;
#[cfg(test)]
mod project;
#[cfg(test)]
mod project_items;
#[cfg(test)]
mod proposals;
#[cfg(test)]
mod radar;
#[cfg(test)]
mod ready;
#[cfg(test)]
mod reports;
#[cfg(test)]
mod review;
#[cfg(test)]
mod roles;
#[cfg(test)]
mod run_asks;
#[cfg(test)]
mod run_changes;
#[cfg(test)]
mod run_claims;
#[cfg(test)]
mod run_list;
#[cfg(test)]
mod run_orders;
#[cfg(test)]
mod run_pictures;
#[cfg(test)]
mod run_setups;
#[cfg(test)]
mod run_words;
#[cfg(test)]
mod runs;
#[cfg(test)]
mod search;
#[cfg(test)]
mod sessions;
#[cfg(test)]
mod similar;
#[cfg(test)]
mod slots;
#[cfg(test)]
mod stream;
#[cfg(test)]
mod tenancy;
#[cfg(test)]
mod texts;
#[cfg(test)]
mod threads;
#[cfg(test)]
mod tracker_forge;
#[cfg(test)]
mod tracker_ingest;
#[cfg(test)]
mod tracker_publish;
#[cfg(test)]
mod tracker_tokens;
#[cfg(test)]
mod tracker_worker;
#[cfg(test)]
mod transport;
#[cfg(test)]
mod ui;
#[cfg(test)]
mod ui_areas;
#[cfg(test)]
mod ui_candidates;
#[cfg(test)]
mod ui_claims;
#[cfg(test)]
mod ui_files;
#[cfg(test)]
mod ui_impact;
#[cfg(test)]
mod ui_inbox;
#[cfg(test)]
mod ui_item;
#[cfg(test)]
mod ui_kanban;
#[cfg(test)]
mod ui_news;
#[cfg(test)]
mod ui_now;
#[cfg(test)]
mod ui_queue;
#[cfg(test)]
mod ui_search;
#[cfg(test)]
mod ui_shell;
#[cfg(test)]
mod ui_support;
#[cfg(test)]
mod versions;
#[cfg(test)]
mod wide;
#[cfg(test)]
mod word_pictures;
#[cfg(test)]
mod worktrees;
