// @ts-check
/**
 * Asking a machine something while a person looks at the page. The server only passes it on: the machine
 * hears of it when it next asks the server for something to do, so an ask is made once and its answer
 * read again and again until it is there. An ask that nobody answered in time is gone from the server.
 */

import { id, record } from './shape.js';

/**
 * What came of an ask: the answer; the server's refusal to pass it on; none in time; the server could not
 * be reached, or was understood in no way, so the machine may have heard of it or not; or nobody waits
 * for it any more.
 * @template A
 * @typedef {{ kind: 'answered', answer: A } | Extract<import('./kanban-gateway.js').ChangeOutcome, { kind: 'refused' }>
 *   | { kind: 'silent' | 'failed' | 'signed-out' | 'given-up' }} Heard
 */

/** How long after an ask was made, and after each look, its answer is looked for, in milliseconds. */
const LOOK_MS = 500;

/**
 * Waits.
 * @template H
 * @param {import('./coalesce.js').Timer<H>} timer
 * @param {number} ms
 * @param {AbortSignal} signal ends the wait
 * @returns {Promise<void>}
 */
export const pause = (timer, ms, signal) => new Promise((resolve) => {
  const giveUp = () => {
    timer.clear(handle);
    resolve();
  };
  const handle = timer.set(() => {
    signal.removeEventListener('abort', giveUp);
    resolve();
  }, ms);
  signal.addEventListener('abort', giveUp, { once: true });
});

/**
 * Asks, and waits for the answer.
 * @template A
 * @template H
 * @param {{
 *   make: () => Promise<import('./kanban-gateway.js').ChangeOutcome>,
 *   read: (ask: number, signal: AbortSignal) => Promise<import('./kanban-gateway.js').ReadOutcome<A | null>>,
 *   timer: import('./coalesce.js').Timer<H>,
 *   leaves: () => boolean,
 * }} deps `read` reads the answer to the ask that was made, `null` while there is none; `leaves` says
 *   whether the answer is wanted no more
 * @param {AbortSignal} signal
 * @returns {Promise<Heard<A>>}
 */
export async function askMachine({ make, read, timer, leaves }, signal) {
  try {
    const made = await make();
    if (made.kind !== 'ok') {
      return made.kind === 'unknown' ? { kind: 'failed' } : made;
    }
    const ask = id(record(made.body, '$').ask, '$.ask');
    while (!signal.aborted) {
      await pause(timer, LOOK_MS, signal);
      if (leaves()) {
        break;
      }
      const heard = signal.aborted ? null : await read(ask, signal);
      if (heard !== null && heard.kind !== 'ok') {
        return { kind: heard.kind === 'missing' ? 'silent' : heard.kind };
      }
      if (heard !== null && heard.value !== null) {
        return { kind: 'answered', answer: heard.value };
      }
    }
  } catch (error) {
    if (!signal.aborted) {
      console.error('yw: a machine could not be asked', error);
      return { kind: 'failed' };
    }
  }
  return { kind: 'given-up' };
}
