// @ts-check
/**
 * Which steps of a run its agent goes on without since the person had it go back, and where a mark says so.
 * What cannot be told from the steps that are read gets no mark: none is better than one at a wrong place. Pure.
 */

import { tr } from './translate.js';

/** @typedef {import('./kanban-steps.js').Step} Step */
/** @typedef {import('./kanban-turns.js').Turn} Turn */

/** What of steps the run goes on without: their talk and their work, or one of them. @typedef {'both' | 'talk' | 'work'} Left */

/**
 * Steps in a row that the run goes on without in the same way.
 * @typedef {object} Aside
 * @property {Left} left
 * @property {boolean} isWhole whether the first of them is known to be the first
 */

/** @type {Readonly<Record<Left, string>>} */
const MARKS = Object.freeze({
  both: tr('Set aside: the agent goes on without this'),
  talk: tr('The agent goes on without this talk. Its work stays in the files.'),
  work: tr('The agent goes on with this talk. Its work is not in the files.'),
});

/** @param {Turn | undefined} turn one the run does not tell of any more is `undefined` @returns {Left | null} */
function leftOf(turn) {
  if (turn === undefined || (!turn.leftTalk && !turn.leftWork)) {
    return null;
  }
  if (turn.leftTalk && turn.leftWork) {
    return 'both';
  }
  return turn.leftTalk ? 'talk' : 'work';
}

/** Whether a step is words that asked to go back. @param {Step} step */
const asksBack = ({ body }) => body.kind === 'told' && body.back !== null;

/**
 * The steps that the run goes on without, by their numbers. A turn is all that was done since the one before
 * it ended, and the words the run went back with begin the next one. What was done after the last turn and
 * before a return goes with that turn.
 * @param {readonly Step[]} steps by their numbers, all of the run's own agent
 * @param {readonly Turn[]} turns
 * @param {boolean} hasOlder whether there are steps before the first of these
 * @returns {ReadonlyMap<number, Aside>}
 */
export function setAsideOf(steps, turns, hasOlder) {
  const byNumber = new Map(turns.map((turn) => [turn.number, turn]));
  /** @type {Map<number, Aside>} */
  const aside = new Map();
  /** The steps since the last end of a turn or the last return. @type {Step[]} */
  let open = [];
  let isWhole = !hasOlder;
  /** @type {Left | null} */
  let last = null;
  /** @type {Aside | null} */
  let group = null;

  /** @param {readonly Step[]} part @param {Left | null} left */
  const close = (part, left) => {
    if (part.length === 0) {
      return;
    }
    const of = left === null || group?.left === left ? group : { left, isWhole };
    group = left === null ? null : of;
    if (group !== null) {
      for (const { seq } of part) {
        aside.set(seq, group);
      }
    }
    isWhole = true;
  };

  for (const step of steps) {
    if (step.body.kind === 'went_back') {
      const words = open.filter(asksBack).at(-1);
      const next = words === undefined ? open.length : open.indexOf(words);
      close(open.slice(0, next), last);
      open = open.slice(next);
      isWhole = true;
      last = null;
    } else if (step.turn !== null) {
      last = leftOf(byNumber.get(step.turn));
      open.push(step);
      close(open, last);
      open = [];
    } else {
      open.push(step);
    }
  }
  return aside;
}

/** Whether steps are drawn muted: the agent goes on without what was said in them. @param {Aside | undefined} aside */
export const isMuted = (aside) => aside !== undefined && aside.left !== 'work';

/**
 * What is said over the first that is seen of each group, by its number.
 * @param {readonly { seq: number }[]} seen
 * @param {ReadonlyMap<number, Aside>} aside
 * @returns {ReadonlyMap<number, string>}
 */
export function marksOver(seen, aside) {
  /** @type {Set<Aside>} */
  const marked = new Set();
  return new Map(seen.flatMap(({ seq }) => {
    const group = aside.get(seq);
    if (group === undefined || !group.isWhole || marked.has(group)) {
      return [];
    }
    marked.add(group);
    return [/** @type {const} */ ([seq, MARKS[group.left]])];
  }));
}
