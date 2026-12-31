// @ts-check
/**
 * A machine that listens for its member while a case runs and answers what they ask of a run in the
 * browser: what its programs printed, where its work is, what conflicts with its base, and what became of its
 * work once that is deleted. A case changes what it holds as it goes.
 */

import { answerAsk, hearAll } from './machine-api.js';

/** How often the machine asks what is wanted of it, in milliseconds. */
const EVERY_MS = 150;

/** How large a part of an output it tells at once, in letters. */
const PART = 256 * 1024;

/** The checkout that listens there. */
export const CHECKOUT = '0123456789abcdef0123456789abcdef';

/** The machine as it names itself, also where it reports a run. */
export const MACHINE = Object.freeze({ id: '00000000000000000000000000000a11', host: 'alice-laptop' });

/**
 * What a program printed. The text is in letters of one byte; `isGone` when its file is not there any more.
 * @typedef {{ number: number, program: string, stage: string, round: number, stream: string, began_at: string, ended_at: string | null, end: string | null, text: string, isGone?: boolean }} Printed
 */

/** A program that was started at 9:00, and ended five seconds later if it did. @param {number} number @param {string} text @param {Partial<Printed>} [over] @returns {Printed} */
export function printed(number, text, over = {}) {
  const { end = 'passed' } = over;
  return {
    number,
    program: 'unit',
    stage: 'checking',
    round: 1,
    stream: 'all',
    began_at: '2026-03-02T09:00:00Z',
    ended_at: end === null ? null : '2026-03-02T09:00:05Z',
    end,
    text,
    ...over,
  };
}

/** @param {Printed} output @param {'end' | { before: number } | { after: number }} place */
function partOf({ number, text }, place) {
  const to = place === 'end' ? text.length : 'before' in place ? place.before : Math.min(place.after + PART, text.length);
  const least = Math.max(0, to - PART);
  // A part begins at a whole line.
  const from = place !== 'end' && 'after' in place ? place.after : least === 0 ? 0 : text.indexOf('\n', least) + 1;
  return { number, from, to, text: text.slice(from, to) };
}

/**
 * @typedef {object} RunMachine
 * @property {Printed[]} outputs
 * @property {{ own: string | null, opened: Record<string, unknown> }} trees
 * @property {Record<string, unknown>} conflicts
 * @property {(loses: string | undefined) => Record<string, unknown>} onDelete what comes of the work when it is to be
 *   deleted, with the commits up to `loses` where the member agreed to that
 * @property {import('./machine-api.js').Order[]} orders what the board asks it to do, as it was last told
 * @property {string[]} asked what was asked, in order
 * @property {(want: string) => void} onAsk what a case does when a tree is to be opened or removed
 * @property {() => Promise<void>} stop
 */

/**
 * Has a machine ask what is wanted of it again and again, the first time at once.
 * @param {() => Promise<void>} look
 * @returns {Promise<() => Promise<void>>} what ends it
 */
export async function keepsAsking(look) {
  let goesOn = true;
  await look();
  const ended = (async () => {
    while (goesOn) {
      await new Promise((resolve) => setTimeout(resolve, EVERY_MS));
      await look();
    }
  })();
  return async () => {
    goesOn = false;
    await ended;
  };
}

/**
 * Has the machine listen until it is stopped.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {string} run
 * @param {Parameters<typeof hearAll>[4]} [says] what else it says of itself
 * @returns {Promise<RunMachine>}
 */
export async function listening(baseUrl, token, run, says = {}) {
  /** @type {RunMachine} */
  const machine = {
    outputs: [],
    trees: { own: null, opened: { standing: 'closed', why: null } },
    conflicts: { standing: 'none' },
    onDelete: () => ({ standing: 'deleted' }),
    orders: [],
    asked: [],
    onAsk: () => {},
    stop: async () => stop(),
  };
  const look = async () => {
    const { asks, waiting } = await hearAll(baseUrl, token, CHECKOUT, MACHINE, says);
    machine.orders = waiting;
    for (const { id, want, part, loses } of asks) {
      machine.asked.push(want);
      if (want === 'outputs') {
        const output = machine.outputs.find(({ number }) => number === part?.number);
        await answerAsk(baseUrl, token, run, id, {
          outputs: machine.outputs.map(({ text, isGone = false, ...one }) => ({ ...one, size: text.length, is_kept: !isGone })),
          part: part === undefined || output === undefined || output.isGone === true ? null : partOf(output, part.place),
        });
      } else if (want === 'conflicts') {
        await answerAsk(baseUrl, token, run, id, { conflicts: machine.conflicts });
      } else if (want === 'delete_work') {
        await answerAsk(baseUrl, token, run, id, { deletion: machine.onDelete(loses) });
      } else {
        machine.onAsk(want);
        await answerAsk(baseUrl, token, run, id, { trees: machine.trees });
      }
    }
  };
  const stop = await keepsAsking(look);
  return machine;
}
