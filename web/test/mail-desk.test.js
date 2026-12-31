// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseMail } from '../src/mail-address.js';
import { mailDesk } from '../src/mail-desk.js';

/** @typedef {import('../src/server-door.js').ChangeOutcome} ChangeOutcome */
/** @typedef {import('../src/server-door.js').ReadOutcome<import('../src/mail-address.js').MailAddress>} Read */

const NONE = parseMail({ kind: 'email', offered: true, state: 'none', signs_in: false, may_change: true });

const PENDING = parseMail({
  kind: 'email', offered: true, state: 'pending', address: 'bob@example.com', expires_at: '2026-03-02T09:15:00Z', signs_in: false, may_change: true,
});

/** @param {string} code @param {Record<string, unknown>} [details] @returns {ChangeOutcome} */
const refused = (code, details = {}) => ({ kind: 'refused', code, message: `The server says ${code}.`, details });

/** A desk whose server answers a change with `answer` and has `then` after it. @param {ChangeOutcome} answer @param {Read} then */
async function deskWith(answer, then) {
  /** @type {Read[]} */
  const reads = [{ kind: 'ok', value: PENDING }, then];
  /** @type {import('../src/server-door.js').Change[]} */
  const sent = [];
  let ended = 0;
  const desk = mailDesk({
    ask: async () => reads.shift() ?? assert.fail('the address was read once more'),
    send: async (change) => {
      sent.push(change);
      return answer;
    },
    onChange: () => {},
    onSignedOut: () => { ended += 1; },
  });
  await desk.read();
  return { desk, sent, ended: () => ended };
}

test('what a change came to is said beside the address as the server has it after the change, also after a refusal', async () => {
  /** @type {[ChangeOutcome, RegExp][]} */
  const cases = [
    [{ kind: 'ok', body: {} }, /^$/],
    [refused('confirm_exhausted'), /last try/],
    [refused('confirm_wrong', { left: 1 }), /try once more/],
    [refused('confirm_wrong', { left: 3 }), /3 more times/],
    [refused('sign_in_again'), /The server says sign_in_again/],
    [{ kind: 'unknown' }, /No answer came/],
  ];
  for (const [answer, said] of cases) {
    const { desk, sent } = await deskWith(answer, { kind: 'ok', value: NONE });
    assert.match(await desk.confirm('ABCDEFGHJK'), said);
    assert.deepEqual(sent, [{ method: 'POST', path: '/me/mail/confirm', body: { code: 'ABCDEFGHJK' } }]);
    assert.deepEqual(desk.known(), { isFailed: false, mail: NONE });
  }
});

test('an address that cannot be read stays as it was known, and says so', async () => {
  const { desk } = await deskWith({ kind: 'ok', body: {} }, { kind: 'failed' });
  assert.equal(await desk.allow(true), '');
  assert.deepEqual(desk.known(), { isFailed: true, mail: PENDING });
});

test('a change after the session ended leads to signing in and reads nothing', async () => {
  const { desk, ended } = await deskWith({ kind: 'signed-out' }, { kind: 'failed' });
  assert.match(await desk.remove(), /session ended/);
  assert.equal(ended(), 1);
  assert.equal(desk.known().isFailed, false);
});
