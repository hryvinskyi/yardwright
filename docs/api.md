# HTTP API

The server answers JSON under `/v1`, one health probe, and the pages of the web UI under `/ui`. The command line, the
MCP server and the hooks are clients of this API; the examples below use `curl` and a made-up project `widgets` with the
members `alice` and `bob`.

## Conventions

- **Format.** Requests with a body are JSON and carry `Content-Type: application/json`. Answers are JSON. Times are
  RFC 3339 in UTC (`2026-03-02T09:00:00Z`). Ids are positive whole numbers. Members are named by their handle. An area is
  written `repo:area` (`api:billing`); in a project with one repository the repository is called `default`. An external
  reference is `scheme:value` (`gh:acme/widgets#42`); a reference never appears in a path, only in a query string or a
  body, because it holds `/` and `#`. A `gh` reference is `gh:owner/repo#number` and is kept in lower case, since GitHub's
  names are case-insensitive: `gh:Acme/Widgets#42` and `gh:acme/widgets#42` are one reference, and a `gh` value of
  another shape is refused (`invalid_request`). A reference of another scheme is kept as written.
- **Caching.** Every answer carries `Cache-Control: no-store` unless its route sets its own.
- **Limits.** A request body is at most 128 KiB; an import batch (`PUT /v1/items`) at most 2 MiB and 500 items, the steps of a run (`POST /v1/runs/{run}/steps`) at most 2 MiB and 100 steps, what a run changed (`PUT /v1/runs/{run}/changes`) at most 2 MiB, what a machine answers to its member (`PUT /v1/runs/{run}/asks/{ask}` and `PUT /v1/run-listeners/{checkout}/asks/{ask}`) at most 2 MiB, a picture of a run's story (`PUT /v1/runs/{run}/pictures/{sha256}`) 5 MiB, a [file](#files-of-an-item) or a picture for the words to a run (`PUT /v1/runs/{run}/words/pictures/{key}`) 10 MB, and a pack of a [code graph](#code-graphs) 2 MiB. A request is answered within 10 seconds or refused with `timeout`
  (the event stream is bounded only until its answer starts, a file or a picture has 2 minutes to arrive, and a pack of a code graph 30 seconds). A message body is at most 16 KiB.
- **Client versions.** The `yw` client sends `User-Agent: yw/<version>`. When the server sets `YW_MIN_CLIENT`
  (see [operations](operations.md#client-versions)), a client older than it is answered
  `426 client_too_old` on every `/v1` route but `GET /v1/version`, with a sentence saying how to update and
  `details.min_client`. A client before 0.2.0 sends `User-Agent: dibs/<version>`, which is judged exactly as
  `yw/<version>`, here and in what the settings below leave out. Another agent, a browser or a probe is not judged by
  its `User-Agent`. The client's hooks treat this answer as a server that cannot be reached: no decision, one
  warning. A client older than 0.1.1 cannot read protected tags, so `GET /v1/me` serves it the settings without them (its protected branches stay). A
  client older than 0.1.2 (a pre-release of 0.1.2 reads them) cannot read branch patterns (`refs/heads/<prefix>*`), so
  `GET /v1/me` serves it the settings
  without the protected refs and the frozen refs that are patterns (the branches named exactly stay), and the slots in
  the answers of `GET /v1/status` and the slot routes without the frozen refs that are patterns. A client older
  than 0.1.11 cannot read `release_after`, `idle_area_after`, `free_areas_at`, `grant_after` or a hot-file rule's
  `recipe`, so `GET /v1/me` serves it the settings without them (the hot-file rules stay, without their recipes). A
  client older than 0.3.0 (a pre-release of 0.3.0 reads them) cannot read `lists`, the names an item's module,
  environment and work type take, so `GET /v1/me` serves it the settings without them. Every
  other caller gets them whole. A client older than 0.8.0 (a pre-release of 0.8.0 reads them) cannot read that an
  item's parent changed, that a link was taken back, that a note was changed or deleted or that a file was attached or
  removed, what a check of an item's work came to, or that a claim passed to a run of its member or back, so
  `GET /v1/items/{id}/history` serves it a page without these events and without the change of a parent in the others.
- **Retries.** The `yw` command line, run by a person, gives each sending of a request 5 seconds to connect and 20
  seconds in all, so a request sent once more may take up to 40 seconds. Three kinds of request are sent once more. A
  read (`GET`) is, when its connection timed out opening or was reset, or when the answer is `503 store_busy`. So is
  something new: an item without a reference, a hold, a note, a conversation and a message in one. `yw` gives each a
  [`key`](#the-key-of-a-sending) of its own, and after a reset it first asks `GET /v1/version` whether the server has
  `sending_keys`; to a server without them it sends nothing again. The changes in the list below are, only when the
  first sending changed nothing: the connection timed out opening, or the answer is `503 store_busy`:
  - registering a session, applying the settings, and revoking a token;
  - changing a member's role or the project's name and colour, withdrawing an invitation, and keeping a project that is
    to be deleted;
  - acknowledging a message, following an item or ending that, and marking news as read;
  - creating an item named by a reference, narrowing a claim, moving an item's stage, recording what a check came to,
    giving evidence, adding or removing a dependency, and adding or taking back a link;
  - what a run asks and hands over (its question, its review), and what the machine that listens for runs says (that it
    listens or stops, that it took or ended a start asked for);
  - filing a comment or a label for the tracker, removing your tracker token or a notification channel, removing a file,
    and saying which lent worktrees are in use.

  A file may take 130 seconds, and is sent once more in all three cases: its `key` has the server answer with the file the
  first sending stored. So is a note with files, which `yw note --attach` sends with a `key`. For these two, `existing`
  says that a sending before this one made it, which may be the first one of the same command. A picture for the words to
  a run is sent in the same way: its `key` stands in the address, and `200` in place of `201` says that it was there. So
  is a [new project](#a-new-project), whose repeat answers a new token in place of the one that got lost.

  Nothing else is sent again, and none of the changes in the list is sent again after a reset, so that an answer never
  reports as unchanged what a lost first sending changed. The program's hooks, its background sync, its tool server, the
  reports and steps of its runs, and the checks git's hooks run send nothing again.
- **Published names.** Names already published keep their `dibs` spelling: the fields `by_dibs`, `raised_by_dibs`,
  `from_dibs`, `unread_from_dibs`, `acked_by_dibs` and `escalations_by_dibs`; the value `"dibs"` as the `author` and
  `label` of what yw writes, and as `from` in the body of `POST /v1/threads/read`; the default status context
  `dibs`; the reserved handle `dibs`; the web UI's cookies `dibs_ui`, `dibs_tz` and `dibs_login`; and the inbox tab
  `?tab=dibs`.
- **Unknown fields.** A field a route does not read is ignored in a request, except in the settings document and in an
  import batch (`PUT /v1/items`), which refuse unknown fields.

## Authentication

Every route but `GET /health` and the pages needs a member's token:

```sh
curl -H "Authorization: Bearer $YW_TOKEN" https://yw.example.com/v1/me
```

A token is `yw_` followed by 32 to 128 letters, digits, `_` or `-`. A token is issued once: by `yw-server admin init` or
`POST /v1/projects` to the first admin of a new project, by `yw-server admin member add` or `POST /v1/admin/members`,
and to a person who joins with an [invitation](#invitations). It is rotated by `yw-server admin token rotate` or
`POST /v1/admin/members/{handle}/tokens`. The server keeps only a hash. A token belongs to one member of one project,
and every request sees that project only: a record of another project is reported as missing. A token issued by a server
before 0.2.0 starts with `dibs_` in place of `yw_`, and is accepted the same way; so is a browser session id issued
before 0.2.0.

A missing, malformed, unknown or revoked token is answered `401 unauthorized` with `WWW-Authenticate: Bearer`, the same
for every cause. Failed attempts are counted per client address (see `YW_TRUST_PROXY` in
[operations](operations.md)): ten in a minute, refilled evenly, after which the address is answered
`429 too_many_attempts` with a `Retry-After` header and `details.retry_after`, before its token is looked at.

Roles: `member` and `admin` are people; `importer` is an integration that feeds the project from an outside tracker. An
integration holds no claim, receives no message and reads no conversation. Its token may call exactly the routes marked
*any* and *import* below — `GET /v1/version`, `GET /v1/me`, `GET /v1/members`, `GET /v1/events`, `GET`, `POST` and `PUT /v1/items`,
`GET /v1/items/{id}`, `GET /v1/ready`, `GET /v1/slots` and `GET /v1/slots/{name}`, `POST /v1/slots/{name}/run-finished`,
`GET /v1/worktrees`, `GET /v1/labels`, `GET /v1/search`, `GET /v1/items/{id}/history`, `GET /v1/items/{id}/files`,
`GET /v1/items/{id}/files/{file}`, `GET /v1/tracker/status`,
`POST /v1/prs/merged`, `POST /v1/prs/closed`, `POST /v1/prs/state`, `GET /v1/review-claims`, `GET /v1/claims`,
`GET /v1/pr-status`, `PUT /v1/items/{id}/footprint` and the routes under `/v1/code` — and every other route
answers it `403 forbidden`. An integration's calls are recorded, at most one a minute: every call of an importer's
token, and an admin's calls to the routes an integration's job makes (`PUT /v1/items`, `PUT /v1/items/{id}/footprint`,
`POST /v1/prs/merged`, `POST /v1/prs/closed`, `POST /v1/prs/state`, `POST /v1/slots/{name}/run-finished`,
`GET /v1/review-claims`, `GET /v1/pr-status`), so a job that runs under an admin's own token counts too. `GET /v1/status`
says when they all went silent, while the project's reviews rely on them. In a project with a `tracker` table, yw reads
the pull requests from GitHub itself (see [the forge](operations.md#the-forge)), so `POST /v1/prs/merged`, `POST /v1/prs/closed`,
`POST /v1/prs/state`, `GET /v1/pr-status`, `PUT /v1/items/{id}/footprint` and `POST /v1/slots/{name}/run-finished`
answer `409 tracker_owns_forge` there and change nothing; `GET /v1/review-claims` still answers. Routes marked *people*,
*import* and *admin* answer `403 forbidden` to a role they do not name before they read the request.

## Errors

Every failure has the same shape:

```json
{
  "error": {
    "code": "area_held",
    "message": "The area api:billing is held by another member.",
    "details": { "area": "api:billing", "holder": "alice", "item": 12, "item_ref": "gh:acme/widgets#7" }
  }
}
```

`code` is stable and written for programs; `message` is a sentence for the person reading it, in English except under
[`/ui`](#the-web-pages), and never carries an internal error's text; `details` is present only when the refusal names
something the caller can act on. A refusal that names an item names it by its reference (`item_ref`, beside its id
`item`) when it has one. The server logs the cause of an internal failure and answers `internal`.

| Status | Codes |
|---|---|
| `400` | `invalid_json` (the body is not JSON of the shape the route expects), `invalid_query`, `invalid_continuation` (the place to go on from is damaged or of another question), `invalid_token_body` |
| `401` | `unauthorized` |
| `403` | `forbidden`, `form_expired` (a request of a page under `/ui/api` without the form token of its session), `sign_in_again` (the caller signed in more than 15 minutes ago), `not_holder` (details: `holder`; for a slot and a review too), `not_grantor`, `not_a_recipient` (an acknowledgement or a delivery for somebody a message did not reach), `not_author`, `not_an_approver`, `own_proposal`, `not_to_withdraw`, `not_a_publisher` (each with `may`, the members who may do it) |
| `404` | `not_found` (also: a record of another project, a conversation the caller may not read, and a repository whose code graph is closed to the caller), `no_snapshot` (nothing is published of the branch or the revision), `invitation_gone`, `ticket_gone`, `unknown_slot` (`slot`), `nothing_to_confirm`, `hold_not_found` |
| `405` | `method_not_allowed` |
| `409` | `target_moved` (`now`, the pointer), `publication_state`, `pack_taken`, `texts_off`, `scope_changed` (what the caller may read changed while a long answer was read), `no_confirmed_address`, `address_changed`, `picture_not_named`, `run_note_changed`, `run_review_changed`, `nobody_listens`, `run_setup_unsupported` (the checkout listens with a yw that does not tell how its runs work), `files_unsupported` (the checkout listens with a yw that does not name its files), `starts_unsupported` (it listens with a yw that does not do what `begins_from` stands for, see *Runs asked for in the browser* under [Claims](#claims)), `end_unsupported` (it listens with a yw that does not stop when it is asked to), `candidates_unsupported` (it listens with a yw that does nothing about candidates when it is asked to), `run_profile_unknown`, `run_pipeline_unknown`, `run_order_open`, `run_order_taken`, `run_order_gone`, `run_over`, `run_not_over`, `run_pull_open` (the pull request of the run is open), `run_asks`, `run_words_wait`, `run_words_heard`, `run_words_not_understood`, `run_not_waiting`, `too_many_sessions`, `run_turn_unknown`, `run_files_moved`, `run_session_unknown`, `too_many_pictures` (`limit`), `picture_gone` (`pictures`, their keys), `run_item_held`, `run_at_work`, `run_waits_there` (another run of yours waits for you at that pull request), `run_item_changed`, `run_session_mismatch`, `run_worktree_required`, `run_claim_conflict`, `run_claim_changed` (the claim was renewed or made anew since), `run_merge_pending`, `held` (details: `holder`, `since`, `last_seen`), `stale` (`holder`, `last_seen`), `area_held` (`area`, `holder`, `item`, `item_ref`; for an area another claim waits for also `waiting`, `own`), `wide_overlap` (`area`, `holder`, `item`, `item_ref`), `kind_fixed` (`kind`), `not_stale` (`holder`, `last_seen`), `nothing_to_take`, `own_claim`, `no_claim`, `item_closed` (`status`), `grantee_has_no_claim`, `handle_taken`, `login_taken` (`login`), `role_fixed`, `role_changed_meanwhile` (`now`), `last_admin`, `invitations_full` (`limit`), `mail_off`, `signed_in_already` (`signed_in`), `project_exists`, `dependency_cycle`, `parent_cycle`, `link_stays`, `ack_not_required`, `holds_other_slot` (`held`), `slot_not_held`, `not_waiting`, `own_hold`, `not_stalled` (`holder`, `last_seen`), `run_ended`, `taken_over` (`holder`), `delivered` (`session_id`, `at`), `reserved` (`until`), `offer_gone`, `no_arbiters`, `already_escalated` (`thread_id`), `self_removal`, `claim_stale`, `pr_recorded` (`item`, `item_ref`, `holder`), `pr_not_recorded` (`pr`), `worktree_not_held`, `channel_unavailable`, `claimed_item_cannot_be_dropped`, `item_not_open`, `invalid_stage_move`, `evidence_not_accepted`, `qa_not_accepted` (`status`), `similar_items_need_answers` (`similar`), `tracker_off`, `tracker_owns_items`, `tracker_owns_forge`, `tracker_action_state` (`action`, `state`), `token_login_taken` (`login`), `token_login_mismatch` (`login`), `tracker_token_missing` (`member`), `not_publishable` (`ref` for an item whose reference names an issue elsewhere), `comment_key_taken` (`key`), `tracker_label_conflict`, `hold_already_met`, `note_stays`, `note_edited_meanwhile`, `item_edited_meanwhile`, `too_many_files` (`limit`), `files_full` (`limit`, `used`, in bytes), `file_gone` (`files`), `text_name_taken`, `texts_full` (`limit`), `label_name_taken`, `labels_full` (`limit`), `project_moved` (`moved_to` when the address is known), `project_ends` (`at`; `by`, `null` for the operator), `project_being_erased`, `project_changed_meanwhile` (`now`: `name`, `colour`), `slug_differs`; of a [proposal](#proposals-of-candidates): `proposal_differs` (`parts`), `proposal_approved` (`member`), `proposal_closed`, `not_approved` (`may`), `approval_lapsed` (`member`, `may`), `another_way_to_publish`, `recipient_moved` (`at`; `version` when it is known), `publication_runs` (`candidate`; `member`, `host` and `since` when a process leads it), `publication_led_elsewhere`, `publication_still_asked` (`seconds_left`), `publication_taken`, `publication_began`, `publication_went_on` |
| `410` | `cursor_expired` (details: `pruned_through`), `view_expired` (a snapshot of a code graph that is not kept) |
| `413` | `body_too_large`, `file_too_large` (`limit`, in bytes), `pack_too_large` (`limit`, in bytes), `publication_too_large` |
| `415` | `unsupported_media_type` |
| `422` | `invalid_request` (details: `field`; `why` too for a field of a wanted setup), `unknown_area` (`area`), `invalid_area`, `ambiguous_area` (`candidates`), `wide_and_held` (`area`), `invalid_wide`, `unknown_repo` (`repo`), `unlisted_repository` (`remote`; `pr` for a review; `repo` for a claim's `branches`), `self_grant`, `not_a_recipient`, `no_recipients`, `invalid_settings`, `self_dependency`, `own_parent`, `batch_too_large` (`max`), `invalid_batch`, `duplicate_ref` (`ref`), `worktree_names_invalid` (`worktree`, for a name given twice), `channel_address_invalid`, `channel_unreachable`, `confirm_wrong` (`left`), `confirm_expired`, `confirm_exhausted`, `unknown_module`, `unknown_environment`, `unknown_work_type` (each message names the names the project's settings list), `unknown_label` (`label`, `labels`), `link_to_itself`, `repository_differs_from_ref` (`repo`), `run_answer_incomplete`, `invalid_note`, `picture_mismatch`, `not_a_picture`, `token_refused`, `token_scope_missing` (`missing`), `unknown_board_option` (`kind`, `name`, `options`; `field` for a value), `repo_unreadable` (`repo`), `invalid_publication`, `invalid_pack`, `invalid_question` (a question about code that is empty or too long, has a limit out of range, or names the asked repository among the others), `no_such_place` (a question about code names a declaration, a file or a place that is not in it), `tracker_label_target`, `token_signs_nobody_in`, `unknown_recipient` (`recipient`, `recipients`), `recipient_written_otherwise` (`recipient`; `recipients`, the one it is another spelling of), `ambiguous_candidate` (`candidates`), `proposal_incomplete`, `proposal_too_large`, `withdrawal_needs_words` |
| `426` | `client_too_old` (details: `min_client`) |
| `429` | `too_many_attempts` (details: `retry_after`), `importance_limited` (`limit`, `frees_at`), `code_too_soon` (`retry_at`), `invitations_limited`, `code_graph_busy` (`retry_after`), `too_many_publications` |
| `500` | `internal` |
| `503` | `store_busy` (another change held the database for 5 seconds, and the change asked for was not made: send it again), `timeout`, `too_many_streams`, `too_many_uploads`, `too_many_downloads`, `tracker_unavailable` (`until` while the caller's token is paused), `code_graph_unavailable`, `question_stopped` (a question about code took longer than one may, or its answer would be larger than one may be; the message says which) |

## Routes

*Auth* is `any` (every role), `people` (not an integration), `import` (an admin or the importer) or `admin`.

| Method and path | Auth | What it does |
|---|---|---|
| `GET /health` | none | The process answers: `{"ok":true}`. |
| `GET /v1/version` | any | The server's version, the oldest client it serves and the client it recommends; answered to a client of any version. |
| `GET /v1/me` | any | The caller, their project and its settings. |
| `GET /v1/members` | any | The project's members. |
| `POST /v1/sign-in-tickets` | people | A ticket that signs a browser in as you, once and within a minute. |
| `POST /v1/projects` | admin | Make another project on the server, when it lets admins do so. |
| `GET /v1/project/items.csv` | people | Every item of the project as a table. |
| `GET /v1/project/items.json` | people | Every item of the project as a document. |
| `GET /v1/me/notify` | people | Your outside channels — Slack, Telegram, email — and where each stands. |
| `PUT /v1/me/notify/{kind}` | people | Set your channel of a kind; yw hands out the code that confirms it. |
| `POST /v1/me/notify/confirm` | people | Confirm a channel with the code yw sent to it. |
| `DELETE /v1/me/notify/{kind}` | people | Remove your channel of a kind. |
| `GET /v1/texts` | people | The texts you saved for yourself. |
| `PUT /v1/texts/{name}` | people | Save a text under a name, or change or rename one. |
| `DELETE /v1/texts/{name}` | people | Delete a text you saved. |
| `GET /v1/labels` | any | The project's labels. |
| `PUT /v1/labels` | people | Make a label, or rename or recolour one. |
| `DELETE /v1/labels` | people | Delete a label, and take it off every item. |
| `PUT /v1/tracker/token` | people | Store your GitHub token, once GitHub says whose it is. |
| `GET /v1/tracker/token` | people | Whose your stored GitHub token is, its scopes, and whether yw can use it. |
| `DELETE /v1/tracker/token` | people | Delete your GitHub token. |
| `GET /v1/tracker/tokens` | admin | Where every person's GitHub token stands. |
| `GET /v1/tracker/status` | any | Where the project's writes to GitHub stand, and the ones that need a person. |
| `POST /v1/tracker/comments` | people | File a comment on an issue or a pull request under a key; it is posted once in your name. |
| `POST /v1/tracker/labels` | people | Queue an additive label on an item's tracked issue for a verified release or factory closure. |
| `POST /v1/sessions` | people | Register a session, or update the one of the same label. |
| `POST /v1/heartbeat` | people | A session's sign of life, the checkout it works in and its branch, the edits its machine let through unchecked, and what it counted. |
| `POST /v1/sessions/{id}/end` | people | A session of yours ended: the worktree holds it and its agents have end. |
| `GET /v1/items` | any | A page of work items in queue order, filtered; or the one item a reference names. |
| `POST /v1/items` | any | Create a work item, or return the one a reference or an import key names; a member's local item first answers how it relates to each similar open item. |
| `GET /v1/search` | any | The items a phrase finds, by their words and, with a model, by their meaning. |
| `PUT /v1/items` | import | Create and update the items an outside source lists, and their imported dependencies. |
| `GET /v1/items/{id}` | any | One item, its claim, and its context, cut to 8 KiB beside its summary. |
| `PATCH /v1/items/{id}` | people | Change an item's fields, for a reason. |
| `POST /v1/items/{id}/move` | people | Move an item in the queue, for a reason. |
| `POST /v1/items/{id}/holds` | people | Hold an item until something happens; waiting until another item is done records a dependency. |
| `DELETE /v1/items/{id}/holds/{hold}` | people | Lift one of an item's holds, for a reason. |
| `POST /v1/items/{id}/run-question-hold` | people | Hold an item for the questions one turn of the caller's run asked. |
| `GET /v1/items/{id}/run-question-hold` | people | The hold of such a turn, while it is active. |
| `POST /v1/items/{id}/notes` | people | Add a note to an item. |
| `PATCH /v1/items/{id}/notes/{note}` | its author | Change what a note says. |
| `DELETE /v1/items/{id}/notes/{note}` | its author | Delete a note, its files and the reactions to it. |
| `PUT /v1/items/{id}/notes/{note}/reactions/{reaction}` | people | React to a note. |
| `DELETE /v1/items/{id}/notes/{note}/reactions/{reaction}` | people | Take your reaction back. |
| `POST /v1/items/{id}/files` | people | Attach a file to an item, or send one ahead of the note it is for. |
| `GET /v1/items/{id}/files` | any | Every file of an item and of its notes. |
| `GET /v1/items/{id}/files/{file}` | any | What a file holds. |
| `DELETE /v1/items/{id}/files/{file}` | who attached it, or an admin | Remove a file. |
| `PUT /v1/items/{id}/follow` | people | Follow an item. |
| `DELETE /v1/items/{id}/follow` | people | Follow an item no longer. |
| `GET /v1/news` | people | What others did to the items you follow, newest first. |
| `POST /v1/news/read` | people | Mark news as read. |
| `GET /v1/run-questions` | people | The questions of your runs that hold their items, with the answers given. |
| `POST /v1/run-questions/{item}/{run}/{turn}/answer` | people | Answer a question of your run. |
| `POST /v1/items/{id}/stage` | people | Move a claimed item's work to another stage, for a reason. |
| `POST /v1/items/{id}/qa` | people | Record what a check of an item's work came to. |
| `POST /v1/items/{id}/drop` | people | Drop an open item nobody will do, for a reason. |
| `POST /v1/items/{id}/publish` | people | Open the item's issue in the project's tracker now, under your own token. |
| `POST /v1/items/{id}/evidence` | people | Give evidence to a completed item. |
| `POST /v1/items/{id}/links` | people | Link an item to another. |
| `DELETE /v1/items/{id}/links` | people | Take a link back, for a reason. |
| `GET /v1/items/{id}/history` | any | A page of an item's history, newest first. |
| `POST /v1/items/{id}/dependencies` | people | Record that the item is blocked by another. |
| `DELETE /v1/items/{id}/dependencies` | people | Remove that the item is blocked by another. |
| `GET /v1/ready` | any | A page of the work the caller can pick up now, and why the other open items among it wait. |
| `POST /v1/items/{id}/claim` | people | Claim an item, or renew your claim; with `wide`, a wide claim over many areas; with `kind: "debt"`, debt work a feature may take areas from. |
| `GET /v1/runs/capabilities` | people | Read what the server does for managed runs, before you rely on it. |
| `PUT /v1/runs/{run}` | people | Report where a managed run of yours stands. |
| `POST /v1/runs/{run}/steps` | people | Send what a managed run of yours did, step by step. |
| `PUT /v1/runs/{run}/changes` | people | Send what a managed run of yours changed. |
| `PUT /v1/runs/{run}/pictures/{sha256}` | people | Send a picture that the story of a managed run of yours names. |
| `PUT /v1/runs/{run}/words` | people | Say something to the agent of a run of yours, or ask a reviewer to look at its pull request. |
| `GET /v1/runs/{run}/words` | people | Read what waits to be heard, without taking it. |
| `DELETE /v1/runs/{run}/words` | people | Take it back. |
| `POST /v1/runs/{run}/words/take` | people | Read what was said to a run of yours, as the run. |
| `POST /v1/runs/{run}/words/heard` | people | Say that the run has written it down. |
| `PUT /v1/runs/{run}/words/pictures/{key}` | people | Send a picture for the agent of a run of yours, ahead of the words that name it. |
| `GET /v1/runs/{run}/words/pictures/{key}` | people | Read what such a picture holds. |
| `DELETE /v1/runs/{run}/words/pictures/{key}` | people | Take back one that no words name. |
| `PUT /v1/runs/{run}/asks/{ask}` | people | Answer what you asked in the browser of the machine a run of yours works on. |
| `PUT /v1/run-listeners/{checkout}` | people | Say that a checkout of yours listens, and read what you asked of it in the browser. |
| `DELETE /v1/run-listeners/{checkout}` | people | Say that it listens no more. |
| `PUT /v1/run-listeners/{checkout}/asks/{ask}` | people | Answer what you asked in the browser of how runs work in that checkout and what they execute. |
| `POST /v1/run-orders/{id}/take` | people | Take a request of yours, before anything is begun for it. |
| `POST /v1/run-orders/{id}/end` | people | Say how a request you took went. |
| `POST /v1/items/{id}/claim-for-run` | people | Claim an item under a managed run's session and worktree hold. |
| `POST /v1/items/{id}/claim/narrow` | people | Give areas of your claim up; one another claim waits for is handed over to it. |
| `POST /v1/items/{id}/claim/take-on` | people | Pass your claim in review to a run of yours that goes on in its pull request. |
| `POST /v1/items/{id}/claim/pass-back` | people | Give a claim that a run of yours took on back to yourself. |
| `POST /v1/items/{id}/takeover` | people | Take over another member's stale claim. |
| `POST /v1/items/{id}/release` | people | Release your claim. |
| `POST /v1/items/{id}/release-owned` | people | Release your working claim if its session and start time still match. |
| `POST /v1/items/{id}/done` | people | Complete your claim, with evidence when given. |
| `POST /v1/items/{id}/review` | people | Record a pull request of your claim; the claim waits in review. |
| `POST /v1/items/{id}/review/run` | people | Record or reconcile the pull request of the run's original claim. |
| `POST /v1/items/{id}/review/run/settle` | people | Apply a checked pull request's end to the original claim. |
| `POST /v1/items/{id}/review/drop` | people | Remove a pull request you recorded by mistake. |
| `POST /v1/prs/merged` | import | A pull request was merged: each claim that recorded it moves on, or completes. |
| `POST /v1/prs/closed` | import | A pull request was closed unmerged: each claim that recorded it moves on. |
| `POST /v1/prs/state` | import | Whether a pull request merges cleanly into its base. |
| `GET /v1/review-claims` | import | The claims in review and the pull requests they wait for. |
| `GET /v1/claims` | any | The live claims, with where each one's work stands and the branch it is on in each repository. |
| `GET /v1/pr-status` | import | The status a forge shows on a repository's pull requests into a base branch. |
| `PUT /v1/items/{id}/footprint` | import | What the branch of the item's claim changes against its base; the overlaps it makes are announced. |
| `GET /v1/status` | people | Live claims, stale claims, the areas held, the live wide claims, the caller's ready list, the slots, the caller's worktree pools, whether the integrations went silent, and the overlaps between live claims. |
| `POST /v1/edit-check` | people | May I edit these paths? |
| `POST /v1/grants` | people | Let another member edit in an area you hold. |
| `DELETE /v1/grants/{id}` | people | Withdraw a grant you gave, or, as an admin, any grant. |
| `POST /v1/grant-requests` | people | Ask whoever holds an area for a grant, for your claim on an item; yw starts the conversation that reaches them, and may grant it on their behalf. |
| `POST /v1/threads` | people | Start a conversation. |
| `GET /v1/threads` | people | List the conversations you may read. |
| `GET /v1/threads/{id}` | people | A conversation with its messages. |
| `POST /v1/threads/{id}/messages` | people | Post a message. |
| `POST /v1/threads/{id}/read` | people | Mark a conversation read. |
| `POST /v1/threads/read` | people | Mark read together every message yw wrote, or every message about a work item. |
| `GET /v1/inbox` | people | Conversations waiting for you, the messages awaiting your acknowledgement or still to be delivered to you, the slots offered to you, and the grants asked of you that wait for your decision. |
| `POST /v1/messages/{id}/ack` | people | Acknowledge a message you were sent. |
| `POST /v1/escalations` | people | Ask the project's arbiters to settle a dispute about an item, a slot or a conversation. |
| `POST /v1/feedback` | people | Tell the admins a refusal was wrong, or that a rebase conflict was resolved by hand. |
| `GET /v1/stats` | admin | The figures of a pilot over a range of days. |
| `POST /v1/messages/{id}/deliver` | people | Claim the delivery of a message to one of your sessions; the first claim wins. |
| `GET /v1/messages/{id}/status` | people | Who read and acknowledged a message you wrote. |
| `GET /v1/slots` | any | Every declared slot: its group's hold, queue and offer. |
| `GET /v1/slots/{name}` | any | One slot, fresh. |
| `POST /v1/slots/{name}/take` | people | Take a slot, renew your hold, or join its queue. |
| `POST /v1/slots/{name}/release` | people | Release a slot you hold; a run gives its exit. |
| `POST /v1/slots/{name}/leave` | people | Leave a slot's queue, or give up the offer to you. |
| `POST /v1/slots/{name}/heartbeat` | people | The heartbeat of the run that holds a slot. |
| `POST /v1/slots/{name}/takeover` | people | Take over another member's stalled hold. |
| `POST /v1/slots/{name}/offer/deliver` | people | Claim the delivery of the slot's offer to you to one of your sessions; the first claim wins. |
| `POST /v1/slots/{name}/run-finished` | import | A forge workflow run finished: end the hold that waited for it. |
| `GET /v1/worktrees` | any | Your worktree pools, and every member's worktree holds. |
| `POST /v1/worktrees/take` | people | Take a worktree of your pool for a session or one of its agents, or hear who holds them all. |
| `POST /v1/worktrees/release` | people | End a hold of your pool, by worktree or by holder. |
| `POST /v1/worktrees/beat` | people | The signs of life of the holders of your pool. |
| `GET /v1/proposals` | people | The candidates that are proposed. |
| `POST /v1/proposals` | people | Propose a candidate to those who may approve it. |
| `GET /v1/proposals/live` | people | What was proposed of the last version that worked at a recipient. |
| `GET /v1/candidates/{start}/proposal` | people | The proposal of the candidate whose id begins so. |
| `POST /v1/proposals/{id}/approve` | people | Approve a proposal. |
| `POST /v1/proposals/{id}/decline` | people | Decline a proposal, which closes it. |
| `POST /v1/proposals/{id}/withdraw` | people | Take a proposal back, which closes it. |
| `POST /v1/proposals/{id}/publication/begin` | people | Lead the publication of an approved proposal. |
| `POST /v1/proposals/{id}/publication/beat` | people | Say that the process that leads it still works. |
| `POST /v1/proposals/{id}/publication/ask` | people | Ask to call the program that publishes, once. |
| `POST /v1/proposals/{id}/publication/record` | people | Tell what is found out about the publication. |
| `POST /v1/proposals/{id}/publication/let-go` | people | Leave the publication to another process. |
| `GET /v1/events` | any | A page of the project's event log. |
| `GET /v1/events/stream` | people | The event log as server-sent events. |
| `GET /v1/code` | any | The code graphs that are published, as far as you read or publish them. |
| `POST /v1/code/{repo}/publications` | any | Announce the snapshot of a commit, or find the same announcement again. |
| `PUT /v1/code/{repo}/publications/{id}/packs/{digest}` | any | Send a pack of your publication. |
| `GET /v1/code/{repo}/publications/{id}/missing` | any | The facts or texts your publication names and the server does not have. |
| `POST /v1/code/{repo}/publications/{id}/publish` | any | Check what arrived and publish it. |
| `DELETE /v1/code/{repo}/publications/{id}` | any | Give your publication up. |
| `POST /v1/code/{repo}/targets/back` | any | Make a branch stand at an earlier generation. |
| `GET /v1/code/{repo}/snapshots/{digest}` | any | What a published snapshot consists of. |
| `GET /v1/code/{repo}/snapshots/{digest}/packs/{kind}` | any | A pack of a published snapshot. |
| `GET /v1/code/{repo}/explore` | any | What stands around the definitions that a question names, over several repositories when asked. |
| `GET /v1/code/{repo}/impact` | any | What a published branch changes, whom that reaches, and who else works there. |
| `GET /v1/code/{repo}/type` | any | Which type stands at a place. |
| `POST /v1/admin/members` | admin | Add a member. |
| `PATCH /v1/admin/members/{handle}` | admin | Make a member an admin, or an admin a member. |
| `GET /v1/admin/members/{handle}/holdings` | admin | What a member holds, which their removal ends. |
| `DELETE /v1/admin/members/{handle}` | admin | Remove a member, releasing everything they held. |
| `POST /v1/admin/members/{handle}/tokens` | admin | Rotate a member's token. |
| `POST /v1/admin/invitations` | admin | Invite a person into the project. |
| `GET /v1/admin/invitations` | admin | The project's invitations. |
| `DELETE /v1/admin/invitations/{id}` | admin | Withdraw an invitation. |
| `PATCH /v1/admin/project` | admin | Change the project's name and colour. |
| `POST /v1/admin/project/keep` | admin | Keep a project that is to be deleted. |
| `DELETE /v1/admin/threads/{id}` | admin | Delete a conversation at once. |
| `DELETE /v1/admin/tokens/{prefix}` | admin | Revoke one token. |
| `PUT /v1/admin/settings` | admin | Replace the project's settings. |
| `POST /v1/admin/items/{id}/force-release` | admin | End any member's claim. |
| `POST /v1/admin/tracker/actions/{id}/retry` | its author, admin | Queue a blocked or failed write to GitHub again. |
| `POST /v1/admin/tracker/actions/{id}/cancel` | its author, admin | Drop a write to GitHub that has not been made. |
| `POST /v1/admin/slots/{name}/force-release` | admin | End any member's hold on a slot. |
| `POST /v1/admin/worktrees/force-release` | admin | End a member's hold on a worktree. |

A path that is no route is answered `404 not_found`; a route with the wrong method, `405 method_not_allowed`. A path
segment that is not an id names no record and is answered `404 not_found`.

### Records

```text
member   { handle, display_name, external_login | null, role: "admin" | "member" | "importer" }
session  { session_id, host, label, agent, push, last_seen }
item     { id, ref | null, title, status: "open" | "claimed" | "done" | "dropped",
           repo | null, unlisted_remote | null, priority: 0..4, areas_hint: ["repo:area", …],
           source_status | null, closed, source | null, created_by, tracker_author?, created_at }
item ref { id, ref | null, title, link | null }
claim    { item, holder, session_id, run?, host, areas: ["repo:area", …],
           wide: { areas: ["repo:area", …], reason } | null, claimed_at, renewed_at, last_seen, state, review,
           branches: { "<repo id>": "<branch>", … },
           branch_sources: { "<repo id>": "pull_request" | "worktree" | "named" | "checkout", … },
           kind: "feature" | "debt",
           pending: { "repo:area": { from, asked_at | null, escalated_at | null }, … } }
grant    { id, item, area, from, to, created_at,
           decided: "holder" | "untouched" | "in_review" | "idle" | "waited" }
thread   { id, subject, item | null, author, system, to_project, to: [handle, …], created_at }
message  { id, thread, author, system, label, body, importance: "normal" | "high" | "urgent", ack_required,
           created_at, acks?: [{ member, acked_at | null }, …] }
summary  { thread, messages, unread, unread_from_people, unread_from_dibs, last_unread_from | null, last_message_at | null,
           importance, awaiting_ack }
```

`repo` of an item is the project's repository that its reference names, when the project lists it; `unlisted_remote` is
the repository the reference names when the project does not list it. `priority` (0 is soonest, 4 latest, 2 when nothing
said otherwise), `areas_hint` (the areas the work will probably touch; advisory, no claim declares them),
`source_status` (the outside tracker's own state, as it shows it), `closed` (the tracker closed the item; the import
of its own source that reports it closed, listed or carried as a blocker, completes a claim on it) and `source` (the
importer's source that lists it) are what an importer reports. An item the tracker ingest made from a GitHub issue that
someone who is no member opened carries `tracker_author`, their GitHub login, and its `created_by` is the project's
tracker reader; the key is left out otherwise. An *item ref* is how an answer mentions another item:
`link` is the tracker's page for its reference (a `gh` reference links to its GitHub issue), or `null`.

A message's `importance` says how much it asks for its recipients' attention, and `ack_required` whether it asks each of
them to acknowledge it; `acks` is in a thread read only, for a message that asks.

**What yw writes.** Some messages no member typed: a wide claim's announcements, the request to hand an area over to a
feature claim and the notice that it was handed over, the notice to a member whose stale
claim was taken over, whose claim an admin ended, whose slot hold an admin ended or another member took over, whose slot
hold expired or whose offer lapsed, whose worktree hold an admin ended, the notice to a claim's holder that its pull
request merged, was set aside or left review, or that its ticket was closed in its tracker, that it was released because
nothing of its work showed, that areas of it were given back or handed on, the notice of a grant given, an escalation,
and the notice that a member left. yw writes them itself, in the project's name: `author` is
`"dibs"`, `system` is `true` and `label` is `dibs`.

**A claim's conversation.** Everything yw writes to a claim's holder about that one claim goes into the claim's own
conversation: an overlap the radar found and a base that moved under its branch (see
[Branches and overlaps](#branches-and-overlaps)), done by merge, done in the tracker, set aside in review, back from
review, an area handed over to the claim, a grant given for it, taken over (told to the previous holder, in the previous claim's conversation), ended by
an admin, released as stale, areas given back as idle, and areas handed on at a tracker state (see [Items](#items)). yw starts that conversation at the first such message: `thread.author` is `"dibs"`, it is addressed to the
holder alone and filed under the claim's item, and its subject is `Your claim on gh:acme/widgets#42 "Refund rounding"`
(the item's reference, or `#` and its id, and its title). Each message opens with what happened (`Done by merge: pull
request …`). A claim is the one a member took: a renewal keeps its conversation, while a take-over or a new claim after
one ended has a conversation of its own. A conversation deleted by an admin or pruned is started again at the next
message. Since that conversation reaches the holder alone, a message about another member's action names them and how
to write to them (`yw send alice`). Conversations started before keep their subject.

The other messages keep conversations of their own: a request to hand an area over (one per pair of claims), a grant
request, a wide claim's announcement, an escalation, the notices about slots and worktrees, and a member leaving. When a
member's action caused one, that member starts its thread (`thread.author` is their handle, `thread.system` is `false`)
and the message speaks for them: it reaches the thread's other readers, never them, and asks them nothing. When nobody
acted (an expiry, a lapse, the operator's command), yw starts the thread too. What yw writes is never counted toward anyone's limit on raised messages. A message written
before the server knew a system author keeps the author it was stored with. A summary's `importance` is the highest
among its messages and `awaiting_ack` how many of them ask the caller for an acknowledgement not given yet.

### Versions

`GET /v1/version`:

```json
{ "server": "0.5.0", "min_client": "0.4.0", "latest_client": "0.5.0", "sending_keys": true }
```

`min_client` and `latest_client` are `null` while the server does not set them. `sending_keys` says that everything a
member makes takes [the key of its sending](#the-key-of-a-sending). This route is never answered
`426`, so a client too old for the others still learns what to update to; `yw sync --update` reads it at most once a
day.

### Me and members

`GET /v1/me`:

```json
{
  "member": { "handle": "alice", "display_name": "Alice Example", "external_login": null, "role": "admin" },
  "project": { "slug": "widgets", "name": "Widgets shop", "colour": "green" },
  "repos": [{ "id": "default", "remote": null }],
  "settings": { "stale_after": "1d", "heartbeat_every": "1m", "edit_policy": "require-claim" }
}
```

`settings` is the settings document in its normal form (see [Settings](#settings)); applying it again changes nothing.
The project's `name` is `null` until an admin gives it one, and people see its slug instead. When the operator moved the
project to another server, `project` also has `moved`, with the time of the last export and, when the operator gave it,
the address: `"moved": { "at": "2026-03-02T09:00:00Z", "to": "https://yw.example.com" }`. An absent `to` means the
address is not known.

**A project that moved** can only be read. Every request that would change it answers `409 project_moved` and stores
nothing; its message names the new address, and `details.moved_to` holds it, when it is known. Requests that read are
answered as before, and a read that otherwise records something, such as opening a conversation, which marks it read,
records nothing. Three changes are still taken, each on this server alone: a member deletes their GitHub token, removes
a notification channel, and signs in to and out of the web pages. The way on is the same request on the server at that address, with the same token.

**A project to be deleted** can only be read as well, for the 7 days until it is erased. `project` then has `ends`:
`"ends": { "at": "2026-03-09T09:00:00Z", "by": "alice" }`, with `null` for `by` when the operator asked. Every request
that would change it answers `409 project_ends`, with the same two in `details`, but for the three changes above and for
`POST /v1/admin/project/keep`. After `at` every token of the project is `unauthorized`. A project that moved and is to
be deleted here tells only of the move. No route under `/v1` begins a deletion, because agents read the files that hold
an admin's token: an admin begins one in the browser, the operator on the server (see
[operations](operations.md#delete-a-project)).

`GET /v1/members` answers `{ "members": [member, …] }`, ordered by handle.

### Signing a browser in

`POST /v1/sign-in-tickets` takes no body and answers `201` with a ticket, by which a person who has their token in one
place, such as their terminal, signs a browser in without pasting it:

```json
{ "ticket": "yw_…", "expires_at": "2026-03-02T09:01:00Z" }
```

The browser opens `<address of the server>/ui/enter?next=<page>#<ticket>`, where `next` is the path of a page such as
`/ui/kanban`. A browser sends no server what stands behind the `#`. The page names the member and the project, and signs
nobody in before the person says so.

A ticket works once and for a minute, and a member has one: a newer one ends it. The server keeps its hash, in memory
alone, so a restart ends it too. It is no token: no other route takes it. An integration is answered `403 forbidden`.

On a server that sends mail, the same page signs in with a link sent to a member's mail address, once they allowed that
in Settings. Its ticket works once and for 15 minutes, and several may be valid at a time; signing in with one ends the
others of that address. It stands for the address and not for a token: whom it signs in is looked up when it is used, so
a member who took the permission back, changed the address, got a new token or was removed is signed in by it no longer.
Such a link is asked for on the sign-in page alone, and no route under `/v1` sends one.

### Outside channels

When a message waits for a member that none of their sessions showed them within 10 minutes — a high or urgent message
another member wrote, other than a request for a grant, or an urgent message of yw — or an escalation names them as an
arbiter, yw tells them through their confirmed channels: a direct message from the server's Slack bot, a message from
its Telegram bot, or a mail. A notice names the project, what waits and who wrote it, the conversation's subject and a
link to it below the server's public address; never a message's body. Each member sets their own channels, per project;
`{kind}` is `slack`, `telegram` or `email`, and any other text is answered `404 not_found`. The server offers a kind
only when its operator configured the bot or the mail account for it.

`GET /v1/me/notify` lists every kind the server offers and every kind the caller has a channel of, in that order:

```json
{ "channels": [
  { "kind": "slack", "offered": true, "address": "U0ALICE01", "state": "confirmed" },
  { "kind": "telegram", "offered": true, "state": "pending", "expires_at": "2026-03-02T09:15:00Z" },
  { "kind": "email", "offered": true, "state": "none" }
] }
```

`state` is `none` (no channel of the kind), `pending` (waiting for its code; `expires_at` says until when), `confirmed`
(yw tells the caller there) or `broken` (the channel answered that the address is gone; nothing goes there until it is
set again). `address` is absent for `none` and for a Telegram chat still to be linked.

`PUT /v1/me/notify/{kind}` with `{ "address": "U0ALICE01" }` (a Slack member id) or `{ "address": "alice@example.com" }`
replaces the caller's channel of the kind, a confirmed one included, with one waiting for a new code, sends the code to
the address, and answers `200 { "state": "pending", "expires_at": "…" }`. Nothing but the code goes to an address before
it is confirmed. Telegram takes `{}`: the answer carries the code and the bot, `{ "state": "pending", "expires_at": "…",
"code": "K7QM2XPN4R", "bot": "acme_yw_bot" }`, and the member sends `/start <code>` to the bot from their own chat
with it, which links that chat. The bot answers in the chat either way; when a chat is linked, yw also writes the
member a message naming the project, so a link they did not make shows in their inbox. A code is valid for 15 minutes,
and a new one for the same kind may be asked for a minute after the last, whether the channel was removed, confirmed or
ended by wrong codes meanwhile. Refusals: `channel_unavailable` (`409`: the server has no bot or mail account for the
kind), `channel_address_invalid` (`422`), `code_too_soon` (`429`, details: `retry_at`), `channel_unreachable` (`422`:
the code did not go out, and the caller has no channel of the kind until they set it again).

`POST /v1/me/notify/confirm` with `{ "code": "K7QM2XPN4R" }` confirms the caller's pending Slack or email channel whose
code it is, and answers `200 { "kind": "slack", "state": "confirmed" }`. Refusals: `nothing_to_confirm` (`404`: no
channel of the caller waits for a code), `confirm_wrong` (`422`, details: `left`, the fewest tries left on the caller's
pending channels), `confirm_exhausted` (`422`: that was the fifth wrong code; the pending channel ended),
`confirm_expired` (`422`).

`DELETE /v1/me/notify/{kind}` removes the caller's channel of the kind and everything waiting to be sent there, and
answers `204`, whether or not there was one.

### Tracker tokens

yw acts on GitHub in a member's name with the member's own token: each person stores theirs, and nobody else's is
used for them. The server keeps tokens only when its operator gave it a key file (`YW_TOKEN_KEY_FILE`, see the
operations guide) and it can check a token with GitHub. Otherwise each route below answers `409 tracker_off`, and its
message says which of the two is missing. No answer, event, message or log line carries a token.

`PUT /v1/tracker/token` takes the token alone as the body, as plain text (`Content-Type: text/plain`): at most 512
letters, digits, `_`, `-` or `.`, with blanks around it ignored. Any other body is refused with `400 invalid_token_body`,
and a body above 1 KiB with `413 body_too_large`. GitHub is asked whose the token is before anything is stored, and it
must carry the `repo` and `project` scopes. When the caller has no GitHub login recorded, the token's login becomes it.
A token replaces the caller's earlier one, a refused one included. It answers `200 { "token": status }`:

```json
{ "token": {
  "state": "usable", "login": "bob-gh", "scopes": ["repo", "project"],
  "set_at": "2026-03-02T09:00:00Z", "last_used_at": null, "refused_at": null, "refused_reason": null
} }
```

Refusals, each with nothing stored:

| Code | Status | When |
|---|---|---|
| `token_refused` | `422` | GitHub refused the token. |
| `tracker_unavailable` | `503` | GitHub could not be asked; try again later. |
| `token_scope_missing` | `422` | The token lacks a scope (details: `missing`); the message names `gh auth refresh -s project`. |
| `token_login_taken` | `409` | Another member of the project signs in to GitHub as that login (details: `login`). |
| `token_login_mismatch` | `409` | The token signs in as another login than the one recorded for the caller (details: `login`); the message names both. Logins are compared ignoring case. |

`GET /v1/tracker/token` answers the same `{ "token": status }`. `state` is `none` (no token: every other field is
null), `usable`, `refused` (GitHub refused the token, or said it may not do what yw asked of it, when yw used it;
`refused_reason` is `refused` or `missing_permission`) or `set_again` (the token was stored under another key of the
server, or cannot be read; `refused_reason` is `unreadable`). A token that is not usable is not used again until the
member stores a new one, and yw tells the member once, in a `high` message. `scopes` is null when GitHub reports none,
as for a fine-grained token. `last_used_at` is written at most once a minute.

`DELETE /v1/tracker/token` deletes the caller's token and answers `200 { "removed": true }`, or `{ "removed": false }`
when there was none. Removing a member deletes their token too. After the project moved, each of the two servers may hold
the token, and each deletes only its own.

`GET /v1/tracker/tokens` (admins) answers every person of the project, by handle, never a token:

```json
{ "members": [
  { "handle": "alice", "login": null, "state": "none", "usable": false },
  { "handle": "bob", "login": "bob-gh", "state": "usable", "usable": true }
] }
```

### Saved texts

A member keeps texts for themself, to put into what they write on the web pages: 100 at most, each under a name of its
own. These routes answer about the caller's texts alone; no other member can read them, admins included.

`GET /v1/texts` answers them by name:

```json
{ "texts": [{ "name": "bug-report", "words": "Steps:\nExpected:\nActual:" }] }
```

`PUT /v1/texts/{name}` with `{ "words": "…" }` saves a new text. With `instead_of`, the name of a text of yours, it takes
that one's place, so the same request changes the words of a text, its name or both:

```json
{ "words": "Steps:\nExpected:\nActual:", "instead_of": "bug-report" }
```

A name is 1 to 40 characters: letters and digits of any alphabet, the marks some alphabets put on a letter, `-` and `_`.
Its capital letters become small ones, and it does not begin with a mark. The words are 1 to 8000 characters after
trimming, with no control characters but tabs and line breaks, which are `\n` alone. What breaks these rules is
`invalid_request`, with `name`, `words` or `instead_of` in `details.field`. Success is `200 {}`, and the same request
sent again is answered the same. Refusals:

| Code | Status | When |
|---|---|---|
| `text_name_taken` | `409` | Another text of yours has the name. A new text never replaces one: name it in `instead_of`. |
| `texts_full` | `409` | You have as many texts as a member may keep, `details.limit`. Changing one still works. |
| `not_found` | `404` | You have no text of the name in `instead_of`. |

`DELETE /v1/texts/{name}` deletes a text and answers `200 {}`, also when there is none of that name.

Removing a member deletes their texts. No event tells of a text.

### Labels

A project has up to 100 labels of its own, and each item up to 20 of them. Every member may make, change and delete
them; an integration only reads them. They have nothing to do with the labels of an issue in the tracker: yw neither
reads those into an item nor writes its own there.

`GET /v1/labels` answers them by name. `items` says how many items have each, whatever stage those are at:

```json
{ "labels": [{ "name": "bug", "colour": "red", "items": 3 }, { "name": "team/ui", "colour": "teal", "items": 0 }] }
```

`PUT /v1/labels` with `{ "name": "bug", "colour": "red" }` makes a label. Without a `colour` it is gray. With
`instead_of`, the name of a label there is, it takes that one's place on every item that has it, so the same request
renames a label, recolours it or both, and a `colour` left out stays as it was:

```json
{ "name": "defect", "colour": "orange", "instead_of": "bug" }
```

A name is 1 to 40 characters: letters and digits of any alphabet, the marks some alphabets put on a letter, `-`, `_`,
`.`, `/`, `:` and single spaces inside it. It begins with a letter or a digit, its capital letters become small ones,
a letter and a mark sent after it become the one sign they are written as (Unicode's form NFC), and it is not `none`. A colour is `gray`, `red`, `orange`, `green`, `teal`, `blue`, `violet` or `pink`. What breaks these
rules is `invalid_request`, with `name`, `colour` or `instead_of` in `details.field`. Success is `200 {}`, and the same
request sent again is answered the same. Refusals:

| Code | Status | When |
|---|---|---|
| `label_name_taken` | `409` | Another label has the name. A new label never replaces one: name it in `instead_of`. |
| `labels_full` | `409` | The project has as many labels as it may have, `details.limit`. Changing one still works. |
| `not_found` | `404` | The project has no label of the name in `instead_of`. |

`DELETE /v1/labels?name=team%2Fui` deletes a label, takes it off every item that has it, and answers how many those
were, `{ "items": 2 }`. When there is none of that name, `items` is 0.

An item gets labels from [`POST /v1/items` and `PATCH /v1/items/{id}`](#items). Each change of a label itself is one
event `label_changed`; it is no change of the items that have it.

### Sessions

`POST /v1/sessions`, body `{ "host": "laptop", "label": "laptop/cli", "agent": "cli", "push": false }`; `host`, `label`
and `agent` are required, `push` (default `false`) says the session can be woken while idle. Answers `200` with the
session. A label registers once per member; registering it again updates the session, keeps its id and counts as the
session's sign of life: a session that can be woken registers again every minute while it runs.

`POST /v1/heartbeat`, body
`{ "session_id": 7, "checkout": "3f0c9a4e1b7d2c8a5e6f0b1a2c3d4e5f", "repo": "api", "branch": "bob/42-refunds",
"edits": { "areas": ["api:billing"], "outside": false } }`, keeps the session seen and answers `{ "refreshed": [12] }`:
the items of the claims the edits it reports refreshed. A heartbeat by itself keeps no claim alive. A claim stays live
while its own work shows — an edit made under it, whether the server checked it or the hooks reported it with the next
heartbeat; a push of its branch (a footprint report that changed what was stored); claiming it again; a pull request it
waits for — and goes stale `stale_after` after the last of those.

A working claim that goes the project's `release_after` (7 days unless the settings say otherwise) after the last of those
signs is **released** by the server's sweep, which runs every 30 seconds: the item is `open` again, what the claim held
or waited for is let go as any ending lets it go (an area another claim waits for moves to it), an event
`released_stale` is appended, and its holder is told in the claim's conversation, in a `normal` message from yw:
"Released: yw released your claim on work item … because nothing of its work showed for 7d: no edit made under it, no
push of its branch, no renewal. The item is open again. If the work goes on, claim it again". A claim in review is never
released this way. The sweep decides on the claims as stored when it takes the project, so a request that showed the
claim's work first keeps it.

Each area a claim holds keeps a clock: when the claim declared it (taking or renewing the claim with it named, or having
it handed over) or gained it by an edit, moved by every later declaration of it and by every edit attributed to the
claim in it, whether the server checked the edit or a heartbeat reported it, and restarted by a sweep that finds the
claim's footprint keeping it (below). A renewal that names an area restarts its
clock; one that names none keeps the clocks the claim had. A take-over is a new claim, so every area it keeps from the
previous one starts its clock at the take-over. Areas held when the server was upgraded to keep clocks start theirs at
the upgrade. The same sweep **gives back** an area of a live claim (worked on and seen within `stale_after`, or in
review) whose clock is older than the project's `idle_area_after` (7 days unless the settings say otherwise) and that no
path of the claim's stored footprints falls in (a path falls in the first area of its repository, in declaration
order, that contains it); an area of a repository whose footprint is `truncated` stays, since a path the forge left out
may fall in it. Such an area kept by the footprint has its clock restarted by the sweep, without the claim counting as
seen, so the footprint is not read for it again before `idle_area_after` has passed once more. An area given back: the
claim holds the area no more, the grants its holder gave in it end, an area another claim waits for
moves to that claim, an event `areas_returned` is appended, and its holder is told in the claim's conversation, in a
`normal` message from yw: "Areas given back: yw gave back api:billing of your claim on work item … : no path of its
branch is in them and nothing was edited there under the claim for 7d. To take them back while they are free, declare
them again (yw claim … --area api:billing)." Giving areas back is no sign of the claim's work: when the claim was last
seen stays as it was. A stale claim keeps its areas for the release rule. To keep an area the branch has not touched
yet, edit in it or name it when claiming again.

The guard answers most edits from what its machine knows (an area the member is known to hold, from a status or an
edit check under 30 seconds old) and never asks about a path no area governs, so the hooks record each edit they let
through that way, and each edit they let through when the server gave no decision on it (unreachable, or no answer), and
the next heartbeat reports it in `edits`: `areas`, at most 200, each `repo:area`, the areas of those edits since the
last heartbeat that carried them, and `outside`, whether such an edit was made in a path no area governs. Edits are
attributed as an edit check attributes them, each area to one claim: of the caller's live claims, wherever they were
taken, the one most recently claimed or renewed among those that declared the area, else among their wide claims that
name it, else among those that only gained it, is seen now, and that area's clock moves; the caller's other claims
holding the area are not. An area another member's live claim holds refreshes nothing. An area no live claim holds makes
the caller's target claim, among those that do not wait for it, seen now; no clock moves and no area is given, since
only an edit check gives a claim an area. An edit outside every area makes
the caller's target claim — of the live claims they work on, the one most recently claimed or renewed, else of those in
review — seen now. A report of no edit refreshes no claim, and a heartbeat without `edits`, as a client released before
this field sends, keeps its session seen and refreshes no claim either: its member's claims stay live only by the edit
checks that reach the server, pushes and renewals until they update their client. More than 200 areas, or one that is
not `repo:area`, is `invalid_request` naming `edits.areas`. The client sends what it recorded with each heartbeat and
removes it once the server accepted the heartbeat; a heartbeat that failed leaves it for the next.

The command line keeps a heartbeat clock for each session: every session whose hooks run sends a heartbeat at most once per
`heartbeat_every`, and one session's heartbeat never holds back another's, so every active session reports its
checkout each interval. Another session's sync does not hold a session's heartbeat back: when one runs, or started
less than fifteen seconds ago, a hook whose session's heartbeat is due starts a sync of that heartbeat alone
(`yw sync --heartbeat-only`), which waits up to ten seconds for the running one to end. The sync a hook starts to do
everything due waits as long, since such a heartbeat-only sync may take the lock first; `yw sync` run in a terminal
waits a second. The work done once for the
machine (refreshing its caches, the pool worktrees' signs of life, the check for a newer client) still starts at most
once in fifteen seconds. A session busy in one long tool call fires no hook, and sends none, until the call ends.

`checkout`, `repo` and `branch` are optional. `checkout` names the checkout the session works in: 32 lowercase
hexadecimal characters, the first 16 bytes of the HMAC-SHA-256 of the absolute path of the checkout's root, as the file
system resolves it, keyed with 32 random bytes the client makes once and keeps in its state directory (`checkout-key`,
readable by its user only). The key is never sent, and the machine's id is not part of the token, so the server can
tell a member's checkouts apart, but neither it nor anyone holding its database can work out where a checkout is. The
server compares tokens only between sessions of one member. A client that cannot read or keep its key sends no
`checkout`. The sync the command line starts in the background after a command, to send what the hooks counted
(`yw sync --report` without `--session`), sends no `checkout`, `repo` or `branch`: only a session that works in a
checkout reports it. `repo` and `branch` name
the repository the checkout is of and the branch it is on; a checkout on a detached head sends no `branch`, and a
`branch` needs its `repo`.

A heartbeat that names its checkout stores that the session reported working there now, on a branch or not. When it is
on a branch of a repository the project lists, the branch is recorded, learned from the checkout, on one claim at
most: the one live claim this session took or last renewed and works on (not in review), and only while, within the
last hour, the session reported no other checkout and no other session of the member reported this one (see
[Branches and overlaps](#branches-and-overlaps)). A heartbeat that names no checkout
stores none and records no branch; one that sends `repo` and `branch` without `checkout`, as a client older than the
checkout token does, has them checked and then ignored. Refusals add `invalid_request` for a malformed `checkout`, a
malformed `repo` (whether or not a `branch` comes with it) or `branch`, or a `branch` without `repo`.

`reports`, optional, carries what the session's machine counted, at most 7 days, each day once, and `machine` the id
the member's yw gave that machine once (32 lowercase hexadecimal digits, 128 random bits; see
[Pilot figures](#pilot-figures)):

```json
{ "session_id": 7,
  "machine": "9f86d081884c7d659a2feaa0c55ad015",
  "reports": [
    { "day": "2026-03-02",
      "counts": { "held_by": 2, "unreachable": 1 },
      "durations": [ { "agent": "neutral", "event": "before_tool", "buckets": [40, 10, 0, 0, 0, 0, 0] } ] }
  ] }
```

Each day is kept for the caller and the machine — by its id, whatever the machine is called, so a renamed machine keeps
one report a day and two machines of one name keep two — replacing what was kept for that member, machine and day; the
`host` the session reported is kept beside it. A report that differs from the one kept appends `hook_reported`, one that
does not changes nothing. A day more than 7 days before the day the heartbeat arrives (UTC), or after the day following
it, is not kept. The answer adds `reported`, the days whose report changed what was kept, and `reports_accepted`, every
day whose report was read and is kept, changed or not:
`{ "refreshed": [12], "reported": ["2026-03-02"], "reports_accepted": ["2026-03-02"] }`. A client sends the days that
are not accepted again with a later heartbeat.

**A report never fails its heartbeat.** What the server cannot read is left out, and the heartbeat is applied all the
same: a report without a `day` that is one, whose `counts` are not an object or whose `durations` are not a list, a day
given twice (the first is kept), a day past the seventh, or every report when `machine` is missing or not an id or
`reports` is not a list. Within a report, a count of a kind this server does not know or that is not a whole number, and
a duration whose `agent`, `event` or `buckets` (7 whole numbers) it cannot read, or past the 64th, are left out and the
rest is kept. The server logs each report left out as a warning naming the member and why, never what it held. The
machine's id is in no event and in none of the figures. The browser of the member themselves reads it with their runs and
the checkouts that listen (see `GET /ui/api/run-control`).

`POST /v1/sessions/{id}/end` takes no body: the caller's session `id` ended, and every worktree hold it, or one of its
agents, has in any of the caller's pools ends with it (`worktree_released`, cause `session_ended`). The checkouts it
reported are forgotten, so it no longer keeps another session of the member in the same checkout from recording its
branch. The session stays registered, marked ended: it no longer counts as at work for `no_session_at_work`, nor holds
a message about its claim for itself, until its label is registered again or it sends a heartbeat. Answers `{ "released": [own hold, …] }` (see [Worktrees](#worktrees)), ordered
by pool and worktree, empty when it held nothing, so it may be sent again. `not_found` for a session that is not the caller's.

### Items

`GET /v1/items?ref=gh%3Aacme%2Fwidgets%2342` looks one reference up: it answers `{ "items": [item] }`, or no item. A
request that asks for no page — no `limit`, no `cursor`, and no filter but `status` and `holder` — from a caller that
does not read pages (a `yw` client before 0.3.0, or any caller whose `User-Agent` names no `yw` version) is answered as
before pages: every item that matches `status` and `holder`, by id, as `{ "items": [item, …] }`, with no other key.
Otherwise it answers a page of the items in queue order (by rank, then id), every filter given matching: `stage` (one
stage or several, comma-separated: `open`, `claimed`, `in_review`, `ready_for_qa`, `closed`), `status` (`open`,
`claimed`, `done`, `dropped`), `module`, `severity`, `holder` (a handle; one no member has matches nothing), `held`
(`true` or `false`), `published` (`true`: only items whose issue is published in the project's tracker; `false`: only
the others), `parent` (a local id: only the items that are part of that one) and `label` (one or several,
comma-separated: the items with any of them, and with `none` among them those with no label; a label the project does
not have matches nothing). `limit` is the number of items a page
holds, 1 to 100, 20 unless given; `cursor` is the `next` of the page before.

```json
{
  "items": [
    { …item, "stage": "claimed", "severity": "S2", "module": "billing", "environment": null, "work_type": null,
      "labels": ["bug"], "holds": ["Finance decides the rule"], "link": "https://github.com/acme/widgets/issues/42",
      "parent": 40 }
  ],
  "next": "a0.42",
  "shrunk": false
}
```

Each entry is an item with every key it has always had, and beside them its work fields. `next` is `null` on the last
page; a cursor is opaque: pass it on as it came. A page never holds more than 16 KiB: one that would holds fewer items,
says `"shrunk": true`, and its cursor continues after the last item it holds. `status=done` and `status=dropped` both
read the `closed` stage, so such a page may hold fewer items than `limit` and still have a `next`. Refusals:
`invalid_request` naming `stage`, `status`, `severity`, `held`, `published`, `parent`, `label`, `limit` or `cursor`;
`unknown_module`.

`POST /v1/items`, body `{ "ref": "gh:acme/widgets#42", "title": "Refund rounding" }` (`title` required, the rest
optional; an item without a reference is local). It also takes `priority` (0 to 4, default 2; it places the item in
the queue), `severity` (`S1` to `S4`), `module`, `environment` and `work_type` (each a name the project's settings list
under `[lists]`, else `unknown_module`, `unknown_environment` or `unknown_work_type`, whose message names the allowed
names), `labels` (up to 20 names of the project's [labels](#labels), else `unknown_label`, whose `details.labels` lists
those there are; an integration that names one is refused with `forbidden`), `summary` (up to 8,000 characters, line
breaks and tabs among them, kept as written but for the space at both ends; else `invalid_request` naming `summary`),
and `import_key` (an admin's key for a scripted import: a second create with the same key answers
the item it made; a member who is not an admin is refused with `forbidden`), and `key`, which any member may give
(see [The key of a sending](#the-key-of-a-sending)). Unknown fields are refused. Answers
`201 { "item": …, "created": true, "outcome": "created" }`, or `200` with `"created": false`, `"outcome": "existing"` and
the existing item when the import key, the `key` or the reference already names one; that item is answered before anything else
is asked, so a retried creation finds what the first one made. In a project that lists its repositories, a person's
reference that names a repository the project does not list is refused with `unlisted_repository` (`422`, so a typo
never opens a second item beside the real one); an integration is not refused. `repo` names the listed repository the
item belongs to, by its id (`api`) or its remote's path (`acme/api`): a name the project does not list is refused with
`unlisted_repository` (`422`, `details.repo` the name as written), and one that is not the repository the reference
names with `repository_differs_from_ref` (`422`, `details.repo`). `parent` is the local id of the item the new one is
part of (`not_found` when there is none). The answer carries the item's `parent` and its `labels` too: an item that was
there already stays as it is, so its `parent` may be another one, or `null`, and a label that was asked for may be missing. `publish: true` asks for the item to be published in
the tracker at once. In a project that writes to a tracker (see [Publishing to the tracker](#publishing-to-the-tracker)),
a creation the project's rule publishes at once answers with `issue`: `{ "ref": "gh:acme/widgets#7", "number": 7 }`
when its issue was opened before the answer, or `"pending"` when it is being opened and follows; an item that is not
published yet has no `issue`.

**Similar open items.** A member's new local item is compared with the project's open items first: up to five similar
ones, by meaning when the server has a model (a vector close enough, ordered by meaning and words together) and by
words otherwise (an item holding at least half the title's distinct words of three letters or more). While one of them
has no entry in `answers`, nothing is created and the answer is `409 similar_items_need_answers`, the message saying
how many items look alike and `details.similar` listing those not answered, most alike first. Items are compared by
their titles and the starts of their summaries, and `summary` gives that start: the first 600 characters and `…`, or
all of a shorter one:

```json
{ "error": { "code": "similar_items_need_answers", "message": "1 open item looks like this one; …",
  "details": { "similar": [{ "id": 40, "ref": null, "title": "Refunds arrive a week late",
    "summary": "Customers wait", "status": "open", "stage": "open", "score": 0.033 }] } } }
```

`score` orders the items of one answer and means nothing beside another's. The client sends the same body again with
`answers`, one `{ "item": 40, "kind": "follow_up" }` for each item listed, `kind` one of `same`, `follow_up`, `sibling`,
`twin` or `differs` (else `invalid_request` naming `answers.kind`). Every answer but `same` is stored as a link of the
new item to that item, in the transaction that creates it; a `differs` pair is never asked about again, since an item
linked `differs` is left out of its similar items. `same` creates nothing and answers `200` with that item and
`"outcome": "same"`, at once, even while other items are unanswered; with several `same` answers, the most similar wins.
An answer about an item no longer found similar is ignored. An item with a reference is not compared: it mirrors a
record that exists elsewhere, whose duplicates were that tracker's to find. Neither is an importer's batch
(`PUT /v1/items`), nor an admin's creation with `check_similar: false` and a `reason` (1 to 300 characters, kept on
`item_created` as `similar_unchecked`); a member who is not an admin sending `check_similar: false` is refused with
`forbidden`.

`GET /v1/search?q=refund%20rounding&limit=5` answers the items the phrase finds, best first: `limit` of them (1 to 10,
5 when absent; else `invalid_request` naming `limit`; a missing or blank `q` is `invalid_request` naming `q`), within
16 KiB:

```json
{ "items": [{ "id": 40, "ref": null, "title": "Refunds arrive a week late", "summary": "Customers wait",
  "status": "open", "stage": "open", "score": 0.033 }], "meaning": "on", "shrunk": false }
```

Any item is searched, open or closed, by all the words of its summary, and `summary` gives the start of it: the first
600 characters and `…`, or all of a shorter one. `meaning` is `on` when the items were matched by meaning as well as by
words, and `off` when the server has no model, or the model could not place the phrase: words alone matched then. An answer
that would be larger than 16 KiB holds fewer items and says `"shrunk": true`.

`GET /v1/items/{id}` answers the item, its claim (live or stale), and its context:

```json
{
  "item": item,
  "claim": claim | null,
  "digest": "9f2c…",
  "context": {
    "stage": "in_review", "severity": "S2", "module": "billing", "environment": null, "work_type": null,
    "labels": ["bug"], "summary": "Refunds round half-cents down.", "link": "https://github.com/acme/widgets/issues/42",
    "holds": [{ "id": 3, "kind": "needs_person", "text": "Finance decides the rule", "set_at": "…" }],
    "holds_left_out": 0,
    "qa": { "result": "blocked", "commit": "3f2a91c", "summary": "The invoice shows two addresses",
            "needs_person": "Finance decides the rule", "hold": 3, "by": "bob", "at": "…", "standing": "current" },
    "pull_requests": [{ "pr": "acme/widgets#7", "state": "merged", "merge_commit": "2222…", "deployed_to": ["staging"] },
                      { "pr": "acme/widgets#8", "state": "open" }],
    "pull_requests_left_out": 0,
    "parent": { "id": 40, "ref": null, "title": "Refunds arrive a week late", "status": "open", "closed": false },
    "subtask_count": { "done": 1, "of": 2 },
    "subtasks": [{ "id": 43, "ref": null, "title": "Round each line", "status": "done", "closed": false },
                 { "id": 44, "ref": null, "title": "Round the total", "status": "open", "closed": false }],
    "subtasks_left_out": 0,
    "waits_for": [{ "id": 38, "ref": null, "title": "Name the rounding rule", "status": "done", "closed": false }],
    "waits_for_left_out": 0,
    "holds_back": [],
    "holds_back_left_out": 0,
    "links": [{ "from": 42, "to": 40, "kind": "follow_up", "at": "…" }],
    "links_left_out": 0,
    "footprints": [{ "repo": "default", "branch": "bob/42-refunds", "path_count": 3, "truncated": false }],
    "footprints_left_out": 0,
    "files": [{ "id": 21, "name": "receipt.png", "kind": "png", "media_type": "image/png", "size": 48213,
                "by": "bob", "at": "…" }],
    "files_left_out": 0,
    "evidence": [{ "by": "bob", "at": "…", "head": "Verified on staging: totals match.", "size": 35 }],
    "evidence_left_out": 0,
    "notes": [{ "id": 9, "author": "bob", "at": "…", "text": "Reproduced with two lines of 0.005.", "published": false,
                "edited_at": "…", "reactions": [{ "reaction": "agree", "by": ["alice"] }] }],
    "notes_left_out": 12
  }
}
```

`item` and `claim` keep every key they have always had. `digest`, 64 hexadecimal digits, changes with the title, the
summary, the areas and the files of the item itself, and with nothing else. A hold's `kind` is `until_item` (with `item` and `reaches`,
`merged` or `deployed:<environment>`), `until_commit` (`repo`, `commit`, `environment`) or `needs_person`. `qa` is what the
last check of the item's work came to, in the shape of `outcome` in the answer of `POST /v1/items/{id}/qa`, or `null`
when none was recorded; it is never left out to fit the size of the answer. A pull
request is `open` until it is reported merged or closed. In a project that reads its tracker, a merged one gains
`merge_commit` once the ingest has read it from GitHub, and `deployed_to` names the environments a successful deployment
of a commit containing it reached; both are worked out when the item is read, and left out while there is none. `parent`
is the item this one is part of, or `null`. `subtasks` are the items that are part of this one, in queue order.
`subtask_count` says how many of them are done or closed by their tracker (`done`), of all but the dropped ones (`of`),
whatever the list left out; it is `null` when there is none to count. `waits_for` are the items that block this one,
finished ones among them, and `holds_back` those this one blocks. A note written on GitHub by someone who is no member
carries `tracker_author`, their GitHub login, and its `author` is the project's tracker reader; the key is left out
otherwise. `edited_at` says when the author last changed the note, `reactions` who reacted to it, and `files` which files came
with it, each as in `files` of the item; each is left out while there is nothing to say. `evidence` holds the first 1,000 bytes of each piece and its whole `size`, oldest first; `notes` are the
newest first. The answer is cut to 8 KiB, the text of the summary not counted: it leaves out the oldest notes first,
then the oldest evidence, the last footprints, the last files, the last links, the last items it holds back, its last subtasks, the last items it waits for, the
oldest pull requests and the last holds, one at a time until it fits, and each `…_left_out` says how many of its list
were left out. The summary is always whole, and so are the item, its claim, its labels, its `parent` and `qa`: an answer
in which these take more than 8 KiB beside the summary is longer.

`PATCH /v1/items/{id}`, body `{ "severity": "S2", "module": "billing", "summary": "…", "reason": "triage" }`, changes the
fields given: `title`, `priority`, `severity`, `module`, `environment`, `work_type` (each of the last four `null` to
take the value away), `summary` (up to 8,000 characters, as at the creation; an empty one takes it away) and `parent`
(the local id of the item this one is part of, `null` to take it out of that one). With `only_from_parent`, the local id of the item the caller saw it under,
`parent` changes only while the item is part of that one: otherwise it is left as it is, and the other fields change all
the same. With `only_from_summary`, the summary the caller changed it from (`""` for none), an item that has another by
now is refused with `item_edited_meanwhile` (`409`), and no field or label changes; one that already has the summary
asked for is not refused, so the same edit can be sent again. `add_labels` and `remove_labels`, lists of names, put
[labels](#labels) of the project on the item and take them off; the others it has stay, so two members who label one item at the same time both keep what they did. A label
that is on it already, or is not, changes nothing. One the project does not have is `unknown_label` in `add_labels`,
and nothing to do in `remove_labels`. More than 20 labels on an item, or one name in both lists, is `invalid_request`. `reason`, one line of up to 300 characters, is required. A name off the project's lists is refused
(`unknown_module`, …, naming the allowed names) and nothing changes; an unknown field is refused with `invalid_json`. It
answers the item's fields and each field that changed:

```json
{
  "item": { "id": 42, "title": "Refund rounding", "priority": 2, "stage": "open", "severity": "S2",
            "module": "billing", "environment": null, "work_type": null, "summary": "…", "parent": null,
            "labels": ["bug"] },
  "changes": [{ "field": "module", "before": null, "after": "billing" }]
}
```

The change is one event `item_changed` with the reason and each value before and after; an edit that changes nothing
records nothing. In `changes`, here and in the event, a summary is given by its start, the first 600 characters and `…`,
or all of a shorter one; `item.summary` is whole.

**Subtasks.** An item is part of one other at most, and that one may itself be part of another. An item cannot be part
of itself (`own_parent`, `422`) or of an item that is part of it, directly or through others (`parent_cycle`, `409`).
Being part of an item orders nothing: the parent is claimed, completed and dropped whatever its subtasks are at, and a
subtask is ready whatever its parent is at. Record a dependency where one has to wait for the other. A finished or
dropped item keeps its subtasks and can get new ones.

`POST /v1/items/{id}/move`, body with one place — `{ "before": 40 }`, `{ "after": 40 }`, `{ "top": true }` or
`{ "bottom": true }` — and `reason`, moves an item in the queue, open or finished. It answers `{ "item": 42, "moved": true }`, with
`moved: false` when the item was there already. Refusals: `invalid_request` for no place, two, or no `reason`.

`POST /v1/items/{id}/holds`, body `{ "until": { "kind": "needs_person" }, "text": "Finance decides the rule" }`, holds
the item: it leaves the ready list, with the reason `held`, until the hold is lifted. `until` is
`{ "kind": "until_item", "item": 40, "reaches": "merged" | "deployed:<environment>" }` (lifted when that item's pull
request merges or its work is deployed there, or when that item is dropped), `{ "kind": "until_commit", "repo": "default", "commit": "abc1234",
"environment": "production" }` (lifted when a deployment there contains the commit) or `{ "kind": "needs_person" }`
(lifted only by a member). It answers `201 { "recorded": "hold", "hold": hold, "existing": false }`. Waiting until
another item is **done** — `"reaches": "done"` — is what a dependency means: it is recorded as one, and the answer is
`200 { "recorded": "dependency", "dependency": { "item": item, "blocked_by": item, "changed": true } }`. An admin may
give `source_key`, the key of a scripted hold: a hold sent again with the same key answers `200` with the hold it made
and `existing: true`; a member who is not an admin is refused with `forbidden`. Any member may give `key` (see
[The key of a sending](#the-key-of-a-sending)); a dependency needs none. A hold until an item that already got
that far — dropped, or, for `merged`, done or with a pull request merged — would never lift, and is refused with
`hold_already_met` (`409`).

`DELETE /v1/items/{id}/holds/{hold}?reason=Finance%20answered` lifts a hold of any kind and answers `{ "item": 42,
"hold": 3 }`; a hold the item does not hold is `hold_not_found` (`404`).

`POST /v1/items/{id}/run-question-hold` takes `{ "run": "r-example", "turn": 1 }` and creates a needs-person hold
for that member's question turn. It uses the same answer as the item hold route. Repeating the request returns the
existing active hold with `200` and `existing: true`. `GET /v1/items/{id}/run-question-hold?run=r-example&turn=1`
answers `{ "hold": 3 }` or `{ "hold": null }` without paging the item's holds. Use the returned ID to lift the hold.

`GET /v1/run-questions` answers `{ "questions": [{ "item": 42, "run": "r-example", "turn": 1, "question": "1. Which
rate?", "answer": null }] }`: each question the caller's own runs asked and still hold an item for. `answer` is the text
saved for it, or `null`. `question` holds one to five questions, each on a line of its own that begins with its number.
Under one that offers answers follow one to four lines, `   a) No fee`, lettered from `a`.

`POST /v1/run-questions/{item}/{run}/{turn}/answer`, body `{ "answer": "A zero rate." }`, saves the caller's answer as a
note of the item and answers `{ "ok": true }`. It leaves the hold in place: the run lifts it when it goes on. The same
answer sent again changes nothing. A different one is `run_note_changed` (`409`), and a question that no longer holds its
item is `not_found` (`404`).

`POST /v1/items/{id}/notes`, body `{ "text": "Reproduced with two lines of 0.005.", "publish": false }`, adds a note and
answers `201 { "note": { "id": 9, "at": "…", "text": "…", "published": false }, "existing": false }`. `publish: true`
means the note for the item's issue in the tracker too: its text alone, without its files. An admin may give
`source_key`, as for a hold. `files`, the ids of up to 10 files you sent ahead for it, attaches them to the note
(see [Files of an item](#files-of-an-item)); it cannot be combined with `source_key` or `run_note`. Neither can `key`,
which any member may give (see [The key of a sending](#the-key-of-a-sending)).

A person can add an unpublished run note with `"run_note": {"run": "r-example", "turn": 1, "kind": "question"}`.
Use a positive turn number and a kind of `question` or `answer`. The item, signed-in member, run, turn, and kind
identify the note. Repeating the same note returns `200` with `existing: true`, and changing the text returns
`409 run_note_changed`. This field cannot be combined with `source_key` or `publish: true`.
On retry after an upgrade, the server can reuse a note written by an older client. It identifies the turn from the
stored sequence of that member's questions and answers for the run, then saves the run note identity on the original note.

`PATCH /v1/items/{id}/notes/{note}`, body `{ "text": "It rounds per line.", "only_from": "It rounds per order." }`,
changes what a note says and answers `{ "note": { … , "edited_at": "…" }, "changed": true }`; `changed` is `false` when
the note said so already. `only_from` is optional: with it, a note that says something else by now is left as it is,
and the answer is `note_edited_meanwhile` (`409`). `DELETE` on the same address deletes the note, its files and the reactions
to it and answers `{ "removed": true }`, or `false` when the item has no such note any more. Only its author can do
either; anyone else is refused with `forbidden`. A note that is also a comment in the tracker, or that a program
recorded (a run's question or answer, a scripted note), is `note_stays` (`409`). The history keeps who changed or
deleted a note and when, not what it said.

`PUT /v1/items/{id}/notes/{note}/reactions/{reaction}` gives a note your reaction, `DELETE` takes it back. `reaction`
is `agree`, `done`, `looking` or `thanks`. Anyone may react to any note, once with each. Both answer
`{ "given": true, "changed": true }`: whether your reaction is there now, and whether that is new.

#### The key of a sending

A connection may break after the server made a change and before you read the answer. Give a new item, a hold, a note, a
conversation or a message in one a `key` in its body, and you can send it again without making it twice: `200` then
answers what the first sending made, as it says now, with `existing: true` (`"created": false` for an item). A key is
1 to 64 lowercase letters, digits or dashes. Make a new one for each new thing: a key you gave before answers what you
made under it, whatever else the body says. A key is yours alone; for a hold or a note it counts within one item, and
for a message within one conversation. A server that takes a `key` for all of these answers `"sending_keys": true` to
`GET /v1/version`; one that leaves the field out may pass over the `key` of a message and post it twice. `key` beside
`source_key`, `import_key` or `run_note` is `invalid_request`.

#### Files of an item

A file is attached to an item itself or to a note on it. An item has 50 of its own at most and a note 10, each file
holds up to 10 MB, and the files of a project hold 1 GB together, or what `YW_FILES_LIMIT` says
(see [operations](operations.md#files)). `MB` and `GB` here count in steps of 1024.

`POST /v1/items/{id}/files?name=receipt.png&key=5f0c…` attaches a file. The body is what the file holds, as it is:

```sh
curl --fail-with-body --request POST --header "Authorization: Bearer $YW_TOKEN" \
  --header "Content-Type: application/octet-stream" --data-binary @receipt.png \
  "https://yw.example.com/v1/items/42/files?name=receipt.png&key=$(uuidgen | tr 'A-Z' 'a-z')"
```

```json
{ "file": { "id": 21, "name": "receipt.png", "kind": "png", "media_type": "image/png", "size": 48213,
            "by": "bob", "at": "2026-03-02T09:00:00Z" }, "existing": false }
```

- **`name`** is 1 to 200 bytes: one name and no path, with no control character and none that a reader is not shown.
- **`key`** names this sending: 1 to 64 lowercase letters, digits or dashes. Make a new one for each file, and send the
  same one again when the answer was lost: `200` with `existing: true` then answers the file that is there already. A key
  you gave to a file of another item, name or size is `invalid_request`.
- **`draft=true`** sends the file ahead of a note. Only you know of it until a note of yours on the same item names it in
  `files`. One that no note took within a day is removed by the next daily pass. You may have 20 waiting on one item.
- **`kind`** is told from what the file holds, never from its name or the request's `Content-Type`: `png`, `jpeg`, `gif`,
  `webp`, `text` (UTF-8 without a NUL) or `other`.

Refusals: `invalid_request` naming `name`, `key` or `body` (an empty file), `file_too_large`, `too_many_files`,
`files_full`, and `too_many_uploads` when no turn came within 10 seconds: the server takes in 4 files at once, 2 of one
member. Files can be attached to a done or dropped item too.

`POST /v1/items/{id}/notes` with `files` attaches the files to the new note, all or none. A file that is not yours, not of
this item, removed or attached already is `file_gone` (`409`), with the ids of all such files in `details.files`, and no
note is made. Give the note a [`key`](#the-key-of-a-sending), so that it can be sent again when its answer was lost.

`GET /v1/items/{id}/files` answers `{ "files": [file, …], "digest": "9f2c…" }`: every file of the item and of its notes in
the order they were attached, also those `files_left_out` counts. A file of a note has `note`, the note's id. `digest` is
the one the item itself has, read at the same moment as the files.

`GET /v1/items/{id}/files/{file}` answers what a file holds. `Content-Type` is the file's `media_type`, `text/plain;
charset=utf-8` for a text and `application/octet-stream` for `other`. `Content-Disposition` is `inline` for a picture and
`attachment` for everything else, and no file runs a script in a browser. What a file holds never changes, so its `ETag`
sent back in `If-None-Match` is answered `304`. The server sends 16 files at once, 4 to one member; when no turn came
within 10 seconds the answer is `too_many_downloads`. A file not taken whole in 2 minutes is broken off.

`DELETE /v1/items/{id}/files/{file}` removes a file of the item or of a note and answers `{ "removed": true }`, or
`false` when it is gone already. The note stays. A member who neither attached the file nor is an admin is refused with
`forbidden`. The history keeps what the file was called and who removed it. `?draft=true` removes a file only while it
waits for its note, so that a file a note took meanwhile stays: the answer is then `false`.

**Following an item.** `PUT /v1/items/{id}/follow` makes you follow an item, `DELETE` ends it, and both answer
`{ "following": true }` with how it stands now. You also begin to follow an item when you create it, claim it, take it
over, write a note on it or attach a file to it. An item you create by a reference or an import key is not followed for that alone, nor is
one you write a note on with `source_key` or `run_note`. A `key` changes nothing in this. Once you ended a follow, only `PUT` begins it again. Nobody
else sees what you follow.

`GET /v1/news` answers what others did to the items you follow since you began to, newest first, 100 at most:

```json
{
  "news": [{
    "event": { "id": 812, "at": "…", "kind": "note_added",
               "payload": { "item": 42, "note": 9, "by": 8, "publish": false }, "members": { "8": "bob" } },
    "by": "bob",
    "item": { "id": 42, "ref": "gh:acme/widgets#42", "title": "Refund rounding",
              "link": "https://github.com/acme/widgets/issues/42" },
    "other": null,
    "read": false
  }],
  "through": 815,
  "more": false
}
```

`event` is an event of the item's history. `by` is `null` for what a merge, the tracker or yw itself did. `other` is the
other item the event names, as in a link. `more` says that there is older news than the list holds. With
`?unread=true` the list holds only what you have not read. What you did yourself is no news to you. News is
an event of one of these kinds, and no other event of the item's history is: `claimed`, `taken_over`, `released`,
`force_released`, `released_stale`, `completed`, `completed_by_merge`, `completed_by_close`, `item_reopened`,
`item_updated`, `item_changed`, `item_dropped`, `stage_changed`, `review_started`, `review_ended`, `hold_set`,
`hold_lifted`, `qa_told`, `note_added`, `file_attached`, `linked`, `unlinked`, `dependency_added` and
`dependency_removed`.

`POST /v1/news/read`, body `{ "through": 815 }` or `{ "events": [812] }`, marks news as read and answers `{}`: all of it
up to that event, or those events alone, 100 at most. Send the `through` a list answered, so that nothing that came
after the list is marked. When the list says `more`, `through` also marks the older news it left out; send its `events`
to mark only what it holds. A body with both or neither is `invalid_request`.

`POST /v1/items/{id}/stage`, body `{ "stage": "ready_for_qa", "reason": "merged and deployed" }`, moves a claimed item's
work to `ready_for_qa` or back to `claimed`; another stage, `in_review` included, is `invalid_stage_move` (`409`): an
item reaches `in_review` only when a pull request is recorded for review. The claim's own state stays as it is. With
`"only_from": ["in_review"]` the move is made only from one of those stages: an item at another stays where it is, and
the answer says so with `from` equal to `to`. It answers `{ "item": 42, "from": "claimed", "to": "ready_for_qa" }`.

`POST /v1/items/{id}/qa` records what a check of an item's work came to:

```json
{ "result": "blocked", "commit": "3f2a91c", "summary": "The invoice shows two addresses",
  "needs_person": "Which address should the invoice show?" }
```

`result` is `passed`, `failed` or `blocked`. `summary` says what the check found, in one line of 1 to 280 characters.
`commit`, optional, names what was checked by 4 to 64 hexadecimal digits: give the head commit of the pull request, not
the commit a build merged it into, which counts as another commit. `needs_person`, optional with any result, says what
a person has to decide, in one line of 1 to 200 characters. A claimed item takes an outcome at any stage, and so does a
done one; an open or dropped item is `qa_not_accepted` (`409`). A field that is missing or against its rule is
`invalid_request` with `details.field`; an unknown field is `invalid_json`.

It answers `201`:

```json
{ "item": 42, "existing": false,
  "outcome": { "result": "blocked", "commit": "3f2a91c", "summary": "The invoice shows two addresses",
               "needs_person": "Which address should the invoice show?", "hold": 71, "by": "bob",
               "at": "2026-03-02T09:00:00Z", "standing": "current" } }
```

- An outcome moves no stage, completes no claim and closes nothing. Move the stage or complete the item with their own
  routes.
- With `needs_person`, the item gets a `needs_person` hold with that text. `hold` is its id while it stands and `null`
  once it is lifted; a person answers it by lifting it (`DELETE /v1/items/{id}/holds/{hold}`).
- The item shows the newest outcome, and its history keeps every one. A newer outcome also lifts the hold the one before
  put on the item, if that still stands. Other holds stay.
- The same outcome told again by the same member (`result`, `commit`, `summary` and `needs_person`) records nothing and
  answers `200` with `"existing": true`. After the work went back, or after the hold it put was lifted, it is another
  check and answers `201`. Naming the commit keeps a later check apart from a repeat.
- `standing` says whether the outcome still speaks of the work. `went_back`: after it was told, the work went back to
  `claimed`, because the item was claimed or reopened, its review ended or its stage was moved there; a takeover or a
  renewal does not count. `other_commit`: yw knows the head commit of a pull request of the item that is open, or was
  merged after the outcome was told, and `commit` is the head of none of its open and merged ones; an abbreviated name
  matches the full one. It holds for completed work too. `current`: neither. An outcome told once every pull request was
  merged is taken at its word: the commit that was deployed and checked holds them. A hold stays whatever the standing,
  until it is lifted.
- It is one news, `qa_told`, to each follower of the item but its author (`GET /v1/news`). yw sends it to no outside
  channel.

`POST /v1/items/{id}/drop`, body `{ "reason": "nobody needs it" }`, drops an open item and answers `{ "item": 42 }`.
An item somebody holds is `claimed_item_cannot_be_dropped` (`409`); a closed one is `item_not_open`.

`POST /v1/items/{id}/publish`, with no body, opens the item's issue in the project's tracker now, whatever the
project's rule says, under the caller's own GitHub token, and answers `200 { "item": …, "issue": { "ref":
"gh:acme/widgets#7", "number": 7 }, "outcome": "opened" }`. An item that has its issue answers the same with `"outcome":
"existing"` and opens nothing; one whose issue another request is opening answers `202` with `"issue": "pending"` and
`"outcome": "pending"`. Refusals: `not_publishable` (`409`) when the project writes to no tracker, the item is done or
dropped, or its reference names an issue in another tracker (`details.ref`); the refusals of
[Publishing to the tracker](#publishing-to-the-tracker).

`POST /v1/items/{id}/evidence`, body `{ "evidence": "Checked in production." }` (1 byte to 60,000), gives evidence to a
completed item and answers `{ "item": 42, "recorded": true }`. A person's first submission of text already stored
as automated run evidence records their attestation on the same entry. Repeating evidence already given by a person
answers `recorded: false`. An item that is not done is `evidence_not_accepted` (`409`).

`POST /v1/items/{id}/links`, body `{ "to": 40, "kind": "same" }`, links the item to another. `kind` is `same` (the same
work: the newer of the two is dropped when it is open, and the answer names it in `dropped`), `follow_up`, `sibling`,
`twin`, `found_at` or `differs`. It answers `201 { "link": { "from": 42, "to": 40, "kind": "same", "at": "…" },
"dropped": 42, "existing": false }`, or `200` with `existing: true` when the two were linked so already. A link to the
item itself is `link_to_itself`.

In the same transaction, the older item takes over what waited for the one dropped into it. Each item blocked by the
dropped one is blocked by the older one instead (a `dependency_removed` and a `dependency_added` event); when the new
edge would make an item wait for itself, repeat an edge or close a cycle, the old edge is only removed. Each hold until
the dropped item reaches a point now waits for the older one to reach that point (a `hold_set` event for the same hold
id). A hold is lifted instead (a `hold_lifted` event with cause `item_dropped`) when it would make the older item wait
for itself, when it would repeat another hold of its item, or when the older item already got where it waited for, so
the fact it waits for will not come: the older item was dropped, or the hold waits for a merge and the older item is
done or a pull request of it was merged. The subtasks of the dropped item become part of the older one. When the older
item is itself one of them, or part of one of them, that subtask takes the place of the dropped item: it becomes part
of what the dropped item was part of, or of nothing. Each such move is an `item_changed` event.

`DELETE /v1/items/{id}/links?to=40&kind=follow_up&reason=Unrelated%20after%20all` takes a link back, whichever of the
two items it was recorded on, and answers `{ "removed": true }`, or `false` when the two are not linked so. `reason`,
one line of up to 300 characters, is required. A `same` link is `link_stays` (`409`): it dropped an item and moved what
waited for it.

`GET /v1/items/{id}/history?limit=20&cursor=…` answers a page of the item's events, newest first:
`{ "events": [event, …], "next": "118" | null, "shrunk": false }`. Each event is shaped as in the event log
([Events](#events)). `next` reads the page of older events; it is set whenever a page is full, so the page it reads may
be empty. A page never holds more than 16 KiB: one that would holds fewer events and says `"shrunk": true`.

`PUT /v1/items` is how an integration worker feeds the project from an outside tracker (an admin may call it too). Its
body is the whole view the worker read:

```json
{
  "source": "board",
  "complete": true,
  "items": [
    { "ref": "gh:acme/widgets#41", "title": "Refund rounding", "priority": 1, "areas_hint": ["billing"],
      "source_status": "Todo", "closed": false, "blocked_by": ["gh:acme/widgets#40"] },
    { "ref": "gh:acme/widgets#40", "title": "Rate table", "blocker": true }
  ]
}
```

`ref` and `title` are required; `priority` (default 2), `areas_hint`, `source_status`, `closed` (default `false`) and
`blocked_by` are optional. An item marked `"blocker": true` is carried only because a listed item waits for it: it gets
its title and `closed` from the batch, keeps the source it had (none when the batch creates it), and its own facts and
edges are left as they are; a closed blocker is marked closed, and completes the claim on it only when the batch's
`source` is the item's own (below). Unknown fields are refused. One batch reports at most 500 items, each reference once
(`batch_too_large`, `duplicate_ref`). The rules, applied in one transaction:

- An item is keyed by its reference: one the project does not have is created (an event `item_created`), one it has is
  updated only when a fact changed (`item_updated`). A batch equal to what is stored writes nothing and appends no
  event, unless a claim stands on an item it finds closed (below), so a worker may send its view as often as it
  likes.
- An area of `areas_hint` the project does not declare is left out and named in `dropped_hints`, never refused. A bare
  name is the item's own repository's area, else the one area of that name the project declares.
- A `closed` item the project does not know is not created (`skipped_closed`); a known one is marked closed.
- `blocked_by` replaces the item's *imported* edges; an edge a person added with `POST …/dependencies` stays. An edge to
  a reference neither the project nor the batch knows is refused on its own (`unknown_blocker`), and so is one that
  would make two items wait for each other (`dependency_cycle`) or an item wait for itself (`self_dependency`); the rest
  of the batch applies. A closed blocker the project does not know blocks nothing and is dropped.
- With `"complete": true` (the worker read every page without an error; it needs `source`), every open item of that
  source the batch did not mention is marked closed. A partial read never sends `complete`.
- A claim on an item the batch's own source reports closed — by a batch that names its `source`, which lists the item
  or carries it as a blocker whose stored source is that same `source`, whether that changes the item or it was closed
  already — or on an item of that source a complete batch leaves out, whether it closes it now or it was closed
  already, is **completed**, whatever its state (working, in review, stale): it holds no areas any more, the grants on
  it end, what other claims waited for it to hand over moves to them, the item is `done`, an event `completed_by_close` is
  appended, and its holder is told in the claim's conversation, "Done in the tracker: work item … was closed in its
  tracker; the claim on it is done". The items, closures and edges are written first, all in the batch's transaction. A claim on an item the batch
  reports open, or that a partial batch does not mention, is left as it is. A closed blocker of another source or of
  none, or an item reported closed by a batch with no `source`, is only marked closed: that is not its own tracker's
  word, so its claim stands. Nothing in a batch claims or releases anything. The answer does not list the completed
  claims; the log does.
- A claim whose item the batch moves into a tracker state the project's `free_areas_at` lists (see
  [Settings](#settings); none by default) **hands its work on**, whether it is worked on or in review: it gives up every
  area it holds and stops waiting for every area it waits for, and keeps its item, which stays `claimed`. The move is
  read against the item's `source_status` as stored before the batch: the batch names its `source` and lists the item
  (not as a blocker) with a `source_status` that is one of the listed states, compared exactly, while the stored one is
  not or is absent. An item that already sat in a listed state, a listing with no `source_status`, a batch with no
  `source`, and an item the same batch reports closed (that completes the claim instead) hand nothing on, so a claim
  taken while its item sat in such a state is left alone, and the same batch sent again does nothing more. The grants
  its holder gave in those areas end, each wait ends (`wait_withdrawn`, the debt holder told the request no longer
  stands), an area another claim waited for moves to that claim, an event `areas_handed_on` is appended, and the holder
  is told in the claim's conversation, in a `normal` message from yw: "Handed on: work item … moved to "Ready for QA"
  in its tracker, so your claim on it gave its areas up (default:billing). The claim and the item stay yours, and the
  claim completes when the tracker closes the item. Declare an area again (yw claim … --area <area>) only to edit
  there." It is no sign of the claim's work: when the claim was last seen stays as it was. A claim that neither holds
  nor waits for an area is left alone, and nobody is told. This runs after the closed items' claims are completed.

It answers `200`:

```json
{
  "items": [
    { "ref": "gh:acme/widgets#41", "outcome": "created", "id": 52, "dropped_hints": [] },
    { "ref": "gh:acme/widgets#40", "outcome": "unchanged", "id": 51, "dropped_hints": [] }
  ],
  "closed": [47],
  "edges_added": 1,
  "edges_removed": 0,
  "refused_edges": [
    { "item": "gh:acme/widgets#41", "blocked_by": "gh:acme/api#9", "reason": "unknown_blocker",
      "message": "The blocker is neither a work item of the project nor in the batch." }
  ]
}
```

`outcome` is `created`, `updated`, `unchanged`, `skipped_closed` or `refused` (with `refusal: { code, message }`, an
admin naming a repository the project does not list); `dropped_hints` lists `{ area, reason }` with `reason`
`undeclared`, `ambiguous` or `malformed`; `closed` holds the ids a complete batch closed.

### Publishing to the tracker

A project whose settings hold a `tracker` table (see [Settings](#settings)) writes its items to GitHub: each published
item has an issue, and a board card that follows its stage. An item is published when it is claimed, when a member
asks for it (`POST /v1/items/{id}/publish`, or `publish: true` on a creation), and, before that, when its severity is
the table's `min_severity` or worse (`S3` unless given; `S1` is the worst). With `when = "always"` every item is
published as it is created. Switching to `always`, or applying a `tracker` table for the first time, queues the issue
of each open item that is not published and that the new rule publishes; switching back unpublishes nothing.

The issue is opened under the token of the member whose request publishes the item, before the request is answered:
GitHub is given 3 seconds. The claim's answer then carries `issue`, as a creation's does (see [Items](#items)). Each
refusal below leaves the item, its claim and its fields as they were:

| Code | Status | When |
|---|---|---|
| `tracker_token_missing` | `409` | The caller has no usable GitHub token (details: `member`); the message names `yw tracker token set`. A token GitHub refuses at the call is marked refused, and the message says so. |
| `tracker_unavailable` | `503` | The caller's token is paused while GitHub's allowance for it renews (details: `until`), the issue could not be opened in time, or the server has no connection to GitHub. Try again later. |

A claim whose issue could not be opened is refused with `tracker_unavailable`, and yw keeps only the request to open
it. When GitHub may have opened the issue all the same (its answer did not come in time), that request stays
unfinished, so claiming again opens no second issue: the claim is made with `"issue": "pending"`. A claim refused after its issue was
opened (another member claimed the item meanwhile) keeps the issue: the refusal carries `details.issue`. A creation
whose issue could not be opened keeps the item and answers `"issue": "pending"`; yw opens the issue later. An admin's
scripted creation (`check_similar: false`) never waits for GitHub: its issue is queued.

While a project writes to GitHub, its items are made in yw, and an importer's batch (`PUT /v1/items`) is refused with
`409 tracker_owns_items`, changing nothing.

#### The writes that follow

Every other write to GitHub is queued with the change that calls for it and made by the server's tracker worker, which
passes over each such project every 30 seconds: the issues still to open, the board row of each published item, moved
to the column the settings give the item's stage, each note given `publish: true`, as a comment, and, when an item is
done, its evidence as a comment and then the issue closed. A write is made under the token of the
member whose change queued it; a row moved by yw itself (a stale claim released) is written under the token of the
project's `reader`. The writes of one item are made in the order they were queued; one waiting holds back no other
item's writes, and no write of the same item that another member's token makes.

A write whose member has no usable token waits (`waiting_for_token`) until they store one, spending no attempt; when
GitHub starts refusing a member's token, their writes wait the same way and yw tells them once to set it again. One
GitHub refuses (an issue that is gone, a field the board no longer has) is `blocked`, with
GitHub's reason; one that fails for now (GitHub answers `5xx`, or no answer comes) is tried again, after 30 seconds,
then 1, 2 and 4 minutes, and is `failed` after its fifth attempt. When GitHub says a token's allowance is spent, the
token rests until GitHub says it renews, at least 2 minutes after a secondary limit, and the write spends no attempt.
A write whose answer never came is looked for on GitHub before it is made again, so a pass after a crash opens no
second issue and posts no second comment.

`GET /v1/tracker/status` (any member) answers where the project's writes stand:

```json
{ "tracker": {
  "actions": { "queued": 2, "held": 0, "running": 0, "waiting_for_token": 1, "unknown": 0,
               "done": 40, "blocked": 1, "failed": 0, "cancelled": 0 },
  "paused": [ { "member": "bob", "until": "2026-03-02T10:15:00Z" } ],
  "passes": { "worker": { "last_ended_at": "2026-03-02T10:14:30Z", "stopped": null,
                          "unread": [], "cursors": {} },
              "ingest": { "last_ended_at": "2026-03-02T10:14:00Z",
                          "stopped": { "reason": "reader_allowance", "at": "2026-03-02T10:14:00Z",
                                       "resumes_at": "comments acme/widgets" },
                          "unread": [], "cursors": {} },
              "forge": { "last_ended_at": "2026-03-02T10:13:00Z", "stopped": null,
                         "unread": ["reviews acme/widgets"],
                         "cursors": { "acme/widgets": "2026-03-02T10:12:41Z" } } },
  "needs_attention": [
    { "id": 17, "kind": "set_fields", "state": "blocked", "item": { "id": 12, "ref": "gh:acme/widgets#3" },
      "author": "bob", "attempts": 1, "reason": "…", "updated_at": "…" }
  ],
  "writes": [ { "member": "alice", "last_hour": 12 } ],
  "statuses": [ { "repo": "acme/widgets", "sha": "9f2c…", "context": "dibs", "state": "failure",
                  "description": "A freezing action is in progress until 10:30 UTC.",
                  "written_at": "2026-03-02T10:13:00Z" } ] } }
```

`actions` counts every state, zero included; `paused` lists the tokens resting while GitHub's allowance for them
renews; `passes` says when the worker, the ingest and the forge last finished a pass over the project, and `stopped`,
`null` when the last one ran to its end, why a reading pass stopped early: `no_reader_token` (the tracker's reader has
no token GitHub takes, so nothing more was read) or `reader_allowance` (little was left of the reader's allowance), with the
step the next pass starts from in `resumes_at`. `unread` names the steps of the last pass GitHub did not answer
(`pulls acme/widgets`, `reviews acme/widgets`, `files acme/widgets#12`); the next pass reads them again. `cursors`, for
the forge, says by repository the newest change of a pull request it has read. A write on a pull request no item names
(a comment filed with `POST /v1/tracker/comments`) has `item` `null` and `target` `{ "repo", "number" }`; an item's
write has `target` `null`. `needs_attention` lists the
`blocked` and `failed` writes, in the order queued. `writes` lists each member whose token wrote to GitHub in the last
hour, by handle, with how many writes it made, whatever made them; a token writes at most 400 an hour. `statuses`
lists the commit statuses the forge wrote in the last hour and still stands behind, oldest first. `tracker_off`
(`409`) refuses it in a project that writes to no tracker. Its author or an admin acts on such a write
with `POST /v1/admin/tracker/actions/{id}/retry` or `…/cancel` (see [Admin routes](#admin-routes)).

### Comments on pull requests

`POST /v1/tracker/comments` (people), body
`{ "repo": "acme/widgets", "number": 12, "key": "release-7", "body": "Shipped in 7." }`, files a comment on issue or pull
request 12 of `acme/widgets`, written by the worker under the caller's own token with the marker
`<!-- yw comment release-7 -->` after the text. `key` is 1 to 100 letters, digits and `._:/#-`, and is the project's:
the first filing under it answers `201` and `{ "action": action }`, the write as `GET /v1/tracker/status` lists it, and
a later one by the same member on the same issue or pull request answers `200` with that same write and files nothing,
whatever its body. So a filing sent again after its answer was lost posts nothing twice; and a post whose answer GitHub
lost is looked for by its marker among the comments of the login it was written under before it is made again.
Refusals: `tracker_off` (`409`) in a project with no tracker; `comment_key_taken` (`409`, details: `key`) for a key
another member's filing holds, or one on another issue or pull request; `unknown_repo` (`422`, details: `repo`) for a
repository the `tracker` table does not list; `invalid_request` for a missing or malformed field. From the command
line: `yw tracker comment --repo acme/widgets --number 12 --key release-7 --body-file note.md` (`--body-file -` reads
standard input).

### Labels on tracked issues

`POST /v1/tracker/labels` queues an existing label on the issue of an item in the caller's project.

```json
{
  "item": 51,
  "repo": "acme/widgets",
  "number": 7,
  "pr": "acme/widgets#12",
  "checked_sha": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "run": "run-refunds",
  "event": "delivered",
  "event_ref": "release-7",
  "label": "factory: delivered"
}
```

The caller attests that the release identified by `event_ref` includes the pull request and checked
commit. For `event: "closed"`, `event_ref` identifies an authoritative closure made by the run.
The caller must have recorded the pull request for the item. Finishing the claim keeps that
association, and explicitly dropping the pull request removes it. The item must still name the
specified issue in a tracked repository.

The first request for a project, item, run and event returns `201` with `{ "action": action }`.
Replaying the same filing returns `200` with the original action. The worker applies the label
under the caller's tracker token and preserves existing labels. Its status shows the
`add_issue_label` action and the existing retry and cancellation controls apply.

Refusals include `invalid_request` (`422`) for missing or malformed proof fields, `forbidden`
(`403`) for an integration or a caller without the recorded pull request association, `not_found`
(`404`) for an unknown item, `tracker_off` (`409`) when tracking is disabled,
`tracker_label_conflict` (`409`) for conflicting replay, and `tracker_label_target` (`422`)
for an unrelated issue. Upgrade servers that do not provide the route before using reconciliation.

### Ready work and dependencies

`GET /v1/ready?limit=20&cursor=…` answers a page of the caller's ready list and, beside it, the other open items among
it with why each waits:

```json
{
  "ready": [
    { "item": item, "link": "https://github.com/acme/widgets/issues/40", "stale_holder": null }
  ],
  "excluded": [
    { "item": item, "link": "https://github.com/acme/widgets/issues/41", "reasons": [
      { "reason": "blocked_by", "items": [item ref] },
      { "reason": "area_held", "area": "default:billing", "holder": "bob", "item": item ref }
    ] }
  ],
  "excluded_left_out": 0,
  "next": "a0.41",
  "shrunk": false
}
```

A page holds `limit` ready items (1 to 100, 20 unless given) after `cursor`, the `next` of the page before; `excluded`
holds the open items that are not ready between them, and on the last page every one left. `next` is `null` on the last
page. A page never holds more than 16 KiB: it leaves out the last of the items that are not ready first, one at a time,
counting them in `excluded_left_out`; one that still would holds fewer ready items, says `"shrunk": true`, and its
cursor continues after the last ready item it holds. A request with no `limit` and no `cursor` from a caller that
does not read pages (a `yw` client before 0.3.0, or any caller whose `User-Agent` names no `yw` version) is answered as
before pages: every ready item and every other open item, as `{ "ready": […], "excluded": […] }`, with no other key.
The `yw` client always sends `limit`. Refusals: `invalid_request` naming `limit` or `cursor`.

An item is weighed when it is open — not done, not dropped, not closed by its tracker. It is *ready* when no live claim
holds it, it has no hold, nothing it waits for is still unfinished (a blocker stops blocking when it is done, dropped or closed),
and no area of its `areas_hint` is held by another member's live claim. A stale claim does not hide an item: it is
ready, with `stale_holder` naming whose claim went stale (taking it is a takeover). Both lists follow the queue: by rank,
then id; an item's priority places it in the queue when it is created. `reasons` are, in order: `claimed` (`holder`),
`held` (`holds`, the text of each hold in the order they were set), `blocked_by` (`items`), `area_held` (`area`,
`holder`, `item`).
What is held depends on who asks: an area the caller holds does not keep an item from them.

`POST /v1/items/{id}/dependencies`, body `{ "blocked_by": 51 }`, records that the item is blocked by `blocked_by` (both by
local id). The edge is the person's: an import never removes it. `DELETE /v1/items/{id}/dependencies?blocked_by=51`
removes the edge, whoever recorded it (an imported one comes back with the next import that reports it). Both answer
`{ "item": item, "blocked_by": item, "changed": true }`, with `changed: false` when the edge was already there or was not
there. Refusals: `dependency_cycle` (`409`, the blocker already waits for the item, directly or through others),
`self_dependency`, `not_found`, `invalid_request`.

### Claims

`POST /v1/items/{id}/claim`, body `{ "session_id": 7, "areas": ["billing"], "branches": { "api": "bob/42-refunds" } }`.
An area is written as a person writes it: `repo:area`, or a bare name that exactly one repository declares. `branches`
(optional) names the branch the claim's work is on in each repository, the repository by its id (`api`) or the path of
its `remote` (`acme/api`; in a project that lists no repositories, `default`); each is recorded as `named` (see
[Branches and overlaps](#branches-and-overlaps)) on the claim made or renewed, in the same transaction. Answers

```json
{ "outcome": "new", "claim": { "item": 12, "holder": "alice", "areas": ["default:billing"], "…": "…" }, "dropped_areas": [],
  "blocked_by": [], "item": { "id": 12, "ref": "gh:acme/widgets#7", "title": "…", "link": "…" },
  "similar_closed": [{ "item": { "id": 9, "ref": null, "title": "…", "link": null },
    "pull_requests": [{ "pr": "acme/widgets#3", "state": "merged" }] }] }
```

`similar_closed` names up to five done or dropped items similar to the claimed one, most similar first, each with the
pull requests its work was reported in: earlier work to read before starting. They are found by the vector the index
keeps of the claimed item, so a claim never embeds text, and read before the claim's transaction opens; an item not yet
indexed is compared by its words. An item answered `differs` against the claimed one is left out.

`outcome` is `new` for a first claim and `renewed` when the caller already held the item (a stale claim of the caller's
included); a renewal adds the requested areas to those held and lists in `dropped_areas` those it no longer holds
because another member holds them now, another live wide claim names them now, or the settings dropped them. Refusals:
`held` (another member's live claim holds the item), `stale` (their claim is stale: only a takeover may take it),
`area_held` (another member's live claim holds an area, or another claim already waits for it to be handed over; see
below), `kind_fixed`, `unknown_area`, `invalid_area`, `ambiguous_area`, `item_closed` (a dropped item, or a done one
no tracker has open), `unlisted_repository` (`422`, `details.repo` the repository of `branches` as written) for a
branch in a repository the project does not list, `invalid_request` for a `kind` that is neither `feature` nor `debt`,
and for `branches` that is not an object from a repository to a branch name, names a malformed branch, or names one
repository twice with two branches (`details.field` `branches`). A refused `branches` writes nothing. A done item
that an importer lists, or whose reference names an issue of a repository the `tracker` table reads, and that its
tracker has not closed (`closed: false`), is claimed again: the work went on to be checked and came back, or its issue
was reopened, so the claim is made as a new one, the item is `claimed` again, and the log appends `item_reopened`
before `claimed`. This holds whether the item was made from its issue or its issue was opened for the item. Any other
item has no tracker to say so and stays done; a dropped item stays dropped. An area belongs to one member at a time. A claim on a blocked item is made all the same — dependent work
is often started in parallel — and `blocked_by` lists, as item refs, the items it waits for that are neither done nor
closed, for the client to warn about. `item` is the claimed item as an item ref, so a client names it by its reference.

`GET /v1/runs/capabilities` answers `{ "pool": true, "sessions": true }`. `pool` says that the server takes the claims
of managed runs. `sessions` says that the words to a run can have a `wish` (see *Saying something to a run* below). Read
a field that is missing as `false`.

A managed run first calls `GET /v1/runs/capabilities` and requires `"pool": true` before taking a worktree.
It then calls `POST /v1/items/{id}/claim-for-run` with the ordinary claim fields and a `run` such as
`"r-000000000001"`. The session must belong to the caller, have a label like `laptop/r-000000000001`,
and hold a live managed worktree for that item. The response includes `claim.run` while the managed run owns it.
`run_session_mismatch` and `run_worktree_required` are `409` refusals for an invalid session identity or hold.
`run_claim_conflict` (`409`) means the request would change a claim's run ownership or move it to another session.
Use the same run endpoint and session to renew the claim. Two runs of the same member can declare the same areas.
The overlap radar still compares their branches, and edits from a run session update only its own live claim.

**Where a run stands.** The machine a run works on reports it with `PUT /v1/runs/{run}`, where `{run}` is `r-` and 12
lowercase hexadecimal digits:

```json
{
  "seq": 7,
  "items": [{ "item": 42, "claimed_at": "2026-03-01T10:03:14Z" }, { "item": 43, "claimed_at": null }],
  "state": "implementing",
  "held_up": false,
  "round": 2,
  "checks": { "passed": 4, "total": 5 },
  "reason": null,
  "machine": { "id": "0123456789abcdef0123456789abcdef", "host": "alice-mac" },
  "spending": {
    "time_ms": { "taken": 2460000, "limit": 7200000 },
    "cost_micros": { "taken": 1420000, "partial": true, "limit": 10000000 },
    "tokens": { "taken": 1240000 },
    "fixes": { "taken": 1, "limit": 3 }
  },
  "story": {
    "title": "Round the bill once",
    "why": "Cents got lost when each line was rounded.",
    "changes": ["The sum of a bill is exact."],
    "checks": ["tests", "lint"],
    "views": [{
      "name": "cart",
      "caption": "The total of the cart is exact",
      "before": { "sha256": "5e884898da28047151d0e56f8dc6292773603d0d6aabbdd62a11ef721d1542d8", "width": 1280, "height": 2400, "size": 183211, "commit": "9f2c1e7a40b3d5c6e8f1a2b3c4d5e6f708192a3b" },
      "after": { "sha256": "2c624232cdd221771294dfbb310aca000a0df6ac8b66b696d90ef06fdefb64a3", "width": 1280, "height": 2400, "size": 184020, "commit": "4ead0c1b2d3e4f5061728394a5b6c7d8e9f00112" }
    }],
    "pull": "acme/widgets#7",
    "shared": true
  },
  "pipeline": { "name": "bug", "step": "reproduce", "number": 1, "of": 5 },
  "sessions": {
    "current": 2,
    "list": [
      { "number": 1, "agents": "fast", "program": "Agent One", "model": "one-large", "began_at": "2026-03-01T10:00:00Z",
        "context": { "used": 410000, "window": 1000000 }, "shortened": 1 },
      { "number": 2, "agents": "fast", "program": "Agent One", "model": "one-large", "began_at": "2026-03-01T11:30:00Z" }
    ],
    "takes": ["new_session", "agents", "review", "back"],
    "put_off": { "key": "w-7", "why": "not_ready" },
    "turns": [
      { "number": 1, "session": 1, "at": "2026-03-01T10:40:00Z", "files": "can" },
      { "number": 2, "session": 1, "at": "2026-03-01T11:20:00Z", "files": "can", "left_talk": true, "left_work": true },
      { "number": 3, "session": 2, "at": "2026-03-01T11:50:00Z", "files": "can" }
    ],
    "returns": [
      { "number": 1, "at": "2026-03-01T11:30:00Z", "to": { "turn": 1 }, "files": true, "files_before": "can" }
    ]
  }
}
```

| Field | Holds |
|---|---|
| `seq` | Required. The report's number. Each later report of the run has a higher one. |
| `items` | Required. The 1 to 20 items the run works on, each once, the one it was started for first. `claimed_at` is `claim.claimed_at` as the server answered the run's claim; leave it out or `null` before there is a claim. |
| `state` | Required. `preparing`, `implementing`, `checking`, `rechecking`, `reviewing`, `publishing`, `waiting_for_ci`, `waiting_for_answer`, `waiting_for_person`, or one that ends the run: `merged`, `rejected`, `answered` (it gave an answer and no pull request), `failed`, `stopped`. |
| `held_up` | `true` when something other than the work stopped the run, until a person has it go on. `false` by default. |
| `round` | Required. How many times the agent was given the work, the first time included. |
| `checks` | How many checks passed when they last ran, of how many (1 at least). `null` before they ran. |
| `reason` | Why the run stopped or waits, one line of 1 to 500 characters. Only the member who runs it can read it back. |
| `machine` | The machine the run works on: `id`, 32 lowercase hexadecimal digits that stay the same for the machine, and `host`, its name. Leave it out or `null` when it is not known. A stop or a resume asked for in the browser goes to a listener on that machine. Only the member who runs it can read it back. |
| `spending` | What the run took so far: `time_ms`, the time of its work in milliseconds; `cost_micros`, the cost of its agents in millionths of a US dollar; `tokens`, those the agents read and wrote; `fixes`, how many times the work went back to the agent. All four are required in it. Each has `taken`, a whole number, `partial`, `true` when part of it is not known (`false` by default), and `limit`, left out when there is none. A number above 9007199254740991 is kept as that one. `yw` adds what an agent takes when that agent is done. Leave `spending` out or `null` when it is not known. Only the member who runs it can read it back. |
| `story` | What the change is about, once it is on a pull request. `title`, at most 200 characters, may be empty. `why`, the reason for the change, has at most 400. `changes` are at most 5 things a person who uses the project gets, of at most 200 characters each. `checks` name at most 6 of the checks that passed, of at most 100 characters each, and `more_checks` counts the others (0 by default). `title`, `changes`, `checks` and `pull`, the pull request as `<owner>/<name>#<number>`, are required in it, and so is a `why` or at least one of the `changes`. `views` show what the change looks like, at most 6, each with a `name` of its own, 1 to 40 lowercase letters, digits and `-`, and a `caption` of at most 120 characters. `before` is the picture from before the change, left out or `null` when there is none. It has either `after`, the picture of the change, or `missing`, why there is none, in at most 120 characters. A picture is a PNG file: its `sha256` in 64 lowercase hexadecimal digits, `width` and `height` in pixels, 1 to 20,000 each, `size` in bytes, 5 MiB at most, and `commit`, the one it was taken of. `no_views` says in at most 200 characters why there is nothing to see. Leave both out when nobody said. Each text is one line of plain text and holds no character that a reader is not shown. With `shared` every member of the project can read the story; without it (`false` by default) only the member who runs it can. Leave `story` out or `null` when there is none: each report replaces the story of the one before. |
| `pipeline` | Where the run stands in its pipeline, the order of steps it goes through: `name`, what the pipeline is called; `step`, what the step is called; `number`, which step it is, counted from 1; `of`, how many steps there are, at most 12. All four are required in it. A name is 1 to 40 lowercase letters, digits and `-`, and begins with a letter or a digit. Leave `pipeline` out or `null` for a run that follows the usual order: each report replaces the place of the one before. Every member of the project can read it, so everybody sees the names that the owner of the machine gave the pipeline and its steps. |
| `sessions` | The sessions of the run's own agent, the one that does the work: `current`, the number of the one it works in, and `list`, 1 to 100 of them, numbered from 1 with none missing. Each has its `number`, its `program` (one line of 1 to 40 characters) and `began_at`. Left out when they are not known are `agents`, the profile that the agents of the session are from (1 to 40 lowercase letters, digits, `-` and `_`), and the `model` and the `effort` (1 to 200 letters, digits and `-._/:` each). `context` says how large the session is, in tokens: `used`, and `window`, how many the model can hold, 1 at least. Leave it out when the program does not tell. `shortened` counts how many times the program made the session shorter to make room, and is left out at 0. When another agent of the same program goes on in a session, the session tells of that agent. `takes` lists what the `wish` of words to the run can ask for: `new_session`, `agents`, `review` and `back`. Left out, the run takes no words with a `wish`. A name that the server does not know is passed over. `put_off` names words that the machine leaves waiting because it cannot do what they ask for: their `key`, and `why`, which is `no_agents` (it has no such profile), `not_ready` (that agent or reviewer cannot work there now), `too_many_sessions`, `branches_apart` (a review or a return is asked for, and the work on the machine and what the pull request shows went apart), `tree_locked` (a return is asked for, and a git holds the index of the run's worktree, or one that was killed there left its lock), or one of a return with files: `file_in_the_way` (git does not hold a file that stands where one would come back), `submodule_moved` (a submodule is not as it was then), `commit_gone` (the machine does not have the commit of that turn any more) and `others_came_in` (work of others came into the branch since, or its base was written anew, and that would be undone). The server reads any other `why` as `other`. Left out, there are no such words. `turns` and `returns` are told below the table. Leave `sessions` out or `null` when nothing is known: each report replaces those of the one before. Only the member who runs it can read them back. |
| `began` | What the run was started with: the `base` and the `profile` that the person chose, and `from`, where the run began when not from its base: `{ "pull": { "pr": "acme/widgets#12", "way": "go_on" } }` for a pull request by its full name, with the `way` `beside` when the run has a branch of its own, or `{ "run": "r-000000000001" }` for the work of another run. What nobody chose is left out. Send `began` in every report: each report replaces the one before. Only the member who runs it can read it back. |
| `drift` | How the open pull request of the run differs from what the run knows of it: `target`, the branch it goes into on GitHub when that is not the base the run keeps to; `head`, the commit its branch shows when others pushed to it or the run cannot go back below it, by its whole name of 40 or 64 hexadecimal digits; `unpublished`, `true` when the run keeps work that the pull request does not show; `goes_back`, `true` when the run is still to go back to an earlier turn, which it does before anything else there; with it `without_files`, `true` when the run cannot bring the files of that turn back, and can go back to it without them. What does not differ is left out. Leave `drift` out or `null` when nothing does: each report replaces the one before. Only the member who runs it can read it back. |

`turns` in `sessions` are the turns of the run's agent that it can go back to: the work up to an answer that ends it.
Each has its `number`, from 1 over all sessions, its `session`, and `at`, when it ended. `files` says whether its files
can come back: `can`, or `others_came_in` when work of others came into the branch since, or its base was written anew
and no longer holds the commit that the run works from. The server reads any other value as `others_came_in`.
`left_talk` is `true` when the agent goes on without what was said in the turn, `left_work` when the files are without
its work; each is left out when it is not so.

`returns` are the times that the run went back. Each has its `number`, from 1, and `at`. `to` is where it went:
`{ "turn": 1 }`, the end of that turn, or `{ "return": 1 }`, where the run was before that return. `files` says whether
the files were to come back with it. `files_before` says of the files from before the return what `files` says of those
of a turn.

In both lists the numbers go up. A return leads to a turn no later than the last one in the list, or to a return before
it. A report that breaks this is `invalid_request`. The server keeps the last 50 of each list. Leave a list out when it
is empty.

The first report makes the run the caller's. The answer is `{ "seq": 7, "taken": true }`: the number of the report the
server keeps, and whether that is the one just sent. When the story names pictures the server does not have, `wanted`
lists their `sha256`: send each as below. A report whose `seq` is not higher than the kept one changes nothing and
answers `taken: false`, with the pictures the kept story still waits for in `wanted`. So a report can be repeated and
can arrive out of order. A report that changes what the project sees of the run, its `pipeline` and a shared story
included, appends `run_moved`, which carries no text of the report. So does one by which the run waits for its member for
another reason than before, and one whose `sessions` or `drift` say something else than before. How large a session is
and how often it was shortened append no event when nothing else changed.
Refusals: `invalid_request` for a key of another form or a field that breaks its rule, `not_found` for an unknown item,
for a run another member reported, and for one nobody reported while another member holds a claim made under its key.

**The pictures of a story.** The same machine sends each picture of `wanted` with
`PUT /v1/runs/{run}/pictures/{sha256}`: the PNG file is the body as it is, and the answer is `204` without a body. The
server compares the file with what the story says of it, and keeps it in the room of the project's
[files](#files-of-an-item). A picture it has already is answered `204` too, so that one can be sent again when its
answer was lost. A server that keeps no pictures answers a report without `wanted`.

| Refusal | Means |
|---|---|
| `409 picture_not_named` | The story the run tells now names no such picture. Send none of it again until a report asks for it. |
| `409 files_full` | The project has no room for it. The page says so, and the picture is wanted again only with another story. |
| `413 file_too_large` | The body is longer than 5 MiB. |
| `422 not_a_picture` | The body is no PNG file with sides of 1 to 20,000 pixels. |
| `422 picture_mismatch` | Its bytes, width or height are not those the story names. |
| `503 too_many_uploads` | No turn came within 10 seconds. The turns are shared with the files of items. |
| `404 not_found` | Nobody reported the run, or another member did; `{sha256}` is no digest. |

Whoever may read the story sees its pictures, on the item's window and at their address there. A picture that the next
story does not name is deleted with it. The rest are deleted with the steps of the run, and the page then says that they
are no longer kept. A `run_moved` event is appended when the last picture that was awaited has come, or had no room.

**What a run did.** The same machine sends the steps of a run it reported with `POST /v1/runs/{run}/steps`, up to 100 at
a time:

```json
{
  "steps": [
    { "seq": 1, "at": "2026-03-01T10:03:14Z", "agent": null, "kind": "entered", "state": "implementing", "round": 1, "program": "Some Agent" },
    { "seq": 2, "at": "2026-03-01T10:03:20Z", "agent": null, "kind": "called", "call": "c-1", "tool": "Bash", "does": "run", "title": "cargo test", "input": null },
    { "seq": 3, "at": "2026-03-01T10:03:41Z", "agent": null, "kind": "answered", "call": "c-1", "failed": true, "exit": 101, "output": { "start": "1 test failed" } }
  ]
}
```

The answer is `{ "after": 3, "full": false }`. `after` is the number of the last step the server took: send on from the
one that follows it. The server skips a step it took before, and takes nothing after a gap in the numbers, so a batch can
be repeated. An empty `steps` only asks how far the server is. The server keeps the first 20,000 steps of a run, or 32 MiB
of them. `full` is `true` once it turned a step away for that: it takes no more.

Every step has `seq`, from 1 and one more each time, `at`, and `agent`, the helper that did it or `null` for the run's
own agent. `session` is the number of the session it belongs to, one of `sessions` in the report. Left out, it is the
first. `turn` is the number of the turn that ended with this step, as `turns` in the report has it: on what the agent
`said` last in it, or on the `entered` after it when the agent said nothing. It is left out on every other step. `kind`
says what else a step holds:

| `kind` | Holds |
|---|---|
| `entered` | `state` and `round`, as in a report; `program`, the program that works in that state, or `null` |
| `said` | `text`; and `review`, what the text came to when it is a reviewer's answer, left out when it is none |
| `thought` | `text` and `took_ms`, each `null` when the program does not tell |
| `planned` | `entries`, 1 to 50 of `{ text, state }`: `waiting`, `doing` or `done` |
| `called` | `call`, `tool`, `does` (`read`, `search`, `edit`, `run`, `web`, `other`), `title`, `input` or `null` |
| `answered` | `call`, `failed`, `exit` or `null`, `output`; and `refused`, why the call was not allowed, left out when it was: `can_allow` (the person who runs the agent can allow it beforehand), `never` (no setting allows it) or `unknown` (the program does not tell what refused it) |
| `edited` | `call`, the call that changed the file and that ends with this step, or `null`; `path`, `change` (`added`, `changed`, `deleted`), `diff` or `null` |
| `helper_started` | `helper`, `call` or `null`, `role`, `title`, `task` |
| `helper_ended` | `helper`, `state` (`done`, `failed`, `stopped`), `summary` or `null` |
| `checked` | `name`; `passed`, whether the command ended as it had to; `had_to_fail`, left out when it had to succeed; `output`; and `whole`, the number of the output on the machine that holds all of it, left out when there is none |
| `asked` | `text` |
| `told` | `text`: what the member who runs it said to the agent; `pictures`, those that went with it, each with its `key`, `name`, `kind` and `size`, left out when there are none; and `wish`, what they asked for with it, left out when nothing. With `"to": "reviewer"` in the `wish`, they said it to a reviewer |
| `went_back` | `return`, its number in `returns` of the report; `to`, as there; `files`: `brought` by a commit, `same` when they were so already, or `kept` as they were before it. The server reads any other as `kept`. And `reply`, how the answer began that the run went back to, left out when that is not kept. The step stands after the `told` with the words that asked for it |
| `not_reviewed` | `why` a review that the member asked for ended without a decision: `stopped`, `limit` (one of the run, or the reviewer's own time), `work_changed` (the reviewer changed the work, so its answer does not count) or `failed`. The server reads any other `why` as `failed` |
| `cut_off` | nothing: the agent ended before its answer, and the run starts it again |
| `lost` | nothing: steps before this one were not written down |

A name of a call or a helper is 1 to 128 visible ASCII characters. `program`, `tool`, `title`, `role`, `path`, `name` and
an entry's `text` are one line of 1 to 500 characters. Every other text is `{ "start", "left_out", "end" }`, 16 KiB at
most: `left_out` counts the bytes missing after `start`, and `end` is what follows them, absent when it is not known. Both
are absent when nothing is missing.

A `review` holds what a reviewer decided and found:

```json
{ "decision": "revise",
  "findings": [{ "path": "src/round.rs", "line": 12, "text": { "start": "It rounds twice" } }],
  "left_out": 3 }
```

`decision` is `approve` or `revise`. Each of the `findings`, 100 at most, names a file by its path in the repository and
a `line` from 1, and has a `text` of the same shape, 2 KiB at most. The paths and texts of all findings take 16 KiB at
most together. `left_out` counts the findings after those, and is absent at 0.

A review that the member asked for also has `on_request`: `{ "unshown": true }` says that the reviewer looked at work
that the pull request does not show, and `false` that there was none. A review of the pipeline has no `on_request`.

**What a run changed.** The same machine sends, after each commit, what the work changes from the commit it started from
to its last one, with `PUT /v1/runs/{run}/changes`:

```json
{
  "changes": {
    "base": "9f2c1e7a40b3d5c6e8f1a2b3c4d5e6f708192a3b",
    "head": "4ead0c1b2d3e4f5061728394a5b6c7d8e9f00112",
    "files": [
      { "path": "src/fees.rs", "from": "src/late.rs", "kind": "changed", "added": 2, "removed": 1, "patch": { "text": "@@ -10,3 +10,4 @@\n let days = overdue(due, now);\n-total.floor()\n+total.ceil()\n+    .max(0)\n }\n" } },
      { "path": "web/logo.png", "kind": "added", "added": 0, "removed": 0, "patch": "binary" }
    ],
    "tally": { "files": 2, "added": 2, "removed": 1 }
  }
}
```

It takes the place of what was sent before, and the answer is `{}`. `kind` is `added`, `changed` or `deleted`, and `from`
is where a moved file was. `patch` is the lines as git prints them from the first `@@` on, `binary` for a file whose lines
git does not show (it holds no text, or the repository's attributes say `-diff`), or `left_out` for lines that are too many
or that the machine's connection was too slow for. `tally` counts all the files, those that `files` does not name
included. A path is 1 to 4,096 bytes, the lines of one file take at most 256 KiB of JSON, and all files together 1.75 MiB.

Only the member who runs it reads the lines, in the browser. The members of the project see `tally` on the run's card. A
`run_moved` event is appended when `tally` is another than the one kept before. The changes are deleted with the steps of
the run. Refusals: `invalid_request` with the field `changes` for a body without them and for changes that break one of these rules; `not_found` for a run nobody reported and for another
member's.

**Saying something to a run.** `PUT /v1/runs/{run}/words` keeps what a member says to the agent of a run of theirs until
the run has it:

```json
{ "key": "4f0c2b7a91d3", "text": "Keep the old button." }
```

`key` names this sending, 1 to 64 lowercase letters, digits or dashes: sent again with the same key, the words are kept
once. `text` is 1 to 8,000 characters. One thing waits at a time. To replace it, add its key as `instead_of`. `pictures`
lists the keys of the pictures that go with the words, sent as under *Pictures for a run* below: 10 at most, each once.
Left out, the pictures of the words that `instead_of` names stay; `[]` takes them away.
`DELETE /v1/runs/{run}/words?key=<key>` takes it back, and answers the same when nothing waits. Both answer `{}`.

`wish` asks for something together with the words: a new session, another agent, or both; or else a review; or else a
return to an earlier turn.

```json
{ "key": "8a1d90c4e7b2", "text": "Try it without a cache.",
  "wish": { "new_session": true, "agents": { "profile": "fast" } } }
```

`"new_session": true` has the agent begin a new session. `agents` gives the work to the agent of the `profile` it names
on the run's machine, or with `"profile": null` to the usual one there.

```json
{ "key": "c52e07a9f1d8", "text": "Are the totals rounded only once?",
  "wish": { "to": "reviewer", "agents": { "profile": "careful" } } }
```

`"to": "reviewer"` asks for a review of the open pull request. The words then go to a reviewer and not to the agent.
`agents` says whose reviewer it is: that of the `profile`, or with `"profile": null` the usual one of the machine. Left
out, it is the run's own, or the usual one when the pipeline of the run has no review. The run reports `preparing` and
`reviewing` during the review, and then `waiting_for_person` again.

```json
{ "key": "e07b4d2c91fa", "text": "Try it by hand.",
  "wish": { "back": { "turn": 4, "files": true } } }
```

`back` has the run go back before its agent hears the words: to the end of the `turn`, or with
`{ "return": 2, "files": false }` to where it was before that return. Both numbers are those of `sessions` in the last
report. `files` is required, and says whether the files are to be again what they were there. Nothing else goes with
`back`.

What each means for the run is under [Follow, stop and pick up runs](../README.md#follow-stop-and-pick-up-runs). Leave
out what you do not ask for: `wish` holds at least one of `new_session`, `agents`, `to` and `back`, and nothing else.
`to` and `"new_session": true` do not go together. Any other `wish` is `invalid_request`, with `wish` in
`details.field`. Left out, the `wish` of the words that `instead_of` names stays; `null` takes it away. A server that
does not know `wish` keeps the words without it and says nothing. So ask `GET /v1/runs/capabilities` first, and send a
`wish` only when `sessions` is `true`.

| Refusal | When | `PUT` | `DELETE` |
|---|---|---|---|
| `run_words_heard` | The run was given the words that `instead_of` or `key` names. | yes | yes |
| `run_words_wait` | Other words wait. | yes | no |
| `run_asks` | The agent waits for an answer, which is what to give it then. | yes | no |
| `run_over` | The run ended. | yes | no |
| `run_words_not_understood` | `takes` in the last report of the run does not list all that the `wish` asks for, or the report has no `sessions`. | yes | no |
| `run_not_waiting` | The `wish` asks for a review, and the last report of the run has another `state` than `waiting_for_person`. | yes | no |
| `too_many_sessions` | The `wish` asks for a new session, and the run has had 100. | yes | no |
| `run_turn_unknown` | The `turn` or the `return` in `back` is not among those that the last report of the run tells of. | yes | no |
| `run_files_moved` | `back` asks for the files, and the last report says of that place that they cannot come back. Ask with `"files": false`. | yes | no |
| `picture_gone` | A picture in `pictures` is not there, or went with words the run was given. `details.pictures` lists the keys of all such. Nothing changes. | yes | no |

Words that a run was given and never wrote down can be taken back once it ended. While its pull request waits for people,
they can be taken back or replaced a minute after the run was given them.

`GET /v1/runs/{run}/words` answers what waits, as below, and leaves it there: it can still be changed.

The process at the run's work asks with `POST /v1/runs/{run}/words/take` between two pieces of its work. The answer is
`{ "words": { "key": "4f0c2b7a91d3", "text": "Keep the old button." } }`, or `{ "words": null }`. It is the same until
`POST /v1/runs/{run}/words/heard` with `{ "key": "4f0c2b7a91d3" }` says that the run has written them down. A key that
nothing waits under is answered `{}` too.

Add `?pictures=true` to both the `GET` and the `take` when you hand the agent the pictures too. The words then have
`pictures`, each as the server answered its sending, left out when there are none:

```json
{ "words": { "key": "w-1", "text": "Like this.",
             "pictures": [{ "key": "p-1", "name": "cart total.png", "kind": "png", "size": 204800 }] } }
```

Add `wishes=new_session,agents,review,back` to both when you do what a `wish` asks for. Name what you do, separated by
commas; a name that the server does not know is passed over. The words then have their `wish`, left out when there is
none. Do not give the agent words that ask for a review: leave them until the member has the run go on. Before you give
it words that ask for a return, have the run go back, and tell of that with a `went_back` step.

Words with a picture are answered as `{ "words": null }` without `pictures=true`, and so are words whose `wish` asks for
something that `wishes` does not name. They go on waiting and can be changed, and the page tells the member that the yw
at the run's work is too old for them.

To look at a `wish` before you take the words, read them with `GET`. Then take them with
`POST /v1/runs/{run}/words/take?wishes=new_session,agents,review,back&key=<key>`, with the same `wishes` and `pictures`
as in the `GET`: without them the answer is `null` for words that have a `wish` or a picture. It gives the words under
that key alone. When others wait by then, it answers `{ "words": null }` too, and the member can still change those. When
you cannot do what the `wish` asks, do not take the words. Name them in `put_off` of the next report, and the page tells
the member why they wait.

**Pictures for a run.** A picture is sent ahead of the words that name it, with
`PUT /v1/runs/{run}/words/pictures/{key}?name=cart%20total.png`. The body is what the file holds, as it is. `key` and
`name` follow the rules of a [file](#files-of-an-item). The answer is `201`:

```json
{ "picture": { "key": "p-1", "name": "cart total.png", "kind": "png", "size": 204800 } }
```

`kind` is `png`, `jpeg`, `gif` or `webp`, told from what the picture holds. Sent again under its key, the picture is
answered with `200` and kept once, also when the run ended meanwhile. A picture that no words name is deleted by the
first daily pass a day or more after it came. One that waits with its words is deleted at once when these are taken back
or replaced by words without it. One the run heard of is deleted with the steps of the run, and goes with no other
words: send it again under a new key.

| Refusal | Means |
|---|---|
| `409 run_over` | The run ended. |
| `409 too_many_pictures` | The run has 50 pictures already, those that no words name included. |
| `409 files_full` | The project has no room for it: such a picture counts there like a file. |
| `413 file_too_large` | It is longer than 10 MB. |
| `422 not_a_picture` | It is no PNG, JPEG, GIF or WebP picture, whatever its name says. |
| `422 invalid_request` | `details.field` is `run`, `key`, `name` or `body` (it is empty, or the key was given to a picture of another name or size). |
| `503 too_many_uploads` | No turn came within 10 seconds. The turns are shared with the files of items. |

`GET` at the same address, without `name`, answers what the picture holds, under the headers of a
[file](#files-of-an-item), and is `too_many_downloads` when no turn came. Another picture sent under the key of one that
is gone has another `ETag`. `DELETE` takes back a picture that no words
name and answers `{ "removed": true }`, or `false` when there is none or words name it.

All eight are `not_found` for another member's run, an admin's request included.

Only the member who runs it reads the steps, in the browser. No event tells of them. Refusals: `invalid_request` for a key
of another form, a body without `steps`, more than 100 of them, and an `at` outside the years 1678 to 2261; `invalid_json`
for a step of another shape or with a text that is too long; `not_found` for a run nobody reported and for another
member's. One refused step refuses the whole batch.

**Runs asked for in the browser.** A member asks a machine of theirs to start, stop or resume a run on the Kanban screen,
to bring its base in, or to have it work at its open pull request.
No route under `/v1` places such a request. `yw run listen` on the machine reads and answers them with four calls.
`{checkout}` names the checkout it runs in: 32 lowercase hexadecimal digits, the same as a session's.

`PUT /v1/run-listeners/{checkout}`, sent again every few seconds, says that the checkout listens:

```json
{ "machine": { "id": "0123456789abcdef0123456789abcdef", "host": "alice-mac" },
  "repository": "web", "room": 2, "resting": ["r-000000000001"], "lacks": [],
  "agents": {
    "usual": { "ready": { "implementer": { "program": "Some Agent" },
                          "reviewer": { "ready": { "program": "Other Agent", "effort": "high" } } } },
    "profiles": { "thorough": { "unready": "Other Agent is not installed." } } },
  "pipelines": { "feature": { "fit": "Work, the required checks and a review" },
                 "plan-first": { "fit": "A plan you approve first" }, "bug": "unfit",
                 "research": { "fit": "An answer, and no change" } },
  "answer_only": ["research"],
  "shows_setup": true, "takes_commands": true, "names_files": true, "begins_from": true,
  "ends_and_checks": true, "keeps_candidates": true }
```

All fields but `lacks`, `agents`, `pipelines`, `answer_only`, `shows_setup`, `takes_commands`, `names_files`,
`begins_from`, `ends_and_checks` and `keeps_candidates` are required. `room` is how many more runs may begin there.
`resting` names at most 50 runs of that machine that should be at work while no process is. `lacks` names what the
machine misses to open a pull request: `forge_tool` when `gh` is not installed, `forge_sign_in` when it is not signed
in; left out, nothing. `agents` says who does the work of a run there: `usual` for a run that names no profile, and
`profiles`, 20 at most, by name. Each is `ready` or `unready`. `ready` holds the `implementer`: its `program`, and when
they are set its `model` and `effort`. It also holds the `reviewer`: `{ "ready": … }` with the same of the agent that
reviews, `"unneeded"` when no run there has a review, or `{ "unready": … }` with the reason why a run with a review
cannot start there, though one without can. The reason of an `unready` is one line of 1 to 500 characters. Left out, the
machine does not say, and no run can be asked for with a profile. `pipelines` names at most 20 orders of steps a run
there can follow. Each is `{ "fit": … }` with its title, one line of 1 to 80 characters, or `"unfit"` when its
description breaks a rule: which one is told on the machine alone, by `yw run pipelines`. A machine names `feature` and
`plan-first` also when its owner described none, and one with an older yw `feature` alone. Left out, the machine does
not say, and no run can be asked for with a pipeline. `answer_only` names those of the `pipelines`, at most 20, whose
runs change no code and open no pull request: the web page offers them also at a machine that `lacks` something. Left
out, there is none, as an older yw says. `shows_setup` is `true` when the checkout answers `setup_asks`; left out, it
does not, and none is placed. `takes_commands` is `true` when it also opens those that are [sealed](#sealed-asks); left
out, it does not, and the settings offer no form of its commands, none of what its project proposes, none of what its
agents are given and none of its worktree pool. `names_files` is `true` when it answers asks for `files`; left out, it
does not, and none is placed. `begins_from` is `true` when the checkout begins a run from a pull request or from another
run, names its branch and opens its pull request as asked, and does what `publish`, `retarget`, `go_on_from`,
`conflicts`, `delete_work` and `starts` ask; left out, it does not. `ends_and_checks` is `true` when it ends when asked
to, and, with `takes_commands`, looks its machine over; left out, it does neither. `keeps_candidates` is `true` when it
answers asks for `candidates`; left out, it does not, and none is placed. The server keeps the version of yw that the
`User-Agent` of the request names, and shows it to the member. A checkout that sends nothing for 45 seconds does not
count as listening. Answers

```json
{ "waiting": [{ "id": 7, "kind": "start", "item": 42, "areas": ["web:orders"], "seen": "9f2c…",
                "base": "release/2", "profile": "thorough", "pipeline": "plan-first" },
              { "id": 8, "kind": "stop", "run": "r-000000000001" }],
  "taken": [{ "id": 6, "kind": "resume", "run": "r-000000000002" }],
  "answered": ["r-000000000003"],
  "asks": [{ "id": 41, "run": "r-000000000001", "want": "trees" }],
  "setup_asks": [{ "id": 52, "want": "read" }] }
```

`waiting` lists the requests to this checkout that nobody took, the oldest first, and `taken` those it took without
saying how they went. A `start` or a `start_from` in `taken` also has the `run` it was taken with. Its `seen` is the
`digest` of the item as the member read it: do not begin when the item read for the run has another one. Its `base` is
the branch the run starts from and proposes its work to, on the remote the checkout's own settings name; it is left out
when the member chose none. Its `profile` names the profile whose agents are to do the work, and is left out when the
member chose none: refuse a request whose profile the settings do not name. Its `pipeline` names the pipeline the run is
to follow, whatever the item's labels say, and is left out when the member chose none: the machine then chooses. A
request of kind `bring_in_base` names a `run`, as `stop` and `resume` do: merge what the base got meanwhile into the
branch of that run. `answered` lists the member's runs, on any machine, whose question has an answer that was not read.
A request about a run that waits for a checkout which listens no more goes to the next checkout on the run's machine
that sends this. A `start` or a `start_from` waits for the checkout the member chose.

Four kinds of request go only to a checkout that has `begins_from`. A `start_from` waits until the checkout that the
member chose says so. The other three go to any checkout on the run's machine that says so, also while the one they wait
for listens without it:

```json
{ "waiting": [{ "id": 9, "kind": "start_from", "item": 42, "areas": ["web:orders"], "seen": "9f2c…",
                "from": { "pull": { "pr": "acme/widgets#12", "head": "4ead0c1b2d3e4f5061728394a5b6c7d8e9f00112",
                                    "way": "beside", "agreed": { "their_branch": false, "fork_code": false } } },
                "branch": "alice/42-round", "opens": "draft" },
              { "id": 10, "kind": "publish", "run": "r-000000000001" },
              { "id": 11, "kind": "retarget", "run": "r-000000000002", "base": "release/2", "moved": false },
              { "id": 12, "kind": "go_on_from", "run": "r-000000000003",
                "head": "9f2c1e7a40b3d5c6e8f1a2b3c4d5e6f708192a3b" }] }
```

| `kind` | Asks for |
|---|---|
| `start_from` | A run of an item, as `start` does, with at least one of `from`, `branch` and `opens`. |
| `publish` | Check and review the work that the run kept and its pull request does not show, and show it there. |
| `retarget` | Have the pull request of the run go into the branch `base`. `moved` is `true` when it goes there already, because somebody changed it on GitHub. |
| `go_on_from` | Have the run go on from commits that others pushed to its pull request. `head` is the last of them: the member agreed to go on from that one. |

A start that says where it begins, what its branch is called or how its pull request opens has the kind `start_from`. A
yw that does not know the kind leaves it out and begins nothing. The other fields of a `start_from` are those of a
`start`. What the member did not choose is left out:

| Field | Holds |
|---|---|
| `from` | Where the run begins when not from its base: a `pull` or a `run`. |
| `from.pull` | A pull request: `pr` is its full name, such as `acme/widgets#12`. Do not begin from one of another repository than the one that is checked out: the server does not look at that. `head` is the commit it showed the member: begin only while the pull request is open and shows that one. `way` is `go_on` when the run works on the branch of the pull request, and `beside` when it has a branch and a pull request of its own, to the same base. `agreed` holds what the member allows this one run: `their_branch`, to push to the branch of a pull request that somebody else opened, and `fork_code`, to run the code of a fork on the machine. Do not begin a run that needs what is `false`. No run goes on in a pull request from a fork. |
| `from.run` | The key of another run of the member, whose work is on the same machine. What the new run has of it is under *What a run can begin from* below. |
| `branch` | What the branch of the run is to be called. Left out, the machine makes the name. |
| `opens` | `draft` or `ready`: how the run opens its pull request. Left out, the settings of the machine say it. |

`branch` and `base`, in a `start` and a `retarget` too, are names of branches. `HEAD`, a name that begins with `refs/`
and the whole name of a commit are none. A `branch` does not begin with `+` either, and has no character that is not
seen. A commit in `head` has its whole name, 40 or 64 hexadecimal digits. These do not go together, and the server gives
no such request:

- `from` and `base`: the place where the run begins has a base already.
- `from.pull` with the `way` `go_on`, and `branch` or `opens`: the run works on the branch of that pull request and
  opens none.

`POST /v1/run-orders/{id}/take` with `{ "listener": "<checkout>", "run": "r-000000000004" }` takes a request. `run` is
the key of the run a `start` or a `start_from` is to begin, made by the caller; the other kinds take none. Begin nothing
before this answers `{}`. Taken again with the same body, it answers the same, so repeat it when an answer is lost. A
request to begin a run is judged once more here: when somebody holds the item, a run of the member is at work on it,
another run of the member, on whatever item, works in the pull request that the new run is to go on in or waits for them
with it, or the item changed, the request is refused for good and keeps that reason. The member's own claim is not in
the way of a run that goes on in the pull request which that claim has in review, unless a run owns the claim. The run
then takes the claim on, as under *A claim that passes to a run* below. A request of a member whose token was rotated or
revoked since is gone, and so is what they asked of a run with that token.

`POST /v1/run-orders/{id}/end` with `{ "listener": "<checkout>" }` says that the request was carried out: the run began,
was stopped or goes on. With `"refused": "The pool of worktrees is full."`, one line of 1 to 500 characters, it was not,
and the member reads why. Answers `{}`.

`asks` lists what the member asks of their runs there while they look at them, the oldest first, until each is answered
with `PUT /v1/runs/{run}/asks/{ask}`. `want` says what:

| `want` | Is answered with |
|---|---|
| `outputs` | `outputs`, and `part` when the ask has one. The ask's `part` is `{ "number": 4, "place": "end" }`, or a `place` of `{ "before": 262144 }` or `{ "after": 262144 }`, a number of bytes from the beginning of the output. |
| `trees` | `trees` |
| `open_tree` | `trees`, once a worktree is on its way for the member, or is prepared once more |
| `close_tree` | `trees`, once that worktree is being removed, or is to be when the commands that prepare it have ended |
| `files` | `files`: the names of the files the work of the run is in. The ask's `sought`, 1 to 200 characters on one line, is a part of the paths wanted; without it all are. |
| `conflicts` | `conflicts`: whether the work of the run conflicts with its base as that is now, and in which files. No branch and no worktree changes for it. |
| `delete_work` | `deletion`: what became of the work that the run left on the machine, once its deletion is on its way. The ask's `loses` is there when the member agreed to lose the commits that are nowhere else. It is the `tip` that an answer named. |

```json
{ "outputs": [{ "number": 4, "program": "unit", "stage": "checking", "round": 1, "stream": "all", "size": 18,
                "is_kept": true, "began_at": "2026-03-01T10:03:20Z", "ended_at": "2026-03-01T10:03:41Z",
                "end": "failed" }],
  "part": { "number": 4, "from": 0, "to": 18, "text": "1 test failed of 7" } }
```

```json
{ "trees": { "own": null,
             "opened": { "standing": "open", "path": "/Users/alice/work/widgets-runs/r-000000000001-open",
                         "at": "4ead0c1b2d3e4f5061728394a5b6c7d8e9f00112", "is_ready": true, "holds_changes": false,
                         "why": null } } }
```

`outputs` are 200 at most, in the order of their numbers: the last ones, and among them the one asked for when it is
older. `stage` is `preparing`, `opening` (a worktree is prepared for the member), `implementing`, `checking`,
`reviewing` or `publishing`. What a command that cleans up after a tree printed has the `program` `clean-up: <name>`,
with the `stage` `preparing` for the tree of a run and `opening` for one opened for the member. `stream` is `all`, or
`out` and `err` for a program whose answer is kept apart from what else it prints. `size` is how many bytes were
printed, and `is_kept` is `false` once they are not on the machine any more. `ended_at` and `end` are `null` while the
program works, and `ended_at` stays `null` when nobody saw it end; `end` is `passed`, `failed`, `expected_failure` (it
had to fail, and did), `unexpected_pass` (it had to fail, and passed), `disturbed` (something other than the work made
it fail), `stopped`, `out_of_time` or `unknown`. `part` holds 262144 bytes at most, from `from` to `to`; a sign stands
for a byte that is no text. Leave it out when there is no such output, or its text is not there any more.

The answer to `files` has this shape:

```json
{ "files": { "names": ["src/task.rs", "docs/a mask.md"], "whole": false } }
```

`names` are paths in the repository, the ones to offer first at the beginning: 5,000 at most, and 256 KiB together.
Leave out a file whose name has a control character, a line separator, a mark that turns the text round or any other
character that is not seen, emoji with U+FE0F or U+200D included: a list with such a name is refused.
`whole` is `false` when there are more than these. No name with `whole` `true` says that nothing fits, and no name with
`whole` `false` that the machine could not make the list.

The answer to `conflicts` says in `standing` how the work and its base go together:

```json
{ "conflicts": { "standing": "in_files", "files": { "names": ["src/total.rs"], "whole": true } } }
```

| `standing` | Means |
|---|---|
| `reckoning` | The machine works it out. Another ask can tell more. |
| `none` | The base can be merged without a conflict. |
| `in_files` | They conflict in `files`, which has the shape of the answer to `files`. `whole` is `false` when others cannot be named. |
| `unnamed` | They conflict, and git names no file, as when both sides renamed a directory. |
| `unknown` | It cannot be worked out there. `why` says the reason, one line of 1 to 500 characters. |

`delete_work` comes only for a run that is over and whose pull request is not open, as far as the server knows. For a run
that went on in a pull request and published nothing, that is the pull request it went on in. Look at the pull request
again before you delete anything. What goes is the worktrees of the run, its branch on the machine and
what its programs printed. The run itself stays, and so does its branch on GitHub. The answer says in `standing` how far
it is:

```json
{ "deletion": { "standing": "only_here", "tip": "4ead0c1b2d3e4f5061728394a5b6c7d8e9f00112",
                "commits": [{ "commit": "4ead0c1b2d3e4f5061728394a5b6c7d8e9f00112", "title": "Round the bill once" }],
                "more": 0 } }
```

| `standing` | Means |
|---|---|
| `deleting` | It is being deleted. Another ask can tell more. |
| `deleted` | It is gone, also when it was before. |
| `only_here` | Nothing was deleted, as the branch has commits that are nowhere else. `tip` is the commit the branch is at, which `loses` names once the member agrees. `commits` lists the latest of them first, 20 at most, each with the first line of its message as `title` (300 characters at most), and `more` counts the others. |
| `kept` | Not all of it was deleted. `why` says the reason, one line of 1 to 500 characters. |

In `trees`, `own` is the
worktree the run works in, or `null`. `opened` is the one opened for the member, by its `standing`: `none` (there is
none, and none can be opened now; `why` says why, with the command that did not clean up after the last one before it,
or that the removal of the last one was cut off, and is `null` while the run has one of its own), `closed` (one can be
opened; `why` says why the last one did not open, that its removal was cut off, or which command did not clean up after
it), `opening` and `closing` with the `path`, or `open` as above, where `why` says why it is not ready or was not
removed. A path is absolute, on one line and 4096 bytes at most.

Every such answer is taken with `{}`, also when sent again. Refusals: `not_found` when nobody waits for the answer, or
it is none to what was asked; `invalid_request` for an answer that breaks a rule. An ask can be answered, and its answer
read, for one minute. The server keeps both in memory, 16 of one member at most. A new one takes the place of the
oldest that is answered, or of the oldest of all when none is. The server forgets them within half a minute after their
minute, and never writes them to the database.

`setup_asks` lists what the member asks of how runs work in the checkout, the oldest first, until each is answered with
`PUT /v1/run-listeners/{checkout}/asks/{ask}`. `want` is `read`, `change` with three more fields, `sealed` with one,
which [Sealed asks](#sealed-asks) describes, `files`, which can have a `sought`, `starts`, which can have a `search` and
is told under *What a run can begin from* below, `candidates`, which [Asks about candidates](#asks-about-candidates)
describes, or `end`. An `end` asks the checkout to listen no more: finish the
request you are carrying out, answer `{ "answer": "ends" }`, take no other request, and send
`DELETE /v1/run-listeners/{checkout}`. The runs at work go on. An ask for `files` is about the files of the checkout and
is otherwise the same as for a run. Its answer is `{ "answer": { "files": … } }` with the same `names` and `whole`. In a
`change`, `key` is the name the page gives to the change, 1 to 64 lowercase letters, digits or dashes: write it down
once the change is made, and when one with that `key` was made already, answer `stands` and make it no second time,
whatever the setup says by then. `seen` is the `digest` of the setup the member was shown: change nothing when another
one stands. `wanted` is what they want of it:

```json
{ "id": 53, "want": "change", "key": "5f0c2a9e7b1d4c36",
  "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "wanted": {
    "implementer": { "program": "some-agent", "model": null, "effort": "high" },
    "reviewer": null,
    "profiles": [{ "name": "thorough", "was": "careful", "implementer": "left", "reviewer": "kept" }],
    "pipeline": null, "base": "release/2", "branch_prefix": "agents",
    "pull_request": { "describe": true, "draft": false, "template": "own", "own_template": "## Why" } } }
```

Every field of `wanted` is required. `null` for `implementer`, `reviewer`, `pipeline`, `base` and `own_template` leaves it
as it is; for `branch_prefix` it means the member's handle. In an agent, `null` names no `program`, `model` or `effort`.
`profiles` is every profile there is to be, 20 at most: one that is not in it is deleted. `was` names the profile it is
made of, or is `null` for a new one. Each role is `"kept"` (the agent that profile has), `"left"` (the profile says
nothing of the role) or `{ "agent": … }`; not both are `"left"`. `base` is a branch, on the remote the setup names: its
name alone, without the remote, and not `HEAD`, a name that begins with `refs/` or the whole name of a commit. Where the
setup names no remote, it is a branch that the checkout has, and not one whose name can be the short one of a commit.
`branch_prefix` has 100 bytes at most, and `own_template` 16 KiB. `template` is `none`, `repository` or `own`, and only
`none` without `describe`.

The answer to `read` and `change` is `{ "answer": … }` with one of three. `stands` says how runs work there now, after a
`read` and after a change that was made:

```json
{ "answer": { "stands": {
    "setup": {
      "implementer": { "program": { "named": "some-agent" }, "effort": "high", "is_timed": false,
                       "has_variables": true, "has_tool_servers": true },
      "reviewer": { "program": "any", "is_timed": true },
      "profiles": { "thorough": { "implementer": null,
                                  "reviewer": { "program": "unknown", "model": "large", "is_timed": false } } },
      "pipeline": "implement",
      "base": { "remote": { "remote": "origin", "branch": "release/2" } },
      "branch_prefix": "agents",
      "pull_request": { "describe": true, "draft": false, "template": "own", "own_template": { "text": "## Why" } } },
    "digest": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "programs": [{ "id": "some-agent", "name": "Some Agent", "efforts": ["low", "high"],
                   "models": ["example-model"], "is_explicit": false }],
    "pipelines": { "feature": { "fit": "Work, the required checks and a review" },
                   "plan-first": { "fit": "A plan you approve first" },
                   "implement": { "fit": "Implement and review" }, "bug": "unfit" },
    "described": ["r-000000000001"],
    "made": ["5f0c2a9e7b1d4c36"] } } }
```

A `program` is `"any"` (none is named), `{ "named": … }` or `"unknown"` (the file names something that is no program yw
runs). `is_timed` says that a time limit is set for the agent. `has_variables` says that the file gives it environment
variables, and `has_tool_servers` that it gives it tool servers; each is left out when it does not. What they are is
told [under the seal](#sealed-asks) alone. `pipeline` is `null` when what the file says of pipelines cannot be used.
`base` is `{ "remote": … }`, `{ "local": "main" }` for a branch of the checkout itself, or `"in_file"` for anything
else. `own_template` is `"absent"`, `{ "text": … }` or `"in_file"` (a file is there that is not read). `digest` is a
SHA-256, 64 lowercase hexadecimal digits, of the setup, the time limits of its agents and the programs told as
`"unknown"`. Of the variables and the tool servers it tells no more than `has_variables` and `has_tool_servers` do: it
stays the same when another variable or another tool server takes the place of one. `is_explicit` of a program is `true`
when a run works in it only where it is named, and `false` when the machine can choose it for an agent that names none.
`models` of a program names the models that the machine knows for it, those to offer first at the beginning. The program
can work with others too. Leave it out when there are none. Each name is a text. The server leaves out one that is not 1
to 200 letters `A` to `Z` and `a` to `z`, digits and `-._/:` with a letter or a digit first, and one that is there
already. It keeps the first 20 of the rest, and takes the answer all the same. `digest` does not cover `models`: a list
that changed does not stand in the way of a `change`.
`described` names the runs that wait with an open pull request which has a description. They do not go on while
`describe` is off. `made` lists the `key` of each of the last 16 changes that the machine made, the newest at the end. A
page that got no answer to its change learns from it whether that one was made: the setup does not tell, as it does not
show what a profile was made of.

`closed` says that there is nothing to show or change: `"no_file"`, or `"unusable"` when `run.toml` cannot be used.
`refused` says why nothing was changed, and answers a `change` alone:

| `refused` | Means |
|---|---|
| `{ "changed": … }` | It is not the setup in `seen` any more. Holds what `stands` holds. |
| `{ "field": { "field": "profiles.0.reviewer.model", "why": "…" } }` | This field of `wanted` cannot be so on the machine. |
| `{ "runs_at_work": { "runs": ["r-000000000001"], "why": "described" } }` | These runs would not go on. `why` is `described` (they began with a description, which the change turns off, and are to publish work still) or `led_by_an_older_yw`. |
| `"linked"` | A file to write is a link. |
| `"not_written"` | The file could not be written. |

Answers `{}`. Refusals: `not_found` when nobody waits for the answer, or it is none to what was asked, such as a
`refused` to a `read` or a `stands` to a `sealed`; `invalid_request` for
an answer of another shape. These asks live as long as those about a run and are kept the same way, and 16 of one member
at most beside them. One placed with a token that was rotated or revoked since is given to no checkout.

**What a run can begin from.** An ask with the `want` `starts` is for the places in the checkout where a run can begin.
Its `search` is 1 to 200 characters on one line: a part of what is written of a pull request, or the number, the full
name or the address of one. Without it all open pull requests are wanted. The answer:

```json
{ "answer": { "starts": {
    "pulls": { "listed": {
      "pulls": [{ "pr": "acme/widgets#12", "title": "Round the bill once", "author": "alice",
                  "branch": "alice/42-round", "base": "main", "head": "4ead0c1b2d3e4f5061728394a5b6c7d8e9f00112",
                  "is_own": true, "is_draft": false, "is_fork": false }],
      "rest": "nothing" } },
    "branches": ["main", "release/2"], "all_branches": true,
    "runs": [{ "run": "r-000000000001", "item": 42, "branch": "alice/42-round", "pull": "acme/widgets#12" }],
    "all_runs": true } } }
```

| Field | Holds |
|---|---|
| `pulls` | `{ "listed": … }`, or `{ "unread": { "why": "…" } }` with the reason why there are none to choose from, one line of 1 to 500 characters: GitHub was not asked or did not answer, or it knows none by the name in `search`. `branches` and `runs` are told all the same. |
| `pulls.listed.pulls` | 50 at most, the last changed first. For a number, a full name or an address in `search` it is that one alone, also when it is no longer open. |
| `pulls.listed.rest` | What is open beside them: `nothing` that was sought, `more` of what was sought, or `not_looked_at` when there are some that the machine did not look at. |
| `branches` | The branches a run can go into, 1,000 at most, whatever was sought. Leave out one that holds the work of a run with the code of a fork: nobody agrees to such code by the name of a branch. `all_branches` says whether these are all. |
| `runs` | The runs whose work another can begin from, 50 at most, the last started first, whatever was sought. `all_runs` says whether these are all. |

In a pull request `pr` is its full name, which `from.pull.pr` of a start names. `title`, `branch` and `base` are one
line of 300 characters at most. `author` is `null` when the account is deleted. `head` is the commit it shows, by its
full name, which `from.pull.head` of a start names. `is_own` says that the person who is signed in to GitHub on the
machine opened it. `why_not` says why no run can begin from it, whatever the member agrees to, in one line of 1 to 500
characters; it is left out when one can.

A run has the `item` it was started for and the `branch` its work is on. `pull` is its open pull request. A run that
begins from it begins from what that pull request shows, and its own goes into that `branch`. `pull` is left out for a
run that is over and has none open: another then begins from the last commit of the `branch`.

A list that is longer is refused, not cut.

A request can be taken for 12 hours. One that was taken and not ended within 10 minutes is shown to the member as
unanswered. It can still be ended, but not taken again. `DELETE /v1/run-listeners/{checkout}` ends the listening and
leaves the requests as they are.

Refusals: `not_found` for an unknown request and for another member's; `run_order_gone` for a request to another
checkout, or one that can no longer be taken; `run_item_held`, `run_at_work`, `run_waits_there`, `run_item_changed` and
`item_closed` for a `start` or a `start_from` that something stands in the way of; `starts_unsupported` for a kind that needs `begins_from`
when the checkout did not say it last, and `nobody_listens` for one when the checkout said that it listens no more;
`invalid_request` for a `start` or a `start_from` without `run`, another kind with one, and a field that breaks its
rule.

#### Asks about candidates

An ask with the `want` `candidates` is about the candidates that the checkout joins and checks. Its `candidates` says
in `do` what is asked:

```json
{ "id": 55, "want": "candidates",
  "candidates": { "do": "check", "key": "5f0c2a9e7b1d4c36", "scenario": "release",
                  "changes": { "branches": ["alice/42-round", "bob/43-rates"] } } }
```

| `do` | Beside it | Asks the checkout |
|---|---|---|
| `look` | `candidate`, can be left out | To tell what is there: the scenarios, the newest candidates, this `candidate` too, and what is at work. |
| `report` | `candidate` | To tell what came of its check. |
| `check` | `key`, `scenario`, `changes` | To join changes and check them. `changes` is `"listed"`, those that the command of the scenario names, or `{ "branches": … }`, 1 to 500 names of branches, each once. |
| `again` | `key`, `candidate`, `how` | To check it once more. `how` is `"go_on"` (what was not tried yet), `"all_over"` or `{ "without": [0, 3] }`, the same changes without those at these places, counted from 0. |
| `stop` | `key`, that of the check | To end the check. What it tried is kept. |
| `propose` | `key`, `candidate` | To put it before those who may approve it. |
| `publish` | `key`, `candidate`, `proposal` | To publish it, as that `proposal` was approved. |
| `tell` | `key`, `candidate` | To write on their work items what the changes do that break a check. |
| `remove` | `key`, `candidate` | To delete all that is kept of it. |

A `candidate` is a SHA-256, 64 lowercase hexadecimal digits. A `key` is the name the page gives to one thing it asks
for, 1 to 64 lowercase letters, digits or dashes. Asked again under the same `key`, do not begin it a second time. The
name of a branch does not begin with `-` and holds no blank and no control character: the server refuses an ask with
another one, and no checkout is given it.

The answer is `{ "answer": { "candidates": … } }` with one of these:

| | To | Means |
|---|---|---|
| `{ "here": … }` | `look` | What is there. |
| `{ "report": … }` | `report` | What came of the check. |
| `"began"` | `check`, `again`, `propose`, `publish`, `tell`, `remove` | It is at work, or was begun under this `key` before. Another `look` tells how it goes. |
| `"stops"`, `"over"` | `stop` | The check is told to end, or no check is at work under this `key`: it is over, was never begun, or the `key` is that of other work. |
| `{ "refused": … }` | see below | Nothing was begun, or nothing can be told. |

```json
{ "answer": { "candidates": { "here": {
    "place": "0123456789abcdef01234567",
    "scenarios": { "told": { "first": [{
      "name": "release", "base": { "ref": "origin/main" }, "recipient": "production", "lists_changes": true,
      "checks": { "first": ["test"], "more": 0 }, "trials": 25, "minutes": 120, "publication": "browser",
      "lacks": { "changes": { "first": [], "more": 0 }, "checks": { "first": ["DATABASE_URL"], "more": 0 },
                 "publication": { "first": [], "more": 0 } } }], "more": 0 } },
    "kept": [{ "kind": "read", "candidate": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
               "name": "release", "recipient": "production", "began_at": "2026-03-02T09:00:00Z",
               "standing": "passed", "trials": 1, "most_trials": 25, "may_be_proposed": true }],
    "has_more": false,
    "processes": [{ "key": "5f0c2a9e7b1d4c36", "kind": "publish",
                    "candidate": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc", "proposal": 7,
                    "began_at": "2026-03-02T09:20:00Z",
                    "state": { "kind": "refused", "code": "not_approved", "words": "Nobody approved it." } }],
    "is_busy_in_terminal": false } } } }
```

A list that can be longer than what is told of it is `{ "first": […], "more": 3 }`: its beginning, and how many follow.
`place` tells the folder of the records from others on the same machine: two checkouts with the same `place` share all
of this. `scenarios` is `{ "told": … }` with 50 at most, `"no_file"`, or `{ "unusable": "…" }` with the reason. Of a
scenario, `base` is a `ref` or the pattern of a `tag`, `publication` is `none`, `terminal` (its file does not let it be
published from the browser) or `browser`, `minutes` is rounded up, and `lacks` names the variables that the scenario
needs and the listener does not have. What a scenario executes is not told. `kept` holds 21 candidates at most: the 20
whose records were written last, and the one that was asked about. The last begun is the first of them, and behind them
come those whose record cannot be read, as `{ "kind": "unreadable", "candidate": "…", "why": "…" }`. `standing` is
`checking`, `open` (the check stopped before anything was known), `passed`, `no_answer`, `unsteady`, `base_fails` or
`broken`. `processes` holds the last 50 things at most that were begun from the browser. The `state` of one is `runs`,
`done`, `refused` with a `code` and `words`, or `unsure`, with what it `said` last or `null`. After a `publish` that
ended `unsure`, the same ask under another `key` goes on with the same publication. `is_busy_in_terminal` says that a
command nobody began from the browser is at work.

```json
{ "answer": { "candidates": { "report": {
    "candidate": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
    "name": "release", "recipient": "production",
    "base": { "name": "origin/main", "commit": "1111111111111111111111111111111111111111" },
    "commit": "2222222222222222222222222222222222222222",
    "changes": [{ "name": "alice/42-round", "revision": "3333333333333333333333333333333333333333",
                  "title": "Round the bill once", "item": "gh:acme/widgets#42", "adds": 2 },
                { "name": "bob/43-rates", "revision": "4444444444444444444444444444444444444444",
                  "title": "Read the rates once", "item": null, "adds": 1 }],
    "needs": { "first": [{ "change": 1, "needs": 0, "known_from": "it holds its commits" }], "more": 0 },
    "blockers": "all", "in_base": { "first": [], "more": 0 }, "left_out": { "first": [], "more": 0 },
    "prepared_by": { "first": ["install"], "more": 0 }, "checked_by": { "first": ["test"], "more": 0 },
    "most_trials": 25, "minutes": 120,
    "machine": { "name": "bob-mac", "system": "macos aarch64", "git": "git version 2.53.0" },
    "began_at": "2026-03-02T09:00:00Z", "tried_at": "2026-03-02T09:10:00Z",
    "trials": [{ "number": 1, "purpose": "whole", "changes": [0, 1], "in_used_tree": false, "seconds": 90,
                 "outcome": { "kind": "failed", "step": "test", "how": "exit status 1", "others": 0 } }],
    "earlier_trials": 0,
    "verdict": { "kind": "broken", "failure": { "kind": "step", "step": "test", "has_started": true },
                 "also_failed": { "first": [], "more": 0 }, "changes": [0, 1], "needed": [0], "comes_back": true,
                 "unproven": { "first": [], "more": 0 }, "without": { "first": [[1]], "more": 0 }, "stopped": null },
    "printed": [{ "trial": 1, "step": "test", "how": "exit status 1", "tail": "2 tests failed\n", "is_cut": false,
                  "file": "/home/bob/trials/1-test.log" }],
    "reproduce": ["git merge --no-edit 3333333333333333333333333333333333333333"],
    "may_go_on": false, "has_items": true } } } }
```

A change is named by its place in `changes`, from 0, everywhere else in the report: a report that names a place without
a change is refused. It holds 500 `changes` at most, the last 100 `trials`, 5 `printed` with a `tail` of 16 KiB each
and 20 lines of `reproduce`. A name, a title, a step, a file and how a command ended are one line of 256 bytes at most,
and other lines have 300 characters at most. The body holds 2 MiB at most.

`refused` is one of these:

| `refused` | To | Means |
|---|---|---|
| `"no_record"` | those that name a `candidate`, but not `look` | Nothing is kept of it. |
| `"no_scenario"` | `check`, `again`, `publish` | The file of the checkout names no such scenario. |
| `"not_among_them"` | `again` | A place in `without` is not one of its changes. |
| `"runs"` | those answered with `began` | Something is at work that this would disturb, or that does the same already. |
| `"too_late"` | those answered with `began` | The ask came too late to begin it. |
| `"not_from_browser"` | `publish` | The file of the checkout does not let it be published from the browser. |
| `{ "not_started": "…" }` | those answered with `began` | It could not be started, and why. |
| `{ "unreadable": "…" }` | all but `stop` | A record or the file cannot be read, and why. |

#### Sealed asks

What runs execute in a checkout, what their agents are given, its pool of worktrees, what its project proposes, and what
its machine lacks for a run pass the server sealed: only the member's page and the listener open them. The server judges
the length and the characters of a sealed text and nothing else. It keeps it in memory as it keeps the other asks, and
writes it to no database and no log.

```json
{ "id": 54, "want": "sealed", "sealed": "--_-AQIDBAUGBwj_Vx6_KsHn2IJfVgAmNiwwi7k76w2T2uVfXCRgnZSg3Bs9cos0RADUrVI_NGkYgQALY1us0BzYJE4Sv3ACCmxPZ9Fb" }
```

A sealed text has 1 to 524288 characters: letters `A` to `Z` and `a` to `z`, digits, `-` and `_`. The answer is one of
three:

| `answer` | Means |
|---|---|
| `{ "sealed": "…" }` | The answer, sealed for this ask. |
| `"not_opened"` | Nothing is done for this text now: it does not open with the code of this listener, or the listener has no answer to give to it any more. An earlier listener, or this one when it got the text before, may have done what it asks. |
| `{ "closed": "commands" }` | This listener takes no commands from the browser. |

The page takes no other answer without a seal: whoever has the member's token can write one.

**The seal.** The listener draws a *code* when it starts and shows it on its terminal, and the member types it into the
page. It never goes to the server.

- **The code** is 80 random bits as 16 characters of `23456789ABCDEFGHJKLMNPQRSTUVWXYZ`, five bits each, the highest
  first. It is shown in groups of four joined with `-`. What is typed is read without spaces and `-`, and in capitals.
- **The key** is 32 bytes of HKDF-SHA-256: the input is the 16 characters of the code, without `-`; the salt is the
  `{checkout}`; the info is `yw commands from the browser, 1`. All three are ASCII.
- **The cipher** is AES-256-GCM with a new random nonce of 12 bytes for each text and a tag of 16 bytes. A sealed text
  is the nonce, the ciphertext and the tag, one after the other, in base64url without padding.
- **An ask** holds its *number*, 16 random bytes, and then the body. Its associated data is `ask`, a line feed (`\n`)
  and the `{checkout}`.
- **An answer** holds the body alone. Its associated data is `answer`, a line feed, the `{checkout}`, a line feed and
  the number of the ask in 32 lowercase hexadecimal digits. So it opens as the answer to that ask and to no other.

The text above is made of these, and so is the answer below it:

| | |
|---|---|
| Code | `7KQ2-M9XD-RT4H-B3WP` |
| `{checkout}` | `3f9a0c5de17b4826a0d4c1b7e95f2806` |
| Nonce of the ask | `fbeffe0102030405060708ff` |
| Number of the ask | `00f1a2b3c4d5e6f708192a3b4c5d6eff` |
| Body of the ask | `{"about":"commands","want":"read"}` |
| Nonce of the answer | `0a1b2c3d4e5f60718293a4b5` |
| Body of the answer | `{"commands":{"closed":"no_file"}}` |
| The answer, sealed | `ChssPU5fYHGCk6S1loUemRIgZHTqgrA-A6nk36l4m-Wtdw_IIt4Bc0RNpaZe4sJcSkS-_UxxGJeuQiSGBg` |

Remember the number of every ask you answered for as long as the code holds. The server gives an ask again until its
answer arrives, and somebody else can send it once more: do nothing for it again, and seal the same answer anew.
`yw run listen` keeps the last 16 answers, and says `not_opened` to an older ask. A page takes an answer without a seal
for no word on what became of a change, and asks for that under the seal.

**Under the seal** a body is JSON. An ask says what it is `about`, which is `commands`, `tools`, `pool`, `project` or
`check`, and what is wanted. One about the commands:

```json
{ "about": "commands", "want": "change", "key": "5f0c2a9e7b1d4c36",
  "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "wanted": {
    "checks": [{ "was": 1, "name": "lint", "command": "./scripts/lint" },
               { "was": null, "name": "types", "command": "./scripts/types" }],
    "copy": [{ "was": null, "text": ".env" }] },
  "despite": ["r-000000000001"] }
```

`want` is `read` or `change`. `key` and `seen` are as in a `change` without a seal, and the keys of both count as one
list. `wanted` holds the parts that change, each with all the rows it is to have, in their order; a part that is left out
stays as it is. The rows of `prepare`, `checks`, `before_push` and `clean_up` have a `name` and a `command`, and those of
`commands`, `variables` and `copy` a `text`. `was` is the place of the row it is made of in the part as it was shown,
from 0, or `null` for a new one; no two rows are made of the same one. `despite` names the runs that the member was told
the change is in the way of and makes it all the same; it can be left out.

A `read` can have `gives_up`, the `key` of a change whose answer did not come. Never make that change after it, whoever
brings it: answer the ask that holds it with `not_opened`. `made` tells whether it was made before.

The answer is `"not_understood"` for an ask that you do not know, or `{ "commands": … }` with one of three. `stands`
says what the parts hold now:

```json
{ "commands": { "stands": {
    "prepare": "in_file",
    "checks": { "rows": [{ "name": "lint", "command": "./scripts/lint" },
                         { "name": "types", "command": "./scripts/types" }] },
    "before_push": { "rows": [] }, "clean_up": { "rows": [] },
    "commands": { "rows": ["./scripts/format"] }, "variables": { "rows": ["DATABASE_URL"] },
    "copy": { "rows": [".env"] },
    "digest": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "made": ["5f0c2a9e7b1d4c36"] } } }
```

Each part is there, with its `rows`, or as `"in_file"` when something in it is beyond
[the bounds of the form](operations.md#change-the-commands-of-runs-from-the-browser). `digest` is a SHA-256, 64
lowercase hexadecimal digits, of all that the file says of these parts, also of what is told as `"in_file"`. `made` is
as in a `stands` without a seal. `closed` is `"no_file"` or `"unusable"`. `refused` says why nothing was changed:

| `refused` | Means |
|---|---|
| `{ "changed": … }` | The commands are not those in `seen` any more. Holds what `stands` holds. |
| `{ "field": { "place": { "part": "checks", "row": 1, "field": "name" }, "why": "twice" } }` | This cannot be so. `row` counts from 0 in the part as it is wanted, and is left out for the part as a whole. `field` is `name`, `command` or `was`, and is left out for a row that is one text. |
| `{ "runs_at_work": { "runs": [{ "run": "r-000000000001", "why": "compares" }] } }` | The change is in the way of these runs, and `despite` did not name them all. The list holds every run in the way, the named ones too. `why` is `compares` (the run compares the commands with those it began with) or `led_by_an_older_yw` (its yw knows neither `copy` nor `clean_up`). |
| `"linked"` | A file to write is a link. |
| `"not_written"` | The file could not be written. |

The `why` of a field is `empty`, `long`, `character` (one that cannot stand there), `twice` (a row before it is the
same, or has the same name), `many` (too many rows), `none_left` (`checks` needs one), `was` (no such row, or another
one is made of it), `in_file` (the part is changed in the file alone) or, for a row of `copy`, `{ "path": … }` with
`empty`, `long`, `absolute`, `character`, `part` (`.`, `..` or nothing between two `/`) or `gits_own`.

**About what agents are given.** An ask `about` `tools` concerns the [variables and tool servers of
agents](operations.md#give-an-agent-variables-and-tool-servers). It is a `read` or a `change` as above, with `gives_up`
and `despite` of the same meaning, and its keys count in the same list:

```json
{ "about": "tools", "want": "change", "key": "5f0c2a9e7b1d4c36",
  "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "wanted": {
    "servers": [
      { "was": 0, "name": "tracker",
        "is": { "program": { "command": "./bin/tracker-tools", "arguments": ["--read-only"] } } },
      { "was": null, "name": "docs",
        "is": { "address": { "url": "https://tools.example.com/mcp",
                             "headers": [{ "name": "Authorization", "variable": "DOCS_AUTHORIZATION" }] } } }],
    "agents": [
      { "agent": { "role": "implementer" },
        "environment": [{ "was": null, "name": "LOG_LEVEL", "value": "debug" }],
        "servers": ["tracker", "docs"] },
      { "agent": { "profile": "thorough", "role": "reviewer" }, "environment": [], "servers": null }] },
  "despite": ["r-000000000001"] }
```

`servers` of `wanted` holds all tool servers in their order, and `null` leaves them as they are. `agents` holds the
agents that change. `role` is `implementer` or `reviewer`, and `profile` is left out for the agents of `[run]`.
`environment` holds all variables of the agent, and its `servers` the names of all its tool servers. Both are required,
and `null` leaves them as they are; for a `reviewer`, `servers` has to be `null`. `was` is as above. `wanted` has 64 KiB
at most.

The answer is `"not_understood"` as above, or `{ "tools": … }` with one of three. `stands` says what agents are given
now:

```json
{ "tools": { "stands": {
    "servers": { "rows": [
      { "name": "tracker", "is": { "program": { "command": "./bin/tracker-tools", "arguments": ["--read-only"] } } }] },
    "agents": [
      { "agent": { "role": "implementer" },
        "environment": { "rows": [{ "name": "LOG_LEVEL", "value": "debug" }] }, "servers": ["tracker"] },
      { "agent": { "role": "reviewer" }, "environment": { "rows": [] }, "servers": null,
        "takes_no_variables": "Other Agent" }],
    "digest": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "made": ["5f0c2a9e7b1d4c36"] } } }
```

`servers` and each `environment` are there with their `rows`, or as `"in_file"` when they are beyond [the bounds of the
form](operations.md#change-what-agents-are-given-from-the-browser). `takes_no_variables` and `takes_no_servers` name the
program of an agent that takes none, and are left out for any other. `digest` is a SHA-256, 64 lowercase hexadecimal
digits, of all that the file says of these, the values and what is told as `"in_file"` included. `closed` is `"no_file"`
or `"unusable"`, which also means that all of it is longer than 64 KiB. `refused` says why nothing was changed:

| `refused` | Means |
|---|---|
| `{ "changed": … }` | It is not what `seen` tells any more. Holds what `stands` holds. |
| `{ "field": { "place": { "part": "servers", "row": 1, "field": "header", "item": 0 }, "why": "twice" } }` | This cannot be so. `part` is `servers`, `agents` or `form`, which is all of it. `row` counts from 0 in the part as it is wanted. `field` is `was`, `name`, `command`, `argument`, `url`, `header` or `header_variable` of a server, and `was`, `variable`, `value` or `server` of an agent. `item` counts from 0 the argument, header, variable or server of that row. What is left out means the whole. |
| `{ "runs_at_work": { "runs": [{ "run": "r-000000000001", "why": "holds_variable" }] } }` | The change is in the way of these runs, and `despite` did not name them all. The list holds every run in the way, the named ones too. `why` is `holds_variable` (an agent of the run began with a variable that the change takes away, or that the change empties while the run sends it in a header), `holds_server` (it began with a tool server that it sends a header to, and the change takes that server away or changes its address or its headers) or `led_by_an_older_yw` (its yw knows neither variables nor tool servers of agents). |
| `"linked"` | A file to write is a link. |
| `"not_written"` | The file could not be written. |

The `why` of a field is `empty`, `long`, `character` (one that cannot stand there), `twice`, `many`, `large` (all of it
is longer than 64 KiB), `reserved` (a variable that no agent is given), `two_underscores`, `expands` (it has `${`),
`home_directory` (it begins with `~`), `no_address`, `sign_in` (a name or a password in an address), `no_server` (no
tool server has this name), `not_for_reviewer`, `not_taken` (the program of the agent does not take it), `no_agent` (the
file has no such agent), `was` (no such row, or another one is made of it) or `in_file` (it is changed in the file
alone).

**About the pool.** An ask `about` `pool` concerns the [pool of worktrees](../README.md#worktree-pools) of the checkout.
It is a `read` or a `change` as above, with `gives_up` and `despite` of the same meaning:

```json
{ "about": "pool", "want": "change", "key": "5f0c2a9e7b1d4c36",
  "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "wanted": { "count": 3, "prepare": "./scripts/prepare", "reset": "./scripts/reset", "idle": null,
              "idle_after": null, "root": "../widgets-pool", "prefix": null, "base": null } }
```

`wanted` holds the keys of `[worktrees]` in `worktrees.toml`: each of the eight is required, and no other is taken.
`count` is a whole number, and every other one a text or `null`. `null` takes the key out of the file, so that its
default holds. For a field that was shown as `"in_file"` it has to be `null`, and the file keeps what it says.

The answer is `"not_understood"` as above, or `{ "pool": … }` with one of three. `stands` says what the pool is now:

```json
{ "pool": { "stands": {
    "says": { "fields": {
      "count": 3, "prepare": { "is": "./scripts/prepare" }, "reset": { "is": "./scripts/reset" },
      "idle": "in_file", "idle_after": null, "root": { "is": "../widgets-pool" }, "prefix": null, "base": null } },
    "defaults": { "root": "/home/alice/widgets-worktrees", "prefix": "worktree", "base": "origin/main",
                  "idle_after": "30m" },
    "digest": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "made": ["5f0c2a9e7b1d4c36"],
    "worktrees": { "ready": 0, "preparing": true },
    "left_in": "/home/alice/widgets-worktrees" } } }
```

`says` is `"none"` where there is no pool, and `worktrees` is `null` then. In `fields`, `null` is a key that is not in
the file, and `"in_file"` a text beyond [the bounds of the
form](operations.md#change-the-worktree-pool-from-the-browser). `defaults` says what holds without a key; its `root` is
`null` when the checkout has no name to put a directory beside. `digest` is a SHA-256, 64 lowercase hexadecimal digits,
of all that the file says of the pool, also of what is told as `"in_file"`. `made` lists the `key` of each of the last
16 changes of the pool, the newest at the end, apart from those of the run settings. `ready` counts the worktrees that
are prepared and not set aside. `preparing` says that others are being prepared there now, or are about to be. `left_in` is
there only in the answer to a change that gave the pool another directory or prefix: it names the directory in which the
worktrees it had are left, also one that is still being prepared.

`closed` is `"unusable"`: the file cannot be used, and the terminal says why. `refused` says why nothing was changed:

| `refused` | Means |
|---|---|
| `{ "changed": … }` | The pool is not the one in `seen` any more. Holds what `stands` holds. |
| `{ "field": { "field": "root", "why": "inside_checkout" } }` | This field of `wanted` cannot be so. |
| `{ "held": { "worktrees": [{ "name": "worktree3", "field": "count", "holder": "the agent cli-7f3a of alice-mac/cli for try the index" }] } }` | The change takes these worktrees from who holds them. `field` is what takes them: `root`, `prefix` or `count`. `holder` is one line for a person to read. |
| `{ "runs_at_work": { "runs": [{ "run": "r-000000000001", "why": "own_tree" }] } }` | There was no pool, these runs work in trees of their own, and `despite` did not name them all. The list holds every such run. |
| `"linked"` | A file to write is a link. |
| `"not_written"` | The file could not be written, or it is not known who holds the worktrees that the change takes away. |

The `why` of a field is `empty`, `long`, `character` (one that cannot stand there), `range` (`count` is not 1 to 32),
`no_names` (`prefix` makes no names of worktrees), `no_duration`, `no_ref` (`base` is an option or not one word),
`inside_checkout`, `around_checkout` (the checkout lies in `root`), `no_parent` (the directory above `root` is not
there), `not_writable` or `in_file` (the field is changed in the file alone).

**About the project.** An ask `about` `project` has the listener look at the project in its checkout, as [`yw
init`](operations.md#have-the-run-settings-made-for-you) does, and take commands of it into `run.toml`. It is a `read`
or a `change` as above, with `gives_up` and `despite` of the same meaning, and its keys count in the same list as those
of the commands:

```json
{ "about": "project", "want": "change", "key": "5f0c2a9e7b1d4c36",
  "seen": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "wanted": {
    "proposals": { "check:.:npm:test": "take", "check:web:npm:e2e": "leave",
                   "check:web:npm:lint": { "set": "cd web && npm run lint" } },
    "checks": [{ "name": "spelling", "command": "./scripts/spelling" }] },
  "despite": ["r-000000000001"] }
```

`proposals` of `wanted` says by the `id` of a proposal what becomes of it: `take`, `leave`, or `set` with the command to
take in its place. One that is not named is taken when it `is_marked`. `checks` adds checks of the member's own. Both
can be left out, and no other key is taken.

The answer is `"not_understood"` as above, or `{ "project": … }` with one of three. `stands` says what was found,
beside the settings as they are now:

```json
{ "project": { "stands": {
    "folder": "/home/alice/widgets", "files": 214, "has_settings": true,
    "components": [
      { "root": "", "kind": "npm", "name": "widgets", "file": "package.json", "packages": 0, "is_known": true }],
    "proposals": [
      { "id": "check:.:npm:test", "root": "", "kind": "npm", "name": "test",
        "commands": [{ "text": "npm run test", "program": "npm", "is_here": true }],
        "runs": [{ "text": "node --test", "more": 0 }],
        "said_by": [{ "file": "package.json", "line": 5 }],
        "certainty": "named", "in_workflow": true, "part": "checks", "row": "test",
        "stands": "changed", "now": "npm test", "is_marked": true }],
    "without_room": 0,
    "not_named": [{ "part": "checks", "row": "types", "command": "npm run types" }],
    "questions": [{ "root": "web", "kind": "npm", "files": ["package-lock.json", "yarn.lock"] }],
    "uncovered": [{ "extension": "sh", "files": 3 }],
    "not_read": { "files": [{ "file": "tools/package.json", "why": "it is no text" }],
                  "commands": { ".github/workflows/ci.yml": 2 }, "unfit_commands": 0, "packages": 0,
                  "components": 0, "proposals": 0, "unnamed_files": 0, "repositories": ["vendor/other"] },
    "base": { "named": "origin/main" }, "not_told": 0,
    "digest": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "made": ["5f0c2a9e7b1d4c36"] } } }
```

| Field | Says |
|---|---|
| `folder`, `files`, `has_settings` | The folder of the checkout, how many files the look went by, and whether there is a `run.toml`. |
| `components` | What the project consists of. `root` is a folder from the top of the checkout, and `""` the top. Each has `packages`, the number of packages below its own, or `documents`, the number of its files. `is_known` is `false` for a `kind` that yw does not know how to judge. `name` and `file` are left out where there is none. |
| `proposals` | The commands of the project, as the next table says. |
| `without_room` | How many more proposals would be marked if their part of `run.toml` had room for them. |
| `not_named` | The rows of `run.toml` that were taken from the project, which does not name them any more. |
| `questions` | The components in whose folder these `files` contradict each other. |
| `uncovered` | How many files belong to no component, by the end of their names. |
| `not_read` | What was left aside: the `files` that were not read, and `why`; how many `commands` of each workflow yw does not know; how many commands cannot be shown as they are (`unfit_commands`); how many `packages` lie among code of others, samples and built files; how many more `components` and `proposals` there are; how many files are too many or have a name that is no text (`unnamed_files`); and the folders of other `repositories`. |
| `base` | What settings that are made now say of the branch that work begins from. `{ "named": … }` holds it. `{ "unsaid": … }` means that they name none, and says `why`: the first branch of a remote has a name that cannot be shown as it is (`{ "not_shown": remote }`), the clone does not know which branch that is (`{ "unknown": remote }`), none of several remotes is called `origin` (`{ "any_of": [remotes] }`), or there is none (`"no_remote"`). `begins` is the branch that runs begin from then, if its remote has that branch: the machine did not look. It is left out when no run can begin before the file names one. `base` is left out when there is a `run.toml`. |
| `not_told` | How many entries of the lists after `proposals` are left out, because the answer has no room for them. |
| `digest` | A SHA-256, 64 lowercase hexadecimal digits, of the proposals, the branch in `base`, all of `run.toml` and what was answered of the project before. |
| `made` | As in the answer about the commands. |

| Field of a proposal | Says |
|---|---|
| `id`, `root`, `kind`, `name` | What `wanted` names it by; the folder of its component, `""` for the top; the kind of that; and what the command does, in a word of the project, `""` for one that makes a tree ready. |
| `commands` | The command, or each of several when the project does not decide. `program` is the one that a command plainly starts, and `is_here` whether that machine has it. Both are left out otherwise. |
| `runs` | The beginning of what the scripts behind it do, and how many characters come after it (`more`). |
| `said_by` | The files that name it, each with its `line` where that is known. |
| `certainty` | `named` by the project, `usual` for its kind, or `unclear`: the project does not decide between the `commands`. |
| `in_workflow` | Whether a workflow of the project runs it. |
| `part`, `row` | The part of `run.toml` and the name that its row has, or would have. |
| `stands` | `new`; `left_out` before; `there`, so its row runs it; `changed`, so its row runs what the project said before; or `yours`, so its row runs what a person wrote. `now` is what the row runs, left out when there is none. |

`closed` says why nothing is shown. The terminal says more of the first three:

| `closed` | Means |
|---|---|
| `"no_look"` | Git did not name the files within 10 seconds, or failed. |
| `"unusable"` | `run.toml` cannot be used. |
| `"answers_unread"` | `init.toml`, which keeps what was answered before, cannot be read. |
| `"too_long"` | It is more than a sealed text holds. |

A checkout without a `run.toml` is no reason: the first `change` makes the file. `refused` says why nothing was changed:

| `refused` | Means |
|---|---|
| `{ "changed": … }` | It is not what `seen` tells any more. Holds what `stands` holds. |
| `{ "choice": "no_check" }` | There would be no check, and a run needs one. |
| `{ "choice": { "unknown": "check:.:npm:test" } }` | The project proposes nothing by this `id`. |
| `{ "choice": { "open": "check:.:npm:test" } }` | It has several `commands`, so it is taken with `set` alone. |
| `{ "choice": { "is_there": "check:.:npm:test" } }` | It cannot be left out, as its row is in `run.toml`: an ask about the commands removes that. |
| `{ "choice": { "name_taken": "spelling" } }` | Another check has the name of this one of the member's own. |
| `{ "choice": { "row": { "name": "lint", "place": { "part": "checks", "row": 1, "field": "command" }, "why": "long" } } }` | This row cannot be so. `place` and `why` are those of a `field` in the answer about the commands, with the place that the row would have. `name` is left out for a part as a whole. |
| `{ "by_hand": { "rows": "[[run.checks]]\nname = …" } }` | `run.toml` is written in a way that yw does not change. A person puts these `rows` into it, each in the place of the one with its name where the part has that. |
| `{ "runs_at_work": … }`, `"linked"`, `"not_written"` | As in the answer about the commands. |

**About the machine.** An ask `about` `check` has no other field: `{ "about": "check" }`. It has the listener look at
all that `yw doctor` and `yw run preflight` look at there, adds what it found when it last started the programs of its
agents, and changes nothing. The answer is `"not_understood"` as above, or `{ "check": … }` with the `parts`:

```json
{ "check": { "parts": [
    { "part": "program", "name": "git", "standing": "fit" },
    { "part": "agent", "agent": { "profile": "quick", "role": "reviewer" }, "standing": "amiss",
      "why": "Other Agent is not installed." },
    { "part": "checks", "count": 3, "standing": "unseen" },
    { "part": "forge_sign_in", "standing": "amiss" },
    { "part": "sign_in", "standing": "fit" } ] } }
```

| `part` | Is about |
|---|---|
| `sign_in` | Whether yw is signed in to this server. It is `unseen` when the credential store of that computer did not give the token in time. |
| `hooks` | Whether the hooks of yw do their work for the agents beside a run, or `YW_OFF` switches them off there. Those of a run always do. |
| `settings` | The file `run.toml`. When it cannot be used, no `agent`, `pool`, `checks` and `agents_at_work` are told. It is also `amiss` when the `base` that it names is no branch; the other parts are told then. |
| `program` | A program that runs need, by its `name`: `git` and `sh` every one, `gh` those that open a pull request. |
| `forge_sign_in` | Whether `gh` is signed in. Left out when that is not known. |
| `agent` | An agent of the settings: its `role`, `implementer` or `reviewer`, its `profile`, left out for a run that names none, and the `program`, left out when there is none to name. It is `unseen` while the listener has not tried its program. |
| `agents_at_work` | Whether the agents are signed in and the hooks of yw reach them. |
| `checks` | The checks that the settings name, and their `count`. |
| `pool` | The place in which runs work. A pool is `amiss` while no worktree of it is ready. |
| `installed` | `what` is there for agents beside a run: a program or a plugin. |

`standing` is `fit` (as a run needs it), `amiss` (not so, which stops a run), `absent` (not there, and a run can do
without it) or `unseen` (only a run shows it). `why` holds what is in the way, in the words of yw, and is left out when
`part` and `standing` say it all. An answer too long to be sealed has no `why` at all.

**Taking an area from debt work.** A claim is of a `kind`: `feature` (the default) or `debt`, for work that only pays
off debt — refactoring, clean-up. The body's `kind` applies to a new claim. A renewal keeps the kind the claim has; one
that names another kind is refused with `kind_fixed` (`409`, `details.kind` the kind the claim has): "The claim was
made as debt; release it and claim again to change it." A takeover carries the previous claim's kind on unless its body
names one. A feature claim that declares an area other members hold **only under live debt claims** is not refused: the
area is **pending** on it, waiting to be handed over, and listed in the claim's `pending` by area, with `from` the item
of the debt claim it waits for (the lowest, when one member holds it under several), `asked_at`, `escalated_at`. The
answer's `pending` names each one: `[{ "area": "default:billing", "holder": "alice", "item": item ref, "asked": true }]`.
Each area waits on its own, so one claim may hold some of its areas at once and wait for others. The claim is atomic
all the same: when any declared area answers `area_held` the whole claim is refused and nothing waits. That is so when
another member holds the area under any claim a feature does not take from — a feature claim, even beside debt claims
of the same member — and when another claim already waits for the area, since an area waits for one claim at a time:
then `details.waiting` is `true` and the message says who waits, "The area default:billing is waited for by another
member's claim #42." (`details.holder` its member, `details.item` its item), or, when the claim that waits is the
caller's own, "Your claim #42 already waits for default:billing to be handed over." (`details.own` `true`, no
`holder`). A debt claim never takes an area, and one feature never takes an area from another: those keep the refusal,
and the negotiation goes by message. A wide claim holds none of its named areas, so a feature claim takes such an area at
once; the areas a wide debt claim holds under `areas` are pending like any debt claim's. Nothing is decided by the
item's `priority`; the request shows it.

In the same transaction the debt claim's holder is asked, once per pair of claims: a conversation about their item,
started by the feature claim's member and addressed to them, whose message yw writes, `urgent` and asking to be
acknowledged, under the subject "Yield default:billing to gh:acme/widgets#42, priority 1", and `yield_requested` is
appended for each area. Its text asks them to tell their person and, once the person agrees, to commit what they have
in those areas, push their branch, give them up with `yw claim narrow <item> --area <area>` and list the files they
hand over in that conversation. A later area the same feature claim waits for from the same debt claim, a request asked
again after a review, and a reclaim while the conversation is open, add a message to that conversation rather than
start another. A debt claim **in review** is not asked — its files sit in a pull request under review — until it is
worked on again; the area stays pending, with `asked_at` `null`, and a request asked before the claim went into review
counts no more from the moment the review starts, so that it is asked again, with a fresh wait, once the claim is back.

An area is **handed over** only once no live claim of another member holds it any more, in the same transaction as
whatever lets the last one go: a debt claim narrows it away (`POST /v1/items/{id}/claim/narrow`), completes, is
released, force-released or taken over, its member is removed, a merge completes it, or it goes stale (the server's
sweep, every 30 seconds, applies that). The area then moves to the feature claim's `areas`, the debt claim drops it,
`area_handed_over` is appended, and the feature claim's holder is told in a `high` message from yw, in that claim's
conversation. When the debt
claim the wait was on lets go and another debt claim still holds the area, the wait turns to that claim and asks it
afresh. A wait also ends without a handover, appending `wait_withdrawn` with its `reason`, and the debt holder asked is
told in the request's conversation, in a `normal` message, that "The request for default:billing no longer stands":
`stale` (the waiting claim went stale), `narrowed` (its holder gave the area up), `ended` (the waiting claim ended, or a
takeover made it debt work), `holder_changed` (a claim a feature does not take from holds the area now), `handed_on`
(the waiting claim's item moved into a tracker state the project lists in `free_areas_at`, so yw gave its areas up)
or `returned` (yw gave the waiting claim's idle areas back).

A request that waited the project's `yield_escalates_after` (30 minutes unless the settings say otherwise) without the
area being handed over is escalated by the sweep, once per pair of claims, to the project's arbiters and the debt
claim's holder, about the debt claim's item, sent for the feature claim's member (`escalated`). When an escalation of
that item already stands, the request is added to its conversation instead, in an `urgent` message from yw. When no
arbiter would receive it — the project names none who is a person of it, other than the feature claim's member — each
of its areas appends `yield_unescalated` with `reason: "no_arbiters"`, the server logs a warning, and it is not tried
again.

`POST /v1/items/{id}/claim/narrow`, body `{ "areas": ["billing"] }`, gives areas of the caller's claim up, live or stale:
the claim neither holds nor waits for them any more, the grants its holder gave in them end, and an area another claim
waited for is handed over to it in the same transaction. Answers

```json
{ "claim": claim, "item": item ref, "areas": ["default:billing"],
  "handed_over": [{ "area": "default:billing", "to": item ref, "holder": "bob" }] }
```

`areas` lists what it gave up and appends `claim_narrowed`; a wait it gave up appends `wait_withdrawn` (`narrowed`)
and tells the debt holder asked; an area the claim neither holds nor waits for changes nothing, so a repeat answers `areas: []` and appends nothing. Refusals: `not_holder` (`403`, `details.holder`),
`no_claim` (`409`), `unknown_area`, `invalid_area`, `ambiguous_area`, `invalid_request` for a missing `areas`.

**A claim that passes to a run.** A run that goes on in a pull request works under the claim that its member has in
review with it. The run takes the claim on when it begins, and gives it back when it ends with nothing published. The
areas, the branches, the pull requests and the `claimed_at` of the claim stay as they are.

`POST /v1/items/{id}/claim/take-on` passes your own claim to a run of yours:

```json
{ "session_id": 9, "run": "r-000000000001", "in_pool": true, "pr": "acme/widgets#12",
  "claimed_at": "2026-03-02T09:00:00Z", "renewed_at": "2026-03-02T11:30:00Z" }
```

| Field | Holds |
|---|---|
| `session_id` | The session of the run. Its label names the run after the machine, as in `laptop/r-000000000001`. |
| `run` | The key of the run. |
| `in_pool` | `true` when the run works in a worktree of a pool. Its session must then hold a live worktree for the item. |
| `pr` | The pull request that the run goes on in, which the claim has in review. |
| `claimed_at`, `renewed_at` | Those of the claim as you saw it when you gave the pull request to the run. |

All fields are required, and a body with another one is `invalid_json`. The answer is
`{ "claim": claim, "item": item ref }`. The claim is renewed: it has the session and the host of the run, and a new
`renewed_at`. When `in_pool` is `true`, the run owns the claim, `claim.run` names it, and `claim_passed` is appended.
When it is `false`, the run renews the claim for you, no run owns it, and `renewed` is appended. Sent again, it answers the claim as it
stands and changes nothing.

| Refusal | When |
|---|---|
| `404 not_found` | There is no such item, or the session is not yours. |
| `403 not_holder` | Another member holds the item (`holder`). |
| `409 no_claim` | Nobody holds it. |
| `409 run_session_mismatch` | The label of the session does not name the run. |
| `409 run_worktree_required` | `in_pool` is `true`, and the session holds no live worktree for the item. |
| `409 run_claim_conflict` | Another run owns the claim, or this run owns the claim on another item. |
| `409 pr_not_recorded` | The claim does not have the pull request in review (`pr`). |
| `409 run_claim_changed` | The item was claimed anew, or the claim was renewed, after you saw it. Read the item again. |
| `409 run_at_work` | Another run of yours is at work on the item, or in that pull request. |
| `409 run_waits_there` | Another run of yours waits for you at that pull request. |

`POST /v1/items/{id}/claim/pass-back`, body `{ "run": "r-000000000001", "claimed_at": "2026-03-02T09:00:00Z" }`, gives
the claim back to you. Both fields are required, and a body with another one is `invalid_json`. The run owns the claim
no more, and all else stays as it is, `renewed_at` included. The answer has the same form, and `claim_passed` is
appended. A claim that the run does not own stays as it is, and nothing is appended: it was given back before, another
run took it on since, or the run works without a pool. Refusals: `not_holder` (`403`, `details.holder`), `no_claim`
(`409`) when nobody holds the item or it was claimed anew since `claimed_at`, and `not_found` for an unknown item.

**Wide claims.** A change that cuts across many areas at once (a dependency upgrade, a rename across packages) is claimed
wide: `{ "session_id": 7, "wide": { "areas": ["billing", "search"], "reason": "Upgrade the HTTP client" } }`, the
reason 1 to 300 characters. A wide claim **holds none of the areas it names**, so it never refuses anyone's claim of
them, and nobody's claim refuses it; it may still hold areas of its own under `areas` (an edit outside its scope adds the
area there, as for any claim), but never one it also names. One area is named by one live wide claim at a time. In the
same transaction every member whose live claim holds one of the named areas is sent an **announcement**: a conversation
about the wide claim's item, started by the wide claim's member and addressed to the holder alone, whose one message
yw writes (`author` `dibs`, `system`), `high` and asking to be acknowledged; a holder whose claim is in review is sent
one as well. Its text says yw sent it for that member, why, which of the recipient's areas it is about, and when yw
acknowledges it on their behalf. `announced` in the answer lists them, each with `acked_by_dibs`: why yw acknowledged
it on its holder's behalf as it was sent (`untouched`, `idle`, `in_review`, `waited`), or `null` while it waits for the
holder:

```json
{ "outcome": "new", "claim": { "item": 50, "holder": "bob", "areas": [],
    "wide": { "areas": ["default:billing", "default:search"], "reason": "Upgrade the HTTP client" }, "…": "…" },
  "announced": [{ "to": "alice", "areas": ["default:billing"], "message_id": 91, "thread_id": 90,
                  "acked_by_dibs": null }],
  "inside_wide": [], "…": "…" }
```

**A holder's acknowledgement of the announcement is their grant**: for each area it asked about that they still hold
through a live claim, the wide claim's member may edit there for the wide claim's item. The grant is like any other: in
force while both claims are live, ended (`grant_revoked`) when either ends, revocable by the holder or an admin.

**yw acknowledges an announcement on the holder's behalf** by the test it grants requests by (see
[Asking for a grant](#asking-for-a-grant)), judged for every area of the holder the announcement names, against the
holder's live claim that holds it: at once, as it is sent or at the next sweep, when every such area passes — the
reason named is `in_review` when any of those claims is in review, else `idle` when any area is idle, else
`untouched` — and otherwise once the project's `grant_after` has passed since it was sent (`waited`). The grants it
makes are the holder's, carry that reason as their `decided`, and append `wide_granted_by_ack` with it; yw says so in
the announcement's conversation with the grants' ids and how to revoke them. An announcement yw acknowledged is
answered: it no longer waits for an acknowledgement (in `unacked`, `deliverable` or anywhere else), and the areas it
named are not announced again to that holder for that wide claim. A revoke sticks as for a grant: yw never
acknowledges for that holder an announcement of that wide claim in an area where a grant from them to the wide claim's
member was revoked while both claims last, and leaves it to the holder: yw says so once in the announcement's
conversation, never acknowledges it, and the holder may still acknowledge it. yw settles it at the next sweep once no
revoke recorded between the two members in its areas applies any more, so a holder who holds those areas through
another claim is announced to anew. An area the holder no longer holds is left out of the test. An announcement is
**closed** once no claim, live or stale, leaves an area to judge — its wide claim ended, or its holder holds none of its
areas through any claim — and yw settles it at the next sweep, left to the holder or not, and never judges it again;
the holder may still acknowledge it. One that only stale claims keep is left as it is, and judged again if they are live again.

Until a holder or yw acknowledges, the wide claim's member's edits in their area answer `held_by` with
`reason: "awaiting_ack"`; in a named
area nobody holds they answer `allowed`, and nothing is added to the claim's `areas`. A member who comes to hold a named
area later — by claiming it, by a takeover, or by an edit that adds it — is sent the same announcement in the same
transaction, and the claim answer lists the area in `inside_wide`:
`[{ "area": "default:billing", "holder": "bob", "item": item ref, "message_id": 93 }]` (`message_id` is the
announcement waiting for them, or `null`). Nobody is asked twice about one area while an announcement to them waits for
them or for yw — one left to them included — nor while a grant yw's acknowledgement made is in force, nor after a
revoke of one. Once those grants ended with the holder's claim, or an announcement was settled because it closed, a
holder who holds the area again is sent a new announcement, judged afresh.
A renewal adds the requested areas to the scope and takes the new reason; without `wide` the claim keeps its scope. A
takeover carries the scope on, minus areas another live wide claim names now, and announces it again in the new
member's name. Refusals: `wide_overlap` (`409`: another live wide claim names an area; `details` name its member,
item and the area), `wide_and_held` (`422`: the claim would both hold and name an area), `invalid_wide` (`422`: no area
named), `invalid_request` for a missing or invalid `wide.reason` or a missing `wide.areas`, and the area refusals above.

`POST /v1/items/{id}/takeover`, body `{ "session_id": 7, "reason": "…", "areas": [], "kind": "feature" }` (`kind`
optional: without it the new claim keeps the previous claim's kind), takes over another member's
stale claim and tells them the reason in the previous claim's conversation: a `high` message from yw, asking for no
acknowledgement, that names the new holder, how to write to them (`yw send <handle>`), and quotes the reason.
`reason` is optional from server 0.1.11 on: when it is absent, empty or only whitespace, yw writes the standing
reason instead, which says that the new holder gave none, how long nothing of the claim's work showed (from its
`last_seen`, in whole minutes), and that the new holder needs the item. A given reason holds at most 16384 bytes and no
NUL; anything else is `invalid_request`. A server before 0.1.11 refuses a body without `reason` with `invalid_request`
naming `reason`, and the client passes that refusal on as it is;
`thread_id` is the previous holder's claim conversation, addressed to them alone: only they can read it, and the new
holder is not told to look there (the field stays for older clients). Answers
`{ "claim": …, "previous_holder": "bob", "dropped_areas": [], "thread_id": 31, "item": item ref, "announced": [] }`. Refusals: `not_stale` (the claim is
live), `own_claim`, `nothing_to_take`, `area_held`, `wide_overlap`.

`POST /v1/items/{id}/release` takes no body; `POST /v1/items/{id}/done` takes none or `{ "evidence": "…" }` (1 byte to
60,000), the proof the work is done, which is kept on the item (`GET /v1/items/{id}` shows its start; an item done
already takes more with `POST /v1/items/{id}/evidence`). `session_id` is accepted and ignored, as it always was; any
other field is refused with `invalid_json`. Both answer
`{ "claim": claim, "item": item ref }`, the claim that ended and its item; the item is open again, or done. Refusals: `not_holder` (`403`), `no_claim` (`409`), `invalid_request` for invalid evidence.

`POST /v1/items/{id}/release-owned` takes `{ "session_id": 7, "claimed_at": "2026-03-02T09:00:00Z" }`.
It releases the caller's working claim if the last session to claim it and the original claim time both match.
The server checks ownership in the transaction that releases the claim. It returns the released claim and item
in the same form as `/release`, or `no_claim` (`409`) if the expected working claim is gone or changed.
When a caller lost the initial claim response, it can send only `session_id`. The server also verifies from the
claim history that this session originally took the current claim. Renewing another session's claim does not qualify.

A claim carries `state`: `working` while its holder works on it, `in_review` while its work waits in pull requests, with
`review: { "prs": ["acme/api#12"], "since": "…", "more": false }` (`null` while it is worked on).

`GET /v1/status` answers

```json
{
  "live":  [{ "item": item, "claim": claim }],
  "stale": [{ "item": item, "claim": claim }],
  "holds": [{ "area": "default:billing", "holder": "alice", "item": 12 }],
  "wide":  [{ "item": item, "claim": claim,
              "areas": [{ "area": "default:billing", "state": "waiting", "holder": "alice", "item": 12 },
                        { "area": "default:search", "state": "free", "holder": null, "item": null }] }],
  "ready": { "ready": [], "excluded": [] },
  "slots": [],
  "worktrees": [{ "machine": "…", "pool": "…", "holds": [own hold] }],
  "escalations": [{ "subject": { "item": 12 }, "about": "work item gh:acme/widgets#7 \"Refund rounding\"",
                    "by": "bob", "raised_by_dibs": false, "arbiters": ["carol"], "thread_id": 40,
                    "message_id": 41, "at": "…" }],
  "integration_silent_since": null,
  "overlaps": [{ "kind": "same_file",
                 "items": [{ "id": 12, "ref": "gh:acme/widgets#7", "title": "…", "link": "…", "holder": "alice" },
                           { "id": 14, "ref": "gh:acme/widgets#9", "title": "…", "link": "…", "holder": "bob" }],
                 "pr": null, "paths": ["default:config/app.yaml"],
                 "order": { "first": 12, "because": "in_review" } }]
}
```

`integration_silent_since` is the last recorded integration call (see [Authentication](#authentication) for what counts) when none has
come for 15 minutes (or, for an importer that never called, when it joined), shown only while the project's reviews rely on one — a claim is in review,
or a repository's `pr_status` is enabled — and `null` otherwise, while one calls, or when the project has none: while
they are silent, merges complete no claims and pull request statuses go stale. A claim in review is always live.

`overlaps` lists, by kind and then by items, the overlaps the radar found whose claims are all live (see
[Branches and overlaps](#branches-and-overlaps)). `order` says which of a collision's two claims lands first:
`{ "first": <item id>, "because": "in_review" | "priority" | "older" }`, or `{ "tied": true }` when the order rule
cannot decide; it is `null` for a moved base (`main_moved`) and while the order is not worked out yet. A client reads
`because` leniently, since later releases may add reasons.

`worktrees` lists the caller's own worktree pools with a hold, each with the machine and pool its client named it by,
as `GET /v1/worktrees` answers them (see [Worktrees](#worktrees)); silent holds end before it is read.

`escalations` lists, newest first, the escalations the caller may read (it reached them, or they sent it) that no arbiter
has acknowledged yet. `by` is the member who escalated. `raised_by_dibs` is `true` for an escalation yw raised on its
own, nobody having asked, as it does for a tie; `by` is then the member it is recorded for, one of its parties, who
asked nothing, and a client shows it as raised by yw (`Escalated by yw: …`). `by` is always a handle; a client
reads a missing `raised_by_dibs` as `false`. `holds` never lists an area a wide claim names. `wide` lists the live wide claims by item, each area with where it
stands for the wide claim's member: `free` (nobody else holds it), `granted` (its holder acknowledged the announcement,
or granted the edits, or yw did on their behalf) or `waiting` (neither has). `ready` is the caller's ready list, as `GET /v1/ready` answers
it.

### Review

A teammate works on a branch and opens a pull request; whoever the project lets merge reviews and merges it. yw keeps
the claim alive through that wait and ends it with the merge, through these routes. yw speaks no forge API: an
integration watching the forge calls the `import` routes.

`POST /v1/items/{id}/review`, body `{ "pr": "acme/api#12", "more": false, "head": "bob/42-refunds" }`, records a pull
request on the caller's live
claim of the item. A pull request is written `<owner>/<name>#<number>` and compared in one form (lowercased, no leading
zeros); in a project that lists repositories it must belong to one of them, matched by the path of its `remote`. The
claim is **in review**: it never goes stale while it is in review and is never released while its pull request is open,
so it needs no sign of work and cannot be taken over; and its holder may go on editing its branch for review comments. It
keeps its areas, so nobody else edits the files under review (their edits answer `held_by` with `reason: "in_review"`
and the pull requests), unless one of two rules gives them up: its item's tracker moving into a state the project lists
in `free_areas_at` (the claim gives up every area and keeps the item), or the sweep giving back an area no path of the
claim's stored footprints falls in and that saw no edit of the claim's work for `idle_area_after`. Declaring the area
again takes it back while it is free. A claim may record several
pull requests — an API change and its client in two repositories, or a series — and `more: true` says more pull
requests of the item follow the ones recorded: the latest request decides it. yw records some pull requests itself, and
a run records its own. While the holder recorded none, yw works `more` out: it is true while a repository the claim has a
branch in has no pull request recorded, and none whose merge delivered its work (`delivered` of `pr_merged` says so; a
merge logged before 0.8.0 does not say, and does not count). yw works it out again when the claim gets a branch, and when
a pull request is recorded or dropped. Once a pull request is set aside (below), `more` stays true until the holder's
next request. Recording one the claim has changes `more` and, when the request names a `head` or yw has learned the pull
request's head since, the claim's branch; nothing else.

yw records an open pull request itself where the server reads the project's pull requests from GitHub: on the claims of
its author that work on its head branch, or else on the one claim of its author whose item or issue its branch or its
title names by number (see [operations](operations.md#the-forge)). The holder drops it as any other. yw does not record
it again while it stays open.

One pull request may deliver several items: its holder records it on each of their claims, one request for each item,
and every one of those claims is in review on it, with a `more` of its own. The claims that record one pull request
belong to one member; a claim of another member is refused with `pr_recorded`.

`head` (optional; `bob/42-refunds` or `refs/heads/bob/42-refunds`) is the pull request's head branch: it is recorded as
the claim's branch in the pull request's repository, learned from that pull request (`pull_request`, see [Branches and
overlaps](#branches-and-overlaps)). Without `head`, the claim keeps the head it learned from this pull request already,
or takes the one another claim that records it learned, or else the one yw read from the tracker while the pull request
is open, if any. Answers `{ "claim": claim, "item": item ref }` and appends `review_started` with every pull request
recorded, then `branch_recorded` when the head changed the claim's branch. Refusals: `no_claim` (`409`), `not_holder` (`403`, `details.holder`), `claim_stale` (`409`: claim the item again
first), `pr_recorded` (`409`: another member's claim recorded it; `details` name its `item`, `item_ref` and `holder`),
`unlisted_repository` (`422`, `details.pr`), `invalid_request` (a missing or malformed `pr`, a malformed `head`).

`POST /v1/items/{id}/review/run` accepts `pr`, `claimed_at` from the original claim, and the checked `head` branch.
For a managed claim, include `run` with the exact key from the claim. Omit `run` for an ordinary claim.
For a live managed claim, a missing or mismatched key returns `run_review_changed` (`409`).
An authoritative end for the original claim and pull request takes precedence over that key check.
It keeps a `more` the holder gave, works it out otherwise, and answers `{ "acknowledged": true }` if it records the
pull request, already records it, or has an authoritative end for that claim and pull request. Renewals preserve the
original claim identity. A replacement claim or a dropped pull request answers `run_review_changed` (`409`).

`POST /v1/items/{id}/review/run/settle` accepts `pr`, `claimed_at`, and `state` (`merged` or `closed`). A merge also
requires the checked target `base` branch and the run's `evidence` text. One transaction verifies the original claim
and pull request and applies the project's protected-branch and review rules. When a merge delivers the work, the
project tracker or an authorized `POST /v1/prs/merged` report must record it first. Until then, settlement answers
`run_merge_pending` (`409`) and leaves the claim in review. Radar uses the authoritative merge timestamp to find
older branch bases before the original footprint is removed. Callers may still include `merged_at` in the settlement
request for compatibility. The answer's `completed` flag says whether the merge completed the item. Settlement after
a recorded completion adds the checked evidence once. Projects that close issues on evidence still require their
ordinary QA evidence. A caller connected to an older server that lacks these routes leaves settlement pending.

`POST /v1/items/{id}/review/drop`, body `{ "pr": "acme/api#12" }`, removes a pull request the holder recorded by mistake
(`pr_dropped`). With others left the claim stays in review as it was, and yw works `more` out again unless the holder
gave it; with none left it is worked on again, seen now (`review_ended`). Other claims that record it keep it. Answers
as recording one does. Refusals: `no_claim`, `pr_not_recorded` (`409`, `details.pr`), `not_holder` (`403`).

A pull request leaves a claim through its holder's removal, or through a report that it was merged or closed, matched
against the pull requests claims in review recorded — never by a ticket number read from a branch or a description. Both
reports answer `{ "matched": false }` and change nothing for a pull request no claim records, or one already reported,
so a worker may send every report again. A report settles every claim that records the pull request, each by its own
review, in one transaction: one claim may complete while another is worked on again. A match answers each of them in
`claims`, by item:

```json
{ "matched": true, "item": 12, "claim": "completed",
  "claims": [ { "item": 12, "claim": "completed" }, { "item": 15, "claim": "working" } ] }
```

`claim` is `in_review`, `set_aside`, `working` or `completed`. The `item` and `claim` beside `matched` repeat the first
entry of `claims`.

`POST /v1/prs/merged`, body `{ "pr": "acme/api#12", "base": "main", "merged_at": "2026-03-02T10:00:00Z", "files": [],
"head": "bob/42-refunds" }` (`files`, the paths the merge changed relative to the repository's root, is optional and
holds at most 3000; `head`, the branch the pull request was merged from, is optional; the body may be up to 2 MiB). The
pull request leaves every claim that records it (`pr_merged`, one event for each claim). A merge that delivers also
**moves the base** under other members' branches: see [Branches and overlaps](#branches-and-overlaps). That happens
whether or not a claim recorded the pull request, so a merge no claim recorded still answers `matched: false` and
changes no claim. A merge **delivers** the work when its repository protects no branch (protected tags do not count), or
when `base` (`main` or `refs/heads/main`) is one of its protected branches, named exactly or covered by a pattern
(`release/2.4` under `refs/heads/release/*`). A repository that protects branches must protect `main` too for a merge
into `main` to deliver: one that protects only `refs/heads/release/*` delivers nothing into `main`. A merge into any
other base — a stacked pull request merged into the branch of the one below it — delivers nothing yet, and is treated as
a close (below). After a merge that delivers, a claim with other pull requests recorded stays in review (`in_review`).
One with none left **completes** (`completed`, event `completed_by_merge`: its areas given up, grants on it ended, the
item done, counted in the day's completions) and its holder is told in the claim's conversation, "Done by merge: pull
request … merged; the claim on … is done"; or, when `more` was set, it is worked on again with its areas, seen now
(`working`, `review_ended`).

A claim also completes when the tracker closes its item, whatever its state, in review with more pull requests to come
included: the next `PUT /v1/items` of its own source that reports the item closed (listed, or carried as a blocker), or
a complete one that leaves it out, completes it (event `completed_by_close`, with the same consequences and counted in
the day's completions too), and its holder is told in the claim's conversation, "Done in the tracker: work item … was
closed in its tracker; the claim on it is done". See [Items](#items).

`POST /v1/prs/closed`, body `{ "pr": "acme/api#12" }`: the pull request was closed without being merged and leaves every
claim that records it (`pr_closed`, one event for each claim). Its work is not in, so a claim's other pull requests can
no longer complete that claim: with others left
the claim stays in review with `more` set (`set_aside`), and its holder is told in the claim's conversation ("Set aside
in review: …") to record the pull request that brings the work in, or to mark the item done once it is in. With none
left the claim is worked on again, seen now — a claim that sat in review for days is not stale on arrival — and its
holder is told there ("Back from review: …"; `working`, `review_ended`).

`GET /v1/review-claims` answers the claims in review, by item:
`{ "claims": [{ "item": item ref, "holder": "bob", "prs": ["acme/api#12"], "since": "…", "more": false,
"branches": { "api": "bob/42-refunds" } }] }`, `branches` being the branch the claim's work is on in each repository. A worker
reconciles **every** pull request listed here on each pass: it asks the forge where each one stands and reports those
already merged or closed. That is how a pull request merged before its holder recorded it, or while the worker was
down, is reported at all; the forge's own lists of recent changes alone would miss it.

`GET /v1/pr-status?repo=api&base=main` answers the status a forge shows on a repository's pull requests into a branch.
`repo` is a repository's id or the path of its declared `remote` (`acme/api`); in a project that lists no repositories,
its one repository's id is `default` and it has no remote, so `repo=default`. `base` is a branch, `main` or
`refs/heads/main`.

```json
{ "enabled": true, "context": "dibs", "state": "failure",
  "description": "A freezing action is in progress until 14:40 UTC." }
```

`state` is `failure` while any member holds a slot that `freezes` the branch, by its name or by a pattern that covers
it, `success` otherwise. `enabled`,
`context` and whether `description` names the slot, its holder and their purpose come from the repository's
`pr_status` setting: a status is visible to everyone who can read the repository, so by default it names neither. The
description holds at most 140 characters. Reading it applies what time changed about the slots, as every read of them
does (an expired hold is ended and its holder told, once). Refusals: `not_found` for a repository the project does not
list or a base that is no branch, `invalid_request` for a missing field. A worker writes a status only when its state or
description changed since the last one it wrote for that commit, and only on pull requests of the project's members.

### Branches and overlaps

Work that collides rarely does so in one commit: it collides over the days a branch spends apart from its base, on the
files every branch touches, and through a published interface changed in one place and used in another. yw records
which branch each claim works on, keeps what each of those branches changes, and tells the holders when two of them meet.

**Branches.** Which branch a claim works on is recorded, never guessed from a branch's name. A claim keeps one branch
per repository (`branches` in the claim) and where it was learned from (`branch_sources`), and `branch_recorded`, which
carries the `source`, marks each change of branch. What records it, strongest first:

1. `pull_request`: the head branch of a pull request the claim recorded for review, sent as `head` with the review
   (`POST /v1/items/{id}/review`) or by an integration with the pull request's state (`POST /v1/prs/state`), recorded
   in the repository the pull request belongs to. A pull request that yw recorded by itself brings its head branch in
   the same way. The head a merge report carries records nothing;
2. `worktree`: the branch of a pool worktree the member holds for the claim's item, sent with the worktree's signs of
   life (`branch` of `POST /v1/worktrees/beat`, see [Worktrees](#worktrees)) or with an edit check that reserves and
   names the worktree it is made in (`worktree` of `POST /v1/edit-check`), and recorded on the member's live claim on
   the item the hold names. Only a hold that names an item records. The holds the guard takes for a host's agents and
   sessions name none when they are taken; such a hold learns its item from an edit check that reserves, names the
   worktree and comes from the holding session or one of its agents, when the check attributes the edits to exactly
   one claim, the holding session took or last renewed that claim, and the claim declared an edited area (not one it
   gained only because an edit fell to it), names it in its wide scope or was granted edits in it (see
   [Edit check](#edit-check)). A later such check attributed to another claim
   of that session teaches the hold that claim's item instead, and the claim it named before no longer has this
   worktree as a source that holds. An item named when the worktree was taken is never replaced;
3. `named`: a branch the claim named when it was taken or renewed (`branches` of `POST /v1/items/{id}/claim`);
4. `checkout`: the branch of the checkout a session works in, sent by a heartbeat or an edit check that reserves, under
   three conditions judged within the last hour: the session took or last renewed exactly one live claim it works on
   (a claim in review does not count), and for an edit check the edits were attributed to that claim; the session
   reported no other checkout (an agent of it editing in a worktree is another); and no other session of the member
   reported this checkout. Several sessions in one checkout, whose branch changes under all of them, say nothing of
   which claim the branch is for, and record nothing. A session reports nothing while it waits on one long tool call or
   on its person, so its report counts for an hour: a session silent for less than that still shares the checkout. A
   claim is live within the project's `stale_after` as ever; the hour applies to the reports alone, so a session that
   crashed, moved to another checkout or ended without its host saying so stops blocking the next session in its
   checkout an hour after its last report. A session sharing the checkout that sends no heartbeat and no edit check for
   longer than an hour is not seen either, and the branch is then recorded as if the checkout were the session's alone:
   name the branch (`branches`) where several sessions share a checkout.

A weaker source never replaces a stronger one while the stronger one holds: a pull request's head while the claim is in
review and records that pull request, a worktree's branch while the worktree is held for the item by a hold that has
not gone silent, a named branch until the claim names another or a stronger source replaces it. A checkout's branch
holds against nothing. Two sources of one strength but another pull request or another worktree do not replace each
other while the recorded one holds: while a claim records the pull request whose head it holds, another pull
request's head in that repository is not stored, whichever route sends it; the answer and the claim keep the first
head. Once the first pull request leaves the claim (merged, closed or dropped) and the claim stays in review on the
second, the next report that carries the second head records it: a review with `head`, or `POST /v1/prs/state` with
`head`. Once a claim leaves review, a pull request's head no longer holds, and a named branch, or even a checkout's,
replaces it. The same branch learned from another source changes the source alone. When the
branch changes, the claim's footprint of that repository goes with what it made: it measured the branch the claim left.
The command line reads the branch from git's own files (`HEAD` of the directory `GIT_DIR` names, or of the nearest
`.git`, in a linked worktree the one its `.git` file names), never by starting git, and sends none on a detached head
or in a repository that keeps its refs in a reftable.

`GET /v1/claims` answers every live claim, ordered by item:
`{ "claims": [{ "item": 12, "holder": "bob", "state": "working" | "in_review", "branches": { "api": "bob/42-refunds" } }] }`.
It names no path and no conversation, so every role reads it; it is the list an integration measures footprints of.

**Footprints.** `PUT /v1/items/{id}/footprint`, body

```json
{ "repo": "api", "branch": "bob/42-refunds", "base": "main", "base_sha": "4f2a91c0",
  "base_at": "2026-03-02T08:12:00Z", "paths": ["src/billing/refund.rs"], "truncated": false }
```

is what an integration reports, for each branch of `GET /v1/claims`, after asking the forge what the branch changes
against its base. `repo` is a repository's id or the path of its `remote` (`acme/api`; in a project that lists no
repositories, `default`). `base` is the base branch it compared against (`main` or `refs/heads/main`); `base_sha` is the
**merge base** of the branch and that base (4 to 64 hexadecimal digits) — the commit the branch left the base at, not the
base's tip — and `base_at` that commit's committer time (RFC 3339); with GitHub's compare of `{base}...{branch}`, they
are `merge_base_commit.sha` and `merge_base_commit.commit.committer.date`. `paths` holds at most 3000 paths relative to
the repository's root, and `truncated: true` says the forge gave fewer than the branch changes. The body may be up to
2 MiB. It replaces the claim's footprint of that repository and answers `{ "stored": true, "changed": true }` with
`footprint_changed`, and, as a push of the claim's work, makes the claim seen now; a report that repeats the stored
footprint answers `"changed": false`, appends nothing and moves nothing. A report for an item no live claim holds, or
for another branch than the one the claim records there, is not stored and answers
`{ "stored": false, "reason": "no_live_claim" | "other_branch" }`: the integration reads the branches between two of its
passes, and a claim may have ended or moved since. So a push never brings a stale claim back; claiming it again does. A footprint is visible to the project like its claim, and goes when
the claim ends, when its branch changes, when it is the branch of a delivering merge, when the project's tracker shows
that branch standing where it was merged into the base it is measured against, with no open pull request proposing it
again, or when the settings stop listing its repository. Refusals: `not_found` (`404`) for a repository the project does not list, `invalid_request` for a
missing or malformed field or more than 3000 paths, `forbidden` for anyone but an integration or an admin.

**Overlaps.** From the footprints yw derives three kinds of overlap:

- `same_file` — two claims of different members change one path. Its `paths` are the shared ones, apart from those a
  `regenerate` rule of their repository matches first: nobody merges such a file by hand, so two branches that share
  only such paths do not overlap.
- `contract` — a claim's branch changes a path a `contracts` entry of its repository covers, and a claim of another
  member changes a path of another area that consumes it: an area `area_deps` declares as depending on the contract
  path's area, or a consumer the contract names (`repo:*` for every path of a repository, `repo:area` for one area).
  Its `paths` are the contract paths. Contracts work across repositories.
- `main_moved` — a pull request merged into a branch that delivers its work (see [Review](#review)) changed a path a
  claim's branch changes, and that branch is measured against the same base branch from a merge base older than the
  merge (`base_at` before `merged_at`). It names one item and the merged `pr`. Every such claim is told, the merge's own
  author's other branches included — one member's series of pull requests is what it is for — but neither a claim the
  same report completes nor one on the branch that was merged. That branch is `head`; without `head`, the one a claim
  learned from the pull request; with neither known, the branches of the claims that recorded the pull request, save one
  learned from another pull request its claim still records. Its paths come from the merge report's `files`, or, without
  them, from the merged branch's footprints of the claims that recorded the pull request. A merge into
  `release/2`, or into a feature branch, tells nobody whose footprint is against `main`. A path a `regenerate` rule of
  the repository matches first never makes a moved base: a moved base names only the paths merged by hand, and a merge
  whose paths shared with a branch are all regenerated moves no base of that branch.

One member's own claims never collide (`same_file`, `contract`), and neither do two claims on one branch of a
repository, whoever holds them.

Each overlap is **announced once**, the first time it is found while every claim it names is live: one message from
yw to the holder of each claim it names (both of them; one for `main_moved`), each in that claim's own conversation
(see *A claim's conversation* under [Records](#records)), so neither holder reads the other's. A message opens with what happened (`Overlap: …`,
`Base moved: …`) and describes the overlap from its reader's side: their branch, and the other claim with its item,
title, holder and branch, or the merged pull request; the paths, the first 20 by name and then how many more. It is
`high` for `same_file` and `contract` and `normal` for `main_moved`. For `same_file` and `contract` it says which claim
lands first and why: the reader of the first goes on with the work, and the reader of the second, once the first
merges, rebases onto the base and resolves the shared files (for a contract, reads the other change and builds on it),
then says so in that conversation. A `main_moved` says to rebase onto the base when the claim is next worked on.
`overlap_found` records each overlap found once, whoever was told. The same overlap on more paths is not new.

**The order of a collision** (`same_file`, `contract`) is decided from what yw stores: the claim in review lands
before a claim at work; otherwise the claim whose item has the higher priority (the lower number); otherwise the older
claim (`claimed_at`). Claims that share a pull request land in one merge, so each of them counts with the highest
priority and the earliest `claimed_at` among them all. A claim that records two pull requests ties the claims of both
together, so that no pull request is told to land both before and after the same work. When all three are equal, the
rule ties. The order is stored on the overlap and shown as its `order`. The server's sweep (every 30 seconds) works it out again for every collision whose claims are all live, so a
claim entering review or a priority that changed shows: a changed order is stored, and told to both holders in their
claims' conversations (`The order changed: …`) when which claim lands first changed or the order became or stopped
being a tie; a change of the reason alone is stored without a notice. A collision found before orders were stored gets
its first order there, told as a first notice. yw raises a tie with the project's arbiters itself, as an escalation
of the lower item that yw starts in nobody's name (`Escalated by yw: …`) and that reaches both holders and the
arbiters; it names both work items and where their changes meet, and asks nobody to stop work, since only the order is
undecided. When an escalation of that item already stands, yw adds the tie to its conversation instead, naming any
holder of the tie who does not read it so that the arbiters write the answer to them too, and that holder's notice says
so. A tie is not added to an escalation one of whose arbiters holds one of its claims, since that holder could settle
their own claim's order alone: both holders' notices say that one of them is among the arbiters of the escalation that
stands, and tell them to write to each other and agree on the order. A pair of claims is put to the arbiters at most
once while an escalation stands: yw records on the escalation each pair it raised it for or added to it, and a pair
that is tied again, after an order in between, is not posted again; the notices say the arbiters were already asked
about these two claims. The notices say the arbiters were asked; with no arbiter to receive it, they tell both holders
to write to each other (`yw send bob`) and agree on the order. While no order is worked out, the notice asks
the holders to write to each other to agree which lands first.

A moved base is **told at most once a day** for each claim. A `main_moved` found within 24 hours of the last one told in
the same claim's conversation is stored, recorded with `overlap_found` and shown, but no message is written: every merge
into a busy base can bring one, and one word to rebase is enough. A claim whose conversation is new, or was deleted or
pruned, has been told nothing. A claim's moved bases are part of what it is: `GET /v1/status` lists them among
`overlaps`, and the session brief adds them to the claim's own line ("the base moved under it: acme/widgets#7 (rebase
onto the base when you next work on it)"); `yw status` adds them as well.

An overlap **ends** only when what it rests on changes: a footprint it rests on changes so that it no longer holds, a
claim's branch changes, a merge delivers the branch it rests on, the settings change so that it no longer holds, or a
claim it names ends. A `main_moved` also ends when the claim's footprint in that repository is measured from a merge
base no older than the merge: the branch caught up. A claim going stale ends nothing: a stale claim is only left out
of what is found anew, so an overlap stays stored, unshown, while a claim of it is stale, and is not announced again
when that claim comes back. One that ended and is found again later is new. The overlaps are derived again whenever a
footprint changes, a branch changes, a merge is reported or the settings change (new `contracts` or `area_deps` apply to
the stored footprints at once). `GET /v1/status`, the Overlap card of Now and the overlaps on a claim's inspector in
Claims list those whose claims are all live.

### Edit check

`POST /v1/edit-check`, body `{ "session_id": 7, "repo": "default", "paths": ["packages/billing/a.rs"], "reserve": false }`.
Every path lies in the one repository `repo` names (an id from `/v1/me`) and is relative to its root, `/`-separated.
With `reserve: true` the edit is being made and what the check plans is recorded on the caller's claim; without it, the
check writes nothing. An optional `checkout` names the checkout the edits are made in, as a heartbeat names it (see
[Sessions](#sessions)), and an optional `branch` the branch it is on. A check with `reserve: true` that names its
checkout stores that the session reported working there, and records the branch, learned from the checkout, on the
session's one working claim when the edits were attributed to it and the checkout rule allows it (see
[Branches and overlaps](#branches-and-overlaps)). `branch` is read only together with `checkout`: a check that names no
checkout records no branch, from its checkout or from a worktree it names. A malformed `checkout` is
`invalid_request`.

An optional `worktree`, `{ "machine": "…", "pool": "…", "name": "worktree2" }`, names the worktree of one of the
caller's pools the edits are made in, its machine and pool spelled as a take spells them (see [Worktrees](#worktrees)).
A check with `reserve: true` that names it teaches the worktree's hold the item its edits are for: when the hold is
held under the check's session (the session itself or one of its agents) and has not gone silent, and the check
attributed the edits to exactly one of the caller's claims, which that session took or last renewed and which declared
an edited area, names it in its wide scope or was granted edits in it, the hold learns that claim's item, replacing an
item it learned before. A hold whose take named an item keeps it. A check attributed to no claim, to several, or to a
claim another session took or last renewed teaches nothing. An edit in an area none of the caller's claims holds, or
of a path under a `warn-shared` rule, still goes to the caller's most recently claimed or renewed claim (keeping it
alive and, for an area, adding the area to it), but teaches the hold nothing and replaces no item it learned. An area a
claim gained that way holds against other members like one it declared — it refuses their edits and claims, keeps the
claim alive and counts in footprints — but a later edit in it is still a guess at the work and teaches no hold either,
until a claim or renewal of that claim names the area. An edit in an area goes to one claim of the caller: the most
recently claimed or renewed of those that declared it, else of the live wide claims that name it, else of those that
only gained it; whichever session took that claim, so a check from another session teaches nothing. `areas` in answers
lists every area a claim holds, declared or gained. No event marks the learning. Then, whenever that hold names an item and the check names its checkout, `branch` is recorded on
the caller's live claim on it, learned from that worktree (`worktree`), as the worktree's signs of life record it; the
checkout's own branch then waits while the hold stands. A worktree held under another session, a silent hold or a free worktree changes nothing and records no
branch. A malformed `worktree` is `invalid_request` naming it. Answers a verdict per path, in the order asked:

```json
{ "verdicts": [
  { "repo": "default", "path": "packages/billing/a.rs", "verdict": "allowed" },
  { "repo": "default", "path": "packages/search/b.rs", "verdict": "needs_claim" },
  { "repo": "default", "path": "packages/billing/c.rs", "verdict": "held_by",
    "holder": "bob", "item": 14, "item_ref": "gh:acme/widgets#14", "area": "default:billing", "reason": "ask_holder" }
] }
```

| `verdict` | Meaning | Extra fields |
|---|---|---|
| `allowed` | The caller may edit. | |
| `allowed_with_note` | The caller may edit; a hot-file rule has something to say. | `rule`, `note`, `recipe` (for a `regenerate` rule that names one, the command that regenerates the file; absent otherwise), `touched_by: [{ holder, item, item_ref }]` |
| `needs_claim` | The path is governed, the policy requires a claim, and the caller holds none that covers it. | |
| `held_by` | Another member's live claim holds the path's area. | `holder`, `item`, `item_ref` (its reference, or `null`), `area`, `reason`, the first that applies: `in_review` (the holder's claim is in review; `prs` lists its pull requests, and the area is free when they merge), `awaiting_ack` (the caller's live wide claim names the area and the holder has not acknowledged its announcement yet), `awaiting_handover` (the caller's live claim waits for the holder's debt claim to hand the area over; `escalates_at` says when the request goes to the arbiters if the area is not handed over by then, absent before the holder was asked and once it was escalated), `ask_holder` with `waiting: { holder, item, item_ref }` (another member's claim already waits for the holder to hand the area over), `ask_handover` (the holder's claim is debt work and the caller's live feature claim did not declare the area: declaring it on the claim `claim` names, `yw claim <claim> --area <area>`, asks for it), or `ask_holder` (ask them for a grant with `POST /v1/grant-requests`, or message them) |
| `granted` | The holder granted the caller edits in the area, by a grant or by acknowledging the caller's wide claim's announcement. | `by`, `area` |

An edit allowed in an area none of the caller's claims holds adds the area to the caller's live claim most recently
claimed or renewed that does not wait for it (one being worked on before one in review), never to a claim whose wide
scope names it; an area another member's claim waits for is added to none. A path that no area or rule governs is
`allowed`. Refusals: `unknown_repo` (`422`), `invalid_request` for a missing
field or a path that is not a relative path, `not_found` for a session that is not the caller's.

### Grants

`POST /v1/grants`, body `{ "item": 14, "area": "default:billing", "to": "bob" }`: the caller, who holds the area, lets
`to` edit in it, for `to`'s live claim on `item`. Answers `201 { "grant": grant, "created": true, "item": item ref }`,
or `200` with `"created": false` when the same grant exists. A grant given tells the grantee in a `high` message from yw
that says what was granted, who granted it and how to write to them (`yw send <handle>`), in the conversation of the
grantee's claim on `item`; a grant that exists tells nobody. A grant given settles every request `to` made of the caller
for that area and `item` (see [Asking for a grant](#asking-for-a-grant)), so yw never decides those requests. A
request of theirs for another item is not answered by it: it lapses while the grant is in force. Once the grant ends,
the request is judged again with its wait timed from when it was asked: yw grants it at the next sweep if
`grant_after` has passed since then, and once it has otherwise, unless it closes or a revoke leaves it to the caller.
Refusals:
`not_holder` (`403`), `self_grant`, `grantee_has_no_claim`, `unknown_area`, `not_found`. A grant ends when it is revoked,
when its grantor no longer holds the area, or when the grantee's claim ends.

A grant's `decided` says who decided it: `holder` for the holder's own grant (and for an acknowledgement of a wide
claim's announcement), or why yw gave it on the holder's behalf — `in_review` (the holder's claim is in review),
`idle` (the area is idle on the holder's claim, as the claim sweep judges idle areas), `untouched` (the branch of the
holder's claim changes no path of the area) or `waited` (the request waited the project's `grant_after`, whatever the holder answered meanwhile).
A grant yw gave is still the holder's grant: `from` is the holder, it ends as the holder's grants end, and the holder
may revoke it. A client reads `decided` leniently, since later releases may add reasons.

`DELETE /v1/grants/{id}` answers `{ "grant": grant }`. The grantor may revoke a grant, and so may an admin of the project,
any grant, one yw gave on a holder's behalf included; anyone else is refused (`not_grantor`, `403`). The event `grant_revoked` names who revoked it (`by`). A revoke
sticks: it settles every request the grantee made of the grantor for that area, and yw never again grants that member
that area on the grantor's behalf while both claims last (the grantee's claim on the grant's item and the grantor's
claim that held the area, each as claimed then). The grantor may still grant it. The command line revokes with
`yw revoke-grant <id>`, and an agent with the tool `yw_revoke_grant`.

### Asking for a grant

`POST /v1/grant-requests`, body `{ "item": 14, "area": "billing" }`: the caller asks for edits in `area` (as a person
writes it: `repo:area`, or a name one repository declares) for their own live claim on `item`. yw judges the area as
an edit check does and answers what it comes to:

| `outcome` | When | What happens |
|---|---|---|
| `asked` (`201`) | Another member's live claim holds the area; the lowest item when, against the rules, several do. | yw starts a conversation in the caller's name, about the holder's item and addressed to the holder alone. The request waits, or is left to the holder (`left_to_holder`). |
| `granted` (`201`) | As for `asked`, and yw granted the request on the holder's behalf at once. | yw starts the conversation, gives the holder's grant, and says so in the conversation. The edit is granted. |
| `granted` (`200`) | The holder's grant to the caller in the area is already in force, for this item or another of the caller's. | Nothing; the edit is granted. |
| `own` (`200`) | No other member's live claim holds the area, and one of the caller's does. | Nothing. |
| `free` (`200`) | No live claim holds the area. A stale claim holds nothing an edit check or a claim respects, and its holder can no longer grant. | Nothing; there is nobody to ask. |

The answer is `{ "outcome": "asked", "holder": "alice", "holder_item": item ref, "thread_id": 31, "item": item ref,
"area": "api:billing", "grant_id": null, "decided": null, "left_to_holder": false }`: `item` is the caller's item and
`area` the area resolved;
`holder` and `holder_item` (the item of the claim that holds the area) are `null` unless the outcome is `asked` or
`granted`. `thread_id` is the conversation that asks the holder: set for `asked` and for a grant yw gave at once,
`null` otherwise. `grant_id` (the grant yw gave) and `decided` (why, as a grant's `decided` names it) are set only
when yw granted the request at once, and `null` for a grant the holder had given already. A client that predates
these two fields reads `granted` as the holder's grant in force, which it is. `left_to_holder` is `true` only for
`asked`, when a revoke of the holder's grant to the caller in the area stands (see below): yw left the request to the
holder for good. A client that predates it reads such a request as waiting, which it does, for the holder alone.

The conversation is routed by its item: a message about an item is kept for the session of the recipient's live claim
on it (see [Delivery to a running session](#delivery-to-a-running-session)), so it is about the holder's item, not the
caller's, and reaches the session working under the claim that holds the area. Its subject is `A grant on <area> for <the caller's item>` (its reference, else its title).
yw decides the request before it writes the first message, which is in the caller's name, asks for no
acknowledgement, is signed with the label of the session of the caller's claim, names the caller, their item and the
area, and says which claim of the holder holds it. What else it says follows the decision:

- **yw granted it at once**: the message is `normal` and says that yw granted it on the holder's behalf; yw's
  reply in the same conversation says why and how to undo it. Nothing is left for the holder to do, so the message
  counts toward no limit.
- **The request waits**: the message is `high`, gives the command that grants it,
  `yw grant <the caller's item> --area <area> --to <caller>` (MCP: `yw_grant`), and says when yw grants it on the
  holder's behalf, naming the project's `grant_after`. Answering in the conversation tells the caller what the holder's
  work still changes there, or asks a question; it does not stop yw from granting.
- **Left to the holder** (`left_to_holder`): the message is `high`, gives the same command, and says that a revoke of
  the holder's grant to the caller in the area stands, so yw leaves the request to them to grant or answer. It
  promises no grant after the wait.

A `high` first message counts toward the caller's `raised_per_hour` like any `high` message they write: past it,
nothing is asked and the answer is `importance_limited` (`429`).

The request is recorded with its message, and the holder's `GET /v1/inbox` lists it under `grant_asks` while it waits
for their decision: until the holder writes in its conversation (an answer takes it out of the list, as a grant does),
or until asking again would no longer ask them — a grant of theirs to the caller in the area is in force, the caller's
claim on the item or the holder's claim on the area is no longer live, or the area is held by someone else. Deleting
the conversation removes the request with it.

**yw decides a request on the holder's behalf**, from what it stores and never from a message's text: at once, in the
same transaction as the ask, and then in the server's sweep (every 30 seconds) while the request is not settled. It
looks at the holder's live claim that holds the area. The first of these that holds names the reason, and yw grants:
the claim is in review (`in_review`); the area is idle on the claim as the claim sweep judges idle areas (`idle`); the
claim has a footprint in the area's repository, none truncated, and no path of it lies in the area (`untouched`). With
none of these, the request waits until the project's `grant_after` (default `10m`) has passed since it was asked, and
is granted then (`waited`); the holder's answer in the conversation does not stop that clock, it only takes the request
out of their inbox. The grant is the holder's (`from` is the holder), given as any grant is: the grantee is told in their
claim's conversation, and yw writes in the request's conversation, which both members read, that it granted the
request on the holder's behalf, why, that the order rule decides which change lands first where both meet in a file
(see [Branches and overlaps](#branches-and-overlaps)), the grant's id, and how the holder or an admin revokes it.

yw decides a request once. A request is **settled**, and never judged again, when yw grants it, when the holder
gives the asker a grant in that area for the request's item, when a grant from the holder to the asker in that area is
revoked (whatever its item), when the claim it was asked under has ended (the asker holds no claim on its item claimed
at or before it was asked), or when its holder holds the area through no claim, live or stale (they released the claim,
or narrowed the area away): a request is never granted to a later claim of either member, so an asker whose holder
holds the area again asks again. While a request has lapsed for now (a claim went stale, a grant is in force, another
member holds the area), yw leaves it, and it may wait again. A request a revoke between the same two claims stands
against is **left to the holder**, at the ask or at the next sweep: yw never grants it, and the holder's inbox still
lists it, with `left_to_holder: true`. It is settled as any other once its claim ends or its holder holds the area
through no claim, and once no revoke recorded between the two members in the area applies any more (the holder holds
the area through another claim than the one the revoke names), so a holder no longer sees it on a claim the revoke does
not reach.

Refusals: `grantee_has_no_claim` (`409`) when the caller holds no live claim on `item`, `unknown_area`, `invalid_area`,
`ambiguous_area`, `not_found` for an unknown item, `importance_limited` (`429`), `invalid_request` for a missing field.

### Conversations

`POST /v1/threads`, body

```json
{ "subject": "Billing rounding", "to": ["alice"], "item": 12, "label": "laptop/cli", "body": "May I touch round.rs?",
  "importance": "high", "ack_required": true }
```

`to` names members by handle; with `"to_project": true` instead the conversation goes to every person in the project;
naming both, or neither, is `invalid_request`. `item` (optional) is the work item it is about, `label` the session
label it is signed with. `importance` is `normal` (the default), `high` or `urgent`; `ack_required` (default `false`)
asks each recipient to acknowledge the message. Give the conversation a [`key`](#the-key-of-a-sending), so that it can
be sent again when its answer was lost. Answers `201 { "thread": thread, "message": message, "existing": false,
"no_session_at_work": [{ "member": "alice", "holds_live_claim": true }, …] }`: `no_session_at_work` lists, ordered by
handle, the members `to` names none of whose open sessions was registered or sent a heartbeat within the last hour (an
ended session does not count), each with
whether they hold a live claim; it is empty for a conversation addressed to the whole project. Heartbeats come from the
syncs a host's hooks start, so a session left open and idle counts as unseen after an hour: the message is sent all the
same and waits for their next session. A client reading a server that leaves the field out lists nobody. Refusals:
`not_found` for an unknown recipient or item, `not_a_recipient` for an integration, `no_recipients` for an empty `to`,
`invalid_request` for an importance that is none of the three, and `importance_limited` (`429`) for a member's `high`
or `urgent` message past the project's `raised_per_hour` (ten unless the settings say otherwise) within the last hour:
its sentence and `frees_at` say when the next one is allowed, and the same message at `normal` goes through. Only what a
member writes through these routes counts; what yw sends itself (a wide claim's announcements, a slot's notices)
never does.

`POST /v1/escalations`, body `{ "item": 12, "reason": "…" }`, `{ "slot": "deploy:prod", "reason": "…" }` or
`{ "thread": 31, "reason": "…" }` (exactly one subject; `reason` 1 to 2000 characters), asks the project's arbiters
(`arbiters` in the settings) to settle what agents do not agree on. yw writes an `urgent` message that asks to be
acknowledged, in a conversation the caller starts, to every arbiter who is still a person of the project and to the
subject's parties, never to the caller:

- an item: its holder (a claim, live or stale), and the caller as the one who asks;
- a slot: the holder of its group, and the member it is offered to or else the first in its queue;
- a conversation the caller may read: the holder of its item, the recipients who did not acknowledge its newest message
  that asks for one, and that message's sender, who asked.

It answers `201 { "escalation": { "thread_id", "message_id", "arbiters": [handle, …], "reached": [handle, …] } }` and
appends `escalated`. The escalation stands, in `GET /v1/status` and on the Arbitrate card of Now, until one of the
arbiters it reached acknowledges its message; a holder's acknowledgement settles nothing. While it stands, the same
subject is not escalated again: `already_escalated` (`409`, `details.thread_id` naming the escalation's conversation) — follow the arbiters'
answer there. A conversation is named in an escalation by its id alone (`conversation #31`), never by its subject,
since the arbiters and holders it reaches may not read it; the caller's reason is theirs to word. What yw writes is
never counted toward the limit on raised messages. Refusals: `no_arbiters` (`409`) when the project names no arbiter
but the caller, `not_found` for an unknown item or a conversation the caller may not read,
`unknown_slot` (`404`), `invalid_request` for no subject, more than one, or no reason.

`GET /v1/threads?item=12` answers `{ "threads": [summary, …] }`, the conversations the caller may read, newest activity
first. A summary's `unread` counts the messages the caller has not read and did not write; what yw wrote in a
conversation started in the caller's name is the caller's own. A message is *from people* when a member wrote it and
*from yw* when yw wrote it (its author is `dibs`), whoever started the conversation and in whose name, so `unread`
is always `unread_from_people` and `unread_from_dibs` together; `last_unread_from` is the member who wrote the newest
unread message from people, or `null`. `GET /v1/inbox` answers the same shape for the conversations waiting for the
caller; with `unread=true` (or `1`) only those with messages they have not read. Every inbox answer carries
`"unread_conversations": { "from_people": 2, "from_dibs": 3 }`: how many conversations the caller may read have unread
messages from people and from yw, whatever `unread` leaves out of `threads`; a conversation with both is counted in
both. A client reading a server that leaves out these fields counts every unread message as from people. With `unacked=1` (or `true`) the answer also carries
`"unacked": [{ "thread": thread, "message": message }, …]`, newest first: every message that asks the caller for an
acknowledgement they have not given. A conversation the caller may not read is reported as missing, the same as one that
does not exist. Every inbox answer carries `"offers": [{ "slot": "deploy:prod", "until": "…" }, …]`: the slots offered
to the caller now, each theirs if they take it before `until` (what time changed about the slots is applied first).
With `deliverable=1` the answer also carries `"deliverable": [{ "thread": thread, "message": message, "awaiting_ack":
true, "ack_grants": false }, …]`, newest first, at most 20 (`ack_grants` is `true` for a wide claim's announcement, whose
acknowledgement grants edits, so a client never asks an agent to acknowledge it unattended): the messages still to be delivered to the caller's agent while it works — written
by someone else within the last day, reaching the caller (in a conversation addressed to members: its author and the
members it names), not yet delivered to any of the caller's sessions, and either awaiting the caller's acknowledgement
or unread and one of these: a message a member wrote in a conversation addressed to members, at any importance; any
other message — what yw wrote, or a message to the whole project — when `high` or `urgent`. A client lists what it
claims as the server lists it; clients released before this rule claim only `high` or `urgent` messages and those
awaiting an acknowledgement, so a member's `normal` message reaches a session only through a client that follows it. A wide claim's announcement whose wide claim has
ended, or that yw acknowledged on its holder's behalf, is in neither `unacked` nor `deliverable`, and is not counted as
awaiting an acknowledgement: it asks for nothing any more. Every inbox answer also carries `"grant_asks": [{ "thread_id": 31, "message_id": 41, "asker": "bob", "item":
item ref, "area": "api:billing", "holder_item": item ref, "asked_at": "…", "left_to_holder": false }, …]`, newest
first, at most 10: the grants asked of the caller (see [Asking for a grant](#asking-for-a-grant)) that still wait for
their decision. `item` is the asker's item, the one a grant is for, and `holder_item` the item of the caller's claim
that holds the area. `left_to_holder` is `true` for a request yw no longer decides on the caller's behalf, because a
revoke of their grant to the asker in the area stands.

`GET /v1/threads/{id}` answers `{ "thread": thread, "messages": [message, …] }`, oldest first; a message that asks to be
acknowledged carries `acks`, each recipient ordered by handle with when they acknowledged it (`null` while they have
not). Reading does not mark it read. `POST /v1/threads/{id}/messages`, body
`{ "label": "laptop/cli", "body": "…", "importance": "normal", "ack_required": false }` (the last two optional, as when
starting a thread, and held to the same hourly limit) and a [`key`](#the-key-of-a-sending) if you want to be able to
send it again, answers `201 { "message": message, "no_session_at_work": […], "existing": false }`:
`no_session_at_work` as when starting a thread, over the members the reply reaches in a conversation addressed to
members — its author and the members it names, but the caller — and empty in a conversation addressed to the whole
project. `POST /v1/threads/{id}/read` answers `{ "newly_read": 2 }`.

`POST /v1/threads/read` marks many messages read by the caller at once, never their own nor what yw wrote in a
conversation started in their name. Its body names exactly one choice: `{ "from": "dibs" }` marks every message yw
wrote in a conversation the caller may read; `{ "item": 12 }` marks every message of every conversation filed under that
work item that the caller may read. Who may read a conversation is decided as for every other route. It answers
`{ "newly_read": 5 }`, how many of those messages were unread, and appends no event. Refusals: `invalid_request`
(`details.field` `from`) for a body naming neither or both, or a `from` other than `dibs`; `not_found` for an unknown
item.

### Delivery to a running session

A message the inbox lists under `deliverable` or a slot offered to a member reaches their agent between its tool calls (the guard's hooks show it),
or is pushed to a session that waits for its person by a tool server that can wake it. A member runs several sessions,
so each subject is delivered once per member: the first of their sessions to claim it delivers it, and every later
claim, from any session, is refused. Claiming appends no event.

A message in a conversation about a work item is kept, for 60 seconds after it was posted, for the session that took or
last renewed the caller's live claim on that item, when that session can be woken while idle (`push: true`) and was
registered or seen within the last three minutes. Meanwhile a claim from any other of the caller's sessions is refused
with `reserved`; afterwards the first claim wins as usual.

`POST /v1/messages/{id}/deliver`, body `{ "session_id": 9 }`, claims a message for the caller's session `session_id`.
Answers `201 { "delivery": { "subject": "41", "session_id": 9, "at": "…" } }`. Refusals: `delivered` (`409`, details
the `session_id` that claimed it and `at`), `reserved` (`409`, details `until`, when another session may claim it), `not_a_recipient` (`403`) for a message the caller wrote or was not sent,
`not_found` for a message in a conversation the caller may not read or a session that is not theirs.

`POST /v1/slots/{name}/offer/deliver`, body `{ "session_id": 9, "until": "2026-03-02T09:05:00Z" }`, claims the offer of
the slot to the caller that lapses at `until`, as the inbox gave it; its `subject` is `offer:<slot>:<until in unix
nanoseconds>`, so a new offer after one lapsed is claimed anew. Refusals: `delivered` (`409`), `offer_gone` (`409`) when
the slot is not on offer to the caller until that time (taken, lapsed, or never theirs; what time changed is applied
first), `invalid_request` for a missing `session_id` or an `until` that is no RFC 3339 time.

### Acknowledgements

A message reaches everyone who may read its thread but the member it speaks for — its author, or for what yw wrote the
thread's starter: the thread's author and the members it names, or, for a thread addressed to the project, every person
who was in the project when the message was written. An integration, and a member who was removed, is never a
recipient. A message never changes; an acknowledgement is a record of its own, one per recipient.

`POST /v1/messages/{id}/ack` takes no body and records the caller's acknowledgement. Answers
`201 { "ack": { "message", "thread", "member", "at" }, "created": true, "granted": [] }` and appends `acked`.
Acknowledging a wide claim's announcement also grants its member edits, for the wide claim's item, in each area it asked
about that the caller still holds through a live claim: `granted` lists those grants, and each appends
`wide_granted_by_ack`. Acknowledging again is harmless, so a client may retry after a lost answer: it answers `200` with
the first acknowledgement (its original `at`), `"created": false` and `"granted": []`, and records and appends nothing.
An announcement whose wide claim has ended (released, completed or taken over) grants nothing when acknowledged; the
answer then carries `"announcement_ended": true`. A holder may still acknowledge an announcement yw acknowledged for
them: that is their own grant, and it grants again any area of it whose grant was revoked. Refusals: `not_a_recipient` (`403`: the message did not
reach the caller, or the caller wrote it), `ack_not_required` (`409`: the message asks for none), `not_found` for a
message in a conversation the caller may not read.

`GET /v1/messages/{id}/status` shows the member a message speaks for (its author, or the starter of the thread yw
wrote it in) where each recipient stands:

```json
{ "thread": thread, "message": message,
  "recipients": [{ "member": "bob", "read_at": "2026-03-02T09:02:00Z", "acked_at": "2026-03-02T09:03:00Z" },
                 { "member": "carol", "read_at": null, "acked_at": null }] }
```

Recipients are ordered by handle. Refusals: `not_author` (`403`) for a message somebody else wrote, `not_found` for one
in a conversation the caller may not read.

### Slots

A slot is a named shared action one member does at a time — a deploy, a release, a migration of a shared database. It is
declared in the settings (below); the routes take it, wait for it and end it. A hold is the member's, like a claim: any
session of theirs acts on it. Slots of one `group` exclude each other: one hold across the group at a time, one queue
and one offer. Every slot route applies what time changed before it answers — a hold past its expiry ends
(`slot_expired`), a run's hold without a heartbeat for 2 minutes is stalled (`slot_stalled`), an offer past its deadline
lapses and its member leaves the queue (`slot_offer_lapsed`), a waiter silent for longer than `max_wait` loses their
place (`slot_left`) — and the server does the same every 30 seconds for every project it serves with a hold, a waiter or
an offer, so a freed slot is offered to the first waiter even when nobody touches it. Whichever finds it, yw tells the
holder whose hold expired, and the member whose offer lapsed, once, in a `high` message of its own. The slot name in a
path is percent-encoded like any segment; a name that is no slot name is answered `404 unknown_slot`.

```text
slot   { name, group | null, max_hold: "30m", offer_for: "5m", max_wait: "2h", run_only, freezes: ["api:refs/heads/main"],
         note | null, hold: hold | null, queue: [waiter, …], offer: offer | null }
hold   { slot, holder, purpose, item | null, session_id, host,
         liveness: { "mode": "session" } | { "mode": "run", "run": 7 } | { "mode": "until_run", "workflow", "sha" },
         taken_at, expires_at, last_seen, stalled }
waiter { member, slot, purpose, since, last_seen }
offer  { member, slot, purpose, until }
```

A slot shows its group's hold, queue and offer; `hold.slot` names the slot held when it is another of the group.

`GET /v1/slots` answers `{ "slots": [slot, …] }` in declaration order, `GET /v1/slots/{name}` answers `{ "slot": slot }`.
An integration may read them.

`POST /v1/slots/{name}/take`, body `{ "session_id": 9, "purpose": "ship 2.4", "item": 12, "mode": "session" }` (`item`
and `mode` optional). `purpose` is 1 to 200 characters every member reads — never a credential, a host or a customer's
data. `mode` is `session` (the default: the hold ends at its expiry), `run` (kept by the heartbeats of
`POST …/heartbeat`; the answer names the run), or `until_run` with `workflow` and `sha` (kept until the worker reports
that run finished, or its expiry). Answers
`{ "outcome": "taken" | "renewed" | "queued", "position": 1 | null, "run_id": 7 | null, "slot": slot }`:

- a free slot, or one on offer to the caller, is `taken`: it expires `max_hold` from now (`slot_taken`);
- the caller's own hold is `renewed` to `max_hold` from now, but while somebody waits never past twice `max_hold` from
  when it was taken, and never shortened (`slot_renewed`); a stalled one is live again first (`slot_resumed`); a plain
  take keeps a hold kept by a run or a workflow;
- otherwise the caller is `queued` behind the group's hold or its offer, at `position` from 1 (`slot_queued`). Taking
  again while queued keeps the place, refreshes it and records the slot and purpose asked for now.

Refusals: `unknown_slot` (`404`), `holds_other_slot` (`409`, details `held`) when the caller holds another slot of the
group, `not_found` for a session or item not the caller's, `invalid_request` for a missing purpose or a mode without
its fields.

`POST /v1/slots/{name}/release`, body `{}` or, from a run, `{ "run_id": 7, "exit": { "code": 3 } }` (`exit` is
`{"code": n}` or `{"signal": "SIGTERM"}`). Answers `{ "released": hold, "slot": slot }`: the group's first waiter is
offered the slot for `offer_for` (`slot_released` with `exit`, then `slot_offered`). Refusals: `slot_not_held`
(`409`), `not_holder` (`403`, naming the holder), `run_ended` (`409`) when `run_id` no longer holds it.

`POST /v1/slots/{name}/leave` takes no body: the caller leaves the group's queue, or gives up the offer to them, which
passes to the next waiter (`slot_left`). Answers `{ "slot": slot }`; `not_waiting` (`409`) otherwise.

`POST /v1/slots/{name}/heartbeat`, body `{ "run_id": 7 }`: the run's hold is seen now; a stalled one is live again
(`slot_resumed`). Answers `{ "slot": slot }`. When the hold is no longer the run's: `taken_over` (`409`, naming who
holds it now) or `run_ended` (`409`). A stalled hold offers nothing and does not end at its expiry.

`POST /v1/slots/{name}/takeover`, body `{ "session_id": 9, "purpose": "finish the deploy", "reason": "the deploy log
stopped; nothing runs" }`: takes over another member's **stalled** hold, and yw tells them in a conversation of its
own, quoting `reason` (`slot_stall_taken_over`). Answers `{ "previous": hold, "thread_id": 31, "slot": slot }`. Refusals:
`slot_not_held`, `own_hold`, `not_stalled` (`409`, naming the holder and `last_seen`).

`POST /v1/slots/{name}/run-finished`, body `{ "workflow": "deploy.yml", "sha": "abc1234", "conclusion": "success" }`,
for an integration watching the forge (the importer or an admin): ends the hold taken `until_run` for exactly that
workflow and commit, with `{"conclusion": …}` as its exit (`slot_released`), and answers `{ "matched": true }`. Any
report that matches no hold — a repeat, a slot released since — changes nothing and answers `{ "matched": false }`, so
it may be sent again.

`POST /v1/admin/slots/{name}/force-release`, body `{ "session_id": 9, "reason": "…" }`, ends any member's hold, has yw
tell the holder, quoting `reason`, and offers the slot on (`slot_force_released`, cause `admin`). Answers
`{ "released": hold, "holder": "bob", "thread_id": 31 | null, "slot": slot }`; `slot_not_held` (`409`) when nobody
holds it.

A settings change that no longer declares a slot ends its hold, its queue and its offer in the same change
(`slot_force_released`, cause `slot_removed`).

The payload of every slot event has `slot` and `member`. `slot_taken`, `slot_queued` and `slot_stall_taken_over` add
`purpose`, and `slot_stall_taken_over` also `previous`, the member whose hold stalled. `slot_released` adds `exit`,
`null` when none was given. `slot_force_released` adds `by` (who ended it; `null` for the operator) and `cause`
(`admin`, `slot_removed` or `member_removed`). None of them carries a reason.

### Worktrees

A member's machine may keep a pool of long-lived checkouts beside a checkout (`worktree1`, `worktree2`, …) and lend them
to the member's sessions and to the agents those sessions start. The server keeps the holds only: which worktree is held,
by whom, why and since when. Which worktrees a pool has, and whether they are prepared, is the machine's to know; the
server never lists a free worktree. A pool is the member's, on one machine, for one checkout: a request names it by
`machine` (the id the member's yw gave the machine, 32 lowercase hexadecimal digits) and `pool` (1 to 64 lowercase
letters and digits, a digest of the pool's directory the machine computes). Both are the caller's: the server answers
them to the caller alone, never to another member, never on the log or in a board hold. A request always reaches the
caller's own pool, whatever it names; two members naming the same machine and pool reach two pools.

A hold is not the member's but one **holder**'s: a session of theirs (`holder_session`), or one agent that session started
(`holder_session` with `agent`, the agent host's own id of the agent: 1 to 64 characters, no whitespace). A worktree is
held by one holder at most, and a holder holds one worktree at most in a pool; a session and each of its agents are
different holders. A hold ends when it is released, when its session ends, when its member is removed, or when its
holder goes unseen for too long: **20 minutes** for an agent, which is seen at every tool call it makes, and **12 hours**
for a session, which waits for its person between turns. Every worktree route ends the silent holds of the pool it
reads before it answers, and the server does the same every 30 seconds for every pool with a hold.

```text
own hold   { worktree, holder: "session" | "agent", session_id, session (its label), agent | null, host, purpose,
             item | null, taken_at, last_seen }
own pool   { machine, pool, holds: [own hold, …] }
board hold { member, host, worktree, holder: "session" | "agent", purpose, item | null, since }
```

An *own hold* is a hold of the caller's own pool; a *board hold* is a hold as every member sees it, naming neither the
machine, the pool, the session nor the agent. A hold's `item` is the work item its take named, or the item it learned
from an edit check (see [Edit check](#edit-check)). A named item stays until the hold ends, through a take again too. A
learned item is replaced when a later check from the holding session is attributed to another single claim of that
session. `item` is `null` until either happens.

`GET /v1/worktrees`, optionally `?machine=<id>`, answers `{ "pools": [own pool, …], "board": [board hold, …] }`: the
caller's own pools with a hold (only those on `machine` when it is named), ordered by machine and pool, and every
member's holds, the caller's included, ordered by member, host and worktree. An integration may read it; it has no pool.
`invalid_request` for a `machine` that is no machine id.

`POST /v1/worktrees/take`, body `{ "session_id": 9, "machine": "…", "pool": "…", "names": ["worktree1", "worktree2"],
"agent": "a1b2", "purpose": "fix the totals", "item": 12 }` (`agent`, `item` and `learned_item` optional). `names` are the
worktrees the machine can hand out, best first; `purpose` is 1 to 200 characters every member reads. A new hold is for
the item `item` names until it ends. `learned_item` instead names an item the hold has as learned from an edit, which a
later check from the holding session may replace: a machine sends it to take again a hold the server let go of, with
the item that hold had learned. A holder that takes again keeps the item its hold has. Answers
`{ "outcome": "took" | "busy", "worktree": "worktree2" | null, "again": false, "held": [own hold, …] }`:

- a holder that holds a worktree of the pool gets it again, `again: true`, seen now and otherwise unchanged, whatever
  `names` says — a retried take never gets a second one;
- otherwise the first name nobody holds becomes the holder's (`worktree_taken`);
- otherwise the take is `busy` and `held` names the hold of each worktree named, in the order named. The server queues
  nothing: the machine asks again.

Refusals: `worktree_names_invalid` (`422`) for no name, or a name given twice (details `worktree`); `not_found` for a
session or item not the caller's, `learned_item` included; `invalid_request` for a missing or invalid field, and
(naming `learned_item`) for naming both `item` and `learned_item`.

`POST /v1/worktrees/release`, body `{ "session_id": 9, "machine": "…", "pool": "…", "worktree": "worktree2" }` or
`{ …, "holder_session": 9, "agent": "a1b2" }` (`agent` optional), ends the hold of that worktree, whichever of the
caller's sessions or agents holds it, or the hold of that holder (`worktree_released`, cause `released`). Answers
`{ "released": own hold }`. Refusals: `worktree_not_held` (`409`) when nothing it names is held; `not_found` for a
session not the caller's; `invalid_request` for naming both a worktree and a holder, or neither, or an `agent` without
its `holder_session`.

`POST /v1/worktrees/beat`, body `{ "session_id": 9, "machine": "…", "pool": "…", "repo": "api", "beats": [{ "worktree":
"worktree2", "holder_session": 9, "agent": "a1b2", "seen_at": "2026-03-02T09:14:00Z", "branch": "bob/42-refunds" }, …] }`
(`repo`, `agent` and `branch` optional), carries the holders' signs of life, sent by any session of the caller on behalf
of any of the caller's sessions and their agents. A beat that names a worktree and its holder moves the hold's
`last_seen` to `seen_at` — never back, and a time after now counts as now. Answers
`{ "kept": [kept, …], "unknown": [beaten, …] }`. A beaten entry is `{ worktree, holder_session, agent | null }`; a kept
entry adds `item`, the work item the hold is for (named by its take or learned from an edit), or `null` when it has
none. Each pair is answered once, in the order first named: `kept` the holds the beats named, `unknown` the pairs that
hold nothing — the worktree is free or another holder has it, as when a hold ended while its beats could not reach the
server. Silent holds end before the beats are applied, whenever they were sent. The command line keeps a kept entry's
`item` with its record of the hold, so when the server ended the hold while the beats could not reach it, it takes the
hold again for that item: as `item` when the take named it, as `learned_item` when an edit taught it.

`repo` is the id of the repository the pool's worktrees are of, and a beat's `branch` the branch its worktree is on (the
command line sends none on a detached head, and neither for a pool it took from before it kept the pool's repository). A
kept beat with a branch, for a hold that names an item (`item` of the take, or the item it learned from an edit),
records that branch on the caller's live claim on the item, learned from that worktree of that pool (`worktree`, see
[Branches and overlaps](#branches-and-overlaps)): the same worktree moves the branch it gave, and another worktree held
for the same item waits until the first is no longer held. Nothing is recorded for a hold that names no item, an item
the caller holds no live claim on, a beat without a branch, or a `repo` that is missing or not one the project lists.
Refusals: `not_found` for a session, sending or named by a beat, that is not the caller's; `invalid_request` for a
missing or invalid field, named by its place (`beats[0].seen_at`, `beats[0].branch`, `repo`).

`POST /v1/sessions/{id}/end` ends every hold of a session and its agents; see [Sessions](#sessions).

`POST /v1/admin/worktrees/force-release`, body `{ "session_id": 9, "member": "bob", "host": "desktop", "worktree":
"worktree1", "reason": "…" }`, ends a member's hold, named as a board hold names it, in each of the member's pools on that
host that holds the worktree, and has yw tell the member, quoting `reason` (`worktree_released`, cause `released`, `by`
the admin). Answers `{ "released": [board hold, …], "thread_id": 31 | null }` (`null` when the admin's own hold ended).
Refusals: `worktree_not_held` (`409`) when the member holds that worktree on that host in no pool; `not_found` for a member
the project does not have.

The worktree events, `worktree_taken` and `worktree_released`, carry what a board hold shows and never the machine, the
pool, the session or the agent. Every member of the project sees them, so the rail's *Worktrees held* follows a hold as
it is taken and released.

### Proposals of candidates

A candidate is a set of changes that one machine joined and checked (see [releases](releases.md)). Its proposal puts it
before the people who may approve it, and carries what they decide on. What is proposed never changes: another revision
of a change makes another candidate, and that needs a proposal and an approval of its own. The project's settings say
who approves and who publishes for each recipient (see *Recipients* under [Settings](#settings)), and they are read
again for every decision and every step.

`POST /v1/proposals`, body `{ "proposed": … }`, answers `201`:

```json
{
  "proposal": { "id": 51, "candidate": "0a1b2c3d…", "name": "release", "recipient": "production",
                "commit": "…", "changes": 1, "by": "bob", "at": "2026-03-02T09:00:00Z", "state": "waiting",
                "approved": null, "led": null, "closed": null, "end": null },
  "proposed": {
    "candidate": "0a1b2c3d…", "name": "release", "recipient": "production",
    "base": { "name": "main", "commit": "…" }, "commit": "…",
    "changes": [{ "name": "acme/widgets#42", "revision": "…", "title": "Refund rounding",
                  "item": "gh:acme/widgets#7", "adds": 3 }],
    "check": { "by": ["tests"], "at": "2026-03-02T08:50:00Z", "host": "bob-mac" },
    "way": { "program": "deploy", "version": "1.0.0", "settings": { "service": "\"shop\"" },
             "variables": ["SHOP_TOKEN"], "digest": "…" },
    "way_back": "Deploy the version before it.",
    "by_hand": [{ "what": "Restore the snapshot.", "more": 0,
                  "files": [{ "path": "migrations/7.sql", "change": "acme/widgets#42" }] }],
    "leaves_out": { "since": "5c0f1d2e…", "base": null,
                    "changes": [{ "name": "acme/widgets#40", "revision": "…", "title": "Sum the taxes once",
                                  "how": "missing" }] }
  },
  "key": "0a1b2c3d4e5f-51", "thread_id": 77, "refused": null, "outside": null, "approval_stands": false,
  "approvers": ["alice"], "last_live": null, "failed_since": null, "overtaken": null, "changed": true
}
```

- **`proposed`** is what the machine tells: the id of the candidate (64 hexadecimal digits), the base and every change
  at a full commit, in the order in which they were joined, and the commit that holds them all. `check` names the
  commands that judged it. `way` is the program that publishes it, with what it is set to (each value is a text that
  holds JSON, up to 2000 characters) and the names of its variables; its `digest` covers the program and all of that.
  Every member who reads the proposal sees the settings. `way_back` and `by_hand` say how the version before it is
  brought back, and what a person has to do for files that it does not bring back; `more` counts the files that are not
  named. A proposal holds at most 500 changes, 100 checks, 100 settings and variables together, 20 things to do by hand
  and 100 files for them. No name in it holds a character that a reader would not see, the machine's and the item's
  included. A recipient that is only another spelling of one that is in use is refused with
  `recipient_written_otherwise`, whatever the settings of the project name.
- **`leaves_out`** is what the candidate lacks of the version that was published to the recipient before it: `since` is
  the candidate that version was, `base` what that was joined to (`name`, `commit`, `how`; `null` when the candidate
  holds it) and `changes` those of its changes, at most 500, that the candidate does not hold. `how` is `missing`,
  `other_revision` (the candidate has a change of that name, at a commit that does not hold this one) or `unclear`. The
  machine that proposes finds it out from the commits; `null` says that nothing was compared. The server keeps it as it
  was told. Compare `since` with the candidate of `last_live`: another version may have gone out since. It is no part
  of what tells one proposal from another, so a second one for the same candidate answers with the first as it stands.
- **`state`** is `waiting`, `approved`, `publishing` (something may have been done outside) or `closed`. `approved` and
  `closed` name who did it and when. `end` is how it closed: `{ "kind": "declined", "why": "…" }`, `withdrawn` (`why`,
  or `null`), `published` (`version`, and `names_commit`, whether the program told that this version is made of the
  approved commit) or `failed`, with a `fault` of the kind `told` (`why`, in the program's words), `other_commit`
  (`version`, `commit`: something else works there) or `not_known` (`why`: a person closed it).
- **`led`** is the process that leads the publication: `by`, `host`, `since`. It is `null` once that process was silent
  for 2 minutes.
- **`key`** is what the program that publishes gets with every call for this proposal.
- **`approval_stands`** says whether the approval still counts: whoever gave it is a member and may still give it.
  `approvers` are the members who may approve now; `null` when the settings name recipients and not this one.
- **`refused`** is why the program refused last. **`outside`** is known while the state is `publishing`:
  `asked_until`, until when the program that was called may still work (`null` when nobody here called it), `begun`,
  what the program says of something half done, and `taken`, what the accepted request is called there.
- **`last_live`** is the proposal whose version was the last to work at the recipient, and **`failed_since`** a
  publication there that failed after it, so that something else may work there. For a closed proposal they are the ones
  from before it closed.
- **`overtaken`** is known when the publication of another candidate ended at the recipient, in either way, after this
  one was proposed, and its own did not begin: `at`, and the `version` that works there since (`null` when that is not
  known). Nobody can approve or publish this proposal any more. Withdraw it and propose the candidate anew.
- **`changed`** is `false` when that was so before: the candidate is proposed already in the same way, which answers
  `200` with that proposal, it is approved and that approval still counts, whoever gave it, or the caller declined or
  withdrew it before.

yw starts a conversation (`thread_id`) with those who may approve it, whoever proposed it left out, and tells there what
becomes of the proposal. `thread_id` is `null` when nobody else could be told, and the conversation it names may have
been deleted since. A message allows nobody anything.

`GET /v1/proposals` answers `{ "proposals": [proposal, …] }`, the open ones, newest first and at most 200; with
`?all=true` the closed ones too. Each of them also has `overtaken_at`: the `at` of its `overtaken`, or `null`.
`GET /v1/candidates/{start}/proposal` answers all of the above but `changed`, for the candidate whose id begins with
`start` (1 to 64 hexadecimal digits): its open proposal, or else the newest one. A beginning that several candidates
share is refused with `ambiguous_candidate`.
`GET /v1/proposals/live?recipient=production` answers `{ "proposed": … }`, what was `proposed` of the version that was
the last to work at that recipient, or `null`. Compare a candidate with it before you propose that.

**Decisions.** `POST /v1/proposals/{id}/approve` takes no body, `…/decline` takes `{ "why": "…" }`, and `…/withdraw`
takes `{ "why": "…", "outside": … }`, both optional. They name a proposal by its number, so a decision never reaches
another proposal than the one that was shown. A member who may approve declines one that waits; an approved one is
withdrawn, by whoever proposed it or may approve it. When an approval counts no more, somebody else approves; an
overtaken proposal is refused with `recipient_moved`.

A publication that began is withdrawn only by a member who may approve it, with a `why`, and only when no process leads
it and no program can still work. It closes as `failed` with the fault `not_known`, and the recipient is free for
another candidate. Send the `outside` of the proposal as you read it, so that you give up only what you have seen:
without it the request is refused with `publication_began`, and when something else is known by now, with
`publication_went_on`. Read the proposal again then.

**The publication.** One process at a time leads it. It makes up a name for itself, `hand` (1 to 64 lowercase letters,
digits or dashes), and sends it with every step. `begin` and `ask` also take the `digest` of its way to publish, as
`way`, and `begin` its `host`:

- **`begin`** answers `{ "standing": "unasked" }` when nothing was asked for that may have done something,
  `{ "standing": "asked", "seconds_left": 120 }` when a program that was called may still work for so long (`0`: none
  does), or `{ "standing": "taken" }` when the request was accepted. It is refused while another process leads this
  publication, while another candidate is being published to the recipient, and once the publication of another
  candidate ended there, in either way, after this one was proposed.
- **`beat`** answers the same. A process that sent nothing for 2 minutes can be replaced by another one.
- **`ask`** is sent before each call of the program that publishes: `{ "asking": "allowed" }` allows one call of at most
  5 minutes, and `{ "asking": "not_yet", "seconds_left": 120 }` none, because a program that was called before may
  still work. When the answer is lost, the call was allowed and was not made: look first whether something was done.
- **`record`** takes `{ "hand": "…", "fact": { "kind": "…" } }` and answers `{ "proposal": proposal }`. The kinds are
  `absent` (nothing was done), `refused` (`why`), `begun` (`why`), `taken` (`reference`), `live` (`version`,
  `names_commit`), `other_commit` (`version`, `commit`) and `failed` (`why`). `live`, `other_commit` and `failed` close
  the proposal. The same end told again changes nothing, also by a process that was replaced.
- **`let-go`** leaves the publication to another process at once, and answers `{}`.

Closed proposals are deleted after 180 days, except the last one that was published to each recipient and the last one
that failed there.

### Events

Every change appends an event to the project's log. `GET /v1/events?after=<id>&limit=<n>` answers a page, oldest first:

```json
{
  "events": [
    { "id": 3, "at": "2026-03-02T09:00:00Z", "kind": "claimed",
      "payload": { "item": 12, "member": 7, "session": 9, "host": "laptop", "areas": ["default:billing"] },
      "members": { "7": "alice" } }
  ],
  "next": 3
}
```

`after` is the id of the last event the client has, or `0` (the default) for the start of the log; `limit` is 1 to 500
(500 by default). The events that make up an item's history and `label_changed` are kept for good, and any other event is kept 90 days (see
[operations](operations.md#how-long-records-are-kept) for which are which). A cursor behind events the retention removed is refused with
`410 cursor_expired`, `details.pruned_through` naming the newest removed; the reader reads the state again and follows
the log from `after=0`. `next` is the cursor for the next page, `null` while the log is empty. `members` maps the ids in the
payload to handles. An event carries ids and handles, never a subject or the text of a message.

| `kind` | `payload` |
|---|---|
| `item_created` | `item`, `external_ref`, `title`, `by`, `parent` (the item it was created as a part of; absent when there was none) |
| `claimed`, `renewed` | `item`, `member`, `session`, `host`, `areas` |
| `taken_over` | `item`, `member`, `previous`, `session`, `host`, `areas` |
| `released`, `completed` | `item`, `member` |
| `item_reopened` | `item`, `by` (the member whose claim brought the done item back) |
| `force_released` | `item`, `member`, `by` (the admin; `null` for the operator) |
| `released_stale` | `item`, `member`, `last_seen` (RFC 3339: the claim's last sign of its own work; the server's sweep released it after the project's `release_after`) |
| `areas_returned` | `item`, `member`, `areas` (what the live claim holds no more; the server's sweep gave them back after the project's `idle_area_after` with no sign of the claim's work in them) |
| `areas_handed_on` | `item`, `member`, `areas` (what the claim held or waited for and gave up), `state` (the tracker state, one of the project's `free_areas_at`, an import moved the claim's item into; the claim keeps the item) |
| `reserved` | `item`, `member`, `areas`, `paths` |
| `granted` | `grant`, `item`, `area`, `from` (the holder whose grant it is), `to`, `decided` (`holder`, or why yw gave it on the holder's behalf: `untouched`, `in_review`, `idle`, `waited`; absent from an event stored before, which was the holder's), `asked_at` (RFC 3339: when the request the grant answers was asked; for a grant that settles several requests, whoever decided it, the oldest. Absent for a grant no request asked for, and from an event stored before) |
| `grant_revoked` | `grant`, `item`, `area`, `from`, `to`, `cause` (`revoked`, `grantor_left`, `grantee_left`), `by` (the member who revoked it, the grantor or an admin; `null` unless the cause is `revoked`, and for a revoke stored before 0.1.11) |
| `thread_started` | `thread`, `author` (`null` for yw), `item` |
| `message_posted` | `thread`, `message`, `author` (`null` for yw) |
| `settings_changed` | `by` |
| `item_updated` | `item`, `by`, `from_tracker` (`true` when yw read the change in the tracker with the token of `by`, who did not make it; absent otherwise, and from an event stored before 0.8.0) |
| `item_changed` | `item`, `by`, `reason`, `changes` (each changed field as `{ "field", "before", "after" }`, in the order title, priority, severity, module, environment, work type, summary, parent, labels, areas hint; a parent is written `#40`, labels by their names with commas between them, a summary by its first 600 characters and `…`, or all of a shorter one) |
| `item_moved` | `item`, `by`, `reason`, `before`, `after` (the item's place in the queue, as the rank strings of `GET /v1/items`) |
| `hold_set` | `item`, `hold`, `kind` (`{ "kind": "needs_person" }`, `{ "kind": "until_item", … }` or `{ "kind": "until_commit", … }`), `text`, `by`. A `hold_set` for a hold id already set means that hold now waits for the new `kind`: when an item is linked as `same` and dropped into an older one, each hold that waited for it moves to the older item this way, unless it would wait for the older item itself, repeat another hold, or wait for a point the older item already reached, when it is lifted with cause `item_dropped` instead |
| `hold_lifted` | `item`, `hold`, `by` (`null` when a fact met the hold), `reason`, tagged by `cause`: `{ "cause": "member", "reason": "…" }`, or, when the thing the hold waited for happened, `{ "cause": "item_completed", "item" }`, `{ "cause": "pr_merged", "item", "pr" }`, `{ "cause": "item_dropped", "item" }` or `{ "cause": "deployed", "repo", "environment", "commit" }` |
| `note_added` | `item`, `note`, `by`, `publish` (`true` when the note is also posted on the item's issue), `from_tracker` (`true` when yw read the note in the tracker with the token of `by`, who did not write it here; absent otherwise, and from an event stored before 0.8.0) |
| `note_changed`, `note_removed` | `item`, `note`, `by` |
| `note_reacted` | `item`, `note`, `by`, `reaction`, `given` (`false` when it was taken back) |
| `file_attached` | `item`, `file`, `by`, `name`. A file that came with a note has none: its `note_added` tells of it |
| `file_removed` | `item`, `file`, `by`, `name` (what the removed file was called) |
| `linked` | `from`, `to`, `kind`, `by` |
| `unlinked` | `from`, `to` (as the link was recorded), `kind`, `by`, `reason` |
| `item_dropped` | `item`, `by`, `into` (the older item a `same` link dropped it into; else `null`), `reason` (a member's own drop; else `null`) |
| `stage_changed` | `item`, `by`, `reason`, `from`, `to`, `from_tracker` (`true` when yw took the stage from the tracker's board with the token of `by`, who did not move it here; absent otherwise, and from an event stored before 0.8.0) |
| `evidence_given` | `item`, `by`, `digest` |
| `qa_told` | `item`, `by`, `result`, `commit` (`null` when none was named), `summary`, `needs_person` (`null` when nobody has to decide anything), `hold` (the hold put on the item for it; else `null`), `lifted` (the hold of the outcome before, lifted with it; else `null`). No `hold_set` or `hold_lifted` is appended for either hold |
| `item_published` | `item`, `reference` (the issue the item got) |
| `label_changed` | `by`, `label` (the name it has since; of a deleted one the name it had), `change`, tagged by `did`: `{ "did": "created", "colour" }`, `{ "did": "renamed", "before" }`, `{ "did": "recoloured", "before", "after" }` or `{ "did": "deleted", "items" }` (how many items had it). A label renamed and recoloured at once has one event for each |
| `dependency_added`, `dependency_removed` | `item`, `blocked_by`, `by` |
| `acked` | `thread`, `message`, `by` |
| `wide_claimed` | `item`, `member`, `areas` (every area the wide scope names now) |
| `wide_granted_by_ack` | `grant`, `item`, `area`, `by` (the holder who acknowledged, or on whose behalf yw did), `to` (the wide claim's member), `decided` (`holder`, or why yw acknowledged on the holder's behalf: `untouched`, `in_review`, `idle`, `waited`; absent from an event stored before, which was the holder's) |
| `escalated` | `subject` (`{"item": id}`, `{"slot": name}` or `{"thread": id}`), `by` (the member who escalated; for one yw raised on its own, the member it is recorded for), `by_dibs` (`true` when yw raised it on its own, nobody having asked; absent from an event stored before, which was asked for) |
| `member_joined` | `member`, `role`, `invited_by` (the admin whose invitation they joined with; `null` when they were added without one). None is appended for the first admin of a new project |
| `member_role_changed` | `member`, `from`, `to`, `by` (the admin) |
| `member_removed` | `member`, `by` (the admin; `null` for the operator) |
| `invitation_made` | `role`, `by` (the admin). It tells neither the link nor the address |
| `invitation_withdrawn` | `by` (the admin). None is appended for one that goes with its author's token, role or membership |
| `project_changed` | `name` (`null` for none), `colour`, `by` (the admin; `null` for the operator) |
| `project_ending` | `at` (RFC 3339: when the project is erased), `by` (the admin; `null` for the operator) |
| `project_kept` | `by` (the admin; `null` for the operator) |
| `pruned` | `counts`: `{ threads, messages, events, tracker_writes, forge_statuses, proposals }` (`tracker_writes` and `forge_statuses` 0 in an event logged before 0.3.0, `proposals` in one logged before 0.10.0) |
| `thread_deleted` | `thread`, `by` (the admin; `null` for the operator) |
| `review_started` | `item`, `member`, `prs` (every pull request the claim records now) |
| `pr_merged` | `item`, `member`, `pr`, `delivered` (whether the merge delivered the work; absent from an event stored before 0.8.0) |
| `pr_closed`, `pr_dropped` | `item`, `member`, `pr` (`pr_dropped`: its holder removed it) |
| `review_ended` | `item`, `member` (the claim is worked on again), `by` (the member who ended it by taking the last pull request back; absent when that one was closed, or merged with more to follow, and from an event stored before 0.8.0) |
| `completed_by_merge` | `item`, `member` (the merge of its last pull request completed the claim) |
| `completed_by_close` | `item`, `member` (the tracker closed the claim's item; the server completed the claim) |
| `branch_recorded` | `item`, `member`, `repo`, `branch` (the branch the claim's work is on there now), `source` (`pull_request`, `worktree`, `named` or `checkout`; `checkout` for an event stored before sources were kept) |
| `footprint_changed` | `item`, `member`, `repo`, `branch`, `paths` (how many), `truncated` |
| `overlap_found` | `kind` (`same_file`, `contract`, `main_moved`), `items`, `pr` (`main_moved`; else `null`), `paths` (the first 100) |
| `overlap_ordered` | `kind` (`same_file`, `contract`), `items`, `first` (the item that lands first; `null` for a tie), `rule` (`in_review`, `priority`, `older`, `tied`), `changed` (`true` when it replaced an earlier order). Appended when a collision is found with its order, and when the sweep stores an order in which a different claim lands first, or the order became or stopped being a tie; a change of the reason alone appends none |
| `yield_requested` | `area`, `from` (the debt claim's item), `to` (the item of the feature claim that waits for it) |
| `area_handed_over` | `area`, `from` (the debt claim's item), `to` (the item of the feature claim that holds it now) |
| `claim_narrowed` | `item`, `member`, `areas` (what the claim no longer holds or waits for) |
| `claim_passed` | `item`, `member` (who holds the claim all along), `run`, `to` (whose the claim is since: `run` or `member`). An item's history shows it to a client from 0.8.0 on |
| `wait_withdrawn` | `area`, `from` (the debt claim's item), `to` (the waiting claim's item), `reason` (`stale`, `narrowed`, `ended`, `holder_changed`, `handed_on`, `returned`) |
| `yield_unescalated` | `area`, `from`, `to`, `reason` (`no_arbiters`) |
| `hook_reported` | `member`, `host`, `day`, `counts`, `durations` (the day's report as its machine sent it) |
| `feedback_given` | `member`, `about` (`{"kind": "false_refusal", "refusal", "tally"}` or `{"kind": "conflict", "repo", "area"}`), `reason` |
| `pr_state_reported` | `pr`, `mergeable` |
| `pr_head_changed` | `pr`, `head`: the commit an open or merged pull request of an item is at, when the tracker answers another one than yw knew, or when the pull request was closed before. It is told after the item is completed too |
| `worktree_taken` | `member` (whose pool), `host`, `worktree`, `holder` (`session`, `agent`), `purpose` |
| `worktree_released` | as `worktree_taken`, and `cause` (`released`, `silent`, `session_ended`, `member_removed`), `by` (the admin who ended another member's hold or removed the member; else `null`) |
| `run_moved` | `run`, `member` (who runs it), `items` (the one it was started for first), `state`, `held_up` |
| `candidate_moved` | `proposal`, `candidate`, `recipient`, `by` (whose doing it is), `to`, where the [proposal](#proposals-of-candidates) stands now: `waiting`, `approved`, `publishing` (something may have been done outside), `taken` (the request was accepted there), `published`, `failed`, `declined` or `withdrawn` |

The `slot_*` events and their payloads are described under [Slots](#slots).

`item_updated` is appended when one of an item's reported facts actually changed; read the item for what it says now.
`wide_claimed` is appended when a claim becomes wide or its scope grows; a renewal that names nothing new appends none.
A grant an acknowledgement made ends like any grant, with `grant_revoked` naming its id.
`acked` is about a conversation, like `thread_started` and `message_posted`: a caller who may not read the conversation
does not see it, and so is `escalated` of a conversation. A deleted conversation's events are shown to nobody; its
`thread_deleted` names its id alone. `run_moved` is appended when a run is reported elsewhere than before, on another
step of its pipeline included, when the story of its change that every member may read is another one, when the
pictures of a story have come, when it changed another number of files or lines, when it waits for its member for
another reason, when it tells its member something else of its sessions than how large they are and how often they
were shortened, and when its open pull request differs from what the run knows of it in another way (`drift`); read the
board for the step and the numbers, and the item for the story. `run_moved`, `note_reacted` and `label_changed` are in
no item's history, and `run_moved` holds neither why a run stopped, nor its story, nor the step of its pipeline.
`candidate_moved` is appended when a candidate is proposed, when its proposal comes to another of these places, and when
another approval takes the place of one that does not count any more. `approved` after `publishing` means that nothing
was done outside. It holds nobody's words and neither the changes nor the commits of the candidate: an integration,
which may not read proposals, sees it too.
Removing a member appends a `force_released` for each claim of theirs and a `slot_force_released` (cause
`member_removed`) for each hold, place and offer, a `worktree_released` (cause `member_removed`) for each worktree hold,
then `member_removed`. `hook_reported` and `feedback_given` are seen only by the member they name and by admins, on the
log and on the stream alike; every other reader's cursor moves past them.

### The event stream

`GET /v1/events/stream` sends the same log as server-sent events (`Content-Type: text/event-stream`,
`Cache-Control: no-cache, no-transform`, `X-Accel-Buffering: no`):

```text
id: 5
data: {"id":5,"at":"…","kind":"message_posted","payload":{…},"members":{…},"message":{…}}

: keep-alive
```

- **Where it starts.** After the event named by the `Last-Event-ID` header (which `EventSource` sends when it
  reconnects), else after `?after=`, else from the newest event on, with nothing replayed. `0` means the start of the
  log. A cursor behind events the retention removed is answered `410 cursor_expired`, as for `GET /v1/events`.
- **Frames.** Each event's `id` is its id in the log and its `data` is the event as `GET /v1/events` writes it, on one
  line. A `message_posted` event the caller may read also carries `message`. Events about a conversation the caller
  may not read are left out.
- **Keep-alive.** While nothing happens the server sends a comment line (`: keep-alive`) every 25 seconds.
- **Pace.** The server reads the log a page at a time and only when the connection took every frame of the last page,
  so a slow reader holds at most one page.
- **Limits.** A member may hold 8 streams open and the server 128; one more is `503 too_many_streams`.
- **End.** The stream ends when the server shuts down, when the token stops working, or when the store fails. A client
  reconnects with `Last-Event-ID` and misses nothing.

### Code graphs

A project shares the [code graphs](code-graph.md) of its repositories through the server. A publisher sends the
snapshot of a commit, and the server checks it whole before anyone reads it. What was published before is read until
then.

A **target** is what a snapshot is published as: `{ "branch": "main" }`, or `{ "base_of": "feat/refunds" }` for the
commit at which a branch left the default one. Each publication of a target is a **generation**, with a number of its
own. The target's **pointer** says which generation it stands at:

```json
{ "generation": 4, "moved": 5, "revision": "4b825dc642cb6eb9a060e54bf8d69288fbee4904" }
```

`moved` counts how often the pointer moved, going back included. `{repo}` in a path is the repository's id in the
settings.

**Rights.** Who reads the graph of a repository stands in the settings (`readers`, see [Settings](#settings)). An admin
and the importer publish every target. A member publishes the branches that their live claims record, with the bases of
these branches, but never the default branch, also when a claim records it. A repository that is closed to the caller is
answered exactly as one that does not exist: `not_found` (`404`). Who reads it and may not publish the target is
answered `forbidden` (`403`).

**When the graphs cannot be used.** Every route of this section answers `503 code_graph_unavailable` on a server that
keeps no graphs, and on one whose file of graphs cannot be used. The message says which. Everything else of the server
works meanwhile. Whoever runs the server finds what to do in [operations](operations.md#code-graphs).

**When the server has no room.** Four questions are answered at once and one part of a publication is written at a
time. A member has at most 4 packs on their way in each direction, and all members together 8. A request that found no
room within 3 seconds is answered `429 code_graph_busy` with `Retry-After` and `details.retry_after`. Send it again
after that many seconds.

#### What is published

`GET /v1/code` answers the repositories that the caller reads or publishes something of:

```json
{
  "repositories": [
    {
      "repository": "api",
      "readable": true,
      "texts": false,
      "branch": { "name": "main", "ground": "settings" },
      "targets": [
        {
          "target": { "branch": "main" },
          "pointer": { "generation": 1, "moved": 1, "revision": "4b825dc642cb6eb9a060e54bf8d69288fbee4904" },
          "generations": [
            { "number": 1, "snapshot": "<64 hexadecimal digits>",
              "revision": "4b825dc642cb6eb9a060e54bf8d69288fbee4904", "base": null,
              "built_at": "2026-03-02T09:00:00Z", "files": 3, "bytes": 1024,
              "coverage": { "languages": { "rust": { "syntax": 0, "declared": 3, "semantic": 0 } }, "unread": 0 },
              "texts": false }
          ],
          "moves": [
            { "moved": 1, "generation": 1, "by": "alice", "at": 1772442000, "out_of_order": false, "back": false }
          ]
        }
      ]
    }
  ]
}
```

- `texts` of a repository says whether the settings let the server keep texts of its source.
- `branch` is the default branch, and `ground` says what names it: the `settings`, the `forge`, or `assumed` when
  neither does.
- `generations` lists those that are kept, the newest first, and `moves` the moves of the pointer to them, the last
  first. `at` is when the pointer moved, in seconds since the beginning of 1970, so the age of what is read is the time
  since the first of them. `replaced` is the revision the target stood at before. `by` is left out when the member is
  no longer known.
- `coverage` counts the files of each language by how much is known of them: only names and places (`syntax`), imports
  and stated types too (`declared`), or what a build bound (`semantic`). `unread` files were not read.
- `publications` lists those that have not ended, each as the next section answers it. It is left out when there is none.
- Of a repository that the caller publishes to and does not read, `readable` is `false`, and only the default branch,
  `texts` and the pointers of the targets they may publish are told.

#### Publish a snapshot

`yw` makes the snapshots and the packs. A publication is five steps, and each of them can be sent again:

1. **Announce it.** `POST /v1/code/{repo}/publications` takes the `target`, the `manifest` (what the snapshot consists
   of) and, when the target stands somewhere already, its pointer as `replaces`. Optional are `base` (the commit at which
   the revision left the default branch), `out_of_order` (`true` when the revision is to replace one it does not come
   after) and `requirements` (`{ "languages": { "rust": "declared" } }`: the level every file of a language has to
   reach). The answer is the publication:

   ```json
   { "id": "<64 hexadecimal digits>", "by": "alice", "target": { "branch": "main" },
     "revision": "4b825dc642cb6eb9a060e54bf8d69288fbee4904", "state": { "state": "receiving" },
     "faults": { "first": [], "count": 0 }, "begun": 1772442000, "touched": 1772442000 }
   ```

   The same announcement by the same member finds the same publication again, with everything that arrived. A
   publication that broke off goes on so, after a restart of the server too.
2. **Send the packs that the manifest promises.** `PUT /v1/code/{repo}/publications/{id}/packs/{digest}` takes one pack
   as `application/gzip`: one gzip member with nothing behind it. `{digest}` is the SHA-256 of the unpacked text. The
   answer `{ "was_there": true }` says that the server had everything in it. A pack is at most 2 MiB as it is sent and
   4 MiB unpacked, and has 30 seconds to arrive.
3. **Ask which facts are missing.** `GET /v1/code/{repo}/publications/{id}/missing?kind=facts` answers
   `{ "rows": [digest, …], "more": false }`, at most 1000 digests at once. While `more` is `true`, ask again with
   `after=<the last digest>`. Facts that any earlier publication of the repository brought are not asked for. When the
   manifest says that the snapshot has texts, ask for `kind=texts` too.
4. **Send these** in the same way as the packs of step 2.
5. **Publish.** `POST /v1/code/{repo}/publications/{id}/publish`, with no body, checks the snapshot and moves the
   target's pointer to it:

   | Answer | Meaning |
   |---|---|
   | `202 { "state": "checking" }` | The check goes on. Send the same request again after a second. |
   | `200 { "state": "published", "generation": 4, "pointer": pointer, "was_there": false }` | It is published. `was_there` is `true` when the target had this snapshot already; no generation was added then. |
   | `200 { "state": "refused", "reason": "incomplete", "faults": { "first": [fault, …], "count": 3 } }` | It was turned down for good. `faults` tells the first 20 of `count` faults. |

   The reasons are `incomplete` (something the snapshot names was not sent), `damaged` (what was sent is not what was
   announced), `coverage` (less is covered than `requirements` ask for) and `moved` (another publication of the target
   was faster).

`DELETE /v1/code/{repo}/publications/{id}` gives a publication up and answers `{}`. The server gives up one that nobody
touched for 24 hours.

Refusals:

- `invalid_publication` (`422`): the announcement cannot be published. The message says why.
- `too_many_publications` (`429`): the member has 2 publications of the repository open. Finish one or give it up.
- `pack_too_large` (`413`; details: `limit`, in bytes).
- `invalid_pack` (`422`): the body is not one gzip member, not the pack that its digest names, or one that the
  publication has no use for.
- `pack_taken` (`409`): another pack arrived for the same place before.
- `publication_too_large` (`413`): all packs together are more than one publication may hold, 2 GiB.
- `publication_state` (`409`): the publication is being checked, or has ended.
- `target_moved` (`409`; details: `now`, the pointer, when the target stands anywhere): the target was published again
  meanwhile. Compare the two revisions, then announce with this pointer as `replaces`.
- `texts_off` (`409`): the settings keep no texts of the repository.
- `not_found` (`404`): the caller has no such publication. One of another member is answered so too.

#### Go back to an earlier generation

`POST /v1/code/{repo}/targets/back` makes a target stand at a generation that is still kept, and answers its new pointer.
`expected` is the pointer as the caller saw it:

```json
{ "target": { "branch": "main" },
  "expected": { "generation": 4, "moved": 5, "revision": "4b825dc642cb6eb9a060e54bf8d69288fbee4904" },
  "to": 3 }
```

The rights are those of publishing. Refusals: `target_moved` (`409`; details: `now`) when the target stands elsewhere,
`not_found` for a generation that is not kept.

#### Fetch a snapshot

These two routes give a snapshot out, so that a machine need not read the whole repository itself. `{digest}` is the
`snapshot` of a generation of a branch in `GET /v1/code`.

`GET /v1/code/{repo}/snapshots/{digest}` answers its manifest. `GET /v1/code/{repo}/snapshots/{digest}/packs/{kind}`
answers the first pack of a kind as `application/gzip`, and `204` when there is none. The kinds are `files`, `facts`,
`packages`, `interfaces`, `witnesses`, `bindings`, `observations`, `gaps` and `texts`.

`?after=` asks for the pack behind the last one. It takes the place where that one ended, which `yw` works out from its
last row: base64url without padding of a JSON object such as `{"place":1,"passed":{"files":"src/total.rs"}}`.

Refusals: `view_expired` (`410`) for a snapshot that no branch has any more; read the catalogue again. `texts_off`
(`409`) for `texts` while the settings keep none, whatever was published before. `invalid_pack` (`422`) for an `after`
that is no such place.

#### Ask about published code

Three routes answer from what is published, without a checkout. They ask the questions of `yw explore` and `yw impact`,
and the [guide](code-graph.md) says how to read the answers.

| Route | Query | Answer |
|---|---|---|
| `GET /v1/code/{repo}/explore` | `query`, and optionally `branch` or `revision`, `depth`, `limit`, `bytes`, `across`, `continue` | The definitions that the question names, who uses them, what they use, and the tests |
| `GET /v1/code/{repo}/impact` | `branch`, and optionally `revision`, `base`, `depth`, `limit`, `bytes`, `across`, `continue` | What the branch changes, who depends on that, and which live claims work on the same places |
| `GET /v1/code/{repo}/type` | `at`, and optionally `branch` or `revision` | The types that a value may have at a place |

| Field | Meaning |
|---|---|
| `query` | The question, at most 2000 characters, such as `Transport::send`. |
| `branch` | A published branch, at what it names now. |
| `revision` | The full name of a commit that is published on a branch. `explore` and `type` take a branch or a revision and not both. Without either they read the default branch, and `branch` of the answer names it with its `ground`. `impact` takes it beside `branch`, as one of the revisions published on that branch, and compares it with the base it was published with. |
| `base` | The full name of the commit to compare the branch with. Without it, the one at which the branch left the default branch. |
| `depth` | How many steps are followed, from 0 to 8; 2 when it is left out. |
| `limit` | The most definitions of one part of an answer, from 1 to 200; 40 when it is left out. |
| `bytes` | How long one part of an answer may be, in bytes, from 1 to 131072; 131072 when it is left out. A part always holds at least one thing, however long that is. The texts, `branch` and `related` come on top. |
| `across` | Without it the answer stays in the repository. `all` goes on into every other repository that you read, at its default branch. `web@<commit>,docs@<commit>` does so too, and reads these repositories at these commits. |
| `continue` | What `more` of the part before says. Send every other field as it was. |
| `at` | The place, as `path:line:column`, both counted from 1. A column counts UTF-8 bytes. |

`explore` and `type` answer like this, here without most of the result:

```json
{
  "branch": { "name": "main", "ground": "settings" },
  "answer": {
    "requested": "main",
    "actual": { "repository": "api", "revision": "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
                "layer": { "kind": "published", "generation": 4 }, "snapshot": "<64 hexadecimal digits>" },
    "found": "yes",
    "stopped": "nodes",
    "more": "<text>",
    "restricted": true,
    "result": { "roots": [], "nodes": [], "links": [] }
  }
}
```

- `actual` is the state that answered, and `also` names those of the other repositories.
- `found` is `yes`, `no`, `ambiguous` (several definitions fit: name one of them) or `incomplete`. Only `no` says that
  there is none.
- Each of the `roots` of `explore` says in `found_by` how the question led to it: by its `address`, its `name`, `words`
  of its name, or its `meaning`. The last two count only for a question in which nothing is a name. A likeness is no
  relation: no link is made from it, and among several such definitions none is chosen, so `found` is `ambiguous`.
- `meaning` of the `result` stands there for a question in which nothing is a name. `used` says that definitions of the
  repository were looked for by meaning too, `off` that the server has no model, and `not_ready` that this answer had to
  do without. Only the newest commit of the default branch is ever ready, some time after it was published: asked at
  another branch or at an older commit, the answer stays `not_ready` however long you wait. It is `not_ready` too when
  the model failed or took more than a second. The definitions of other repositories are never looked for by meaning.
  The next parts of an answer use what the first one used.
- `meaning_left_out` counts the definitions that are not compared by meaning because the repository has more than
  50 000 of them. It is told only to those who may read all of the repository, and left out when it is 0.
- `gaps` lists what is not known. A repository of `across` without a snapshot stands there with the reason
  `no_snapshot`. One that is closed to you is told in the same way when you name it, as is one that does not exist.
- `restricted` says that some repository of the project is closed to you. It says nothing of whether anything in it
  belongs to the answer, and nothing else tells of it: no name, no path and no count.
- A link has a `confidence`. A use of a library in another repository is `proven` when that repository locks the
  version that answers. With another version, or an unknown one, it is `possible`, and a gap names both versions.
- `fragments` holds the first lines of the definitions while the settings keep `texts` of their repository and the
  snapshot was published with them. Otherwise `origin` is `none`, and the `address` gives the file, the range and the
  digest of the file, by which your own copy is known to be the right one.

`impact` answers the same parts under `impact`:

```json
{
  "branch": "feat/refunds",
  "actual": { "repository": "api", "revision": "…" },
  "before": { "state": "compared", "version": { "repository": "api", "revision": "…" } },
  "impact": { "result": { "changes": [], "consumers": [] } },
  "related": {
    "items": [
      { "item": 7, "branch": "feat/carts", "repository": "api",
        "shared": [{ "ground": "consumer", "path": "api:src/cart.rs" }], "more_shared": 0 }
    ],
    "left_out": 0,
    "not_compared": 1
  }
}
```

- `before` is `{ "state": "missing", "revision": …, "gap": …, "command": … }` when the commit to compare with is not
  published. `impact` and `related` are left out then. The branch is not compared with a newer state of the default
  branch: the changes of others would look like its own. `command` publishes what is missing.
- `before` is `{ "state": "default_branch" }` when the branch is the default one and you gave no `base`: it left no
  other branch, so it is compared with nothing. `impact` and `related` are left out then too. Pass `base` to compare it
  with a commit.
- `related` lists the live claims whose branches change the places that this part of the answer names. The `ground` is
  `declaration` (they change a file that this branch changes), `consumer` (they change a file that uses what this branch
  changes) or `contract` (this branch changes a declared contract that they change too or rely on). At most 50 items are
  listed with 20 places each; `left_out` and `more_shared` count the rest. `repository` is left out when its graph is
  closed to you.
- `not_compared` counts the live claims of which it is not known, or not whole, what they change. An empty list is
  therefore no promise that nobody works there.

**Go on with an answer.** An answer that a limit ended has `more`. The server keeps the snapshots of such an answer for
15 minutes from the last part that you asked for, whatever is published meanwhile.

**Ask again.** An answer carries an `ETag` and `Cache-Control: private, no-cache`. Send the tag as `If-None-Match`. The
server makes the answer again, with your rights and the claims of that moment, and answers `304` without a body when it
is the same.

**Limits.** A question may take 3 seconds, and its answer has at most 256 KiB.

Refusals:

- `invalid_request` (`422`; details: `field`): a field is missing or cannot be read.
- `invalid_question` (`422`): the question is empty, too long or names too much, `depth` or `limit` is out of range, or
  `across` names the repository that is asked.
- `no_such_place` (`422`): the snapshot has no such file, or the file no such line or column.
- `not_found` (`404`): there is no such repository, or it is closed to you.
- `no_snapshot` (`404`): nothing is published of the branch or the commit.
- `invalid_continuation` (`400`): `continue` is damaged or belongs to another question. Ask without it.
- `scope_changed` (`409`): what you may read is not what it was when the answer began. Ask without `continue`.
- `view_expired` (`410`): what the answer began with is no longer kept, a snapshot or that by which definitions were
  found by meaning. Ask without `continue`.
- `question_stopped` (`503`): the message names the limit that was met. After *the limit of size* ask with a smaller
  `limit`, and after *the limit of time* with a smaller `depth` too. When the model is slow or fails, a part that goes
  on with an answer found by meaning is stopped by the limit of time: ask for the same part again.

No text of a question is written to the log.

### Settings

`PUT /v1/admin/settings` takes the settings document as JSON (`yw admin settings apply <file>` reads the same
document as TOML), makes it the project's settings and answers `{ "settings": document, "changed": true, "warnings":
[] }` with the document in its normal form. Applying the settings in force again answers `"changed": false`.
`warnings` holds a sentence for each repository that protects branches but neither `main` nor `master`: a merge
delivers its work only into a protected branch, so a pull request merged into `main` there completes no claim (the
command line prints each as a warning). A document that breaks a
rule is `422 invalid_settings`, naming the setting at fault; a body that is no settings document is `400 invalid_json`.

| Setting | Meaning |
|---|---|
| `stale_after` | How long a claim stays live after the last sign of its own work (an edit made under it, a push of its branch, claiming it again): `24h`; 1 hour to 30 days; default 24 hours. |
| `release_after` | How long a working claim may go without a sign of its own work before the server releases it and its item is open again: `7d`; 1 to 90 days, and longer than `stale_after`; default 7 days, or one day more than `stale_after` when that is 7 days or longer. |
| `idle_area_after` | How long an area of a live claim may go with no sign of the claim's work in it (no edit made there under the claim, no declaration of it, no path of the claim's branch in it) before the server gives the area back: `7d`; 1 to 90 days; default 7 days. |
| `grant_after` | How long a request for a grant, or a wide claim's announcement, waits for its holder before yw grants or acknowledges it on the holder's behalf when nothing lets it at once (see [Asking for a grant](#asking-for-a-grant)): `10m`; 1 minute to 1 day; default 10 minutes. |
| `free_areas_at` | The tracker states, exactly as the import sends an item's `source_status`, at which a claim hands its work on: when an import moves a claimed item into one of them from a state not listed, the claim gives every area up and keeps the item (see [Items](#items)): `["Ready for QA"]`; each 1 to 40 characters with no control characters, trimmed, and named once; default none. |
| `heartbeat_every` | How often a session sends a heartbeat: `1m`; 1 to 15 minutes; default 1 minute. |
| `yield_escalates_after` | How long a request to hand an area over from debt work to a feature claim waits before it is escalated to the arbiters: `30m`; 5 minutes to 24 hours; default 30 minutes. A top-level setting in either layout. |
| `edit_policy` | `require-claim` (default): a governed path needs a live claim. `advise`: it does not. |
| `raised_per_hour` | How many `high` or `urgent` messages one member may write within an hour: 1 to 1000; default 10. What yw writes itself is not counted. |
| `areas` | For a project with one repository: `[{ "name": "billing", "paths": ["packages/billing/**"] }]`. |
| `hot` | For a project with one repository: hot-file rules, first match wins. |
| `protected_refs` | For a project with one repository: the branches and tags only some members may push to; see below. |
| `pr_status` | For a project with one repository: whether and how its pull requests get a status; see below. |
| `contracts` | For a project with one repository: its published contracts; see below. |
| `area_deps` | For a project with one repository: which of its areas depend on which; see below. |
| `code` | For a project with one repository: who reads its published code graph and what is kept of it; see below. |
| `repos` | For a project with several: `[{ "id", "remote", "areas", "hot", "protected_refs", "pr_status", "contracts", "area_deps", "code" }]`. The two layouts are never mixed. |
| `slots` | The shared actions one member does at a time; see below. |
| `arbiters` | The handles of the members who settle what agents do not agree on (`POST /v1/escalations`). A handle that is no person of the project, or a member removed since, settles nothing. |
| `recipients` | Who may approve and who may publish what goes to a recipient; see below. |
| `lists` | The names an item's module, environment and work type take: `{ "modules": […], "environments": […], "work_types": […] }`. |
| `tracker` | The GitHub board and repositories items are published to; see below. |

A path glob is matched against a path relative to the repository root: `*` and `?` never cross a `/`, `**` as a whole
segment crosses any number of them, `[…]` and `{a,b}` work as in shells, and matching is case-sensitive. The first area
in declaration order that contains a path governs it. A hot-file rule has `paths`, a `kind`, optionally a `note` (1 to
500 characters) and, for a `regenerate` rule only, optionally a `recipe`: the command that regenerates its files
(`cargo generate-lockfile`), one line of 1 to 200 characters, trimmed, with no control character, backtick, line separator or
default-ignorable code point (a bidirectional control, a zero-width character, a variation selector). yw never runs a
recipe; it shows it with the note in the edit check's verdict. A rule of another kind that names a recipe is refused
(`invalid_settings`).

| `kind` | Effect on a matching path |
|---|---|
| `regenerate` | A generated file anyone may change and nobody merges by hand: always allowed, with the note and the recipe. It never makes a `same_file` overlap or a moved base (`main_moved`). |
| `owner` | Only the holder of the `area` it names (an area of the same repository) edits it. |
| `warn-shared` | Anyone may edit; the verdict names the other members' live claims that edited the same file. |
| `free` | Anyone may edit, with nothing said. |

A slot has a `name` (1 to 64 characters: lowercase letters, digits and `:._-`) and:

| Field | Meaning |
|---|---|
| `max_hold` | Required: the longest one hold lasts before it is renewed, 1 minute to 24 hours. |
| `offer_for` | How long an offer to the first waiter stands: 1 minute to 1 hour; default 5 minutes. |
| `max_wait` | How long a waiter keeps their place without a sign of life: 1 minute to 24 hours; default 2 hours. |
| `commands` | Up to 20 `{ "matches": "<regex>", "unless": "<regex>" }`, each 1 to 500 characters, matched against one simple command of a command line (below). |
| `run_only` | Its commands run only inside `yw slot run`: a hold from a plain take does not let them through. |
| `group` | Slots of one group exclude each other. |
| `freezes` | Branches nobody but the holder may push to while it is held: `api:refs/heads/main`, or `api:refs/heads/<prefix>*` for every branch whose name starts with the prefix (`api:refs/heads/release/*`); `refs/heads/…` alone in a project with one repository. A pattern follows the rules of a protected branch pattern (below). A tag is refused (`invalid_settings`): a slot freezes branches only. |
| `note` | Shown with the slot, 1 to 500 characters. |

The patterns are regular expressions of the Rust `regex` crate, which match in time linear in the input and have no
look-around (`unless` is the exclusion). A command line is split into simple commands before a pattern sees it — on
`;`, `&&`, `||`, `|`, `&`, parentheses and line breaks outside quotes, without `VAR=value`, `env`, `sudo`, `nohup`,
`time`, `command`, `exec`, `yw secret run … --` and a leading `./`, and with the script of `sh -c` split too — so `^deploy\.sh prod` matches
`cd ops && ./deploy.sh prod` and not `echo "./deploy.sh prod"`. `yw slot test <settings.toml> -- <command line>`
shows what a line needs without a server.

The command line itself never leaves the member's machine: the guard splits and judges it there, against the settings
it keeps, and asks the server only `GET /v1/slots/{name}` for the few slots its verdict reads — the one whose pattern
matches, and those that freeze a ref a `git push` in the line names, exactly or by a pattern that covers it. A line
no slot governs asks the server nothing. A line that no slot's pattern matches, in question only for the refs it pushes
to, is judged against the slots of the status the machine fetched within the last 30 seconds when it has one, since a
freeze is judged on a best-effort reading; a hold taken since then is seen once the status is fetched again.
`yw check --push`, run from git's `pre-push` hook, judges the refs git says a push goes to by the same rule, asking
the server for the state of the slots that freeze them.

**Recipients.** `recipients: [{ "name": "production", "approvers": ["alice"], "publishers": ["bob"], "second_person":
true }]` says who decides on a candidate that is to go to a recipient, by the name a release scenario gives it
(`recipient` in [releases.md](releases.md)). A project that names none lets its admins approve and any of its people
publish. Once it names one, nothing goes to a recipient that is not named: a name written in another way would
otherwise go around the rule of the one it means. An integration never approves and never publishes.

| Field | Meaning |
|---|---|
| `name` | Required: 1 to 100 characters on one line. Two names that differ only in capital letters or blank space are refused. |
| `approvers` | Required: the handles of the members who may approve; at least one. Being an admin is not enough where others are named. |
| `publishers` | The handles of the members who may publish what was approved; at least one. Without the key, any person of the project. |
| `second_person` | Whether whoever proposes may not approve: `true` or `false`, the default. A project of one person leaves it off. |

A client older than 0.10.0 is served the settings without them (see *Client versions* above).

**Protected branches and tags.** `protected_refs: [{ "ref": "refs/heads/main", "pushers": ["alice"] }]` names, per
repository, the branches and tags only the members listed (by handle) may push to; an empty `pushers` means nobody
pushes there directly. Where the forge offers no branch protection, this is how the agents keep a team's rule that
everyone else's way to the branch is a pull request, and that only the members who cut releases push release tags.
A `ref` is one of:

- `refs/heads/<branch>`: that branch, exactly.
- `refs/heads/<prefix>*`: every branch whose name starts with the prefix (`refs/heads/release/*` covers
  `release/2.4`, not `release` or `release-notes`). The `*` comes once, at the end, after a prefix:
  `refs/heads/release/*/x`, `refs/heads/release/**` and `refs/heads/*`, which would cover every branch, are refused
  (`invalid_settings`, naming the ref and what is wrong with it), as is a prefix git would not accept as the start of a
  branch name.
- `refs/tags/<name>`: that tag, exactly.
- `refs/tags/<prefix>*`: every tag whose name starts with the prefix (`refs/tags/v*` covers `v1.2.0` and `v2/rc1`;
  `refs/tags/*` covers every tag). The `*` comes once, at the end: `refs/tags/v*.0`, `refs/tags/v**` and an empty
  `refs/tags/` are refused (`invalid_settings`, naming the ref and what is wrong with it), as is a name git would not
  accept.

Each `ref` is declared once per repository; two patterns that overlap are two entries. A branch or a tag that several
entries cover is pushed only by a member every one of them lists. A pusher of a branch is no pusher of a tag unless the
tag's entry lists them too. A client older than 0.1.1 is served the settings without the tag entries (see
*Client versions* above) and judges no tag; one older than 0.1.2 is served them without the branch patterns and judges
only the branches named exactly. A push is judged against the repository of the remote it goes to: the listed
repository whose `remote` is the URL of that remote (its fetch URL, after `url.<base>.insteadOf`); a remote no listed
repository has — a fork — protects nothing, and in a project that lists no repositories every remote is its one
repository. Protection is judged before any freeze and **fails closed**:

- The agent's command check reads what a `git push` updates from the line and, where the line leaves it to git, from the
  checkout's git settings — the current branch, its push remote and upstream, `push.default`, `push.followTags`,
  `remote.<name>.push`, `remote.<name>.mirror`, the remotes' URLs and `url.<base>.insteadOf` — read once, only for a
  line that pushes, in a project that protects a branch or a tag, without asking the server. The settings a
  `git -c <key>=<value>` sets for the run count over the checkout's. The current branch comes from the checkout's
  `HEAD` file, or from git when that file does not name one (a reftable, a `HEAD` that is a symbolic link); a head git
  cannot name a branch for makes the push unreadable. `HEAD` and `@`, a bare `git push`, `--repo`, `-C .`, `--delete`,
  `+` and `:` refspecs are read as git reads them. A destination is read as everything git may resolve it to: a full
  ref as written; a wildcard under `refs/` as every ref it may match (`refs/*:refs/*` and `refs/h*:refs/h*` may update
  every branch); a short name as `refs/<name>`, the branch of that name and the tag of that name, so `heads/main` and
  `HEAD:heads/release/x` are the branches `main` and `release/x`.
- A branch a pattern covers is judged as a protected branch named exactly: a refspec that names it (`release/2.4`,
  `HEAD:refs/heads/release/2.4`), deletes it (`:release/2.4`, `--delete release/2.4`), or a bare
  `git push` from it. A refusal for a pattern names the branch pushed and the pattern (`the branch release/2.4 of
  api, which release/* covers`), or the pattern alone when the push names no branch exactly. A project with one
  repository is not named in a refusal.
- A push that may update every branch (`--all`, `--branches`, `--mirror`, a remote with `remote.<name>.mirror` set,
  `--prune`, `push.default=matching`, a `:` refspec), a wildcard refspec that may match a protected branch (one whose
  part before the `*` overlaps a protected pattern counts as one that does), and a push whose branches cannot be read
  (another directory with `-C`, `--git-dir`, `--work-tree`, `--namespace`, settings from elsewhere — `--config-env`,
  `-c include.path`, or an assignment of `GIT_DIR`, `GIT_WORK_TREE`, `GIT_COMMON_DIR`, `GIT_NAMESPACE`,
  `GIT_CONFIG*`, `HOME` or `XDG_CONFIG_HOME` anywhere on the line —, a `remote.<name>.push` setting, `HEAD` pushed
  from a detached head, or git settings that cannot be read) is refused for anyone who is not a pusher, saying it may
  update the branch.
- Tags are judged the same way. A refspec under `refs/tags/` names its tag, a deletion included (`:refs/tags/v1.0`,
  `--delete refs/tags/v1.0`); a short name (`v1.0`, `--delete v1.0`) is judged both as the branch and as the tag of that
  name, since git may resolve it to either; a wildcard refspec that may match a covered tag counts as one that does. A
  push that may push any tag (`--tags`, `--follow-tags`, `push.followTags`, `--mirror`, `--prune`, a
  `remote.<name>.push` setting) and a push whose refs cannot be read are refused for anyone who is not a pusher of a
  protected tag, saying it may update those tags. A tag's refusal never names a way past the check.
- `yw check --push`, run from git's `pre-push` hook as `yw check --push --remote "$1" --url "$2"`, judges the exact
  refs git hands it — branches and tags, a deleted ref counting as a push of it — against the repository of that remote,
  from the settings and the member this machine remembers, so a server that cannot be reached does not let such a push
  through (exit 1). A push that names no remote is judged against the repository the checkout governs; with none, it is
  refused for any protected branch of the project the member may not push to, and for a protected tag of any repository
  that covers a tag it pushes. Only a machine that remembers nothing yet asks the server, and lets the push go with a
  warning when it cannot reach it.

A person in a terminal can still push with `git push --no-verify`; that breaks the team's rule.

**Pull-request status.** `pr_status: { "enabled": false, "context": "dibs", "describe_holder": false }` (the defaults)
says whether the repository's pull requests get a status from `GET /v1/pr-status`, the name it is filed under (1 to 100
characters), and whether its description names the slot, its holder and their purpose.

**Contracts and area dependencies.** `contracts: [{ "paths": ["schema/**"], "consumers": ["web:*"] }]` declares, per
repository, paths other work depends on (each entry with at least one glob); `consumers` (optional) names who reads
them besides the areas that depend on the contract's area — it exists because a contract that lies in no area, or is
read by a repository without areas, has no area for `area_deps` to depend on: `repo:*` for every path of a listed repository, `repo:area`
for one declared area, or a bare area of the same repository. `area_deps: { "search": ["billing", "web:checkout"] }`
says, per repository, which of its declared areas depend on which other declared areas — by name in the same
repository, as `repo:area` in another; an area never depends on itself. A team may generate `area_deps` from its
packages' manifests. A path's area is the first in declaration order that contains it. Both feed the radar's `contract`
overlaps (see [Branches and overlaps](#branches-and-overlaps)). Refusals name the contract by its position or the area
at fault.

**The code graph.** `code: { "readers": ["alice", "bob"], "texts": false, "keep": 5, "branch": "main" }` says, per
repository, who reads its published [code graph](code-graph.md) and what the server keeps of it. Every field may be left
out:

| Field | Meaning |
|---|---|
| `readers` | The handles of the members who read the graph. Without it every member does; an empty list is nobody. An admin who is not in it does not read the graph either. A handle named for the first time must be a member's (`404 not_found`); one who leaves the project may stay in the list and reads nothing. |
| `texts` | Whether the server keeps texts of the source and shows them beside the graph: default `false`. Set back to `false`, it shows none from then on. Texts sent before stay in the server's file until the generation they came with goes. yw never sends the text of a file of which it knows only the words, such as a YAML or a shell file. |
| `keep` | How many generations of each branch are kept: 1 to 50; default 5. Beyond this number, the newest generation of a commit stays while a kept branch, or one that is being published, is compared with it. |
| `branch` | The default branch, which a question that names none is about. Without it, the one the forge names, and else `main`. |

A client older than 0.10.0 refuses settings that hold `code`, so the server leaves it out of what it answers to one.

**The tracker.** A `tracker` table makes yw write the project's items to a GitHub board (see
[Publishing to the tracker](#publishing-to-the-tracker)); a worked example in the TOML `yw admin settings apply` reads
is in the [operations guide](operations.md#turning-the-tracker-on). The table's keys:

| Key | Type | Default | Meaning |
|---|---|---|---|
| `kind` | string | required | `github`, the only tracker yw writes to. |
| `repos` | list of strings, at least one | required | The repositories issues open in, each a repository the settings list under `repos`, named by its GitHub remote (`acme/widgets`). |
| `default_repo` | string | required | Where an item of no tracked repository gets its issue; one of `repos`. |
| `reader` | handle | required | The member whose token reads the board, the commit statuses and every call no member caused. |
| `board` | table `{ owner, number, owner_type }` | required | The board: its owner, its number (1 or more) and whether the owner is an `organization` or a `user`. |
| `publish` | table `{ when, min_severity }` | `claimed_or_severity`, `S3` | When an item gets its issue: `claimed_or_severity` or `always`; `min_severity` is `S1` to `S4`. |
| `columns` | table `{ published, claimed, in_review, ready_for_qa }` | none | The board's Status column for each stage; a stage left out leaves the row where it is. A column is never `Done`: GitHub moves a closed issue there itself. |
| `fields` | table `{ severity, module, environment, work_type }` | none | The board's field for each item field; one left out is not written. |
| `close` | table `{ on }` | `completion` | `completion` closes an item's issue when its claim completes and when evidence is given; `evidence` only when evidence is given. A drop closes it as not planned under either. |

The table's keys are written as `[tracker]` with `[tracker.board]`, `[tracker.publish]`, `[tracker.columns]`,
`[tracker.fields]` and `[tracker.close]` beneath it, or as inline tables; a key outside the table above is refused.

Before a changed `tracker` table is saved, yw reads the board with the admin's own token and checks that it offers
every column and field the table names, and, for a field with options, every severity (`S1` to `S4`) and every name of
`lists` it carries. It then reads each repository of `repos` with the same token: an admin cannot make yw read, under
the `reader`'s or any member's token, a repository the admin cannot read. A name matches an option that reads the same in any case, or else the one option that starts
with it (`code` matches `Code review`). Applying the same table again reads no board. Refusals, each with nothing
saved:

| Code | Status | When |
|---|---|---|
| `tracker_token_missing` | `409` | The admin, or the `reader`, has no usable GitHub token (details: `member`). |
| `invalid_settings` | `422` | The `reader` is no member of the project (details: `member`). |
| `unknown_board_option` | `422` | The board lacks a column, a field or a field's option (details: `kind` — `column`, `field` or `value` —, `name`, `options` the board offers, and `field` for a value). |
| `repo_unreadable` | `422` | The admin's own token cannot read a repository of `repos` (details: `repo`). |
| `tracker_unavailable` | `503` | GitHub could not be asked, or the server has no connection to it. |

### Admin routes

`POST /v1/admin/members`, body `{ "handle": "bob", "display_name": "Bob Example", "external_login": "bob-gh", "role": "member" }`
(`external_login` and `role` optional; `role` is `admin`, `member` (the default) or `importer`). Answers `201 { "member": member, "token": "yw_…" }`.
The token is in this answer only. `handle_taken` (`409`) refuses a handle in use, and `login_taken` (`409`) an
`external_login` that a present member has, whatever its case.

The handles `yw` and `dibs` are taken (`handle_taken`): they are the names what yw writes goes by. A member who
already holds one of them keeps it.

`PATCH /v1/admin/members/{handle}`, body `{ "role": "admin", "was": "member" }`, gives a person another role, which
holds from their next request on, and answers `{ "member": member, "invitations_withdrawn": 0 }`. When an admin becomes
a member, their open invitations are withdrawn, and `invitations_withdrawn` says how many. Asking for the role they have
already changes nothing and is answered alike, whatever `was` says. Refusals, all `409`: `role_changed_meanwhile` when
their role is neither the one asked for nor `was`, with the one they have in `now`; `last_admin` for the only admin;
`role_fixed` for an integration.

`GET /v1/admin/members/{handle}/holdings` answers what a removal would end:

```json
{ "items": 1, "slots": ["deploy:prod"], "worktrees": 2, "runs_at_work": 0, "saved_texts": 3, "invitations": 1 }
```

`DELETE /v1/admin/members/{handle}` removes a member, in one transaction: every token of theirs is revoked, every
browser session ended and every invitation of theirs that is open withdrawn; each claim of theirs is released, its item
open again; each slot hold of theirs ends, their places in slot queues and the offers to them go, and a freed slot is
offered on; every hold of their worktree pools ends; what their managed runs did, step by step, what was said to those
runs, what they changed, each story of a change that only the member could read, what the member asked of their machines
in the browser, the texts they saved for themself and which steps they took to their first run are deleted; yw tells
the project what was released, in one message to everyone. Their messages and every record that names them stay, and so
does their handle. Answers

```json
{ "member": member, "removed_at": "…", "released": [item ref, …],
  "slots": { "held": ["deploy:prod"], "waited": [], "offered": [] }, "worktrees": 2, "tokens_revoked": 1,
  "ui_sessions_ended": 0, "invitations_withdrawn": 1 }
```

`worktrees` counts the worktree holds that ended. Refusals: `not_found` for a handle the project has no member of, or
one removed before; `self_removal` (`409`) for the caller's own handle. A removed member is left out of `GET /v1/members`.

`POST /v1/admin/members/{handle}/tokens` revokes every token of the member, ends the browser sessions those tokens
opened, unlinks the member's notification channels, withdraws the open invitations they made and deletes what was asked
of their machines in the browser, then answers `201 { "member": member, "token": "yw_…" }`. The member confirms each
channel again.

`PATCH /v1/admin/project` changes how the project is shown, and answers the `name` and the `colour` it has then:

```json
{ "name": "Widgets shop", "colour": "green", "was": { "name": null, "colour": "gray" } }
```

Both fields are given, and `was` holds them as the caller read them in `GET /v1/me`. When the project looks otherwise by
now, and not as you ask either, the answer is `409 project_changed_meanwhile` with how it looks in `now`. A name is one
line of 1 to 60 characters; `null` or a blank one takes it away. `colour` is one of the colours of [labels](#labels).

`POST /v1/admin/project/keep`, with no body, takes back that the project is to be deleted, and answers
`{ "closed": null }`: it takes changes again. When it cannot, because it also moved to another server, `closed` is
`{ "moved": { "to": "…" } }`. Keeping a project that nobody deletes changes nothing.

`DELETE /v1/admin/threads/{id}` deletes a conversation of the project with every message in it, whether or not the
admin may read it, and answers `{ "thread_id": 31, "messages": 2 }`; the log keeps `thread_deleted` and nothing of the
text.

`DELETE /v1/admin/tokens/{prefix}` revokes the project's token whose prefix is the 8 characters after `yw_`, or
after `dibs_` for a token issued before 0.2.0 (given with its marker or without it), and answers
`{ "token": { "prefix", "member", "created_at", "revoked_at" } }`. It also deletes what was asked of the machines of the
token's member in the browser, withdraws the open invitations they made, and unlinks their notification channels; they
confirm each one again. Revoking a revoked token changes nothing.

The two routes of a write to GitHub serve its author as well as an admin.
`POST /v1/admin/tracker/actions/{id}/retry`, with no body, queues a `blocked` or `failed` write to GitHub again, every
attempt back, and answers `{ "action": action }`, the write as `GET /v1/tracker/status` lists it, now `queued` and with
no reason. An attempt whose answer never came can have made it, so a comment or an issue is looked for on GitHub
first. A write blocked because its member left the project is made under the admin's own token from then on.
Issue label attestations cannot be transferred. Retrying one after removal returns `tracker_action_state`.
`POST /v1/admin/tracker/actions/{id}/cancel` drops a write that is `queued`, `waiting_for_token`, `blocked` or
`failed`, so it is never made, and answers it the same way, now `cancelled`. Refusals: `not_found` for an id the project
has no write of; `forbidden` for a member who is neither the write's author nor an admin; `tracker_action_state`
(`409`, details: `action`, `state`) for a write in another state; `tracker_off` (`409`) in a project that writes to no tracker.

`POST /v1/admin/items/{id}/force-release` ends any member's claim on the item and answers
`{ "claim": claim, "item": item ref }` (`no_claim`, `409`, when nobody holds it). The item is open again, and its holder
is told in the claim's conversation, in a `high` message from yw, who ended it and to claim the item again if they
still work on it.

### Invitations

An invitation lets one person join the project by themself: they open its link in a browser, choose a handle and a name,
and get a token that nobody else saw. `POST /v1/admin/invitations`, body
`{ "role": "member", "email": "bob@example.com" }` (`role` is `member` or `admin`; `email` is optional), answers `201`:

```json
{
  "invitation": { "id": 31, "role": "member", "by": "alice", "state": "open",
                  "made_at": "2026-03-02T09:00:00Z", "expires_at": "2026-03-09T09:00:00Z",
                  "ended_at": null, "used_by": null, "mailed_to": "bob@example.com" },
  "secret": "yw_…",
  "mail": "sent"
}
```

- **The link** is `<address of the server>/ui/join#<secret>`. The secret is in this answer only. It is no token: no
  route takes it as one.
- **`mail`** is `null` without an `email`. With one, the server sends the link there once, under its
  [public address](operations.md#configuration), and says `"sent"` or `{ "not_sent": "…" }` with `unknown_address`,
  `refused` or `unavailable`. The invitation is made in each case. The answer waits for the mail server only as long as
  a request may last, and says `unavailable` then; the mail may arrive all the same.
- **`state`** is `open`, `used` (`used_by` names who joined), `withdrawn` or `expired`. An invitation is open for 7
  days. `by` is the admin who made it. `mailed_to` is `null` once the invitation was used or withdrawn, and from the
  first daily pass after it expired.

Refusals: `mail_off` (`409`) for an `email` on a server that sends no mail, `invitations_full` (`409`) when 50 of the
project are open, `invitations_limited` (`429`) when 20 went out by mail within the hour.

`GET /v1/admin/invitations` answers `{ "invitations": [invitation, …] }`, newest first: the open ones, and those that
ended in the last 30 days. `DELETE /v1/admin/invitations/{id}` withdraws one and answers `{ "invitation": invitation }`;
one that ended already is answered as it ended.

A person joins on the page `/ui/join` alone ([The web pages](#the-web-pages)); no route under `/v1` takes an invitation.

### A new project

`POST /v1/projects` makes another project on the server. The caller is its first admin, with the handle, the name and
the external login they have:

```json
{ "slug": "globex", "name": "Globex", "colour": "teal", "key": "yw_…" }
```

It answers `201 { "slug": "globex", "token": "yw_…" }`, the caller's token for the new project, which is in this answer
only. `slug` is 1 to 32 lowercase letters, digits and dashes, and begins with a letter or a digit; `name` and `colour`
are optional and read as in `PATCH /v1/admin/project`. `key` is a secret you make for this project, in the shape of a
token: send the same request with the same `key` within 10 minutes when the answer was lost, and it answers another
token in place of the first and makes no second project.

Refusals: `project_exists` (`409`) for a slug in use, also by a project that is still being erased, and `forbidden` for
everybody on a server that leaves making projects to its operator, which is the default. The operator changes that (see
[operations](operations.md#make-a-project)).

### Every item as a file

`GET /v1/project/items.csv` and `GET /v1/project/items.json` answer every item of the project, whatever its status, by
number:

```sh
curl --fail-with-body --remote-name --remote-header-name --header "Authorization: Bearer $YW_TOKEN" \
  https://yw.example.com/v1/project/items.csv
```

The file is saved as `widgets-items-20260302T090000Z.csv`, named by the project and by when the reading began. It is
read while it is sent, so an item changed meanwhile may be in it as it was before or after. When the server cannot go
on, or the token was revoked meanwhile, it breaks the connection off, so a download that ended without an error is
complete. Refusals: `forbidden` for an
integration, and `too_many_downloads`, counted together with the [files of items](#files-of-an-item).

**The table** is UTF-8 with a byte order mark, commas between the cells and CRLF at the end of each line. Its columns:
`number`, `ref`, `title`, `summary`, `status`, `stage`, `priority`, `severity`, `module`, `environment`, `work_type`,
`labels`, `parent`, `holder`, `pull_requests`, `created_at`, `changed_at`, `completed_at`. A cell of several values has
a comma and a space between them. A text that a spreadsheet program would run as a formula has a `'` in front, and so
has such a part of a text after a `;`, a tab or the end of a line, where a program set to another separator begins a
new cell.

**The document** holds more: `{ "project": { "slug", "name" }, "started_at", "items": [item, …] }`, each item as
`GET /v1/items/{id}` answers it, with every note whole, and with `changed_at` and `completed_at`. The files of the items
are named in it and not contained.

### Pilot figures

What a team needs to judge a trial of yw comes from three places: the event log, what members' machines count and
report, and what agents and integrations say.

**What a machine counts.** The guard keeps, per project and per day (UTC), counts of these kinds on the member's
machine, and the heartbeats of the background sync carry them (see [Sessions](#sessions)):

| Kind | Counted when |
|---|---|
| `held_by` | an edit was refused because another member holds the area |
| `needs_claim` | an edit was refused because it needs a claim first |
| `needs_slot` | a shell command was refused because it needs a slot |
| `frozen` | a shell command was refused because a slot another member holds freezes what it pushes to |
| `needs_permission` | a shell command was refused because it pushes to a protected branch |
| `unreachable` | a hook answered without a decision because the server could not be reached |
| `push_needs_permission`, `push_frozen` | `yw check --push` refused a push, for the same reasons; `push_needs_permission` counts a protected tag too |
| `switched_off` | a session ran with `YW_OFF` set: each session once, on the day it was first seen switched off |

A refusal of several paths counts once per kind. `durations` gives how long the machine's hooks took, per hook adapter
that ran them (`agent`: the adapter's id, such as `neutral`) and hook event, as runs that took at most 10, 30, 100, 300,
1000 and 2000 ms, and longer, measured from the start of the hook's process to its last step; it is the machine's own
timing record, every hook run on it in any checkout but those switched off, and goes with the report of each project the
machine works in. A report holds counts and kinds only: never a path, a command line, a work item or a session's id.
Each refusal is shown with a short id the machine made for it (`refusal r-7f3a51`, six hexadecimal digits), which
feedback names it by. The server checks nothing about that id: the figures count what members report.

`POST /v1/feedback` (people), one of

```json
{ "kind": "false_refusal", "refusal": "r-7f3a51", "tally": "held_by", "reason": "billing was released an hour ago" }
{ "kind": "conflict", "repo": "api", "path": "src/billing/rates.rs", "reason": "rebased over a rounding change" }
```

records what a member's agent says: a refusal it found wrong, by its id and, when the machine still knows it, its kind
(`tally`, a kind this server does not know left out); or a conflict it resolved by hand while rebasing. A conflict is kept
as its repository and the area its file lies in (`null` outside every area); the path is not kept. `reason` is one line
of 1 to 280 characters, line breaks and tabs folded to spaces; it is kept **as written** in the event for as long as the
log keeps events (90 days) and is shown to the member and to the project's admins, so it should quote no path, command
line or secret. `refusal` is 4 to 8 lowercase hexadecimal digits after `r-`, not checked against anything. Answers `201 { "feedback": { "kind": "conflict", "repo": "api", "area": "api:billing" } }` and appends
`feedback_given`. Refusals: `invalid_request` naming `kind`, `refusal`, `repo`, `path` or `reason`; `unknown_repo` for a
repository the project does not list.

`POST /v1/prs/state` (import), body `{ "pr": "acme/widgets#7", "mergeable": false, "head": "bob/42-refunds" }`: whether
the pull request merges
cleanly into its base, as the forge says. A pull request reported as not merging cleanly, or merging cleanly again after
that, appends `pr_state_reported`; the same report again appends nothing, and one first reported as merging cleanly is
only remembered. Every report, a repeat included, is kept as the integration's last word on the pull request, so the
retention removes it 90 days after the integration last reported it; a report that the pull request was merged or closed
forgets it at once. Any pull request may be reported, not only one a
claim recorded. `head` (optional; `bob/42-refunds` or `refs/heads/bob/42-refunds`), the pull request's head branch, is
recorded on every claim in review that records the pull request, as its branch in the pull request's repository learned
from that pull request (`pull_request`, see [Branches and overlaps](#branches-and-overlaps)); a pull request no claim in
review records, or one of a repository the project does not list, records nothing. Answers `{ "recorded": true }` when
it appended `pr_state_reported`, whatever the head did. Refusals: `invalid_request` for a missing or malformed `pr`, a
missing `mergeable` or a malformed `head`.

A report that appends `pr_state_reported` for a pull request that does not merge cleanly tells the holder of every claim
that records it, in each claim's conversation, at `high`: merge the base into the pull request's branch or rebase it
onto the base, resolve the conflicts and push, or merge it by hand; until then it cannot be merged. The message lists
the `recipe` of every `regenerate` rule of the pull request's repository that names one (the first 20, then how many
more), since those files are taken from the base and regenerated rather than merged by hand; while the project's
stored settings do not parse, it lists none. Since the event is appended only when the state changes, each report of a
conflict is told once. A pull request that merges cleanly again, or that no claim records, tells nobody. A claim that records a
pull request whose last report said it does not merge cleanly (`POST /v1/items/{id}/review`, a pull request new to the
claim, again when it is recorded anew after being dropped) tells its holder the same at once, unless yw read the pull
request from the tracker as merged or closed.

`GET /v1/stats?from=2026-03-02&to=2026-03-08` (admin): the figures of the days from `from` to `to`, both included, at
most 92; `to` is today (UTC) when absent, `from` six days before `to`. Answers

```json
{ "from": "2026-03-02", "to": "2026-03-08", "truncated": false,
  "claims": 14, "takeovers": 1, "stalls": 0, "escalations": 1, "escalations_by_dibs": 1,
  "slot_waits": { "count": 3, "median_seconds": 240, "max_seconds": 900 },
  "reported": { "held_by": 4, "needs_claim": 1, "needs_slot": 2, "frozen": 0, "needs_permission": 0,
                "unreachable": 0, "push_needs_permission": 1, "push_frozen": 0, "switched_off": 0 },
  "reported_days": [ { "member": "bob", "day": "2026-03-02", "counts": { "held_by": 2 } } ],
  "hook_durations": [ { "agent": "neutral", "event": "before_tool", "runs": 120, "p95_ms": 30,
                        "buckets": [100, 15, 5, 0, 0, 0, 0] } ],
  "hook_durations_by_member": [ { "member": "bob", "agent": "neutral", "event": "before_tool", "runs": 120,
                                  "p95_ms": 30, "buckets": [100, 15, 5, 0, 0, 0, 0] } ],
  "feedback": { "false_refusals": 1, "conflicts": 1,
                "entries": [ { "at": "2026-03-03T10:00:00Z", "member": "bob", "kind": "false_refusal",
                               "refusal": "r-7f3a51", "tally": "held_by", "reason": "…" } ] },
  "conflicting_prs": { "reports": 2, "prs": ["acme/widgets#7"] },
  "conflicts_resolved": { "count": 1, "median_seconds": 5400, "max_seconds": 5400 },
  "grants": { "by": { "holder": 3, "untouched": 1, "in_review": 2, "idle": 0, "waited": 1 },
              "acknowledged": { "holder": 1, "untouched": 0, "in_review": 0, "idle": 1, "waited": 0 },
              "revoked": 1,
              "waits": { "holder": { "count": 2, "median_seconds": 420, "max_seconds": 600 },
                         "untouched": { "count": 1, "median_seconds": 0, "max_seconds": 0 },
                         "in_review": { "count": 2, "median_seconds": 0, "max_seconds": 0 },
                         "idle": { "count": 0, "median_seconds": null, "max_seconds": null },
                         "waited": { "count": 1, "median_seconds": 600, "max_seconds": 600 } } },
  "orders": { "by": { "in_review": 2, "priority": 0, "older": 3, "tied": 1 }, "changed": 2 } }
```

| Field | What it is |
|---|---|
| `claims`, `takeovers` | `claimed` and `taken_over` events of the range |
| `stalls` | `slot_stalled` events: holds whose run stopped sending heartbeats |
| `escalations` | `escalated` events |
| `escalations_by_dibs` | those of them yw raised on its own, nobody having asked (`by_dibs`) |
| `slot_waits` | from a member joining a slot's queue (`slot_queued`) to their taking it (`slot_taken`, or a takeover of a stalled hold), for waits that end in the range and began in it; a wait given up counts nothing; seconds, `null` with no wait |
| `reported` | every kind of the table above, the reports of every member and machine of the range's days added up, `0` for a kind that did not happen |
| `reported_days` | the same per member and day, every machine of theirs added up; only the kinds that happened |
| `hook_durations` | per agent and hook event, every member together: `runs`, `buckets`, and `p95_ms`, the upper bound of the bucket the 95th percentile of the runs falls in (`null` when it lies beyond 2000 ms) |
| `hook_durations_by_member` | the same per member |
| `feedback` | `false_refusals` and `conflicts` counted, and the entries, newest first, at most 500 |
| `conflicting_prs` | how often an integration reported a pull request as not merging cleanly, and which |
| `conflicts_resolved` | from an integration's report that a pull request does not merge cleanly to its next report that it does (`pr_state_reported`), for conflicts that end in the range and began in it; a conflict still open at the range's end counts nothing; seconds, `null` with none |
| `grants.by` | `granted` events by `decided`, every decision named, `0` for one that did not happen |
| `grants.acknowledged` | wide claims' announcements acknowledged (`wide_granted_by_ack`), by `decided` likewise |
| `grants.revoked` | `grant_revoked` events whose `cause` is `revoked`: by the grantor or an admin, not a grant that ended with a claim |
| `grants.waits` | per decision, from the oldest request a grant answered (its `asked_at`) to the grant; a grant yw gives at the ask waits 0 seconds unless it also settles an earlier request. Only grants whose oldest answered request was asked inside the range count, as for `slot_waits`, and only those recorded from 0.1.11 on, which record when they were asked; seconds, `null` with no wait |
| `orders.by` | `overlap_ordered` events by the rule that decided which colliding claim lands first (`in_review`, `priority`, `older`), or `tied`, every one named; only orders stored from 0.1.11 on |
| `orders.changed` | those of them that replaced an order stored before for the same collision |
| `truncated` | `true` when the range held more than 100 000 of the events read, of which the first were |

Refusals: `invalid_request` naming `from` or `to` for a day that is not `YYYY-MM-DD`, or `to` for a range that ends
before it starts or is longer than 92 days; `forbidden` for anyone but an admin.

The figures are read in a transaction that only reads, a page of events at a time, so reading them holds up no
heartbeat and no edit check.

**Who sees what.** The figures are the admins' alone. A member sees their own `hook_reported` and `feedback_given` events
on the log and on the event streams (`/v1/events/stream` and the browser's `/ui/events/stream`), nobody else's; an
integration sees none. The figures and the events name members by handle, areas,
repositories and pull requests, which every member sees already; feedback carries the `reason` its member wrote, which
only they and the admins read.

## The web pages

The pages under `/ui` are for people in a browser. They are rendered on the server from templates, all but the Kanban
board, the agents' page, the project's page, the settings and the page that joins, which their scripts draw. They are
not part of the API, and carry a content security policy that allows only the server's own scripts, styles, images,
fonts and connections. A page needs the session cookie (`dibs_ui`, `HttpOnly`, `Secure`, `SameSite=Strict`, scoped to
`/ui`). Without one a page answers `303` to `/ui/login`; with one whose session ended it answers `401` with a page that
says so and removes the cookie. Both name the page asked for in `next`, the query of the sign-in page
(`/ui/login?next=%2Fui%2Fclaims%3Fwho%3Dbob`), so that signing in leads back to it; a `POST` names none, and neither
does `/ui/`. A session ends 12 hours after the page last used it.

An address to come back to, `next` here and `back` in the take-over form, is followed only when it is one of the pages:
its path begins with `/ui/`, is not `/ui/login`, and holds no `\` and no `.` or `..` segment, written as `%2e` or not; the
whole address is visible ASCII, at most 2000 bytes. For anything else a sign-in leads to `/ui/`.

Every page of a signed-in browser is drawn in one frame: a rail (the project, the search box, the screens with their
counts, the people with their claims, the slots and the worktrees held, and the sign-out form) and a main area holding
the screen's list and, on five screens, an inspector for the object the address selects. On every page of a project that
moved to another server, a notice above the list says so and links to its address when that is known; a form posted
there is refused. On every page of a project to be deleted, the notice says when it is erased and who asked for it, and
gives an admin the form that keeps it.

| Route | Answers |
|---|---|
| `GET /ui/login` | The form for a token and, where the server lets members sign in by mail, the form that asks for a link, with a one-hour cookie (`dibs_login`) tying both to this browser. |
| `GET /ui` | `308` to `/ui/`. |
| `GET /ui/` | Now: what waits for a person's look, every claim by how long it has been held, and what happened today. Until a run of the viewer has a pull request, and while the project takes changes, it holds the answer of `GET /ui/api/first-steps` too, for the card that leads them to their first run. |
| `GET /ui/kanban` | Kanban: the page the board is drawn on. The board itself is read from `GET /ui/api/kanban`. With `?new=1` the form of a new item opens over it, for a viewer who may change the project. |
| `GET /ui/kanban/items/{id}` | Kanban, with the window of that item open over it. An address that names no item of the project answers `404` with the board all the same. With `?like={run}`, a run of the viewer on that item that is over, the form of a start opens too, filled in as that run was started. When no other run can be started, the page says why. |
| `GET /ui/kanban/items/{id}/runs/{run}` | Kanban, with what that run of the item did in the item's window. A member who does not run it is told whose run it is. A run that is not one of the item's answers `404` with the board all the same. |
| `GET /ui/kanban/items/{id}/runs/{run}/agents/{helper}` | The same, with the steps of a helper of the run. |
| `GET /ui/kanban/items/{id}/runs/{run}/sessions/{session}` | The same, with the steps of one session of the run, by its number. When the run has no such session, the answer is the same and the page says so. |
| `GET /ui/kanban/items/{id}/runs/{run}/sessions/{session}/agents/{helper}` | The same, with the steps of a helper that the agent started in that session. |
| `GET /ui/kanban/items/{id}/runs/{run}/changes` | The same, with what the run changed. |
| `GET /ui/kanban/items/{id}/runs/{run}/output` | The same, with what the programs of the run printed. |
| `GET /ui/kanban/items/{id}/runs/{run}/output/{number}` | The same, beginning at one output, by its number. |
| `GET /ui/kanban/items/{id}/runs/{run}/changes/{file}` | The same, beginning at one file: its path in the repository, as one part of the address (`src%2Ffees.rs`). |
| `GET /ui/agents` | Agents: the page the agents of the managed runs are drawn on, from `GET /ui/api/kanban` and, for the viewer's own runs, `GET /ui/api/runs/{run}/steps`. With `?view=runs` it lists the runs from `GET /ui/api/runs`, narrowed by `whose`, `show`, `sort` and `q` as there. |
| `GET /ui/claims` | Claims: the live and silent claims by holder. |
| `GET /ui/claims/{item}` | Claims, with the claim on that work item in the inspector: among what it shows, the conversations about the item that hold a member's message, and how many messages yw wrote about it and how many of those are unread. |
| `GET /ui/queue` | Queue: the tickets that wait to be claimed. |
| `GET /ui/queue/{item}` | Queue, with that ticket in the inspector. |
| `GET /ui/items/{id}` | One work item, read-only: its fields and stage, whether it is published, the claim that holds it, its summary, holds, links, pull requests, branches, evidence, files and notes, and its history, newest first, a page at a time (`?cursor=`, the cursor the history route answers), with what it is part of, its subtasks, what it waits for and what it holds back. Reached from the title in the inspector of a claim, a ticket and a search hit. An address that names no item of the project answers `404` with the whole page saying so. |
| `GET /ui/files/{item}/{file}` | What a file of an item or of its notes holds, as `GET /v1/items/{id}/files/{file}` serves it. It needs a live session and does not prolong it. |
| `GET /ui/runs/{run}/pictures/{sha256}` | A picture that the story of a run names, as `image/png`, under the headers of such a file. Its `Content-Disposition` names no file, so that the page that links to it does. It needs a live session and does not prolong it. A picture of a story the viewer may not read, one the story does not name and one the server does not have are all `not_found`. |
| `GET /ui/runs/{run}/words/pictures/{key}` | A picture that the viewer sent to the agent of their run, as `GET /v1/runs/{run}/words/pictures/{key}` serves it. It needs a live session and does not prolong it. |
| `GET /ui/areas` | Areas: the project's areas by repository. |
| `GET /ui/areas/{repo}:{area}` | Areas, with that area, written as yw writes it (`api:billing`), in the inspector. |
| `GET /ui/candidates` | Candidates: the [proposals](#proposals-of-candidates), those that wait for the viewer's approval first, then the other open ones and the last 25 that closed. |
| `GET /ui/candidates/{number}` | Candidates, with that proposal in the inspector, by the `id` that the API gives it: what goes out, how it is published, the way back, what it lacks of the last version, and the forms of what the viewer may decide now. |
| `GET /ui/inbox` | Inbox: the conversations. People lists those from people: holding a message a member wrote, or one waiting for your acknowledgement; Grants, the grant requests waiting for your decision; From yw, every other one, one row per item with how many messages yw wrote and how many are unread; News, what others did to the items you follow, which holds no conversation. People's count is the conversations with unread messages from people, and the rail's adds the unread news to it. |
| `GET /ui/inbox/{thread}` | Inbox, with that conversation and its reply form in the inspector; reading it marks it read. |
| `GET /ui/project` | The project: its name and colour, its people and integrations, the download of its items and, for an admin, the invitations and the forms that change all of it, make another project and delete this one. It is drawn from `GET /ui/api/project`. |
| `GET /ui/join` | The page an invitation's link opens, the same for every link and for everybody, with a one-hour cookie (`yw_join`) tying what it sends to this browser. It needs no session. Its script reads the secret behind the `#`, which the browser does not send with the address. |
| `GET /ui/enter` | The page a [sign-in ticket](#signing-a-browser-in) is used on, the same for every ticket and for everybody, with a one-hour cookie (`yw_enter`). Its script reads the ticket behind the `#`. `?by=mail` changes only where the page says that another link is to be had. Once the browser is signed in it leads to the page `next` names in its query, or to `/ui/`. |
| `GET /ui/settings` | Settings: who the viewer is for the project; how the pages look, which key sends what is typed, which editor opens the files of a run, on which computer each machine is and what calls the viewer, all of it kept by their browser, which forgets it when they ask; where a problem with yw is reported (`YW_SUPPORT_URL`); what `GET /ui/api/run-control` says of the viewer's machines; the viewer's mail address, from `GET /ui/api/me/mail`; the texts they saved, from `GET /ui/api/texts`, and the project's labels, from `GET /ui/api/labels`, with the forms that change them. |
| `GET /ui/new` | What is new: what each release of yw brought, the newest first, from the `CHANGELOG.md` the server was built with, and which release the server is. What is not released yet is left out. |
| `GET /ui/help` | Help: what its pages tell of, from the texts of [`docs/guide`](guide/README.md) the server was built with. |
| `GET /ui/help/{page}` | A page of the help, by the name of its file without the ending. An address that names none answers `404` with what `GET /ui/help` shows. |
| `GET /ui/questions` | Questions: what the viewer's runs ask, with the form that answers each turn, and which channels tell the viewer of a question. |
| `GET /ui/search` | Search: claims, pull requests, tickets in the queue, branches, areas, people, conversations and slots. |
| `POST /ui/login` | Opens a session for a pasted token, or keeps the browser's live one when the same token opened it, and answers `303` to the page `next` names in its query, or to `/ui/`; a refused token shows the form again, at the same address. With `mail` in place of `token`, it answers `200` with the form and one sentence that is the same for every address, and sends the link after that. A text that is no mail address is named so, and more than five requests in a row from one client address are answered `429`. |
| `POST /ui/logout` | Ends the session and answers `303` to `/ui/login?signed_out=1`, whose script drops what the tab kept for the person: the words they typed and did not send. |
| `POST /ui/project/keep` | Keeps a project that is to be deleted. |
| `POST /ui/items/{item}/takeover` | Takes over a silent claim of another member. |
| `POST /ui/inbox/read` | Marks conversations as read: the messages up to `through` in those of `threads` that the list of `tab` still shows, which is `people` or `dibs`, with the words `q` it was narrowed to. A message that came later stays unread, and so does a conversation that came to the list later or waits on another tab. Answers `303` to that list. |
| `POST /ui/news/read` | Marks news as read: the pieces whose event ids `events` names, 100 at most with commas between them, or everything up to `through`. Answers `303` to Inbox's News tab. |
| `POST /ui/threads/{thread}/messages` | Posts a reply to a conversation. |
| `POST /ui/threads/{thread}/messages/{message}/ack` | Acknowledges a message. |
| `POST /ui/questions/{item}/{run}/{turn}/answer` | Answers what a run of the viewer asked in that turn. |
| `POST /ui/questions/alerts/{kind}` | Turns the alerts of a channel, `telegram` or `email`, on or off for the viewer. |
| `POST /ui/candidates/{number}/approve` | Approves the proposal. |
| `POST /ui/candidates/{number}/decline` | Declines the proposal, which closes it. |
| `POST /ui/candidates/{number}/withdraw` | Takes the proposal back while its publication did not begin. |
| `POST /ui/candidates/{number}/give-up` | Gives up a publication of which nobody knows how it ended, which closes the proposal as failed. |
| `GET /ui/events/stream` | The project's log as server-sent events, as `GET /v1/events/stream` sends it to the signed-in member. When it opens, and every 10 seconds while nothing happens, it sends an event named `alive` in place of the comment. |
| `GET /ui/session` | `204` while the session lives, `401` once it ended. |
| `/ui/api/…` | What the scripts of the pages read and change the project through, described below. |
| `GET /ui/static/{hash}/{name}` | A file of the bundle: the stylesheet, the scripts, the fonts and the pictures of the help. Only the current `hash` serves; the file is cached for a year. |

The old addresses stay and lead to the screens that took their place, whether or not a session exists. All answer `308`:
`GET /ui/board` to `/ui/claims` (a `member` in its query becomes `who`; its other parameters are dropped),
`GET /ui/threads` to `/ui/inbox`, and `GET /ui/threads/{id}` to `/ui/inbox/{id}`. `GET /ui/board/fragment` no longer
exists.

**What an address keeps.** Each list keeps its state in the query, so an address reproduces the list and the selection,
and a value that does not read means the default. Kanban compares the names in `who` and the `area` as they are written,
so a value that matches nothing shows no cards; it leaves out what is no priority of `pri`, and shows every card when
nothing is left:

| Parameter | On | Meaning |
|---|---|---|
| `filter` | Claims | `all` (the default), `working`, `review`, `silent`, `held` (held over a week), `finished` (its ticket is finished) or `branch` (the recorded branch is named after another ticket, and is neither a pull request's head nor a branch the holder named). |
| `who` | Claims, Kanban | A member's handle: only that member's claims, and on Kanban the items they completed too. Kanban takes several with a comma between them (`alice,bob`), and `nobody` among them for what nobody holds. It also reads `me` (your claims) and `needs` (what waits for you), each of them alone: beside a name they are left out. |
| `q` | Claims, Queue, Areas, Inbox, Search | Words, each of which must occur in a row's text, whatever the case and the order; a leading `#` on a word is dropped. On Search, one number (`42` or `#42`) also brings the entries of that number first. |
| `q` | Kanban | A phrase that must occur, whatever the case, in a card's number, ticket, title or areas, or in the name of its holder or of who completed it. |
| `all` | Queue, Areas, Candidates | `1` lists every row. By default Queue lists the first 25 rows of each group, and Areas leaves out the free areas of a repository that declares more than 80; a `q` lists every match. Candidates lists the last 25 that closed by default, and the last 200 with `1`. |
| `kept_by` | Queue | A work item's local id: only the tickets that wait for an area the claim on that item holds. A narrowed list shows every row. |
| `area` | Queue, Kanban | An area as yw writes it (`api:billing`): on Queue, only the tickets whose area hints name it, and with `kept_by` a ticket must match both. On Kanban, only the cards that show it: the areas a claim holds, or the item's area hints when no claim holds any. |
| `pri` | Kanban | Priorities, `0` to `4`, with a comma between them (`0,1`): only the items of these. |
| `view` | Kanban | `list` shows the cards as rows under headings; anything else shows the columns. |
| `group` | Kanban | What the rows of the list stand under: `column` (the default), `area`, `person`, `priority` or `parent`. An item of several areas stands under each. |
| `sort` | Kanban | The order of the cards in a column, and of the rows under a heading: `queue` (the default), `priority`, `changed` (changed last first), `newest` (created last first) or `title`. By `queue` the rows are the open items as the queue has them, whoever holds them, then the finished ones; *Ready* stands in that order too, and every other column in its own. |
| `way` | Kanban | `back` turns the order around inside each column or heading. It means nothing with `sort=queue`. |
| `tab` | Inbox | `people` (the default), `grants` (grant requests waiting for the viewer's decision), `dibs` (what yw reported, one row per ticket) or `news` (what others did to the items the viewer follows). With a conversation selected and no `tab`, the list opens on the tab the conversation belongs to. |
| `slot` | any page | A slot's name: that slot is open in the rail. |
| `palette` | Search | `1`: the answer is the results alone, without the frame, with at most 5 hits per kind instead of 50. |

An address whose object is gone, or whose segment does not read as one, answers `404` with the whole page: the rail, the
list and an inspector that says what is gone. That covers a claim that ended, a ticket that is not in the queue, an area
the project does not declare, a proposal that is not kept any more, and a conversation that does not exist or that the
viewer may not read, which read the same. A claim that ended links to its ticket's place in the queue when it waits
there, and a ticket a claim holds to that claim.

**Forms.** A form posts the token of the session it was rendered for as `csrf`; one without it, or with another
session's, is answered `403` with a page that says the form expired. The sign-in form's `csrf` is the secret of its own
`dibs_login` cookie instead, and it also posts `token`.

| Form | Fields besides `csrf` | Answers |
|---|---|---|
| Take over (Claims, on another member's silent claim) | `reason` (optional: empty, yw writes the standing reason), `back` | `303` to `back`, one of the pages, and to `/ui/claims` for anything else. |
| Reply (Inbox) | `body`, `require_ack` (`1` asks every recipient to acknowledge) | `303` to the message in its conversation (`/ui/inbox/{thread}#m-{message}`). A text the rules refuse, an empty one, one over 16 KiB or one holding a NUL, answers `422` with the conversation and the reply kept in its form. |
| Send answer (Questions) | `choice-<n>` for each question that offers answers: the number of the one taken, or empty for the viewer's own words; `answer`: those words, left out only when every question has an answer taken | `303` to `/ui/questions`. |
| Save alerts (Questions) | `enabled` (`true`, or left out to turn them off) | `303` to `/ui/questions`. |
| Approve (Candidates) | `all` (`1` keeps the longer list of those that closed) | `303` to the proposal (`/ui/candidates/{number}`), as for the three below, which take `all` too. A refusal is that of the [API](#proposals-of-candidates). |
| Decline (Candidates) | `why`: 1 to 2000 characters | |
| Withdraw (Candidates) | `why` (optional) | When the publication began after the page was read, `409` and nothing is changed. |
| Give it up (Candidates) | `why`: 1 to 2000 characters; `outside`: that of the [proposal](#proposals-of-candidates) as the page showed it, as JSON | When the publication went on after the page was read, `409` and nothing is changed. |
| Mark all as read (Inbox, above the conversations of *People* and of *From yw*) | `tab` (`people` or `dibs`), `threads` (the conversations the list showed unread, their ids with commas between them), `through` (the last message to mark), `q` | `303` to `/ui/inbox` with that `tab` and `q`. Another tab, no `threads`, or a `through` that is no message id, is `422` `invalid_request`. |
| Acknowledge (Inbox, on a message that asks for it) | none | `303` to the message in its conversation; one given already changes nothing. |
| Keep the project (the notice of a project to be deleted) | `back` | `303` to `back`, one of the pages, and to `/ui/project` for anything else. |
| Sign out (the rail) | none | `303` to `/ui/login?signed_out=1`. |

Any other refusal of the service, such as a claim that went live again before its take-over, is shown in the frame of the
screen the form came from, with the service's reason and a way back, under the refusal's status.

**The scripts' requests.** The scripts of the pages speak JSON with the server under `/ui/api`: those of Kanban, Agents,
the project's page, Settings, the page that joins and the card of the first steps on Now, and on every page the list of
the texts the viewer saved. These routes serve the pages and may change with them; an integration uses `/v1`. They take the session cookie, never a bearer
token: a request without a live session is answered `401`. A request that changes anything also carries the page's form
token in the `x-form-token` header; without it, or with another session's, it is answered `403 form_expired`. A request
that changes nothing can name the member its page was drawn for in the `x-page-member` header, by the id the page has in
`data-member`: when somebody else signed in with the same browser since, it is answered `401`, and the page says that
its session ended.

| Route | Answers |
|---|---|
| `GET /ui/api/first-steps` | How far the viewer is on the way to their first run. `taken` lists the steps they took, in this order: `signed_in` (a client of theirs asked `GET /v1/me`), `listens` (a checkout of theirs listened for runs), `agent_ready` (one listened that has what opens a pull request and agents that can work) and `pull_request` (a run of theirs had one). A step taken stays taken. While `agent_ready` is not, `unready` names the `host` of a checkout that listens now and why no run there would come to a pull request (`because`): `{"lacks": "forge_tool"}` or `{"lacks": "forge_sign_in"}`, `{"no_agent": …}` with the reason in words, or `"untold"` from a `yw` that does not tell its agents; else it is `null`. |
| `GET /ui/api/kanban` | The board: the open items, those completed in the last 14 days, the latest 200 at most (`history_cut` is `true` when that limit was reached), and those completed earlier whose last check left a hold that still waits for a person, each with its column, its claim, the run that works or last worked under that claim (`run`: its key, `state`, `held_up`, `round`, `checks`, `pipeline`, `machine`, when it `started`, and how much it `changed`: `files`, `added` and `removed`, `null` when its machine did not say; or `null`), what holds it back, what the last check of its work came to (`qa`, or `null` when nobody recorded one: the `words` a page shows and their `tone`, `standing` as in the answer of `POST /v1/items/{id}/qa` and the `note` that says why it may not be so any more, the `commit` shortened to 7 characters, the `summary` as pieces of text, each with its `link` or `null`, who told it (`by`) and when (`at`), and the `hold` that waits for a person), its `place` in the queue (a number, whoever holds it: the smaller is sooner), when it was `created`, when it last `changed` (its newest event of those that are kept for good; what the machine of its claim reports by itself is no change), its pull requests (`pulls`, the one the work stands in first: an open one before a merged one, that before a closed one; each with `pr`, its name and where it leads, and its `state`: `open`, `merged` or `closed`), the item it is part of (`parent`) and how many of its subtasks are done (`subtasks`: `done` and `of`, or `null`), the names of its `labels`, and what a form needs (`forms`: areas, repositories, modules, environments, work types, severities, and the project's `labels` as `GET /v1/labels` answers them, whose colours the cards take). `taken` lists the areas a claim made here does not simply get, each with the `holder` and the `ticket` of the claim in its way: that claim holds the area (`way` is `held`), waits for it already (`waited`), or is a debt claim, so that a new one can take the area too and wait for it (`handed_over`). `hands_over` on an area that holds an item back is `true` in the last case. `forms.tracker` says which unclaimed items get an issue without anyone asking: all of them (`always`) or those of the listed `severities`; it is `null` in a project that writes to no tracker. `writable` is `false` in a project that moved to another server or is to be deleted. The `machine` of a run is its `id` and `host`; it is `null` for a run of another member and for one whose machine did not say which it is. The `pipeline` of a run is where it stands in its pipeline, as `PUT /v1/runs/{run}` takes it; every member sees it, and it is `null` for a run that follows the usual order. On an item nobody holds, `run` comes with its `runner`: the `holder` and whether it is the viewer (`mine`). It is a run that is being made ready, one whose answer waits to be read, or, while the hold of the last check waits for a person, the run that worked on the item last. |
| `GET /ui/api/kanban/items/{id}` | One item as its page shows it, with its fields as an edit reads them, its `labels` (each with its `name` and `colour`), whether the viewer follows it (`following`), what the last check of its work came to (`qa`, as on a card), all the files of it and of each note, each with its address (`href`) and whether the viewer may remove it (`may_remove`), the `digest` of its title, description, areas and own files, which a request to start a run names, and all its `runs`, the one started last first: each as on a card, `pipeline` and `machine` included, with its `holder`, the `name` its member gave it (or `null`), `started_at` and `ended_at`, the `story` of its change (as `PUT /v1/runs/{run}` takes it, with `more_checks` and `shared` always there, `why` `null` when none was told, and `pull` with its links; `null` when there is none or the viewer may not read it. A picture in its `views` has `width`, `height`, `commit` and either its `address` or why the server does not have it, `missing`: `awaited` (its machine did not send it yet), `no_room` or `old` (it was deleted at its date). `before` is `null` when there is none, and `after` without a picture is `{ "reason": "…" }`), and, when the viewer runs it (`mine`), `reason`, `spending`, `sessions`, `began` and `drift` (each as `PUT /v1/runs/{run}` takes it, `null` when its machine did not say), `session_names` (the names the viewer gave to those `sessions`, by their numbers: `{ "2": "Another try" }`; `null` when `sessions` is), `marks` (as in `GET /ui/api/runs`), the `note` the viewer wrote about it, and `steps`: `none` when its machine sent none, `kept`, or `removed` once they were deleted, or when the project moved here without them. For another member's run `sessions`, `began`, `drift`, `session_names`, `marks` and `note` are `null`. |
| `GET /ui/api/runs` | The managed runs, those that are over too. `whose` is `mine` (when it is left out) or `all`. `machine` is the id of a machine of the viewer's: only their own runs there are listed, also with `whose=all`, and any other text, the id of another member's machine too, finds none. `show` is `waits` (for a person: for an answer, for a decision on the pull request, or held up), `works`, `over` or `archived` (the viewer's own that they put away, also with `whose=all`); left out, it shows every run but those. `sort` is `changed` (the last report first, when it is left out), `started` (the last one first) or `name`; the runs the viewer pinned come first in each. `q` is 1 to 200 characters that the run's name or key, or the title, the reference or the `#` and id of an item it works on has, in capitals or not. `limit` is 1 to 500, 50 when it is left out. `runs`: each with its key (`run`), `holder`, whether it is the viewer's (`mine`), its `name` (or `null`), `state`, `held_up`, `round`, `checks` and `pipeline` as on a card, the first `item` it works on (`id`, `ticket`, `title`) and how many `more_items`, `started_at`, `reported_at` and, for a run of the viewer, `marks`: `pinned`, `archived`, `new` (it began to wait for them, or was over, after they last looked) and `turned`, the number of the report since which that is so; `null` for another member's. `more` says whether there are others, `new` how many of the viewer's own runs are new, whatever was asked for, `machine` the `id` and the `host` of the machine that was asked for (`null` when no run of the viewer works there), and `writable` is `false` in a project that moved to another server or is to be deleted. A value that breaks its rule is `invalid_request`. |
| `PATCH /ui/api/runs/{run}` | Changes what the viewer keeps of a run of theirs; what the body leaves out stays: `name` (one line of 1 to 80 characters, which every member reads), `note` (up to 4,000 characters, which only the viewer reads), `session_names` (names of sessions of the run by their numbers, `{ "2": "Another try" }`, each one line of 1 to 80 characters, which only the viewer reads), `pinned` and `archived`. An empty `name` or `note` takes it away, and so does an empty name of a session. Sessions that `session_names` leaves out keep their names. Answers `{}`. A run that is in the archive and goes on is out of it by itself. Refusals: `run_not_over` for `archived` on a run that is not over, `run_session_unknown` for the name of a session that the run does not have, `not_found` for another member's run, `invalid_request`. A refused change changes nothing. |
| `PUT /ui/api/runs/{run}/seen` | Says that the viewer saw their run: `{ "turned": 7 }`, the number from its `marks`. A run that turned to them again since stays `new`. Answers `{}`; another member's run is `not_found`. |
| `GET /ui/api/runs/{run}/steps` | What a run of the viewer did: its latest 100 steps, or those `after` or `before` a number (both at once, or a number above 9223372036854775807, are `invalid_request`), of the run's own agent or of the helper `agent` names. `session` narrows them to one session of the run, by its number, also together with `agent`; `more` and `helpers` are then of that session alone. A number outside 1 to 100 is `invalid_request`, and a session the run does not have has no steps. `more` says whether there are others on that side, `helpers` lists every helper by the name `agent` takes (`helper`), with its `role`, its `title`, how it ended (`end`, `null` until then) and `left`, `true` when its agent went on in another session before that was told, else left out, `ended` whether the run is over, `full` whether it did more than is kept, `removed` whether its steps are gone, `words` what the viewer said to the agent or to a reviewer and the run has not written down, or `null`: `key`, `text`, `said_at`, `taken`, which is `true` while it can no longer be changed, `pictures`, those that go with it, left out when there are none, `wish`, what the viewer asked for with it, left out when nothing, and `pictures_not_taken`, `true` when it waits because the yw that came for it does not take all that goes with it, its pictures or what its `wish` asks for, else left out; and `changed` how many times the run told what it changed, or `null` when nothing is kept of it: another number means that `GET /ui/api/runs/{run}/changes` has something new. Another member's run is `not_found`. |
| `GET /ui/api/runs/{run}/changes` | What a run of the viewer changed, as its machine sent it (`changes`), or `null` when nothing is kept of it. Another member's run is `not_found`. |
| `GET /ui/api/runs/{run}/reviewers` | What reviewers said at the lines of the open pull request of a run of the viewer, read from GitHub at each call with the token of the project's `reader`. `status` is `said`; `no_pull` when the run has none open; `not_read` when the project's `tracker` table does not name the repository, or the reader has no token yw can use; or `unanswered`: GitHub did not answer in 8 seconds, it told the token to wait, or fewer than 1,000 requests are left to the `reader`, which are for the server's own passes. `pr` names the pull request, or is `null`. `talks`: the conversations, the oldest first, each with `path`, `side` (`old` or `now`), `line` (where it stood when the conversation began, once the line is gone; `null` for one about the whole file), the `quote` of the line as it was then, whether it is `settled`, and its `comments`: `author` (`null` for an account that is gone), `text`, whether it was `cut`, `at` and `url`. `more` says whether GitHub has others. Another member's run is `not_found`. |
| `PUT /ui/api/runs/{run}/words`, `DELETE /ui/api/runs/{run}/words`, `PUT` and `DELETE /ui/api/runs/{run}/words/pictures/{key}` | What the same route under `/v1` answers. |
| `POST /ui/api/runs/{run}/asks` | Asks the machine of a run of the viewer's: `{ "want": "outputs", "part": { "number": 4, "place": "end" } }`, or `want` alone with `outputs`, `trees`, `open_tree`, `close_tree`, `files`, `conflicts` or `delete_work`. `files` can have a `sought` and `delete_work` a `loses`; what each means is under *Runs asked for in the browser*. Answers `201` with `ask`, the id its answer is read under. An ask for `files` goes to a checkout on the run's machine that names files, and one for `conflicts` or `delete_work` to one that has `begins_from`. Refusals: `nobody_listens` when no checkout listens on the run's machine, `files_unsupported` when none of those that do names files, `starts_unsupported` when none of them has `begins_from`, for `delete_work` `run_not_over` and `run_pull_open` (the pull request of the run, or the one it went on in, is open, also when it was opened again after the run ended), `not_found` for another member's run, `invalid_request`. |
| `GET /ui/api/runs/{run}/asks/{ask}` | `answer`: what the machine said, or `null` while it said nothing. `not_found` once the ask is a minute old. |
| `POST /ui/api/run-listeners/{checkout}/asks` | Asks a checkout of the viewer's that listens how its runs work: `{ "want": "read" }`; or to have them work otherwise: `{ "want": "change", "key": "…", "seen": "…", "wanted": { … } }`, as under *Runs asked for in the browser*; or for something that only the checkout opens: `{ "want": "sealed", "sealed": "…" }`, as under [Sealed asks](#sealed-asks); or for the names of its files: `{ "want": "files", "sought": "…" }`, where `sought` can be left out; or for what a run can begin from there: `{ "want": "starts", "search": "…" }`, where `search` can be left out; or about its candidates: `{ "want": "candidates", "candidates": { "do": "look" } }`, as under [Asks about candidates](#asks-about-candidates); or to listen no more: `{ "want": "end" }`. Each kind has its own fields and none of the others'. The body holds 768 KiB at most. Answers `201` with `ask`, the id its answer is read under. A `sealed` is placed also when the checkout takes no commands, which then says so itself. Refusals: `nobody_listens`, `run_setup_unsupported`, `files_unsupported`, `starts_unsupported`, `end_unsupported`, `candidates_unsupported`, `body_too_large`, and `invalid_request` with the `field`, which is `sealed` for a text that is no sealed one and repeats nothing of it. For a field of `wanted` that is `wanted.` and the way to it, such as `wanted.profiles.0.name`, and `why` says the reason alone. |
| `GET /ui/api/run-listeners/{checkout}/asks/{ask}` | `answer`: what the checkout said, or `null` while it said nothing. `not_found` once the ask is a minute old, and for another member's. |
| `GET /ui/api/candidates/published` | `published`: those of the candidates in `among` that were published, in order. `among` holds their whole ids with commas between them, 21 at most. With more, or with an id that cannot be read, the answer is `422`. |
| `GET /ui/api/run-control` | The viewer's own machines and what the viewer asked of them. `listeners`: the checkouts that listen, each with `listener` (what a request names it by), `machine`, `host`, `repository`, `room`, `resting`, `lacks`, `agents`, `pipelines`, `shows_setup`, whether it can be asked how its runs work, `takes_commands`, whether it opens [sealed asks](#sealed-asks) about what they execute, what their agents are given and the pool they work in, `names_files`, whether it can be asked for the names of its files, and `begins_from`, `ends_and_checks` and `keeps_candidates`, as its machine said them, `version`, that of its yw, `null` when that does not say, and `newer_version`, the one in `YW_LATEST_CLIENT` where that is newer, `null` otherwise. `agents`: the agents a run can be started with, first those of a run that names no profile, each with its `profile` (`null` for those), the `implementer` and the `reviewer` (`program`, `model`, `effort`), `unreviewed` and `why`, the reason when no run can work with them. It is empty when the machine does not say. With a `why`, `implementer`, `reviewer` and `unreviewed` are `null`. Without one, a `reviewer` that is `null` means that nobody reviews: `unreviewed` then says why a run that has a review cannot start, or is `null` when no run there has one. With a `reviewer`, `unreviewed` is `null`. `pipelines`, by name: each with its `name`, with the `title` of one a run can follow, or with `why` none can (the other of the two is `null`), and with `answer_only`, `true` for one whose runs open no pull request. It is empty when the machine does not say. `orders`, the latest first: each with `id`, `kind` (`start`, also for one that a checkout is given as `start_from`, `stop`, `resume`, `bring_in_base`, `publish`, `retarget`, `go_on_from`), `item`, `run` (`null` for a start that was not taken), `listener`, `host`, `placed_at`, `standing` and `why`: the reason of a refused one, or what holds up one that waits though its checkout listens; `null` otherwise. A `start` also has `asked`, what the viewer asked for: `base`, `profile`, `pipeline`, `branch` and `opens` as in the request, and `from`, a `pull` with its `pr`, the full name, and its `way`, or the key of a `run`. What they did not choose is left out, and so is what they agreed to. `asked` is `null` for any other kind. `standing` is `waiting`; `lapsed` when nobody took it in 12 hours; `taken`; `unheard` when its machine said nothing for 10 minutes after that; or `refused`. A request that was carried out is not listed. |
| `POST /ui/api/run-orders` | Asks a machine of the viewer's: `{ "kind": "start", "item": 42, "areas": ["web:orders"], "listener": "…", "seen": "…" }` with the `digest` of the item as the member read it in `seen` and, when it is not to start from the branch the machine's settings name, a `base`, for the agents of a profile its name in `profile`, and for a run that follows a pipeline of your choice its name in `pipeline`. `from`, `branch` and `opens` say where the run begins, what its branch is called and how its pull request opens; what they hold and what does not go together is under *Runs asked for in the browser*. What `agreed` leaves out is `false`. The other requests are `{ "kind": "stop", "run": "r-…" }`, or the same with `resume`, `bring_in_base` or `publish`; or `{ "kind": "retarget", "run": "r-…", "base": "release/2" }`, with `"moved": true` when the pull request goes there already; or `{ "kind": "go_on_from", "run": "r-…", "head": "…" }`. A field it does not know is refused. Answers `201` with `order`, as above. Refusals: `nobody_listens`, `run_profile_unknown` (the machine names no such profile), `run_pipeline_unknown` (the machine offers no such pipeline, or its description does not fit), `starts_unsupported` (what is asked needs `begins_from`, and the checkout listens without it), `run_order_open` (the same is asked already, the run is asked to stop, it is to do something else at its pull request first, or another run you asked for is still to begin in the pull request this one is to go on in), `run_over`, `run_not_waiting` (what `publish`, `retarget` and `go_on_from` ask is for a run that is `waiting_for_person`), `run_item_held` (somebody holds the item; your own claim is not in the way of a run that goes on in the pull request which that claim has in review, unless a run owns the claim), `run_at_work` (another run of yours is at work on the item, or in the pull request the run is to go on in), `run_waits_there` (another run of yours waits for you at that pull request), `run_item_changed` (the item says something else than what `seen` names), `item_closed`, `unknown_area`, `ambiguous_area`, `not_found` (also when the run to begin from is not one of yours), and `invalid_request` with the `field`, such as `base` for a text that is no name of a branch or for a `base` beside a `from`. |
| `DELETE /ui/api/run-orders/{id}` | Takes a request back, or puts away one that came to nothing. `run_order_taken` while its machine carries it out. |
| `GET /ui/api/texts`, `PUT` and `DELETE /ui/api/texts/{name}` | What the same route under `/v1` answers (see [Saved texts](#saved-texts)). A page asks for the texts when the viewer types `@` in a field of several lines, unless it read them in the last 30 seconds and its tab was in sight since. Settings reads them when it opens, when its tab is shown again and after each change. |
| `GET /ui/api/me/mail` | The viewer's mail address: as the `email` channel of [`GET /v1/me/notify`](#outside-channels), with `offered` saying whether members can sign in by mail here, `signs_in`, whether a link sent to the address signs them in, and `may_change`, whether they signed in within the last 15 minutes. |
| `PUT /ui/api/me/mail`, `POST /ui/api/me/mail/confirm`, `PUT /ui/api/me/mail/signs-in`, `DELETE /ui/api/me/mail` | Set the address (`{ "address": "bob@example.com" }`), confirm it (`{ "code": "K7QM2XPN4R" }`), allow a link sent there to sign the viewer in (`{ "signs_in": true, "address": "bob@example.com" }`, with the address the viewer was shown) or take that back (`{ "signs_in": false }`), and remove it. Each answers what the `GET` does, and refuses as the routes of the channel do; a code is tried on the mail address alone. To set and to allow also need a sign-in within the last 15 minutes: `sign_in_again` (`403`). `no_confirmed_address` (`409`) is for allowing an address that is not confirmed, and `address_changed` (`409`) for one that another address took the place of. |
| `GET`, `PUT` and `DELETE /ui/api/labels` | What the same route under `/v1` answers (see [Labels](#labels)). Settings reads them when it opens, when its tab is shown again, and after each `label_changed`, `item_created` and `item_changed`, as the last two can change how many items have one; the board has them in `forms`. |
| `GET /ui/api/project` | The project as its page draws it: `slug`, `name`, `colour`, `role` (the viewer's), `members` and `integrations` (each a member with `since`), `closed` (`null`, or as `POST /v1/admin/project/keep` answers it, with `{ "ends": { "at", "by" } }` for a project to be deleted), `may` (`administer`, `make_projects`), `has_mail`, and `invitations`, which is `null` for anybody but an admin. |
| `PATCH /ui/api/project`, `POST /ui/api/project/keep`, `GET /ui/api/project/items.csv` and `items.json`, `POST /ui/api/projects` | What `PATCH /v1/admin/project`, `POST /v1/admin/project/keep`, `GET /v1/project/items.csv` and `items.json`, and `POST /v1/projects` answer. |
| `POST /ui/api/project/members`, `PATCH` and `DELETE /ui/api/project/members/{handle}`, `GET …/holdings`, `POST …/tokens`, `GET` and `POST /ui/api/project/invitations`, `DELETE /ui/api/project/invitations/{id}` | What the same route under `/v1/admin` answers. |
| `GET /ui/api/project/ending` | What goes with the project, for an admin about to delete it: `people`, `items`, `runs_at_work`, `unsent_writes` (to the tracker) and `days`, how long it can be kept. |
| `POST /ui/api/project/end` | Begins the deletion: `{ "slug": "widgets" }`, the slug as the admin typed it; `slug_differs` for another one. Answers `closed` as above. A project that is to be deleted already keeps its time. |
| `POST /ui/api/session` | Signs the browser in as the member of `{ "token": "yw_…" }` in place of the viewer, answers `{ "member": 9 }` and sets the cookie. `token_signs_nobody_in` (`422`) and `forbidden`, for an integration's, leave the viewer signed in. |
| `POST /ui/api/items/{id}/claim` | Claims the item for a person, with `areas` alone in the body. The server keeps one session for the member's browser and claims from it. |
| `POST /ui/api/threads` | Writes to one member about an item: `{ "item": 42, "to": "bob", "subject": "…", "body": "…", "key": "…" }`. Answers and refuses as `POST /v1/threads`; `item` and `to` are required. |
| `POST /ui/api/items`, `PATCH /ui/api/items/{id}`, `POST /ui/api/items/{id}/move`, `…/dependencies`, `…/links`, `…/holds`, `…/notes`, `…/stage`, `…/drop`, `…/release`, `…/review`, `…/review/drop`, `DELETE /ui/api/items/{id}/holds/{hold}`, `…/dependencies`, `…/links`, `PATCH` and `DELETE /ui/api/items/{id}/notes/{note}`, `PUT` and `DELETE …/notes/{note}/reactions/{reaction}` and `…/follow`, `POST …/files` and `DELETE …/files/{file}` | What the same route under `/v1` answers: the body, the refusals and the statuses are the same. |

The page that joins and the page that signs in with a ticket have two routes each. They need no session but the cookie
and the form token of their page, in `x-form-token`, and take 8 KiB at most.

A link that was used, withdrawn, is too old or was never made is
`404 invitation_gone`, the same for each, and counts among the failed attempts of the address (see
[Authentication](#authentication)). An open invitation into a project that is to be deleted is `409 project_ends`, and
into one that moved `409 project_moved`; these two do not count.

| Route | Answers |
|---|---|
| `POST /ui/api/join/look` | What the link of `{ "secret": "yw_…" }` leads into: `project` (`slug`, `name`, `colour`), `by` (`handle`, `name`), `role`, `expires_at` and `signed_in`, whom this browser is signed in as (`member`, the id; `handle`; `project`; `null` for nobody). It uses nothing up. |
| `POST /ui/api/join` | Makes the person a member: `{ "secret", "handle", "display_name", "key", "signs_out" }`. `key` is a secret of the page, by which the same request sent again within 10 minutes answers the same member with another token. `signs_out` is `{ "handle", "project" }`: whom the person agrees to sign out of this browser, as `signed_in` named them, or `null`. While somebody else is signed in, the answer is `signed_in_already` (`409`, details: `signed_in`, as above); whoever joined with this link needs no such word. Answers `201` with `member`, `token` (in this answer only) and `is_signed_in`, whether the browser is signed in as them now. Refusals: `handle_taken`, `invalid_request`. |

A ticket that was used, replaced by a newer one, is too old, was never issued, or that signs nobody in any more is
`404 ticket_gone`, the same for each, and counts among the failed attempts of the address too.

| Route | Answers |
|---|---|
| `POST /ui/api/enter/look` | What `{ "ticket": "yw_…" }` does: `by`, `terminal` or `mail`, where its link came from; `members`, whom it signs in, each with `member` (the id), `handle`, `name` and `project`; and `signed_in`. `project` and `signed_in` are as for a link of an invitation. A link sent by mail names several members when the address is theirs in several projects. It uses nothing up. |
| `POST /ui/api/enter` | Signs the browser in: `{ "ticket", "member", "project", "signs_out" }`, with the id and the project's slug of one of the `members`, and `signs_out` as above. A member whom the ticket signs in no longer is `ticket_gone`, and the ticket stays as it is. While another member is signed in whom it does not name, the answer is `signed_in_already` (`409`, details: `signed_in`), and the ticket stays as it is. Answers `{ "member": 9 }` and sets the cookie. The session is one of the token that asked for the ticket, or with a link sent by mail of the member's newest token, so it ends when that token is replaced or revoked. |

**The stream and the session check.** The pages follow `GET /ui/events/stream` from the position they were rendered at,
which the service reads before it reads what the page shows. A stream that brings nothing for 15 seconds, not even an
`alive`, is closed and opened anew. A page's script asks `GET /ui/session?after=<cursor>` when its stream is refused:
`204` while the session lives, `401` once it ended, and `410 cursor_expired` with `details.latest` when the retention
removed events after its cursor, so the page reads its state again and follows the stream from `latest`. A script also
records the browser's offset from UTC in the `dibs_tz` cookie, so that *Today* on Now starts at the viewer's midnight;
UTC's is used without it. Two more cookies hold what a person chose in Settings, so that a page comes right from its
first frame, the sign-in page too: `yw_theme` is `light` or `dark`, and `yw_rail` is `folded`. Any other value counts as
none: the colours of the system, and the whole rail.

**The language.** The pages come in English or in Ukrainian, and so do the sentences of a refusal under `/ui`. The first
of these that names one of the two decides: the `Yw-Language` header, with which an open page asks in its own language
whatever was chosen since; the `yw_language` cookie, `en` or `uk`, which holds what the person chose in Settings; the
browser's `Accept-Language`, by its weights. English is the answer when none does. The help, what is new, the reasons
that yw writes into a history and what people and agents wrote stay as they are.

**What the scripts ask for by themselves.** The steps of a run come by no event: while a window shows them, or
the Agents screen an agent at work, the script asks for new ones every 2 to 10 seconds, and not while the tab is hidden.
When the run is over it goes on for about 15 seconds after the last step it read, because the last steps may come after
the end. While a window shows what the programs of a run printed, the script asks the run's machine for more every 2
seconds as long as the program shown works, and every 5 seconds while the run does; while a worktree is opened or
removed, every second. While somebody looks at the worktree the run works in, it asks every 10 seconds whether that is
still there. It looks for each answer twice a second while the tab is seen, and after an ask that came to nothing it
asks again 10 seconds later. No event tells of the viewer's machines either. The board reads `GET /ui/api/run-control`
whenever it reads itself, and so does the Agents screen, in both of its views. It asks again every 3 to 10 seconds while
a request waits or is carried out, while a form is open that starts, stops or resumes a run, and after a read that
failed. While a run of the viewer is at work and none of these holds, it asks every 10 seconds, to learn that the run
lost its process. The settings ask every 3 to 10 seconds. None of them asks while the tab is hidden. While the settings
wait for a machine to say how its runs work or what they execute, or to change it, they look for the answer as a window
does. A field that offers files when the viewer types `@` in it makes any page read `GET /ui/api/run-control`, every 10
seconds at most, and ask one of those machines for `files`: one ask at a time, for all of them first, and with a
`sought` from the third letter on when these were not `whole`. An answer serves for a minute.

**The scripts.** The scripts enhance pages that work without them; only the Kanban board, the agents' page, the
project's page, the settings and the page that joins are drawn by their own. The first two read the board again after
each change and each burst of events; the agents' page reads `GET /ui/api/runs` too, and in its list of runs that alone.
What a member keeps of their runs is told by no event, so that list is also read when the tab is shown again. The
project's page is read again after an event about its people, its invitations, its look or its deletion. The settings
ask for the viewer's machines and saved texts and for the project's labels, the labels again after each change of one.
On the other screens the scripts fetch a page of this service and swap its named regions (`data-region`: `rail`,
`standing`, which holds the notice above the list, `list`, `inspector`, `results`) into the page shown, and read nothing
else out of an answer but whose page it is. On every page a script also asks `GET /ui/api/texts` when the viewer types
`@` in a field of several lines. A click on a link that selects an object loads the page at its address and swaps the
inspector in place; the address goes into the browser's history, and `Escape` closes the inspector. After an event of a
kind the screen shows, the screen fetches its own address again, once per burst of events and not while the tab is
hidden. A region the person is writing in is left as it is and a banner offers a reload, and a conversation follows the
stream by itself. The search palette asks `GET /ui/search?q=…&palette=1` after a pause in the typing; what it can do
beside finding, the page's script knows itself. That answer has no frame, so its results name the member in
`data-member` as the frame of a page does. An answer that is not the page of a live session, such as the sign-in page,
never reaches the page, and neither does one drawn for another member who signed in with the same browser since: the
script shows that the session ended instead. An answer that names no member is not shown either.
