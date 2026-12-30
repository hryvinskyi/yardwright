// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { hunksOf } from '../src/kanban-diff.js';
import { placed } from '../src/kanban-line-places.js';
import { parseReviewers, toldOf } from '../src/kanban-reviewers.js';
import { ContractError } from '../src/shape.js';

const URL = 'https://github.com/acme/widgets/pull/9#discussion_r1';
const SAID = { author: 'bob', text: 'Up or down?', cut: false, at: '2026-03-02T09:00:00Z', url: URL };
const TALK = { path: 'src/list.js', side: 'now', line: 2, quote: 'b', settled: false, comments: [SAID] };

/** @param {object} [over] */
const answer = (over = {}) => ({ status: 'said', pr: 'acme/widgets#9', talks: [{ ...TALK, ...over }], more: false });

/** @param {object} [over] */
function talkOf(over) {
  const [talk] = parseReviewers(answer(over)).talks;
  assert.ok(talk);
  return talk;
}

test('what reviewers said is read, and an address that is not one of the web is refused', () => {
  assert.deepEqual(parseReviewers(answer()), {
    status: 'said',
    pull: 'acme/widgets#9',
    talks: [{ ...TALK, comments: [{ ...SAID, at: new Date('2026-03-02T09:00:00Z') }] }],
    more: false,
  });
  assert.throws(() => parseReviewers(answer({ comments: [{ ...SAID, url: 'javascript:alert(1)' }] })), ContractError);
});

test('a conversation stands at its line; one whose line is gone, or that is about the whole file, stands apart', () => {
  const lines = hunksOf('@@ -1,2 +1,3 @@\n+x\n a\n+b\n').flatMap((hunk) => hunk.lines);
  const here = talkOf();
  const gone = talkOf({ quote: 'c' });
  const whole = talkOf({ line: null, quote: '' });
  const { on, apart } = placed([here, gone, whole], lines);
  assert.deepEqual([...on].map(([line, talks]) => [line.now, talks]), [[3, [here]]]);
  assert.deepEqual(apart, [gone, whole]);
});

test('an agent is told who said what in a conversation, and where it is', () => {
  const talk = talkOf({ comments: [SAID, { ...SAID, author: null, text: ' Up. ', cut: true, url: `${URL}2` }] });
  assert.equal(toldOf(talk), `bob wrote in the review: Up or down?\nsomebody whose account is gone wrote in the review: Up.…\n${URL}`);
});
