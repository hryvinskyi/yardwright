// @ts-check
/**
 * Asking the machine of a run something while its owner looks at the run. The server only passes it on:
 * the machine hears of it when it next asks the server for something to do, so an ask is made first and
 * its answer read again and again until it is there or nobody sees the page any more. Nothing asked here
 * changes the run, so what came to nothing is asked anew.
 */

import { parseAsk } from './kanban-machine-answer.js';

/** @typedef {import('./kanban-machine-answer.js').MachineAnswer} MachineAnswer */

/** Which part of an output: its end, or what comes before or after a place in it. @typedef {'end' | { before: number } | { after: number }} Place */

/**
 * What can be asked: the outputs of the run, with a part of one of them, or its trees, after one was
 * opened or removed when that is wanted.
 * @typedef {{ want: 'outputs', part?: { number: number, place: Place } } | { want: 'trees' | 'open_tree' | 'close_tree' }} Want
 */

/**
 * Why there is no answer: no checkout listens on the machine; it did not answer in time; the server has
 * no such run of the viewer's; or the server could not be reached.
 * @typedef {'nobody' | 'silent' | 'missing' | 'failed'} Problem
 */

/** @typedef {{ kind: 'answered', answer: MachineAnswer } | { kind: Problem | 'signed-out' | 'given-up' }} Heard */

/** @typedef {(run: string, want: Want, signal: AbortSignal) => Promise<Heard>} Ask */

/** How long after an ask was made, and after each look, its answer is looked for, in milliseconds. */
const LOOK_MS = 500;

/** How long after a problem the machine is asked again, in milliseconds. */
const AGAIN_MS = 10_000;

/** How often it is looked whether somebody sees the page again, in milliseconds. */
const SEEN_MS = 1000;

/** What the server refuses an ask with. @type {Readonly<Record<string, Problem>>} */
const REFUSED = Object.freeze({ nobody_listens: 'nobody', not_found: 'missing' });

/**
 * @template H
 * @param {import('./coalesce.js').Timer<H>} timer
 * @param {number} ms
 * @param {AbortSignal} signal ends the wait
 * @returns {Promise<void>}
 */
const pause = (timer, ms, signal) => new Promise((resolve) => {
  const handle = timer.set(resolve, ms);
  signal.addEventListener('abort', () => {
    timer.clear(handle);
    resolve();
  }, { once: true });
});

/**
 * The way to ask the machines through the board's door.
 * @template H
 * @param {{
 *   gateway: Pick<import('./kanban-gateway.js').KanbanGateway, 'send' | 'answer'>,
 *   timer: import('./coalesce.js').Timer<H>,
 *   hidden: () => boolean,
 * }} deps `hidden` says whether nobody can see the page
 * @returns {Ask}
 */
export const machineAsker = ({ gateway, timer, hidden }) => async (run, want, signal) => {
  try {
    const made = await gateway.send({ method: 'POST', path: `/runs/${encodeURIComponent(run)}/asks`, body: want });
    if (made.kind !== 'ok') {
      return { kind: made.kind === 'signed-out' ? 'signed-out' : (made.kind === 'refused' && REFUSED[made.code]) || 'failed' };
    }
    const ask = parseAsk(made.body);
    while (!signal.aborted) {
      await pause(timer, LOOK_MS, signal);
      if (hidden()) {
        break;
      }
      const read = signal.aborted ? null : await gateway.answer(run, ask, signal);
      if (read !== null && read.kind !== 'ok') {
        return { kind: read.kind === 'missing' ? 'silent' : read.kind };
      }
      if (read !== null && read.value !== null) {
        return { kind: 'answered', answer: read.value };
      }
    }
  } catch (error) {
    if (!signal.aborted) {
      console.error('yw: the machine of a run could not be asked', error);
      return { kind: 'failed' };
    }
  }
  return { kind: 'given-up' };
};

/**
 * What is asked in turns, one ask after the other.
 * @typedef {object} Turns
 * @property {() => Want} wanted what to ask next
 * @property {(answer: MachineAnswer) => number | null} take answers how long after it the next is asked,
 *   in milliseconds; `null` when nothing more is to come
 * @property {(why: Problem) => void} fail
 */

/**
 * Asks the machine of `run` in turns. After a problem it is asked again after a while, since a machine
 * may begin to listen. None is asked while nobody can see the page.
 * @template H
 * @param {{ ask: Ask, timer: import('./coalesce.js').Timer<H>, hidden: () => boolean, onSignedOut: () => void }} deps
 * @param {string} run
 * @param {Turns} turns
 */
export function askInTurns({ ask, timer, hidden, onSignedOut }, run, { wanted, take, fail }) {
  let asking = new AbortController();
  /** @type {{ handle: H } | null} */
  let next = null;

  const stop = () => {
    asking.abort();
    if (next !== null) {
      timer.clear(next.handle);
      next = null;
    }
  };

  /** @param {number} ms */
  const later = (ms) => {
    next = {
      handle: timer.set(() => {
        next = null;
        now();
      }, ms),
    };
  };

  /** Asks at once, in place of what is asked now. */
  const now = async () => {
    stop();
    if (hidden()) {
      later(SEEN_MS);
      return;
    }
    asking = new AbortController();
    const { signal } = asking;
    const heard = await ask(run, wanted(), signal);
    if (signal.aborted) {
      return;
    }
    if (heard.kind === 'given-up') {
      later(SEEN_MS);
      return;
    }
    if (heard.kind === 'signed-out') {
      onSignedOut();
      return;
    }
    if (heard.kind !== 'answered') {
      fail(heard.kind);
      if (heard.kind !== 'missing') {
        later(AGAIN_MS);
      }
      return;
    }
    const wait = take(heard.answer);
    if (wait !== null) {
      later(wait);
    }
  };

  return { now, stop };
}
