// @ts-check
/**
 * What the cases ask of the server's JSON API as people and integrations: the project's settings, its members and
 * the links that sign a browser in; conversations and their messages; items with their claims, holds, notes,
 * labels, files and relations; sessions, slots, and what a claim's branch changes. Answers are parsed into the
 * few values a case needs.
 */

import { randomUUID } from 'node:crypto';

import { REQUEST_TIMEOUT_MS, idAt, idUnder, isRecord, post, send, textUnder } from './api-request.js';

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
