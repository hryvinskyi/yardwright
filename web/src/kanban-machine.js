// @ts-check
/**
 * Asking the machine of a run something while its owner looks at the run, until nobody sees the page any
 * more. Nothing asked here changes the run, so what came to nothing is asked anew.
 */

import { askMachine } from './machine-ask.js';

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

/** How long after a problem the machine is asked again, in milliseconds. */
const AGAIN_MS = 10_000;

/** How often it is looked whether somebody sees the page again, in milliseconds. */
const SEEN_MS = 1000;

/** What the server refuses an ask with. @type {Readonly<Record<string, Problem>>} */
const REFUSED = Object.freeze({ nobody_listens: 'nobody', not_found: 'missing' });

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
  const heard = await askMachine({
    make: () => gateway.send({ method: 'POST', path: `/runs/${encodeURIComponent(run)}/asks`, body: want }),
    read: (ask) => gateway.answer(run, ask, signal),
    timer,
    leaves: hidden,
  }, signal);
  return heard.kind === 'refused' ? { kind: REFUSED[heard.code] ?? 'failed' } : heard;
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
