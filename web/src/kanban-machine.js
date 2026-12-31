// @ts-check
/**
 * Asking the machine of a run something while its owner looks at the run, until nobody sees the page any
 * more. What came to nothing can be asked anew: an ask changes nothing of the run, or, where it deletes the
 * work of one that is over, a repeat goes on with what is left.
 */

import { refusalText } from './kanban-outcomes.js';
import { askMachine } from './machine-ask.js';

/** @typedef {import('./kanban-machine-answer.js').MachineAnswer} MachineAnswer */

/** Which part of an output: its end, or what comes before or after a place in it. @typedef {'end' | { before: number } | { after: number }} Place */

/**
 * What can be asked: the outputs of the run, with a part of one of them, or its trees, after one was
 * opened or removed when that is wanted; which files of its pull request conflict; or to have its work
 * deleted, with the commits that are nowhere else up to `loses` when its owner agreed to lose them.
 * @typedef {{ want: 'outputs', part?: { number: number, place: Place } } | { want: 'trees' | 'open_tree' | 'close_tree' | 'conflicts' }
 *   | { want: 'delete_work', loses?: string }} Want
 */

/**
 * Why there is no answer: no checkout listens on the machine; it did not answer in time; the server has
 * no such run of the viewer's; it is busy with another change, or there was no connection, so nothing was
 * asked; it refuses to ask this; it could not be reached, or failed in the middle, so the machine may have
 * heard of it or not; the session ended before anything was asked, or was `cut-off` between the ask and its
 * answer; or the page was hidden before the answer came.
 * @typedef {'nobody' | 'silent' | 'missing' | 'busy' | 'unsent' | 'refused' | 'failed' | 'signed-out' | 'cut-off' | 'given-up'} Problem
 */

/**
 * What came of an ask; `says` is why the server refuses it.
 * @typedef {{ kind: 'answered', answer: MachineAnswer } | { kind: 'refused', says: string }
 *   | { kind: Exclude<Problem, 'refused'> }} Heard
 */

/** @typedef {(run: string, want: Want, signal: AbortSignal) => Promise<Heard>} Ask */

/** How long after a problem the machine is asked again, in milliseconds. */
const AGAIN_MS = 10_000;

/** How often it is looked whether somebody sees the page again, in milliseconds. */
const SEEN_MS = 1000;

/**
 * The refusals with a kind of their own, by their code; any other says why in its words.
 * @type {ReadonlyMap<string, 'nobody' | 'missing' | 'busy' | 'unsent'>}
 */
const REFUSALS = new Map(/** @type {const} */ ([['nobody_listens', 'nobody'], ['not_found', 'missing'], ['store_busy', 'busy'], ['not_sent', 'unsent']]));

/** The problems of a session that is over. @type {ReadonlySet<Problem>} */
export const SESSION_OVER = new Set(/** @type {const} */ (['signed-out', 'cut-off']));

/** The problems that asking the same again does not settle. @type {ReadonlySet<Problem>} */
const LASTING = new Set(/** @type {const} */ (['missing', 'refused', ...SESSION_OVER]));

/** What a refusal comes to. @param {Parameters<typeof refusalText>[0]} refusal @returns {Heard} */
const refused = (refusal) => {
  const kind = REFUSALS.get(refusal.code);
  return kind === undefined ? { kind: 'refused', says: refusalText(refusal) } : { kind };
};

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
  let isMade = false;
  const heard = await askMachine({
    make: async () => {
      const made = await gateway.send({ method: 'POST', path: `/runs/${encodeURIComponent(run)}/asks`, body: want });
      isMade = made.kind === 'ok';
      return made;
    },
    read: (ask) => gateway.answer(run, ask, signal),
    timer,
    leaves: hidden,
  }, signal);
  if (heard.kind === 'signed-out' && isMade) {
    return { kind: 'cut-off' };
  }
  return heard.kind === 'refused' ? refused(heard) : heard;
};

/**
 * What is asked in turns, one ask after the other.
 * @typedef {object} Turns
 * @property {() => Want} wanted what to ask next
 * @property {(answer: MachineAnswer) => number | null} take answers how long after it the next is asked,
 *   in milliseconds; `null` when nothing more is to come
 * @property {(why: Problem, says: string | null) => void} fail `says` is why the server refuses the ask
 * @property {boolean} [once] whether nothing is asked again by itself after a problem; a page that was hidden
 *   before the answer came is one too, unless the answer before it had more to come
 */

/**
 * Asks the machine of `run` in turns. After a problem that may pass it is asked again after a while, since a
 * machine may begin to listen. None is asked while nobody can see the page.
 * @template H
 * @param {{ ask: Ask, timer: import('./coalesce.js').Timer<H>, hidden: () => boolean, onSignedOut: () => void }} deps
 * @param {string} run
 * @param {Turns} turns
 */
export function askInTurns({ ask, timer, hidden, onSignedOut }, run, { wanted, take, fail, once = false }) {
  let asking = new AbortController();
  /** @type {{ handle: H } | null} */
  let next = null;
  /** Whether the last answer had more to come. */
  let isUnderWay = false;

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

  const askNext = async () => {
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
    if (heard.kind === 'answered') {
      const wait = take(heard.answer);
      isUnderWay = wait !== null;
      if (wait !== null) {
        later(wait);
      }
      return;
    }
    if (heard.kind === 'given-up' && (!once || isUnderWay)) {
      later(SEEN_MS);
      return;
    }
    isUnderWay = false;
    fail(heard.kind, heard.kind === 'refused' ? heard.says : null);
    if (SESSION_OVER.has(heard.kind)) {
      onSignedOut();
    }
    if (!once && !LASTING.has(heard.kind)) {
      later(AGAIN_MS);
    }
  };

  /** Asks at once, in place of what is asked now. */
  const now = () => {
    askNext().catch((error) => console.error('yw: a machine could not be asked', error));
  };

  return { now, stop };
}
