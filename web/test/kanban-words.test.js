import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isKeptFromOldYw, oldYwText, roomOfWords, roomToSay } from '../src/kanban-words.js';
import { NO_WISH } from '../src/kanban-wishes.js';
import { standing } from './kanban-sample.js';

/** @typedef {import('../src/kanban-runs.js').RunState} RunState */

/**
 * @param {RunState} state
 * @param {boolean | null} taken what waits: nothing, or words that are taken or not
 * @param {{ ended?: boolean, claim?: import('../src/kanban-whose.js').RunClaim }} [about] whether the run is over, and how its claim stands
 */
const room = (state, taken, { ended = false, claim = 'stands' } = {}) => {
  const run = { standing: standing({ state }), ended: ended ? new Date(0) : null };
  return taken === null ? roomToSay(run, claim) : roomOfWords(run, { taken }, claim);
};

test('an agent is told something until its run is over, but for while it waits for an answer', () => {
  /** @type {readonly RunState[]} */
  const hears = ['preparing', 'implementing', 'checking', 'rechecking', 'reviewing', 'publishing', 'waiting_for_ci', 'waiting_for_person'];
  assert.deepEqual(hears.map((state) => room(state, null)), hears.map(() => 'write'));
  assert.equal(room('waiting_for_answer', null), 'asks');
});

test('what was said is changed until the run is given it, and put away when the run ended before', () => {
  assert.equal(room('checking', false), 'waits');
  assert.equal(room('checking', true), 'taken');
  assert.equal(room('waiting_for_person', false), 'rests');
  assert.equal(room('waiting_for_answer', false), 'held', 'the server takes no change while the agent asks');
  assert.equal(room('failed', true, { ended: true }), 'unheard');
  assert.equal(room('merged', null, { ended: true }), 'over');
});

test('an agent that waits hears nothing more once its run cannot go on', () => {
  /** @param {RunState} state @param {import('../src/kanban-whose.js').RunClaim} claim */
  const rooms = (state, claim) => [room(state, null, { claim }), room(state, false, { claim })];
  assert.deepEqual(rooms('waiting_for_person', 'lost'), ['gone', 'gone']);
  assert.deepEqual(rooms('waiting_for_person', 'closed'), ['gone', 'gone']);
  assert.deepEqual(rooms('waiting_for_answer', 'lost'), ['asks', 'held'], 'with its answer the run claims the item again');
  assert.deepEqual(rooms('waiting_for_answer', 'closed'), ['gone', 'gone']);
  assert.deepEqual(rooms('checking', 'lost'), ['write', 'waits'], 'one at work hears until it stops');
  assert.equal(room('waiting_for_person', false, { ended: true, claim: 'lost' }), 'unheard');
});

const CART = { key: 'p-1', name: 'cart.png', size: 2048 };

test('words are said to wait for a newer yw while that still helps', () => {
  /** @type {readonly import('../src/kanban-words.js').RoomOfWords[]} */
  const rooms = ['waits', 'held', 'rests', 'taken', 'unheard', 'gone'];
  assert.deepEqual(rooms.filter((one) => isKeptFromOldYw(one, { picturesNotTaken: true })), ['waits', 'held', 'rests']);
  assert.equal(isKeptFromOldYw('waits', { picturesNotTaken: false }), false);
});

test('words that wait for a newer yw name all of what goes with them, and how to do without it', () => {
  const chosen = { profile: 'fast' };
  /** @param {Partial<import('../src/kanban-wishes.js').Wish>} asked @param {readonly import('../src/kanban-steps.js').WordPicture[]} pictures */
  const says = (asked, pictures) => {
    const told = oldYwText({ pictures, wish: { ...NO_WISH, ...asked }, forReviewer: null, back: null }, 'rests', { key: 'r-3f9c0a1b2d4e', isDriven: false });
    return /too old to (.*?), so .*say it again (.*)\.$/.exec(told)?.slice(1);
  };
  assert.deepEqual(says({}, [CART]), ['take pictures', 'without the picture']);
  assert.deepEqual(says({ newSession: true }, []), ['start a new session', 'without the new session']);
  assert.deepEqual(says({ agents: chosen }, []), ['have another agent go on', 'without the other agent']);
  assert.deepEqual(
    says({ newSession: true, agents: chosen }, [CART]),
    ['take pictures, start a new session or have another agent go on', 'without the picture, the new session and the other agent'],
  );
});

/** @type {[string, readonly import('../src/kanban-steps.js').WordPicture[], import('../src/kanban-words.js').RoomOfWords, boolean, { picture: boolean, when: string | undefined }][]} */
const OLD_YW = [
  ['a picture, of a run at work', [CART], 'waits', true, { picture: true, when: 'Once the pull request waits for you' }],
  ['a picture, of a run that no process is at', [CART], 'rests', false, { picture: true, when: undefined }],
  ['a picture, of an agent that waits for an answer', [CART], 'held', false, { picture: true, when: 'before you answer' }],
  ['no picture, of a run at work', [], 'waits', true, { picture: false, when: 'Once the pull request waits for you' }],
  ['no picture, of a run that no process is at', [], 'rests', false, { picture: false, when: undefined }],
];

for (const [what, pictures, room, isDriven, tells] of OLD_YW) {
  test(`words that wait for a newer yw, with ${what}, tell only what holds for them`, () => {
    const wish = { ...NO_WISH, newSession: pictures.length === 0 };
    const says = oldYwText({ pictures, wish, forReviewer: null, back: null }, room, { key: 'r-3f9c0a1b2d4e', isDriven });
    assert.match(says, /too old/);
    const when = /Once the pull request waits for you|before you answer/.exec(says)?.[0];
    assert.deepEqual({ picture: /picture/.test(says), when }, tells);
    assert.match(says, /take (it|this) back/);
    assert.doesNotMatch(says, /\bchange/i, 'a change keeps what else was asked for, and is refused before the answer');
    assert.doesNotMatch(says, /\bstop/i, 'a run without a pull request would end for good');
    const waitsAgain = says.includes('yw run watch r-3f9c0a1b2d4e');
    assert.equal(waitsAgain, says.includes('Ctrl-C'), 'who ends the yw that waits for the answer starts another');
  });
}
