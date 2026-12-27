import assert from 'node:assert/strict';
import { test } from 'node:test';

import { textDesk } from '../src/text-desk.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */
/** @typedef {import('../src/kanban-gateway.js').ReadOutcome<readonly import('../src/saved-texts.js').SavedText[]>} Read */

const BUG = { name: 'bug', words: 'Steps:' };

/** The desk over a server that answers every change with `answer`, and each read when it is told. */
function desk(/** @type {ChangeOutcome} */ answer) {
  /** @type {((outcome: Read) => void)[]} */
  const reads = [];
  /** @type {import('../src/kanban-gateway.js').Change[]} */
  const sent = [];
  let ended = 0;
  const texts = textDesk({
    savedTexts: () => new Promise((resolve) => { reads.push(resolve); }),
    send: async (change) => {
      sent.push(change);
      return answer;
    },
    onChange: () => {},
    onSignedOut: () => { ended += 1; },
  });
  return { texts, reads, sent, ended: () => ended };
}

/** Lets what is on its way go on. */
const settled = () => new Promise((resolve) => { setImmediate(resolve); });

test('a text that is saved goes under its name in the address, and is read back before it is said to be saved', async () => {
  const { texts, reads, sent } = desk({ kind: 'ok', body: {} });
  const saving = texts.save({ name: 'Мои\u0306', words: 'Steps:' }, 'bug');
  await settled();
  assert.deepEqual(sent, [{ method: 'PUT', path: `/texts/${encodeURIComponent('мой')}`, body: { words: 'Steps:', instead_of: 'bug' } }]);
  reads[0]?.({ kind: 'ok', value: [BUG] });
  assert.equal(await saving, '');
  assert.deepEqual(texts.state(), { status: 'shown', texts: [BUG] });
});

test('a name that the address would lose is refused before anything is sent', async () => {
  const { texts, sent } = desk({ kind: 'ok', body: {} });
  assert.match(await texts.save({ name: '..', words: 'Steps:' }, null), /with no spaces/);
  assert.deepEqual(sent, []);
});

test('a change that is not made says why, and nothing is read again', async () => {
  /** @type {[ChangeOutcome, RegExp, RegExp, number][]} */
  const cases = [
    [{ kind: 'refused', code: 'texts_full', message: 'delete one first', details: { limit: 100 } }, /^delete one first$/, /^delete one first$/, 0],
    [{ kind: 'unknown' }, /may or may not be saved\. Save it again/, /may or may not be deleted\. Delete it again/, 0],
    [{ kind: 'signed-out' }, /^Your session ended\.$/, /^Your session ended\.$/, 2],
  ];
  for (const [answer, saved, deleted, ended] of cases) {
    const at = desk(answer);
    assert.match(await at.texts.save(BUG, null), saved);
    assert.match(await at.texts.forget('bug'), deleted);
    assert.equal(at.ended(), ended, answer.kind);
    assert.equal(at.reads.length, 0, answer.kind);
  }
});

test('what is known stands when it cannot be read again, and a read that was overtaken changes nothing', async () => {
  const { texts, reads, ended } = desk({ kind: 'ok', body: {} });
  assert.deepEqual(texts.state(), { status: 'reading', texts: [] });
  let firstEnded = false;
  const first = texts.read().then(() => { firstEnded = true; });
  const second = texts.read();
  reads[0]?.({ kind: 'ok', value: [] });
  await settled();
  assert.equal(firstEnded, false, 'it ends with what is shown');
  reads[1]?.({ kind: 'ok', value: [BUG] });
  await Promise.all([first, second]);
  assert.deepEqual(texts.state(), { status: 'shown', texts: [BUG] });

  const third = texts.read();
  reads[2]?.({ kind: 'failed' });
  await third;
  assert.deepEqual(texts.state(), { status: 'failed', texts: [BUG] });
  const last = texts.read();
  reads[3]?.({ kind: 'signed-out' });
  await last;
  assert.equal(ended(), 1);
});
