// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { heardFetch } from '../src/heard-fetch.js';

/** @param {number} status @param {string} type */
const answered = (status, type) => async () => new Response('{}', { status, headers: { 'content-type': type } });

/** @type {[string, () => Promise<Response>, 'heard' | 'unanswered' | null][]} */
const CASES = [
  ['a refusal of the server', answered(401, 'application/json'), 'heard'],
  ['a page of the server', answered(200, 'text/html; charset=utf-8'), 'heard'],
  ['the server that says it is busy', answered(503, 'application/json'), 'heard'],
  ['a proxy that reaches no server', answered(503, 'text/html'), 'unanswered'],
  ['a proxy with a status of its own for that', answered(522, 'text/html'), 'unanswered'],
  ['no connection', () => Promise.reject(new TypeError('Failed to fetch')), 'unanswered'],
  ['an answer that does not come in time', () => Promise.reject(new DOMException('', 'TimeoutError')), 'unanswered'],
  ['a request that the page gave up', () => Promise.reject(new DOMException('', 'AbortError')), null],
];

for (const [what, ask, told] of CASES) {
  test(`${what} counts as ${told ?? 'nothing'}`, async () => {
    /** @type {string[]} */
    const said = [];
    const fetching = heardFetch(ask, { heard: () => said.push('heard'), unanswered: () => said.push('unanswered') });
    await fetching('/ui/api/board').catch(() => {});
    assert.deepEqual(said, told === null ? [] : [told]);
  });
}
