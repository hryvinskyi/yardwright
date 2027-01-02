//! What a project's move does with each table of the schema, and which of them hold rows of a
//! project at all.

use yw_app::ports::PULLS_CURSOR;

/// What a move does with the rows of a table.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Handling {
    /// The project's rows move, under its new id; the columns named change too.
    Carried(&'static [(&'static str, Change)]),
    /// Nothing of it moves.
    LeftBehind,
    /// None of its rows is kept for a project: they are the projects themselves, what the database
    /// keeps about itself, or an index filled and emptied with the table it is of.
    OfNoProject,
}

/// What becomes of a column of a row that moves.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Change {
    /// An id of the table named, unique in the whole database: it is counted on from the highest
    /// id that table ever gave out where the row arrives.
    CountedOn(&'static str),
    /// Such an id of the table `ids_of`, kept as text and only in the rows whose column
    /// `told_by` holds `value`. What the other rows keep there is no id, whatever it looks like,
    /// and stays as it is; so does a text in these rows that no id is written as.
    CountedOnAsText {
        ids_of: &'static str,
        told_by: &'static str,
        value: &'static str,
    },
    /// An id nothing refers to: the table the row arrives in gives one of its own.
    GivenAnew,
    /// It is empty where the row arrives.
    Emptied,
}

use Change::{CountedOn, CountedOnAsText, Emptied, GivenAnew};
use Handling::{Carried, LeftBehind, OfNoProject};

/// Rows that move with nothing changed but the id of their project.
const AS_IT_IS: Handling = Carried(&[]);

/// Every table of the schema, apart from those SQLite keeps itself and the ones a full-text index
/// is made of. A table that is not here stops a move and an erasing, so that a table added to the
/// schema is decided on before a project leaves without its rows, or goes and leaves them.
///
/// The row of `projects` is stored by whoever moves the project, and the text, vectors and cursor
/// of the search are made again by the indexer. Browser sessions, and the channels members are
/// notified through with what was sent there, belong to the server that is left.
pub(crate) const TABLES: &[(&str, Handling)] = &[
    ("_sqlx_migrations", OfNoProject),
    ("acks", AS_IT_IS),
    // The process that leads a publication speaks to the server that is left. How long the program it asked
    // may still work holds on the other one too.
    (
        "candidate_proposals",
        Carried(&[
            ("hand", Emptied),
            ("hand_by", Emptied),
            ("hand_host", Emptied),
            ("hand_since", Emptied),
            ("hand_seen_at", Emptied),
        ]),
    ),
    ("claim_pending", AS_IT_IS),
    ("claim_threads", AS_IT_IS),
    ("claims", AS_IT_IS),
    ("dependencies", AS_IT_IS),
    ("document_conflicts", AS_IT_IS),
    ("document_files", AS_IT_IS),
    ("document_links_left", AS_IT_IS),
    ("document_live", AS_IT_IS),
    ("document_live_edits", AS_IT_IS),
    ("document_paths", AS_IT_IS),
    ("document_sendings", AS_IT_IS),
    ("document_texts", AS_IT_IS),
    ("document_versions", AS_IT_IS),
    ("documents", AS_IT_IS),
    ("escalations", AS_IT_IS),
    ("event_items", Carried(&[("event_id", CountedOn("events"))])),
    ("events", Carried(&[("id", CountedOn("events"))])),
    (
        "events_pruned",
        Carried(&[("through", CountedOn("events"))]),
    ),
    ("file_contents", AS_IT_IS),
    ("first_steps", AS_IT_IS),
    ("footprint_paths", AS_IT_IS),
    ("footprints", AS_IT_IS),
    ("grant_asks", AS_IT_IS),
    ("grant_blocks", AS_IT_IS),
    ("grants", AS_IT_IS),
    ("hook_reports", AS_IT_IS),
    // A link with an invitation in it leads to the server that is left.
    ("invitations", LeftBehind),
    ("item_evidence", AS_IT_IS),
    ("item_files", AS_IT_IS),
    ("item_followers", Carried(&[("since", CountedOn("events"))])),
    ("item_holds", AS_IT_IS),
    ("item_links", AS_IT_IS),
    ("item_notes", AS_IT_IS),
    ("item_labels", AS_IT_IS),
    ("item_qa", AS_IT_IS),
    ("item_text", LeftBehind),
    ("item_text_words", OfNoProject),
    ("item_vectors", LeftBehind),
    ("items", AS_IT_IS),
    ("labels", AS_IT_IS),
    ("member_calls", AS_IT_IS),
    ("members", AS_IT_IS),
    ("message_deliveries", AS_IT_IS),
    ("messages", AS_IT_IS),
    ("news_opened", Carried(&[("event_id", CountedOn("events"))])),
    ("news_read", Carried(&[("through", CountedOn("events"))])),
    ("note_reactions", AS_IT_IS),
    ("notification_sends", LeftBehind),
    ("notifications", LeftBehind),
    ("notify_channels", LeftBehind),
    ("notify_code_clock", LeftBehind),
    ("overlap_items", AS_IT_IS),
    ("overlaps", AS_IT_IS),
    ("pr_states", AS_IT_IS),
    ("projects", OfNoProject),
    ("raised_messages", AS_IT_IS),
    ("reads", AS_IT_IS),
    // The lines a run changed are for the member who runs it.
    ("run_changes", LeftBehind),
    ("run_items", AS_IT_IS),
    // What a member asked of their machines, `run_orders` below too, is for the server those machines
    // listen to.
    ("run_listeners", LeftBehind),
    // What a member keeps of their runs goes along, as the texts they saved do.
    ("run_marks", AS_IT_IS),
    ("run_orders", LeftBehind),
    ("run_pictures", LeftBehind),
    ("run_question_deliveries", LeftBehind),
    ("run_question_opt_ins", LeftBehind),
    ("run_question_send_times", LeftBehind),
    // What a run did and why it stopped are for the member who runs it, and an admin exports the
    // project. So are what that member said to its agent, below, and the pictures they added to it.
    ("run_steps", LeftBehind),
    ("run_word_pictures", LeftBehind),
    ("run_words", LeftBehind),
    // The machine a run is on goes along: by it the other server finds the one to stop the run. What
    // the run took, its sessions, what it was started with and how its pull request went apart from it are
    // for the member who runs it, as its reason is. So may its story be, and it stays behind whether it is
    // shared or not. The step it stands on goes along like its state: every member reads both.
    (
        "runs",
        Carried(&[
            ("reason", Emptied),
            ("spending", Emptied),
            ("story", Emptied),
            ("sessions", Emptied),
            ("began", Emptied),
            ("drift", Emptied),
        ]),
    ),
    // What a member keeps for themself goes along, so that they have it on the other server.
    ("saved_texts", AS_IT_IS),
    ("search_cursors", LeftBehind),
    ("session_checkouts", AS_IT_IS),
    ("sessions", AS_IT_IS),
    ("settings", AS_IT_IS),
    ("shared_paths", AS_IT_IS),
    ("slot_holds", AS_IT_IS),
    ("slot_offers", AS_IT_IS),
    ("slot_waiters", AS_IT_IS),
    ("statement_addresses", AS_IT_IS),
    ("statement_checks", AS_IT_IS),
    ("statement_sendings", AS_IT_IS),
    ("store_steps", OfNoProject),
    ("thread_recipients", AS_IT_IS),
    ("threads", AS_IT_IS),
    // The request a token was asked for with was one to the server that is left.
    ("tokens", Carried(&[("again_key", Emptied)])),
    (
        "tracker_actions",
        Carried(&[("id", CountedOn("tracker_actions"))]),
    ),
    ("tracker_commit_checks", AS_IT_IS),
    // Where the reading of the merges is in the project's events. Every other source keeps a place
    // the tracker gave or a time.
    (
        "tracker_cursors",
        Carried(&[(
            "cursor",
            CountedOnAsText {
                ids_of: "events",
                told_by: "source",
                value: PULLS_CURSOR,
            },
        )]),
    ),
    ("tracker_deployments", AS_IT_IS),
    ("tracker_forge_commits", AS_IT_IS),
    ("tracker_forge_comparisons", AS_IT_IS),
    ("tracker_forge_pulls", AS_IT_IS),
    ("tracker_forge_repos", AS_IT_IS),
    ("tracker_forge_statuses", AS_IT_IS),
    // A hold on a pass is held by the server that is left.
    ("tracker_passes", Carried(&[("leased_until", Emptied)])),
    ("tracker_pulls", AS_IT_IS),
    ("tracker_reached", AS_IT_IS),
    ("tracker_rows", AS_IT_IS),
    ("tracker_token_state", AS_IT_IS),
    ("tracker_tokens", AS_IT_IS),
    ("tracker_writes", Carried(&[("id", GivenAnew)])),
    ("ui_sessions", LeftBehind),
    ("wide_asks", AS_IT_IS),
    ("worktree_holds", AS_IT_IS),
];
