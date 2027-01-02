//! One row or more for a project in every table of the schema, written as SQL.

/// A project's rows. `{p}` stands for the project's id and `~n` for the id `n` above the first id
/// the project uses, so two projects of one database share no id. Between them, the rows of a
/// table fill every column that may be empty and move every column off its default, so that a
/// column left behind shows.
///
/// The two pieces of evidence are of one moment, and so are the two reactions. They and the links
/// are stored in an order that no index of their tables has.
const ROWS: &str = r#"
INSERT INTO projects (id, slug, created_at) VALUES ({p}, 'project-{p}', 1000);
INSERT INTO settings VALUES ({p}, '{"of":{p}}');
INSERT INTO members VALUES
    ({p}, ~11, 'alice', 'Alice', 'alice-gh', 'admin', 1001, NULL),
    ({p}, ~12, 'bob', 'Bob', NULL, 'member', 1002, 1900);
INSERT INTO tokens (hash, project_id, prefix, member_id, created_at, revoked_at, again_key) VALUES
    ('hash-{p}-a', {p}, 'yw_a', ~11, 1003, NULL, 'key-{p}'),
    ('hash-{p}-b', {p}, 'yw_b', ~12, 1004, 1901, NULL);
INSERT INTO invitations VALUES
    ({p}, ~95, 'secret-{p}-a', 'member', ~11, 1150, 2150, 1150, 'erin@example.com', NULL, NULL),
    ({p}, ~96, 'secret-{p}-b', 'admin', ~11, 1151, 2151, NULL, NULL, 1152, ~12);
INSERT INTO candidate_proposals VALUES
    ({p}, ~97, 'candidate-a', 'production', '{"name":"release"}', ~11, 1160, ~81, 'publishing', ~12,
        1161, 'The tag is there', 1162, 'run 12', NULL, NULL, NULL, 'process-1', ~11, 'alice-mac', 1163,
        1164),
    ({p}, ~98, 'candidate-b', 'staging', '{"name":"trial"}', ~12, 1165, NULL, 'declined', NULL, NULL,
        NULL, NULL, NULL, ~11, 1166, '{"kind":"declined","why":"Not on Friday"}', NULL, NULL, NULL, NULL,
        NULL);
INSERT INTO documents VALUES
    ({p}, ~71, 'Plans/Fees.md', 'plans/fees.md', 'fees.md', 'note', ~74, NULL),
    ({p}, ~72, 'chart.png', 'chart.png', 'chart.png', 'file', ~75, 1172);
INSERT INTO document_paths VALUES ({p}, ~71, 'fees.md', 'Fees.md', 'fees.md', ~12, ~74, 1);
INSERT INTO document_links_left VALUES ({p}, ~72, ~71, 'fees.md');
INSERT INTO document_versions VALUES
    ({p}, ~73, ~71, 1, 'Fees.md', '[{"member":~11}]', 'r-archive', '{"kind":"written"}', 1170,
        'digest-a', 9, 1),
    ({p}, ~74, ~71, 2, 'Plans/Fees.md', '[{"name":"Erin"}]', NULL, '{"kind":"moved"}', 1171, 'digest-a',
        9, 0),
    ({p}, ~75, ~72, 1, 'chart.png', '[]', NULL, '{"kind":"removed"}', 1172, 'digest-b', 4, 0);
INSERT INTO document_texts VALUES
    ({p}, ~71, 1, 0, NULL, x'0100'),
    ({p}, ~71, 2, 1, 'Ten days.', NULL);
INSERT INTO document_files VALUES ({p}, 'digest-b', 4, x'89504e47');
INSERT INTO document_conflicts VALUES
    ({p}, ~76, ~71, ~73, ~74, '[{"member":~12}]', 'r-archive', 1173, '{"kind":"file"}', NULL, NULL, NULL),
    ({p}, ~77, ~71, ~73, ~74, '[]', NULL, 1174, NULL, 'taken', ~11, 1175);
INSERT INTO document_live VALUES ({p}, ~71, 501, ~74, 2, 502, x'0200');
INSERT INTO document_live_edits VALUES ({p}, ~71, 3, ~12, 1176, x'0201');
INSERT INTO document_sendings VALUES ({p}, ~12, 'key-71', 'digest-c', ~71, ~74, '[~76]');
INSERT INTO statement_checks VALUES
    ({p}, ~78, ~71, 'digest-d', ~73, ~12, 'r-archive', 1177, 'Read it', '[{"written":"src/fees.rs"}]', '[]', 1178,
        '{"api":"abc1"}'),
    ({p}, ~79, ~71, 'digest-e', ~74, ~11, NULL, 1179, NULL, '[{"written":"src/fees.rs"}]', '["fee"]', NULL, NULL);
INSERT INTO statement_sendings VALUES ({p}, ~12, 'key-78', 'digest-f', ~78);
INSERT INTO statement_addresses VALUES ({p}, ~71, 'api', 'fee', 'src/fees.rs', 'fee', 'abc1');
INSERT INTO member_calls VALUES ({p}, ~11, 1905);
INSERT INTO items (project_id, id, external_ref, title, status, repo, remote, created_by,
    created_at, priority, areas_hint, source_status, closed, source, severity, module,
    environment, work_type, summary, rank, stage, import_key, tracker_author, parent) VALUES
    ({p}, ~51, 'acme/widgets#42', 'Sort the results', 'open', 'acme/widgets', NULL, ~11, 1010, 0,
        '["search"]', 'Todo', 0, 'github', 'major', 'search', 'production', 'bug', 'By date.', 'm',
        'claimed', 'key-51', 'carol', NULL),
    ({p}, ~52, NULL, 'Round the totals', 'done', NULL, 'example.com/acme/billing', ~12, 1011, 2,
        '[]', NULL, 1, NULL, NULL, NULL, NULL, NULL, '', 'n', 'closed', NULL, NULL, ~51),
    ({p}, ~53, NULL, 'Page the results', 'open', NULL, NULL, ~11, 1012, 2, '[]', NULL, 0, NULL,
        NULL, NULL, NULL, NULL, '', 'p', 'open', NULL, NULL, NULL);
INSERT INTO dependencies VALUES ({p}, ~53, ~51, 'declared');
INSERT INTO item_holds (project_id, id, item_id, kind, text, set_by, set_at, source_key) VALUES
    ({p}, ~61, ~53, '{"kind":"until_item","item":~51}', 'After the sort', ~11, 1020, 'key-61'),
    ({p}, ~63, ~53, '{"kind":"needs_person"}', 'Which order?', ~11, 1020,
        char(31) || printf('run-question:%d:%d:r-archive:1', ~11, ~53));
INSERT INTO item_qa VALUES
    ({p}, ~51, 'blocked', '3f2a91c', 'Two pages, one order', 'Which order?', ~63, ~12, 1021, 1),
    ({p}, ~52, 'passed', NULL, 'The totals agree', NULL, NULL, ~11, 1022, 0);
INSERT INTO labels VALUES ({p}, 'bug', 'red'), ({p}, 'needs design', 'gray');
INSERT INTO item_labels VALUES ({p}, ~51, 'needs design'), ({p}, ~51, 'bug'), ({p}, ~52, 'bug');
INSERT INTO item_notes VALUES
    ({p}, ~62, ~51, ~11, 1021, 'Seen on two pages', 1, 'key-62', 'carol', 1025);
INSERT INTO note_reactions VALUES
    ({p}, ~62, ~12, 'looking', 1026),
    ({p}, ~62, ~11, 'agree', 1026);
INSERT INTO item_files VALUES
    ({p}, ~65, ~51, 'note', ~62, 'sort.png', 'png', 4, ~11, 1027, 'key-65'),
    ({p}, ~66, ~51, 'draft', NULL, 'later.txt', 'text', 5, ~12, 1028, 'key-66');
INSERT INTO file_contents VALUES
    ({p}, ~65, x'89504e47'),
    ({p}, ~66, CAST('later' AS BLOB));
INSERT INTO item_evidence VALUES
    ({p}, ~51, ~11, 1022, 'The second page repeats the first', 'b'),
    ({p}, ~51, ~12, 1022, 'The log names no sort', 'a');
INSERT INTO item_links VALUES
    ({p}, ~51, ~53, 'sibling', ~11, 1023),
    ({p}, ~51, ~52, 'differs', ~12, 1024);
INSERT INTO sessions VALUES
    ({p}, ~21, ~11, 'desktop', 'laptop', 'agent', 1, 1900, NULL),
    ({p}, ~22, ~12, 'desktop', 'desk', 'agent', 0, 1800, 1810);
INSERT INTO session_checkouts VALUES
    ({p}, ~21, ~11, '0123456789abcdef0123456789abcdef', 1030);
INSERT INTO claims (project_id, item_id, member_id, session_id, host, areas, claimed_at,
    renewed_at, last_seen, wide_areas, wide_reason, review_prs, review_since, review_more,
    branches, kind, gained_areas, area_clocks, run, review_reckoned) VALUES
    ({p}, ~51, ~11, ~21, 'desktop', '["search"]', 1040, 1041, 1042, '["billing"]',
        'One query', '["acme/widgets#43"]', 1043, 1, '{"acme/widgets":"sort"}', 'debt',
        '["paging"]', '{"search":1044}', 'r-000000000001', 1);
INSERT INTO claim_pending VALUES ({p}, 'billing', ~51, ~52, 1045, 1046, ~31);
INSERT INTO threads VALUES
    ({p}, ~31, 'The sort', ~51, ~11, 0, 1050, 'key-31'),
    ({p}, ~32, 'The week', NULL, NULL, 1, 1051, NULL);
INSERT INTO thread_recipients VALUES ({p}, ~31, ~12);
INSERT INTO messages VALUES
    ({p}, ~41, ~31, ~11, 'alice', 'May I take billing?', 1052, 'urgent', 1, 'key-41'),
    ({p}, ~42, ~31, ~12, 'bob', 'Yes.', 1053, 'normal', 0, NULL);
INSERT INTO reads VALUES ({p}, ~12, ~41, 1054);
INSERT INTO acks VALUES ({p}, ~41, ~12, 1055);
INSERT INTO raised_messages VALUES ({p}, ~41, ~12, 1056);
INSERT INTO message_deliveries VALUES ({p}, ~12, 'message:41', ~22, 1057);
INSERT INTO claim_threads VALUES ({p}, ~31, ~51, ~11, 1040, 1058);
INSERT INTO escalations VALUES
    ({p}, ~41, ~31, '{"area":"billing"}', ~11, '["bob"]', 1060, 1, '["alice"]');
INSERT INTO wide_asks (project_id, message_id, item_id, from_id, to_id, areas, dibs_acked_at,
    dibs_acked_because, settled_at, left_to_holder) VALUES
    ({p}, ~41, ~51, ~11, ~12, '["billing"]', 1061, 'idle', NULL, 0),
    ({p}, ~42, ~51, ~11, ~12, '["paging"]', NULL, NULL, 1062, 1);
INSERT INTO grant_asks VALUES
    ({p}, ~41, ~11, ~51, 'acme/widgets', 'billing', ~12, 1063, 1);
INSERT INTO grants VALUES
    ({p}, ~71, ~51, 'acme/widgets', 'billing', ~12, ~11, 1064, 'idle');
INSERT INTO grant_blocks VALUES ({p}, ~11, ~51, 1040, ~12, ~52, 1065, 'billing', 1066);
INSERT INTO events VALUES
    (~1, {p}, 'member_added', '{"member":~11}', 1070, 1),
    (~2, {p}, 'item_created', '{"item":~51}', 1071, 0),
    (~3, {p}, 'item_changed', '{"item":~51}', 1072, 0);
DELETE FROM events WHERE id = ~3;
INSERT INTO event_items VALUES ({p}, ~51, ~2, 1, ~11);
INSERT INTO events_pruned VALUES ({p}, ~3);
INSERT INTO item_followers VALUES
    ({p}, ~11, ~51, 1, ~1),
    ({p}, ~12, ~51, 0, NULL);
INSERT INTO news_read VALUES ({p}, ~11, ~1);
INSERT INTO news_opened VALUES ({p}, ~11, ~2);
INSERT INTO saved_texts VALUES
    ({p}, ~11, 'bug-report', 'Steps, expected, actual'),
    ({p}, ~12, 'tests', 'Say which tests you ran.');
INSERT INTO first_steps VALUES
    ({p}, ~11, 'signed_in'),
    ({p}, ~12, 'listens');
INSERT INTO footprints VALUES
    ({p}, ~51, 'acme/widgets', 'sort', 'main', 'abc1', 1080, 1, 2, '{"files":2}', 3, 1);
INSERT INTO footprint_paths VALUES
    ({p}, ~51, 'acme/widgets', 'src/sort.rs'),
    ({p}, ~51, 'acme/widgets', 'src/page.rs');
INSERT INTO shared_paths VALUES ({p}, ~51, 'acme/widgets', 'Cargo.lock');
INSERT INTO overlaps VALUES
    ({p}, 'o-1', 'same_file', 'acme/widgets#43', 1081, '["src/sort.rs"]', ~51, 'older');
INSERT INTO overlap_items VALUES ({p}, 'o-1', ~51), ({p}, 'o-1', ~52);
INSERT INTO pr_states VALUES ({p}, 'acme/widgets#43', 1, 1082);
INSERT INTO hook_reports VALUES
    ({p}, '2026-03-02', ~11, '0123456789abcdef0123456789abcdef', 'desktop', '{"edit":3}', '[4]');
INSERT INTO slot_holds VALUES
    ({p}, 'staging', ~11, ~21, 'desktop', 'A look', ~51, 'run', 7, NULL, NULL, 1090, 1091,
        1092, 1093),
    ({p}, 'preview', ~12, ~22, 'desktop', 'A deploy', NULL, 'until_run', NULL, 'deploy',
        'abc1', 1094, 1095, 1096, NULL);
INSERT INTO slot_offers VALUES ({p}, 'demo', ~12, 'A demo', 1097);
INSERT INTO slot_waiters VALUES ({p}, ~81, 'staging', ~12, 'A check', 1098, 1099);
INSERT INTO worktree_holds VALUES
    ({p}, ~11, '0123456789abcdef0123456789abcdef', 'pool', 'one', ~21, 'helper', 'desktop',
        'The sort', ~51, 1100, 1101, 1);
INSERT INTO runs VALUES
    ({p}, 'r-0123456789ab', ~11, 4, 'failed', 1, 2, 3, 4, 'The disk is full', 1102, 1103, 1104, 1, 2,
        1, 'fedcba9876543210fedcba9876543210', 'desktop',
        '{"fixes":4}', '{"title":"Round the bill"}', '{"name":"bug"}', 3, '{"current":1}',
        '{"profile":"fast"}', '{"unpublished":true}');
INSERT INTO run_marks VALUES
    ({p}, 'r-0123456789ab', 'The first try', 'Ask Bob about the fee.', 1, 3, 2,
        '{"1":"The rounding"}');
INSERT INTO run_listeners VALUES
    ({p}, ~11, '0123456789abcdef0123456789abcdef', 'fedcba9876543210fedcba9876543210', 'desktop',
        'default', 3, '["r-0123456789ab"]', 1107, '["forge_tool"]',
        '{"usual":{"unready":"None is installed"},"profiles":{}}', '{"plan":"unfit"}', 1, 1, 1, 1, 1,
        '0.9.1', '["plan"]', 1);
INSERT INTO run_orders VALUES
    (~1, {p}, ~11, '0123456789abcdef0123456789abcdef', 'desktop', 'stop', NULL, 'r-0123456789ab',
        '[]', NULL, 1108, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL,
        NULL);
INSERT INTO run_steps VALUES
    ({p}, 'r-0123456789ab', 1, 1106, NULL, NULL, '{"kind":"lost"}', 1, 4);
INSERT INTO run_words VALUES
    ({p}, 'r-0123456789ab', 'w-1', 'Keep the old button.', 1109, NULL, NULL, 1110,
        '{"new_session":true}');
INSERT INTO run_word_pictures VALUES
    ({p}, 'r-0123456789ab', 'p-1', 'cart.png', 'png', 3, 1109, 'w-1', 0, X'0A0B0C');
INSERT INTO run_changes VALUES
    ({p}, 'r-0123456789ab', 4, 1, 2, 3, '{}');
INSERT INTO run_pictures VALUES
    ({p}, 'r-0123456789ab', 'aa', 3, 8, 6, 1120, NULL, X'0A0B0C');
INSERT INTO run_items VALUES ({p}, 'r-0123456789ab', 0, ~51, 1105);
INSERT INTO tracker_tokens VALUES
    ({p}, ~11, X'0102030405060708', X'0A0B', X'0C0D{p}', 'alice-gh', 'repo', 1110, 1111, 1112,
        'refused');
INSERT INTO tracker_token_state VALUES ({p}, ~11, 1113, 2, 4000, 1114, 4500, 1115);
INSERT INTO tracker_writes VALUES (~1, {p}, ~11, 1116), (~2, {p}, ~11, 1117);
INSERT INTO tracker_rows VALUES ({p}, ~51, 'Doing', '{"size":"S"}', 1118, 1);
INSERT INTO tracker_pulls VALUES
    ({p}, 'acme/widgets', 43, ~51, 'abc2', 'etag-1', NULL),
    ({p}, 'acme/widgets', 44, ~52, NULL, NULL, 1119);
INSERT INTO tracker_actions VALUES
    (~1, {p}, ~51, NULL, NULL, NULL, ~11, 'comment', '{"body":"Sorted"}', 'alice-gh', 'failed', 3,
        1120, 'Not found', NULL, 4, 1121, 1122),
    (~2, {p}, NULL, 'acme/widgets', 42, 'comment-1', NULL, 'comment', '{"body":"Merged"}', NULL,
        'done', 1, NULL, NULL, 'acme/widgets#42', 2, 1123, 1124);
INSERT INTO tracker_cursors VALUES
    ({p}, 'issues', 'cursor-1', 1125),
    ({p}, 'comments', '1126', 1127),
    ({p}, 'pulls', '~2', 1128);
INSERT INTO tracker_passes VALUES
    ({p}, 'ingest', 1126, 1127, 'reader_allowance', 1128, '2026-03-02T09:00:00Z', '["board"]');
INSERT INTO tracker_deployments VALUES
    ({p}, 'acme/widgets', 9, 'production', 'abc2', 1130, 'succeeded', 'etag-2');
INSERT INTO tracker_commit_checks VALUES ({p}, 'acme/widgets', 'abc1', 'abc2', 1);
INSERT INTO tracker_reached VALUES ({p}, 'acme/widgets', 'abc2', 'production', 1131);
INSERT INTO tracker_forge_repos VALUES ({p}, 'acme/widgets', 'main', 'etag-3');
INSERT INTO tracker_forge_commits VALUES ({p}, 'abc2', 'acme/widgets', 'abc2ffff');
INSERT INTO tracker_forge_comparisons VALUES ({p}, 'acme/widgets', 'main', 'sort', 'etag-4');
INSERT INTO tracker_forge_statuses VALUES
    ({p}, 'acme/widgets', 'abc2', 'yw/claims', 'success', 'No overlap', 1132);
INSERT INTO tracker_forge_pulls VALUES
    ({p}, 'acme/widgets', 43, 'merged', 1133, 1134, 'alice-gh', 'sort', 'acme/widgets', 'abc1',
        'main', 'etag-5', 'merged', 1, 0, 1, 'Sort the results (#42)');
INSERT INTO item_text (project_id, item_id, title, summary, notes) VALUES
    ({p}, ~51, 'Sort the results', 'By date.', 'Seen on two pages');
INSERT INTO item_vectors VALUES ({p}, ~51, 'a-model', '1', X'00000000');
INSERT INTO search_cursors VALUES ({p}, ~2);
INSERT INTO ui_sessions VALUES ('ui-{p}', {p}, ~11, 'hash-{p}-a', 9000, 8000);
INSERT INTO notify_channels VALUES
    ({p}, ~11, 'email', 'confirmed', 'alice@example.com', NULL, NULL, NULL, 1140, NULL, 1141, 1);
INSERT INTO notify_code_clock VALUES ({p}, ~11, 'email', 1142);
INSERT INTO run_question_opt_ins VALUES ({p}, ~11, 'email');
INSERT INTO run_question_deliveries VALUES ({p}, ~11, ~63, 'email', 1140, 1, 1143, 1, NULL, NULL);
INSERT INTO notifications VALUES ({p}, ~91, ~12, 'message:41', ~31, 1143, 'pending', NULL);
INSERT INTO notification_sends VALUES
    ({p}, ~91, 'email', 'pending', 0, 1144, NULL, NULL, NULL);
"#;

/// The SQL that stores the project `project` with a row or more in every table, its ids counted
/// from `first`.
pub fn of_project(project: i64, first: i64) -> String {
    let mut pieces = ROWS.split('~');
    let mut sql = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        let digits = piece
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(piece.len());
        let (id, rest) = piece.split_at(digits);
        sql.push_str(&(first + id.parse::<i64>().unwrap()).to_string());
        sql.push_str(rest);
    }
    sql.replace("{p}", &project.to_string())
}
