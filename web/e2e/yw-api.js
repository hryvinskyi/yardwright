// @ts-check
/**
 * The server's JSON API as the cases use it: apply settings, among them the project's own
 * repository and areas; make a link that signs a browser in; start a conversation and post a message as a member, each
 * optionally raised in importance or asking to be acknowledged; acknowledge a message; import
 * items as an integration does; open a session and claim an item from it, or give areas of a
 * claim up; search the items; record a pull request on a claim; send a session's heartbeat from a
 * checkout on a branch; report what a claim's branch changes as an integration does; take a slot; hold
 * an item back and complete one; add a file to one; save a text for oneself, and a label for the project,
 * and label an item; escalate a work item to the
 * project's arbiters; ask a member something on behalf of their run; run on an item as a member's
 * machine does, reporting where the run stands and what its agents did, step by step, and sending the
 * pictures its story names; listen for what the board asks of that machine, take it and answer it; and
 * propose a candidate for approval and decline one.
 * Answers are parsed into the few values a case needs; a body of another shape is an error.
 */

import { randomUUID } from 'node:crypto';

/** How long a request may take, in milliseconds. */
const REQUEST_TIMEOUT_MS = 10_000;

/** What the server answers when it could not do in time what it was asked. */
const TOO_SLOW = 503;

/** How many steps of a run the server takes at once. */
const STEPS_AT_ONCE = 100;

/**
 * @param {unknown} value
 * @returns {value is Record<string, unknown>}
 */
function isRecord(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/**
 * The positive whole number at `body[key].id`.
 * @param {unknown} body
 * @param {string} key
 * @returns {number}
 */
function idUnder(body, key) {
  const inner = isRecord(body) ? body[key] : undefined;
  const id = isRecord(inner) ? inner.id : undefined;
  if (typeof id !== 'number' || !Number.isInteger(id) || id <= 0) {
    throw new Error(`the answer holds no ${key} id`);
  }
  return id;
}

/**
 * The positive whole number at `body[key]`.
 * @param {unknown} body
 * @param {string} key
 * @returns {number}
 */
function idAt(body, key) {
  const id = isRecord(body) ? body[key] : undefined;
  if (typeof id !== 'number' || !Number.isInteger(id) || id <= 0) {
    throw new Error(`the answer holds no ${key}`);
  }
  return id;
}

/**
 * The text at `body[key][field]`.
 * @param {unknown} body
 * @param {string} key
 * @param {string} field
 * @returns {string}
 */
function textUnder(body, key, field) {
  const inner = isRecord(body) ? body[key] : undefined;
  const text = isRecord(inner) ? inner[field] : undefined;
  if (typeof text !== 'string') {
    throw new Error(`the answer holds no ${field} of the ${key}`);
  }
  return text;
}

/**
 * @param {string} baseUrl
 * @param {string} token a member's bearer token
 * @param {'GET' | 'PATCH' | 'POST' | 'PUT' | 'DELETE'} method
 * @param {string} path
 * @param {unknown} payload `undefined` for a request without a body
 * @param {number} expected the status a success answers
 * @param {string | null} [program] the program that says it sends this
 * @param {boolean} [isRepeatable] whether it is sent once more to a server that was too slow to answer
 * @returns {Promise<unknown>} the parsed body
 */
async function send(baseUrl, token, method, path, payload, expected, program = null, isRepeatable = false) {
  const response = await fetch(`${baseUrl}${path}`, {
    method,
    headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json', ...(program === null ? {} : { 'user-agent': program }) },
    body: JSON.stringify(payload),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  if (isRepeatable && response.status === TOO_SLOW) {
    return send(baseUrl, token, method, path, payload, expected, program);
  }
  if (response.status !== expected) {
    throw new Error(`${method} ${path} answered ${response.status}`);
  }
  return response.json();
}

/**
 * @param {string} baseUrl
 * @param {string} token a member's bearer token
 * @param {string} path
 * @param {unknown} payload
 * @returns {Promise<unknown>} the parsed body of a `201`
 */
function post(baseUrl, token, path, payload) {
  return send(baseUrl, token, 'POST', path, payload, 201);
}

/**
 * Proposes a candidate of one change for approval, to be published to `production`.
 * @param {string} baseUrl
 * @param {string} token the bearer token of whoever proposes it
 * @param {string} digit the hexadecimal digit its name consists of
 * @returns {Promise<number>} the proposal
 */
export async function proposeCandidate(baseUrl, token, digit) {
  const proposed = {
    candidate: digit.repeat(64),
    name: 'release',
    recipient: 'production',
    base: { name: 'main', commit: 'b'.repeat(40) },
    commit: 'c'.repeat(40),
    changes: [{ name: 'round-the-totals', revision: 'a'.repeat(40), title: 'Round the totals', item: 'gh:acme/widgets#1', adds: 1 }],
    check: { by: ['tests'], at: '2026-03-02T09:00:00Z', host: 'bob-mac' },
    way: { program: 'deploy', version: '1.0.0', settings: {}, variables: [], digest: 'd'.repeat(64) },
    way_back: null,
    by_hand: [],
    leaves_out: null,
  };
  return idUnder(await post(baseUrl, token, '/v1/proposals', { proposed }), 'proposal');
}

/**
 * Declines a candidate that was proposed.
 * @param {string} baseUrl
 * @param {string} token the bearer token of somebody who may approve it
 * @param {number} proposal
 * @param {string} why
 * @returns {Promise<void>}
 */
export async function declineCandidate(baseUrl, token, proposal, why) {
  await send(baseUrl, token, 'POST', `/v1/proposals/${proposal}/decline`, { why }, 200);
}

/**
 * Takes the deletion of the project back.
 * @param {string} baseUrl
 * @param {string} token an admin's bearer token
 * @returns {Promise<void>}
 */
export async function keepProject(baseUrl, token) {
  await send(baseUrl, token, 'POST', '/v1/admin/project/keep', {}, 200);
}

/**
 * Adds a member to the project.
 * @param {string} baseUrl
 * @param {string} token an admin's bearer token
 * @param {string} handle
 * @returns {Promise<string>} the member's token
 */
export async function addMember(baseUrl, token, handle) {
  const body = await post(baseUrl, token, '/v1/admin/members', { handle, display_name: handle });
  if (!isRecord(body) || typeof body.token !== 'string') {
    throw new Error('the new member has no token');
  }
  return body.token;
}

/**
 * Gives a person the role they do not have.
 * @param {string} baseUrl
 * @param {string} token an admin's bearer token
 * @param {string} handle
 * @param {'admin' | 'member'} role
 * @returns {Promise<void>}
 */
export async function changeRole(baseUrl, token, handle, role) {
  await send(baseUrl, token, 'PATCH', `/v1/admin/members/${handle}`, { role, was: role === 'admin' ? 'member' : 'admin' }, 200);
}

/**
 * The link that signs a browser in as a member, which their terminal makes.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {string} next the page it leads to
 * @returns {Promise<string>}
 */
export async function signInLink(baseUrl, token, next) {
  const body = await post(baseUrl, token, '/v1/sign-in-tickets', {});
  if (!isRecord(body) || typeof body.ticket !== 'string') {
    throw new Error('the answer holds no ticket');
  }
  return `${baseUrl}/ui/enter?${new URLSearchParams({ next })}#${body.ticket}`;
}

/**
 * What a message asks of the people it reaches; an ordinary message when left out.
 * @typedef {{ importance?: 'normal' | 'high' | 'urgent', ack_required?: boolean }} Asking
 */

/**
 * Starts a conversation with the members `to`.
 * @param {string} baseUrl
 * @param {string} token the author's token
 * @param {{ subject: string, to: string[], body: string } & Asking} thread
 * @returns {Promise<number>} the conversation's id
 */
export async function startThread(baseUrl, token, thread) {
  const body = await post(baseUrl, token, '/v1/threads', { ...thread, label: 'e2e/api' });
  return idUnder(body, 'thread');
}

/**
 * Posts a message into a conversation.
 * @param {string} baseUrl
 * @param {string} token the author's token
 * @param {number} threadId
 * @param {string} text
 * @param {Asking} [asking]
 * @returns {Promise<number>} the message's id
 */
export async function postMessage(baseUrl, token, threadId, text, asking = {}) {
  const body = await post(baseUrl, token, `/v1/threads/${threadId}/messages`, {
    ...asking,
    label: 'e2e/api',
    body: text,
  });
  return idUnder(body, 'message');
}

/**
 * Acknowledges a message as one of its recipients.
 * @param {string} baseUrl
 * @param {string} token the recipient's token
 * @param {number} messageId
 * @returns {Promise<void>}
 */
export async function ackMessage(baseUrl, token, messageId) {
  await post(baseUrl, token, `/v1/messages/${messageId}/ack`, {});
}

/**
 * Imports items as an integration does, from the source `board`.
 * @param {string} baseUrl
 * @param {string} token an admin's or an importer's token
 * @param {{ ref: string, title: string, priority?: number, areas_hint?: string[] }[]} items
 * @returns {Promise<number[]>} the items' ids, in the order given
 */
export async function importItems(baseUrl, token, items) {
  const body = await send(baseUrl, token, 'PUT', '/v1/items', { source: 'board', items }, 200);
  const outcomes = isRecord(body) && Array.isArray(body.items) ? body.items : [];
  if (outcomes.length !== items.length) {
    throw new Error('the import answered another number of items');
  }
  return outcomes.map((/** @type {unknown} */ outcome) => idAt(outcome, 'id'));
}

/**
 * Registers a session of a member on a machine.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {string} host
 * @returns {Promise<number>} the session's id
 */
export async function openSession(baseUrl, token, host) {
  const body = await send(baseUrl, token, 'POST', '/v1/sessions', { host, label: 'e2e/api', agent: 'e2e' }, 200);
  return idAt(body, 'session_id');
}

/**
 * Claims an item from a session, with the areas and the kind given (none, and a feature, when left
 * out).
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {number} itemId
 * @param {number} sessionId
 * @param {{ areas?: string[], kind?: 'feature' | 'debt' }} [claim]
 * @returns {Promise<string>} when the claim was taken
 */
export async function claimItem(baseUrl, token, itemId, sessionId, claim = {}) {
  const body = await send(
    baseUrl,
    token,
    'POST',
    `/v1/items/${itemId}/claim`,
    { session_id: sessionId, areas: claim.areas ?? [], ...(claim.kind ? { kind: claim.kind } : {}) },
    200,
  );
  return textUnder(body, 'claim', 'claimed_at');
}

/**
 * Opens a session of a member on a machine and claims an item from it.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {number} itemId
 * @param {string} host
 * @param {{ areas?: string[], kind?: 'feature' | 'debt' }} [claim]
 * @returns {Promise<number>} the session's id
 */
export async function claimFrom(baseUrl, token, itemId, host, claim = {}) {
  const session = await openSession(baseUrl, token, host);
  await claimItem(baseUrl, token, itemId, session, claim);
  return session;
}

/**
 * Records a pull request (`owner/name#N`) on the caller's claim of an item, which puts the claim
 * in review.
 * @param {string} baseUrl
 * @param {string} token the holder's token
 * @param {number} itemId
 * @param {string} pr
 * @returns {Promise<void>}
 */
export async function startReview(baseUrl, token, itemId, pr) {
  await send(baseUrl, token, 'POST', `/v1/items/${itemId}/review`, { pr }, 200);
}

/**
 * Holds an item until a person decided.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} itemId
 * @param {string} text what there is to decide
 * @returns {Promise<void>}
 */
export async function holdForDecision(baseUrl, token, itemId, text) {
  await send(baseUrl, token, 'POST', `/v1/items/${itemId}/holds`, { until: { kind: 'needs_person' }, text }, 201);
}

/**
 * Hands the work on an item over to QA.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} itemId
 * @param {string} reason
 * @returns {Promise<void>}
 */
export async function handToQa(baseUrl, token, itemId, reason) {
  await send(baseUrl, token, 'POST', `/v1/items/${itemId}/stage`, { stage: 'ready_for_qa', reason }, 200);
}

/**
 * Says what the QA check of an item came to.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} itemId
 * @param {{ result: 'passed' | 'failed' | 'blocked', summary: string, commit?: string, needs_person?: string }} outcome
 * @returns {Promise<void>}
 */
export async function tellQa(baseUrl, token, itemId, outcome) {
  await send(baseUrl, token, 'POST', `/v1/items/${itemId}/qa`, outcome, 201);
}

/**
 * Gives areas of the caller's claim up.
 * @param {string} baseUrl
 * @param {string} token the holder's token
 * @param {number} itemId
 * @param {string[]} areas
 * @returns {Promise<void>}
 */
export async function narrowClaim(baseUrl, token, itemId, areas) {
  await send(baseUrl, token, 'POST', `/v1/items/${itemId}/claim/narrow`, { areas }, 200);
}

/**
 * The checkout each person the cases sign in as works in, as a client names it: 32 lowercase
 * hexadecimal characters. Checkouts are told apart only within one member, so one each is enough.
 */
export const CHECKOUTS = Object.freeze({
  alice: 'a11ce000a11ce000a11ce000a11ce000',
  bob: 'b0b00000b0b00000b0b00000b0b00000',
});

/** What a checkout's name is: 32 lowercase hexadecimal characters. */
const CHECKOUT = /^[0-9a-f]{32}$/;

/**
 * Sends a session's heartbeat from `checkout`, a checkout of `repo` on `branch`. A session alone
 * in its checkout with one claim records the branch on that claim.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {number} sessionId
 * @param {string} checkout the checkout, 32 lowercase hexadecimal characters
 * @param {string} repo
 * @param {string} branch
 * @returns {Promise<void>}
 */
export async function heartbeatOn(baseUrl, token, sessionId, checkout, repo, branch) {
  if (!CHECKOUT.test(checkout)) {
    throw new Error(`a checkout is named by 32 lowercase hexadecimal characters, not ${checkout}`);
  }
  const body = { session_id: sessionId, checkout, repo, branch };
  await send(baseUrl, token, 'POST', '/v1/heartbeat', body, 200);
}

/**
 * Reports, as an integration does, that the branch of the claim on an item changes these paths.
 * @param {string} baseUrl
 * @param {string} token an admin's or an importer's token
 * @param {number} itemId
 * @param {{ repo: string, branch: string, base: string, base_sha: string, base_at: string, paths: string[] }} footprint
 * @returns {Promise<boolean>} whether the footprint was stored
 */
export async function reportFootprint(baseUrl, token, itemId, footprint) {
  const body = await send(baseUrl, token, 'PUT', `/v1/items/${itemId}/footprint`, footprint, 200);
  const stored = isRecord(body) ? body.stored : undefined;
  if (typeof stored !== 'boolean') {
    throw new Error('the answer says nothing of whether the footprint was stored');
  }
  return stored;
}

/**
 * The settings of the project every case runs in: its repository `api`, at
 * `https://github.com/acme/widgets` on GitHub, with the areas `billing` (`src/billing/**`) and
 * `search` (`src/search/**`); `bob` is its arbiter; and the slots given.
 * @param {{ slots?: { name: string, max_hold: string }[] }} [extra]
 * @returns {Record<string, unknown>}
 */
export function widgetsSettings(extra = {}) {
  return {
    repos: [
      {
        id: 'api',
        remote: 'https://github.com/acme/widgets',
        areas: [
          { name: 'billing', paths: ['src/billing/**'] },
          { name: 'search', paths: ['src/search/**'] },
        ],
      },
    ],
    arbiters: ['bob'],
    ...(extra.slots ? { slots: extra.slots } : {}),
  };
}

/**
 * Makes a settings document the project's settings.
 * @param {string} baseUrl
 * @param {string} token an admin's token
 * @param {unknown} settings
 * @returns {Promise<void>}
 */
export async function applySettings(baseUrl, token, settings) {
  await send(baseUrl, token, 'PUT', '/v1/admin/settings', settings, 200);
}

/**
 * Takes a slot from a session, for a purpose.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {string} slot
 * @param {number} sessionId
 * @param {string} purpose
 * @returns {Promise<void>}
 */
export async function takeSlot(baseUrl, token, slot, sessionId, purpose) {
  await send(
    baseUrl,
    token,
    'POST',
    `/v1/slots/${encodeURIComponent(slot)}/take`,
    { session_id: sessionId, purpose },
    200,
  );
}

/**
 * Escalates a work item to the project's arbiters.
 * @param {string} baseUrl
 * @param {string} token the token of the member escalating
 * @param {number} itemId
 * @param {string} reason
 * @returns {Promise<{ threadId: number, messageId: number }>} the escalation's conversation and
 *   message
 */
export async function escalateItem(baseUrl, token, itemId, reason) {
  const body = await post(baseUrl, token, '/v1/escalations', { item: itemId, reason });
  const escalation = isRecord(body) ? body.escalation : undefined;
  return { threadId: idAt(escalation, 'thread_id'), messageId: idAt(escalation, 'message_id') };
}

/**
 * Holds an item back until a person decides, and says what it waits for.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} itemId
 * @param {string} text
 * @param {string} [key] the name of this sending, which a run gives the hold it leaves
 * @returns {Promise<void>}
 */
export async function holdItem(baseUrl, token, itemId, text, key) {
  await post(baseUrl, token, `/v1/items/${itemId}/holds`, { until: { kind: 'needs_person' }, text, key });
}

/**
 * Writes a note on an item.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} itemId
 * @param {string} text
 * @returns {Promise<void>}
 */
export async function writeNote(baseUrl, token, itemId, text) {
  await post(baseUrl, token, `/v1/items/${itemId}/notes`, { text });
}

/**
 * Saves a text for the member to put into what they write.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} name
 * @param {string} words
 * @returns {Promise<void>}
 */
export async function saveText(baseUrl, token, name, words) {
  await send(baseUrl, token, 'PUT', `/v1/texts/${encodeURIComponent(name)}`, { words }, 200);
}

/**
 * Keeps a label for the project.
 * @param {string} baseUrl
 * @param {string} token a member's token
 * @param {string} name
 * @param {import('../src/kanban-labels.js').Colour} colour
 * @returns {Promise<void>}
 */
export async function saveLabel(baseUrl, token, name, colour) {
  await send(baseUrl, token, 'PUT', '/v1/labels', { name, colour }, 200);
}

/**
 * Deletes a label of the project, which takes it off its items.
 * @param {string} baseUrl
 * @param {string} token a member's token
 * @param {string} name
 * @returns {Promise<void>}
 */
export async function deleteLabel(baseUrl, token, name) {
  await send(baseUrl, token, 'DELETE', `/v1/labels?${new URLSearchParams({ name })}`, undefined, 200);
}

/**
 * Gives an item labels the project keeps, beside those it has.
 * @param {string} baseUrl
 * @param {string} token a member's token
 * @param {number} itemId
 * @param {readonly string[]} labels
 * @returns {Promise<void>}
 */
export async function labelItem(baseUrl, token, itemId, labels) {
  await send(baseUrl, token, 'PATCH', `/v1/items/${itemId}`, { add_labels: labels, reason: 'sorted' }, 200);
}

/**
 * Adds a file to an item itself.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} itemId
 * @param {string} name
 * @param {Buffer | string} content
 * @returns {Promise<number>} the file's id
 */
export async function attachFile(baseUrl, token, itemId, name, content) {
  const query = new URLSearchParams({ name, key: randomUUID() });
  const response = await fetch(`${baseUrl}/v1/items/${itemId}/files?${query}`, {
    method: 'POST',
    headers: { authorization: `Bearer ${token}`, 'content-type': 'application/octet-stream' },
    body: new Uint8Array(Buffer.from(content)),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  if (response.status !== 201) {
    throw new Error(`the file ${name} was answered ${response.status}`);
  }
  return idUnder(await response.json(), 'file');
}

/**
 * Changes what an item says to do.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} itemId
 * @param {string} summary
 * @returns {Promise<void>}
 */
export async function describeItem(baseUrl, token, itemId, summary) {
  await send(baseUrl, token, 'PATCH', `/v1/items/${itemId}`, { summary, reason: 'More is known now.' }, 200);
}

/**
 * The titles of the items the search finds for `phrase`. An item is found a moment after it was written.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} phrase
 * @returns {Promise<string[]>}
 */
export async function foundFor(baseUrl, token, phrase) {
  const answer = await fetch(`${baseUrl}/v1/search?q=${encodeURIComponent(phrase)}`, {
    headers: { authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  const body = await answer.json();
  if (!answer.ok || !isRecord(body) || !Array.isArray(body.items)) {
    throw new Error(`the search answered ${answer.status} without items`);
  }
  return body.items.map((item) => (isRecord(item) ? String(item.title) : ''));
}

/**
 * Makes an item part of another one, or of none.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} itemId
 * @param {number | null} parent
 * @returns {Promise<void>}
 */
export async function putUnder(baseUrl, token, itemId, parent) {
  await send(baseUrl, token, 'PATCH', `/v1/items/${itemId}`, { parent, reason: 'The work is split another way.' }, 200);
}

/**
 * Releases the caller's claim of an item.
 * @param {string} baseUrl
 * @param {string} token the holder's token
 * @param {number} itemId
 * @returns {Promise<void>}
 */
export async function releaseItem(baseUrl, token, itemId) {
  await send(baseUrl, token, 'POST', `/v1/items/${itemId}/release`, {}, 200);
}

/**
 * Completes the caller's claim of an item.
 * @param {string} baseUrl
 * @param {string} token the holder's token
 * @param {number} itemId
 * @returns {Promise<void>}
 */
export async function completeItem(baseUrl, token, itemId) {
  await send(baseUrl, token, 'POST', `/v1/items/${itemId}/done`, {}, 200);
}

/**
 * Asks the member of `token` something as a run of theirs does: its question as a note, and the hold
 * under which the run waits for the answer.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} item
 * @param {string} run
 * @param {string} text
 * @returns {Promise<void>}
 */
export async function askFromRun(baseUrl, token, item, run, text) {
  const turn = 1;
  await post(baseUrl, token, `/v1/items/${item}/notes`, { text, run_note: { run, turn, kind: 'question' } });
  await post(baseUrl, token, `/v1/items/${item}/run-question-hold`, { run, turn });
}

/** A machine as it names itself: 32 lowercase hexadecimal characters, and its host name. @typedef {{ id: string, host: string }} Machine */

/** What the board asked of a machine, as the machine is told it. @typedef {{ id: number, kind: string, item?: number, areas?: string[], base?: string, profile?: string, pipeline?: string, run?: string, from?: Record<string, unknown>, branch?: string, opens?: string, moved?: boolean, head?: string }} Order */

/** What a member asks of a run's machine while they look at the run. @typedef {{ id: number, run: string, want: string, sought?: string, loses?: string, part?: { number: number, place: 'end' | { before: number } | { after: number } } }} RunAsk */

/**
 * What a member asks of a checkout: how its runs work, to have that changed, something only the machine can open,
 * the names of its files, what a run can begin from there, or to listen no more.
 * @typedef {{ id: number, want: 'read' } | { id: number, want: 'change', key: string, seen: string, wanted: Record<string, any> } | { id: number, want: 'sealed', sealed: string } | { id: number, want: 'files', sought?: string } | { id: number, want: 'starts', search?: string } | { id: number, want: 'end' }} SetupAsk
 */

/**
 * Says that a checkout of `api` on a machine listens for what its member asks on the board, as the
 * machine does every other second.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {string} checkout
 * @param {Machine} machine
 * @param {{ room?: number, resting?: string[], repository?: string, lacks?: string[], agents?: Record<string, unknown>, pipelines?: Record<string, unknown>, answer_only?: string[], shows_setup?: boolean, takes_commands?: boolean, names_files?: boolean, begins_from?: boolean, ends_and_checks?: boolean }} [over]
 * @param {string | null} [program] the yw that listens, as it names itself
 * @returns {Promise<{ waiting: Order[], asks: RunAsk[], setupAsks: SetupAsk[] }>} what waits for that checkout, what
 *   is asked of the runs of that machine, and what of how its runs work
 */
export async function hearAll(baseUrl, token, checkout, machine, over = {}, program = null) {
  const says = { machine, repository: 'api', room: 2, resting: [], ...over };
  const body = await send(baseUrl, token, 'PUT', `/v1/run-listeners/${checkout}`, says, 200, program, true);
  if (!isRecord(body) || !Array.isArray(body.waiting) || !Array.isArray(body.asks) || !Array.isArray(body.setup_asks)) {
    throw new Error('the answer says nothing of what waits');
  }
  return { waiting: body.waiting, asks: body.asks, setupAsks: body.setup_asks };
}

/**
 * Listens as {@link hearAll} does, for what waits for the checkout alone.
 * @param {Parameters<typeof hearAll>} says
 * @returns {Promise<Order[]>}
 */
export const listenForRuns = async (...says) => (await hearAll(...says)).waiting;

/**
 * Says that a checkout listens no more, as it does when it ends.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} checkout
 * @returns {Promise<void>}
 */
export async function leaves(baseUrl, token, checkout) {
  await send(baseUrl, token, 'DELETE', `/v1/run-listeners/${checkout}`, undefined, 200);
}

/**
 * Answers what a member asked of a run, as its machine does.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} run
 * @param {number} ask
 * @param {Record<string, unknown>} answer
 * @returns {Promise<void>}
 */
export async function answerAsk(baseUrl, token, run, ask, answer) {
  await send(baseUrl, token, 'PUT', `/v1/runs/${run}/asks/${ask}`, answer, 200);
}

/**
 * Answers what a member asked of how the runs of a checkout work, as its machine does.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} checkout
 * @param {number} ask
 * @param {unknown} answer
 * @returns {Promise<void>}
 */
export async function answerSetupAsk(baseUrl, token, checkout, ask, answer) {
  await send(baseUrl, token, 'PUT', `/v1/run-listeners/${checkout}/asks/${ask}`, { answer }, 200);
}

/**
 * Takes what the board asked, as the machine does before it begins; `run` is the key it made for a
 * start, and none for anything else.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} order
 * @param {string} checkout
 * @param {string | null} [run]
 * @returns {Promise<void>}
 */
export async function takeOrder(baseUrl, token, order, checkout, run = null) {
  await send(baseUrl, token, 'POST', `/v1/run-orders/${order}/take`, { listener: checkout, run }, 200);
}

/**
 * Answers what the board asked: done, or refused in the machine's own words.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} order
 * @param {string} checkout
 * @param {string | null} [refused]
 * @returns {Promise<void>}
 */
export async function endOrder(baseUrl, token, order, checkout, refused = null) {
  await send(baseUrl, token, 'POST', `/v1/run-orders/${order}/end`, { listener: checkout, refused }, 200);
}

/**
 * A picture as the story of a run names it.
 * @typedef {{ sha256: string, width: number, height: number, size: number, commit: string }} NamedPicture
 */

/**
 * What the change a run published is about, as its machine tells it.
 * @typedef {object} RunStory
 * @property {string} title
 * @property {string} [why]
 * @property {string[]} changes
 * @property {string[]} checks
 * @property {number} [more_checks]
 * @property {string} pull
 * @property {boolean} shared
 * @property {{ name: string, caption: string, before?: NamedPicture, after?: NamedPicture, missing?: string }[]} [views]
 *   each with how it looks after the change, or with why nobody has a picture of that
 * @property {string} [no_views]
 */

/**
 * Where a run stands, as its machine reports it; what is left out reads as a first round at work.
 * @typedef {{ state: string, held_up?: boolean, round?: number, checks?: { passed: number, total: number }, pipeline?: { name: string, step: string, number: number, of: number }, reason?: string, machine?: Machine, spending?: Record<string, { taken: number, partial?: boolean, limit?: number }>, sessions?: { current: number, list: readonly Record<string, unknown>[], takes?: readonly string[], put_off?: { key: string, why: string }, turns?: readonly object[], returns?: readonly object[] }, story?: RunStory, began?: Record<string, unknown>, drift?: { target?: string, head?: string, unpublished?: true, goes_back?: true, without_files?: true } }} RunStanding
 */

/**
 * How a machine reports a run on an item, each report later than the one before.
 * @param {string} baseUrl
 * @param {string} token the token of the member who runs it
 * @param {number} itemId
 * @param {string} run
 * @param {string | null} [claimedAt] when the claim was made that it works under
 * @returns {(standing: RunStanding) => Promise<void>}
 */
export function runOn(baseUrl, token, itemId, run, claimedAt = null) {
  let seq = 0;
  return async (standing) => {
    seq += 1;
    await send(
      baseUrl,
      token,
      'PUT',
      `/v1/runs/${run}`,
      { seq, items: [{ item: itemId, claimed_at: claimedAt }], round: 1, ...standing },
      200,
    );
  };
}

/**
 * Sends a picture that the story of a run names, as its machine does once the report was taken.
 * @param {string} baseUrl
 * @param {string} token the token of the member who runs it
 * @param {string} run
 * @param {{ named: NamedPicture, content: Buffer }} picture
 * @returns {Promise<void>}
 */
export async function sendPicture(baseUrl, token, run, { named, content }) {
  const response = await fetch(`${baseUrl}/v1/runs/${run}/pictures/${named.sha256}`, {
    method: 'PUT',
    headers: { authorization: `Bearer ${token}`, 'content-type': 'image/png' },
    body: new Uint8Array(content),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  if (response.status !== 204) {
    throw new Error(`the server did not take the picture: ${response.status} ${await response.text()}`);
  }
}

/**
 * A managed run of a member: claims an item from a session of its own on a machine, and answers how
 * that machine then reports the run.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {number} itemId
 * @param {string} host
 * @param {string} run the run's key
 * @returns {Promise<(standing: RunStanding) => Promise<void>>}
 */
export async function startRun(baseUrl, token, itemId, host, run) {
  const session = await openSession(baseUrl, token, host);
  return runOn(baseUrl, token, itemId, run, await claimItem(baseUrl, token, itemId, session));
}

/**
 * Sends steps of a run as its machine does, each written down a second after the one before.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @param {number} from the number of the first of them
 * @param {readonly Record<string, unknown>[]} steps the kind of each and what it holds, and the helper
 *   whose step it is under `agent`
 */
export async function sendSteps(baseUrl, token, run, from, steps) {
  const began = Date.now() - steps.length * 1000;
  for (let sent = 0; sent < steps.length; sent += STEPS_AT_ONCE) {
    const part = steps.slice(sent, sent + STEPS_AT_ONCE).map((step, at) => ({
      seq: from + sent + at,
      at: new Date(began + (sent + at) * 1000).toISOString(),
      agent: null,
      ...step,
    }));
    await send(baseUrl, token, 'POST', `/v1/runs/${run}/steps`, { steps: part }, 200);
  }
}

/**
 * Tells what a run changed, as its machine does after a commit.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @param {string} head the last commit of the work
 * @param {readonly { path: string, from?: string, kind: string, added: number, removed: number, patch: unknown }[]} files
 * @param {number} [unnamed] how many more files it changed than it names
 */
export async function tellChanges(baseUrl, token, run, head, files, unnamed = 0) {
  /** @param {'added' | 'removed'} which */
  const all = (which) => files.reduce((sum, file) => sum + file[which], 0);
  const tally = { files: files.length + unnamed, added: all('added'), removed: all('removed') };
  await send(baseUrl, token, 'PUT', `/v1/runs/${run}/changes`, { changes: { base: 'b'.repeat(40), head, files, tally } }, 200);
}

/**
 * Says something to a run, as its member does from another place than the page.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @param {string} key the name of this sending
 * @param {string} text
 * @param {string} [insteadOf] the name under which what waits was sent, when this replaces it
 * @param {readonly string[]} [pictures] the names of the pictures sent for it; left out, those of what it replaces go on
 */
export async function sayToRun(baseUrl, token, run, key, text, insteadOf, pictures) {
  await send(baseUrl, token, 'PUT', `/v1/runs/${run}/words`, { key, text, instead_of: insteadOf, pictures }, 200);
}

/**
 * Sends a picture for what is going to be said to a run.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @param {string} key the name of this sending
 * @param {string} name
 * @param {Buffer} content
 */
export async function sendWordPicture(baseUrl, token, run, key, name, content) {
  const response = await fetch(`${baseUrl}/v1/runs/${run}/words/pictures/${key}?${new URLSearchParams({ name })}`, {
    method: 'PUT',
    headers: { authorization: `Bearer ${token}`, 'content-type': 'application/octet-stream' },
    body: new Uint8Array(content),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  if (response.status !== 201) {
    throw new Error(`the picture ${name} was answered ${response.status}`);
  }
}

/** What a yw says that takes all that can go with words. */
const TAKES_ALL = 'pictures=true&wishes=new_session,agents,review,back';

/** What a run is given of words: what they ask for beside is `undefined` when that is nothing. @param {unknown} body */
const givenWords = (body) => ({
  key: textUnder(body, 'words', 'key'),
  text: textUnder(body, 'words', 'text'),
  wish: isRecord(body) && isRecord(body.words) ? body.words.wish : undefined,
});

/**
 * Asks what a member said to their run, as the process at its work does between two pieces of it.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 */
export async function takeWords(baseUrl, token, run) {
  return givenWords(await send(baseUrl, token, 'POST', `/v1/runs/${run}/words/take?${TAKES_ALL}`, {}, 200));
}

/**
 * Looks at what a member said to their run and does not take it, as the process at its work does first.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 */
export async function seeWords(baseUrl, token, run) {
  return givenWords(await send(baseUrl, token, 'GET', `/v1/runs/${run}/words?${TAKES_ALL}`, undefined, 200));
}

/**
 * Asks for what a member said to their run as a yw does that takes no pictures.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @returns {Promise<boolean>} whether it was given anything
 */
export async function oldYwComes(baseUrl, token, run) {
  const body = await send(baseUrl, token, 'POST', `/v1/runs/${run}/words/take`, {}, 200);
  return isRecord(body) && body.words !== null;
}

/**
 * Says that the run has written down the words sent under `key`.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} run
 * @param {string} key
 */
export async function heardWords(baseUrl, token, run, key) {
  await send(baseUrl, token, 'POST', `/v1/runs/${run}/words/heard`, { key }, 200);
}
