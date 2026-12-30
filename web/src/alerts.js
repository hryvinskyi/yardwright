// @ts-check
/**
 * What the board calls its person for: a run of theirs that stopped, one whose pull request waits for
 * them, and one that answered in place of a pull request. A run is told of once, when it comes to that;
 * how the board stood when it was first read is no news. An alert names no item, since a system shows it
 * to whoever sees the screen. What agents ask is told on every page, so the board leaves it out.
 */

import { isHeldUp, isWithPeople } from './kanban-runs.js';
import { ownRun } from './kanban-whose.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Board} Board */
/** @typedef {'stopped' | 'ready' | 'answered'} Reason */

/** When a run calls for its person. @type {Readonly<Record<Reason, (run: import('./kanban-runs.js').Standing) => boolean>>} */
const CALLS = Object.freeze({
  stopped: (run) => run.state === 'failed' || isHeldUp(run),
  ready: isWithPeople,
  answered: (run) => run.state === 'answered',
});

/** @type {readonly Reason[]} */
const REASONS = ['stopped', 'ready', 'answered'];

/** What each call says. @type {Readonly<Record<Reason, import('./browser-alerts.js').Alert>>} */
export const CALLED = Object.freeze({
  stopped: { title: tr('A run of yours stopped'), body: tr('Open the board in yw to see why.'), tag: 'yw-run-stopped' },
  ready: { title: tr('A run of yours is ready to review'), body: tr('Its pull request waits. Open the board in yw.'), tag: 'yw-run-ready' },
  answered: { title: tr('A run of yours answered'), body: tr('Its answer is a note on the item. Open the board in yw.'), tag: 'yw-run-answered' },
});

/**
 * The viewer's runs that call for them.
 * @param {Board} board
 * @param {Reason} why
 * @returns {ReadonlySet<string>}
 */
const callers = ({ cards }, why) => new Set(cards.flatMap((card) => {
  const own = ownRun(card);
  return own !== null && CALLS[why](own.standing) ? [own.run] : [];
}));

/**
 * What a newly read board calls the viewer for that the one before did not.
 * @param {Board | null} before `null` when none was read before
 * @param {Board} after
 * @returns {Reason[]}
 */
export function arrivals(before, after) {
  if (before === null) {
    return [];
  }
  return REASONS.filter((why) => {
    const known = callers(before, why);
    return [...callers(after, why)].some((run) => !known.has(run));
  });
}
