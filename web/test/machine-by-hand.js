// @ts-check
/** A machine that a test answers for, one ask at a time, and a timer that it rings by hand. */

import assert from 'node:assert/strict';

import { settle } from './kanban-harness.js';

/** @typedef {import('../src/kanban-machine.js').Want} Want */
/** @typedef {import('../src/kanban-machine.js').Heard} Heard */

/** A timer that a test rings by hand. */
export function bell() {
  /** @type {Set<{ run: () => void, ms: number }>} */
  const waiting = new Set();
  return {
    timer: {
      set: (/** @type {() => void} */ run, /** @type {number} */ ms) => {
        const one = { run, ms };
        waiting.add(one);
        return one;
      },
      clear: (/** @type {{ run: () => void, ms: number }} */ one) => {
        waiting.delete(one);
      },
    },
    waits: () => [...waiting].map(({ ms }) => ms),
    /** Lets the time pass until the next is due. */
    async ring() {
      const soonest = Math.min(...[...waiting].map(({ ms }) => ms));
      const due = [...waiting].filter(({ ms }) => ms === soonest);
      due.forEach((one) => waiting.delete(one));
      due.forEach(({ run }) => run());
      await settle();
    },
  };
}

/** A machine that a test answers for, one ask at a time. */
export function machineOf() {
  /** @type {{ run: string, want: Want, signal: AbortSignal, hears: (heard: Heard) => Promise<void> }[]} */
  const asks = [];
  const clock = bell();
  const seen = { hidden: false, signedOut: 0 };
  return {
    asks,
    ...clock,
    seen,
    wants: () => asks.map(({ want }) => want),
    /** @param {Heard} heard */
    async hears(heard) {
      const last = asks.at(-1);
      assert.ok(last !== undefined && !last.signal.aborted);
      await last.hears(heard);
    },
    deps: {
      ask: (/** @type {string} */ run, /** @type {Want} */ want, /** @type {AbortSignal} */ signal) => new Promise((/** @type {(heard: Heard) => void} */ resolve) => {
        asks.push({
          run,
          want,
          signal,
          hears: async (heard) => {
            resolve(heard);
            await settle();
          },
        });
      }),
      timer: clock.timer,
      hidden: () => seen.hidden,
      onSignedOut: () => {
        seen.signedOut += 1;
      },
    },
  };
}
