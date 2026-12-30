import assert from 'node:assert/strict';
import { test } from 'node:test';

import { putOffWords } from '../src/kanban-put-off.js';
import { runWishes, wishWords } from '../src/kanban-wishes.js';
import { RUN } from './kanban-sample.js';

/** @typedef {import('../src/kanban-wishes.js').Wish} Wish */

/** @param {string | null} profile @returns {Wish} */
const asks = (profile) => ({ newSession: false, agents: { profile } });

/** @type {Wish} */
const ANEW = { newSession: true, agents: null };

/** What the machine says of words sent under `w-1`. @param {string} why */
const putOff = (why) => runWishes({ list: [], takes: ['new_session', 'agents'], put_off: { key: 'w-1', why } }, '$').putOff;

/** @type {[string, Wish, RegExp][]} */
const PUT_OFF = [
  ['no_agents', asks('fast'), /^This machine has no agents called “fast” any more\. Choose others, or take it back\.$/],
  ['not_ready', asks('fast'), /agents called “fast” cannot work on this machine now/],
  ['not_ready', asks(null), /usual agents of this machine cannot work now/],
  ['too_many_sessions', ANEW, /100 sessions/],
  ['branches_apart', ANEW, /beside what the pull request shows\. .*Take this back, and say it again\.$/],
  ['the_moon_is_full', ANEW, /did not say why in words this page knows/],
];

for (const [why, wish, says] of PUT_OFF) {
  test(`words that the machine put off say why and what to do: ${why}, ${wishWords(wish)}`, () => {
    assert.match(putOffWords(putOff(why), { key: 'w-1', wish, forReviewer: null, back: null }, 'waits', RUN) ?? '', says);
  });
}

test('words are said to be put off only when they are the ones the machine saw, and can still be changed', () => {
  const words = { key: 'w-1', wish: asks('fast'), forReviewer: null, back: null };
  /** @type {readonly import('../src/kanban-words.js').RoomOfWords[]} */
  const rooms = ['waits', 'rests', 'held', 'taken', 'unheard', 'gone'];
  assert.deepEqual(rooms.filter((room) => putOffWords(putOff('no_agents'), words, room, RUN) !== null), ['waits', 'rests']);
  assert.equal(putOffWords(putOff('no_agents'), { ...words, key: 'w-2' }, 'waits', RUN), null);
  assert.equal(putOffWords(null, words, 'waits', RUN), null);
});
