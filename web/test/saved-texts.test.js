import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseTexts, savedTexts } from '../src/saved-texts.js';

/** @param {string} name */
const text = (name) => ({ name, words: 'Words' });

test('the texts of an answer are taken by name, and an answer of another shape is refused', () => {
  const answer = { texts: ['я', 'tests', 'є', 'bug'].map(text) };
  assert.deepEqual(parseTexts(answer).map(({ name }) => name), ['bug', 'tests', 'є', 'я']);
  assert.throws(() => parseTexts({ texts: [{ name: 'bug' }] }), /texts\[0\]\.words/);
});

/** The person's texts over a server that answers one thing after another. */
function kept() {
  /** @type {((outcome: import('../src/kanban-gateway.js').ReadOutcome<readonly import('../src/saved-texts.js').SavedText[]>) => void)[]} */
  const asked = [];
  const clock = { at: 0 };
  let ended = 0;
  const texts = savedTexts({
    read: () => new Promise((resolve) => { asked.push(resolve); }),
    now: () => clock.at,
    onSignedOut: () => { ended += 1; },
  });
  return { texts, asked, clock, ended: () => ended };
}

test('the texts are read once, and again when they were read more than half a minute ago', async () => {
  const { texts, asked, clock } = kept();
  const both = Promise.all([texts.refresh(), texts.refresh()]);
  assert.equal(asked.length, 1, 'one request for two askers');
  assert.deepEqual(texts.known(), []);
  clock.at = 1_000;
  asked[0]?.({ kind: 'ok', value: [text('bug')] });
  await both;
  assert.deepEqual(texts.known(), [text('bug')]);

  clock.at = 31_000;
  await texts.refresh();
  assert.equal(asked.length, 1);
  clock.at = 31_001;
  const again = texts.refresh();
  assert.equal(asked.length, 2);
  assert.deepEqual(texts.known(), [text('bug')], 'what was read stands until the answer');
  asked[1]?.({ kind: 'ok', value: [] });
  await again;
  assert.deepEqual(texts.known(), []);

  texts.outdated();
  texts.refresh();
  assert.equal(asked.length, 3, 'at once when they can have changed since');
});

test('a read that failed keeps what was known and is made again when it is asked for', async () => {
  const { texts, asked, clock, ended } = kept();
  const first = texts.refresh();
  asked[0]?.({ kind: 'ok', value: [text('bug')] });
  await first;
  clock.at = 40_000;
  const failed = texts.refresh();
  asked[1]?.({ kind: 'failed' });
  await failed;
  assert.deepEqual(texts.known(), [text('bug')]);
  assert.equal(ended(), 0);
  const last = texts.refresh();
  assert.equal(asked.length, 3);
  asked[2]?.({ kind: 'signed-out' });
  await last;
  assert.equal(ended(), 1);
});
