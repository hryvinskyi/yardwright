// @ts-check
/**
 * What is read of what an item affects: once when its section comes into view, and after that only when a
 * person asks. What was read stays in sight until the next is there, or when that could not be read.
 */

import { latestRead } from './latest-read.js';

/** @typedef {import('./kanban-impact.js').Impact} Impact */

/** How the last read went, and what was read before or by it. @typedef {{ status: 'reading' | 'shown' | 'failed', value: Impact | null }} ImpactState */

/** @type {Readonly<ImpactState>} */
export const NO_IMPACT = Object.freeze({ status: 'reading', value: null });

/**
 * @typedef {object} ImpactFeed
 * @property {() => void} start reads it, unless that was done
 * @property {(revisions: readonly string[]) => void} choose reads it at these revisions of the branches
 * @property {() => void} again reads once more what was asked for last
 * @property {() => void} stop
 */

/**
 * @param {{
 *   read: (revisions: readonly string[], signal: AbortSignal) => Promise<import('./kanban-gateway.js').ReadOutcome<Impact>>,
 *   onChange: (state: ImpactState) => void,
 * }} deps
 * @returns {ImpactFeed}
 */
export function openImpact({ read, onChange }) {
  /** @type {ImpactState} */
  let state = NO_IMPACT;
  /** @type {readonly string[] | null} */
  let asked = null;
  const reads = latestRead('what an item affects');

  /** @param {Partial<ImpactState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    onChange(state);
  };

  /** @param {readonly string[]} revisions */
  const ask = async (revisions) => {
    asked = revisions;
    set({ status: 'reading' });
    const answer = await reads.ask((signal) => read(revisions, signal));
    if (answer !== null && answer.kind !== 'signed-out') {
      set(answer.kind === 'ok' ? { status: 'shown', value: answer.value } : { status: 'failed' });
    }
  };

  return {
    start: () => {
      if (asked === null) {
        ask([]);
      }
    },
    choose: (revisions) => {
      ask(revisions);
    },
    again: () => {
      ask(asked ?? []);
    },
    stop: reads.stop,
  };
}
