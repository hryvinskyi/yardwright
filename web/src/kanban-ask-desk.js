// @ts-check
/**
 * Asking the machine of one run at a time for one thing, while a person looks at what it says. What it told
 * last stays in sight while it is asked again about the same run.
 */

import { askInTurns } from './kanban-machine.js';

/** @typedef {import('./kanban-machine.js').Want} Want */
/** @typedef {import('./kanban-machine.js').Problem} Problem */
/** @typedef {import('./kanban-machine-answer.js').MachineAnswer} MachineAnswer */

/**
 * What is known of one run.
 * @template A
 * @typedef {object} Told
 * @property {string | null} run the run that is asked about; `null` for none
 * @property {'reading' | 'shown' | Problem} status how the last ask went
 * @property {string | null} says why the server refused it
 * @property {A | null} answer what the machine told last
 */

/** What an ask is made with, whatever is asked. @template H @typedef {Parameters<typeof askInTurns<H>>[0]} AskDeps */

/** @type {Readonly<Told<never>>} */
export const NOBODY_ASKED = Object.freeze({ run: null, status: 'reading', says: null, answer: null });

/**
 * @template A
 * @template H
 * @param {AskDeps<H>} deps
 * @param {{
 *   wanted: () => Want,
 *   read: (answer: MachineAnswer) => A | null,
 *   again: (answer: A) => number | null,
 *   once?: boolean,
 *   onChange: () => void,
 * }} about `read` takes what was asked for out of an answer, `null` when it holds something else; `again` is how
 *   long after an answer the machine is asked once more, in milliseconds, `null` for not at all; and `once` whether
 *   only the person asks again after a problem
 */
export function createAskDesk(deps, { wanted, read, again, once = false, onChange }) {
  /** @type {Told<A>} */
  let told = NOBODY_ASKED;
  /** @type {ReturnType<typeof askInTurns> | null} */
  let turns = null;

  /** @param {Told<A>} now */
  const set = (now) => {
    told = now;
    onChange();
  };

  return {
    known: () => told,

    /** Asks about a run, in place of what is asked now. @param {string} run */
    look(run) {
      turns?.stop();
      set({ run, status: 'reading', says: null, answer: told.run === run ? told.answer : null });
      turns = askInTurns(deps, run, {
        wanted,
        once,
        take: (heard) => {
          const answer = read(heard);
          if (answer === null) {
            set({ ...told, status: 'failed', says: null });
            return null;
          }
          const wait = again(answer);
          set({ run, status: 'shown', says: null, answer });
          return wait;
        },
        fail: (status, says) => set({ ...told, status, says }),
      });
      turns.now();
    },

    /** Asks nothing more, and forgets what was told. */
    leave() {
      turns?.stop();
      if (told.run !== null) {
        set(NOBODY_ASKED);
      }
    },
  };
}
