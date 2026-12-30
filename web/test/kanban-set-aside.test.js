import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isMuted, marksOver, setAsideOf } from '../src/kanban-set-aside.js';
import { text, turn } from './kanban-sample.js';

/** @typedef {import('../src/kanban-steps.js').Step} Step */

const BOTH = 'Set aside: the agent goes on without this';
const TALK = 'The agent goes on without this talk. Its work stays in the files.';
const WORK = 'The agent goes on with this talk. Its work is not in the files.';

const AT = new Date('2026-03-01T10:00:00Z');
/** @type {Step['body']} */
const SAID = { kind: 'said', text: text('So'), review: null };
/** @param {import('../src/kanban-turns.js').GoingBack | null} back @returns {Step['body']} */
const told = (back) => ({ kind: 'told', text: text('No'), pictures: [], wish: { newSession: false, agents: null }, forReviewer: null, back });

/**
 * Steps by what they are: `.` something the agent did, a number the answer that ended this turn, `t` words
 * with nothing asked for, `b` words to go back by, and `w` that the run went back.
 * @param {string} drawn
 * @returns {Step[]}
 */
const steps = (drawn) => drawn.split(' ').map((one, at) => {
  /** @type {Readonly<Record<string, Step['body']>>} */
  const bodies = {
    t: told(null),
    b: told({ to: { kind: 'turn', number: 1 }, files: true }),
    w: { kind: 'went_back', number: 1, to: { kind: 'turn', number: 1 }, files: 'brought', reply: null },
  };
  return { seq: at + 1, at: AT, turn: /^\d+$/.test(one) ? Number(one) : null, body: bodies[one] ?? SAID };
});

const left = { leftTalk: true, leftWork: true };
const talkOnly = { leftTalk: true };
const workOnly = { leftWork: true };

/**
 * What is seen of steps: each step that is muted as `x`, any other as `-`, and the marks by the number of
 * the step each stands over.
 * @param {string} drawn
 * @param {readonly import('../src/kanban-turns.js').Turn[]} turns
 * @param {{ older?: boolean, seen?: (step: Step) => boolean }} [how]
 */
function drawnOf(drawn, turns, { older = false, seen = () => true } = {}) {
  const all = steps(drawn);
  const aside = setAsideOf(all, turns, older);
  return {
    muted: all.map(({ seq }) => (isMuted(aside.get(seq)) ? 'x' : '-')).join(' '),
    marks: [...marksOver(all.filter(seen), aside)],
  };
}

/** @type {[string, string, import('../src/kanban-turns.js').Turn[], string, [number, string][], { older?: boolean, seen?: (step: Step) => boolean }?][]} */
const GROUPS = [
  ['nothing, in a run that never went back', '. 1 t . 2', [turn(1), turn(2)], '- - - - -', []],
  ['the turns after the place, with what the run did after the last of them, and neither the words to go back by nor what follows',
    '. 1 . 2 t . 3 . b w . 4', [turn(1), turn(2, left), turn(3, left), turn(4)], '- - x x x x x x - - - -', [[3, BOTH]]],
  ['the talk alone, when the files stayed', '. 1 . 2 b w .', [turn(1), turn(2, talkOnly)], '- - x x - - -', [[3, TALK]]],
  ['a group for each of the two, side by side', '. 1 . 2 . 3 b w', [turn(1), turn(2, talkOnly), turn(3, left)], '- - x x x x - -', [[3, TALK], [5, BOTH]]],
  ['one group over two returns in a row, whose rows are not muted', '. 1 . 2 b w . 3 b w .', [turn(1), turn(2, left), turn(3, left)], '- - x x x - x x - - -', [[3, BOTH]]],
  ['a group of its own after a turn that counts again', '. 1 . 2 b w . 3 b w . 4 b w', [turn(1), turn(2, left), turn(3), turn(4, left)], '- - x x - - - - x - x x - -', [[3, BOTH], [9, BOTH]]],
  ['work that is not in the files, whose talk counts and is not muted', '. 1 . 2 b w .', [turn(1), turn(2, workOnly)], '- - - - - - -', [[3, WORK]]],
  ['the entries, and no mark while its beginning is not read', '. 2 . 3 b w', [turn(2, left), turn(3, left)], 'x x x x - -', [], { older: true }],
  ['the mark where the beginning is read, though older steps are not', '1 . 2 b w', [turn(1), turn(2, left)], '- x x - -', [[2, BOTH]], { older: true }],
  ['nothing, for a turn that the run does not tell of any more', '. 1 . 2 b w', [turn(9)], '- - - - - -', []],
  ['nothing of what the agent began after it went back and never ended', '. 1 . 2 b w . b w', [turn(1), turn(2, left)], '- - x x - - - - -', [[3, BOTH]]],
  ['the mark over the first of the group that is in sight', '. 1 . 2 b w', [turn(1), turn(2, left)], '- - x x - -', [[4, BOTH]], { seen: ({ seq }) => seq !== 3 }],
];

for (const [what, drawn, turns, muted, marks, how] of GROUPS) {
  test(`set aside is ${what}`, () => {
    assert.deepEqual(drawnOf(drawn, turns, how), { muted, marks });
  });
}
