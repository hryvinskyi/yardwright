// @ts-check
/** The candidates that a project publishes, as members propose them, decide on them and publish them. */

import { idUnder, post, send } from './api-request.js';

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
 * Approves a candidate that was proposed.
 * @param {string} baseUrl
 * @param {string} token the bearer token of somebody who may approve it
 * @param {number} proposal
 * @returns {Promise<void>}
 */
export async function approveCandidate(baseUrl, token, proposal) {
  await send(baseUrl, token, 'POST', `/v1/proposals/${proposal}/approve`, {}, 200);
}

/** The process that leads a publication here. */
const HAND = 'one';

/**
 * Has a process lead the publication of a candidate that was approved.
 * @param {string} baseUrl
 * @param {string} token the bearer token of whoever publishes it
 * @param {number} proposal
 * @returns {Promise<void>}
 */
export async function leadPublication(baseUrl, token, proposal) {
  const leads = { hand: HAND, way: 'd'.repeat(64), host: 'bob-mac' };
  await send(baseUrl, token, 'POST', `/v1/proposals/${proposal}/publication/begin`, leads, 200);
}

/**
 * Has the process of {@link leadPublication} let go of it.
 * @param {string} baseUrl
 * @param {string} token the bearer token of whoever publishes it
 * @param {number} proposal
 * @returns {Promise<void>}
 */
export async function letGoOfPublication(baseUrl, token, proposal) {
  await send(baseUrl, token, 'POST', `/v1/proposals/${proposal}/publication/let-go`, { hand: HAND }, 200);
}

/**
 * Has the process of {@link leadPublication} publish the candidate.
 * @param {string} baseUrl
 * @param {string} token the bearer token of whoever publishes it
 * @param {number} proposal
 * @returns {Promise<void>}
 */
export async function finishPublication(baseUrl, token, proposal) {
  const leads = { hand: HAND, way: 'd'.repeat(64), host: 'bob-mac' };
  await send(baseUrl, token, 'POST', `/v1/proposals/${proposal}/publication/ask`, leads, 200);
  const fact = { kind: 'live', version: '1.4.0', names_commit: true };
  await send(baseUrl, token, 'POST', `/v1/proposals/${proposal}/publication/record`, { hand: HAND, fact }, 200);
}
