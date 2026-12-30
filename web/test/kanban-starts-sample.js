/** What a machine says a run can begin from, as the tests of a start hold it. */

import { NOT_ASKED } from '../src/kanban-start-point.js';
import { RUN, machine } from './kanban-sample.js';

/** @typedef {import('../src/kanban-start-point.js').Starts} Starts */

/** The commit the pull requests show. */
export const HEAD = 'a'.repeat(40);

/** An open pull request of bob's, in the same repository. @param {Partial<import('../src/kanban-start-point.js').OfferedPull>} [over] @returns {import('../src/kanban-start-point.js').OfferedPull} */
export const offeredPull = (over = {}) => ({
  number: 12, title: 'Round the bill', author: 'bob', branch: 'bob/round', base: 'main', head: HEAD, isOwn: false, isDraft: false, isFork: false, whyNot: null, ...over,
});

/** A run that is over without a pull request. @param {Partial<import('../src/kanban-start-point.js').OfferedRun>} [over] @returns {import('../src/kanban-start-point.js').OfferedRun} */
export const offeredRun = (over = {}) => ({ run: RUN, item: 42, branch: 'alice/42-round', pull: null, ...over });

/** @param {Starts['pulls']['pulls']} pulls @param {Starts['pulls']['rest']} [rest] @returns {Starts['pulls']} */
export const listed = (pulls, rest = 'nothing') => ({ pulls, rest, why: null });

/** @param {Partial<Starts>} over @returns {Starts} */
const starts = (over) => ({ pulls: listed([]), branches: [], allBranches: true, runs: [], allRuns: true, ...over });

/** An answer of the machine. @param {Partial<Starts>} over @returns {{ kind: 'answered', answer: Starts }} */
export const answered = (over) => ({ kind: 'answered', answer: starts(over) });

/** What is known once the machine told of every pull request. @param {Partial<Starts>} over @returns {import('../src/kanban-start-point.js').StartsKnown} */
export function toldOf(over) {
  const told = starts(over);
  return { ...NOT_ASKED, listener: machine().listener, told, list: { sought: '', standing: 'told', why: null, pulls: told.pulls.pulls, rest: told.pulls.rest } };
}
