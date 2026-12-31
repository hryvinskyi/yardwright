// @ts-check
/**
 * What the programs of a run printed, read of its machine while somebody looks at it: the list of the
 * outputs, and of the one that is shown its end first, what comes before it when that is asked for, and
 * what is printed meanwhile.
 */

import { askInTurns } from './kanban-machine.js';
import { beginsAt, endsAt, firstToShow, heldWith } from './kanban-printed.js';

/** @typedef {import('./kanban-machine-answer.js').Output} Output */

/**
 * @typedef {object} OutputsState
 * @property {'reading' | 'shown' | import('./kanban-machine.js').Problem} status how the last ask went;
 *   what was read before a problem stays
 * @property {string | null} says why the server refused it
 * @property {readonly Output[] | null} outputs `null` until the machine told them
 * @property {number | null} chosen the output that is shown
 * @property {import('./kanban-printed.js').Held | null} held what was read of it
 * @property {boolean} isGone whether the machine has no such output, or no more
 * @property {boolean} readingOlder
 */

/** @type {Readonly<OutputsState>} */
export const NOTHING_HEARD = Object.freeze({ status: 'reading', says: null, outputs: null, chosen: null, held: null, isGone: false, readingOlder: false });

/** How long after a part of what a program at work prints the next is asked for, in milliseconds. */
const SOON_MS = 2000;

/** How long after the list it is asked for again while the run may start other programs. */
const SELDOM_MS = 5000;

/**
 * How far behind its end an output that goes on is read on from where it was left, in bytes, unless a
 * person reads above.
 */
const FAR = 1024 * 1024;

/** How much of an output that goes on is kept while its end is in sight, in bytes. */
const KEPT = 4 * 1024 * 1024;

/** With how much of it nothing more is read at its end while a person reads above. All of that stays. */
const FULL = 16 * 1024 * 1024;

/**
 * @template H
 * @typedef {object} OutputsDeps
 * @property {import('./kanban-machine.js').Ask} ask
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {(state: OutputsState) => void} onChange
 * @property {() => void} onSignedOut
 */

/**
 * @template H
 * @param {OutputsDeps<H>} deps
 * @param {string} run
 */
export function openOutputs({ onChange, ...deps }, run) {
  /** @type {OutputsState} */
  let state = NOTHING_HEARD;
  let works = false;
  /** Whether nobody looks at it. */
  let rests = true;
  /** Whether a person named the output that is shown. */
  let isNamed = false;
  /** Whether the one that says most is looked for among those told next. */
  let chooses = false;
  /** Whether a person reads above the end of what is shown. */
  let isAbove = false;
  /** Whether the last ask was for a part of the output. */
  let asksPart = false;

  /** @param {Partial<OutputsState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    onChange(state);
  };

  /** Shows another output, of which nothing is read yet. @param {number | null} chosen @param {Partial<OutputsState>} [change] */
  const turnTo = (chosen, change = {}) => {
    isAbove = false;
    set({ ...change, chosen, held: null, isGone: false, readingOlder: false });
  };

  const shown = () => state.outputs?.find(({ number }) => number === state.chosen) ?? null;

  /** Which part of what is shown to ask for; `null` for none. @returns {import('./kanban-machine.js').Place | null} */
  const place = () => {
    const { held, readingOlder } = state;
    if (held === null) {
      return 'end';
    }
    if (readingOlder) {
      return { before: beginsAt(held) };
    }
    if (isAbove) {
      return endsAt(held) - beginsAt(held) < FULL ? { after: endsAt(held) } : null;
    }
    return (shown()?.size ?? 0) - endsAt(held) > FAR ? 'end' : { after: endsAt(held) };
  };

  /** How long to wait for the next ask. @param {boolean} hasGrown whether the last one brought anything */
  const wait = (hasGrown) => {
    const { chosen, held, isGone } = state;
    const output = shown();
    if (chosen !== null && !isGone) {
      if (held === null || (hasGrown && output !== null && endsAt(held) < output.size)) {
        return 0;
      }
      if (output?.end === null) {
        return SOON_MS;
      }
    }
    return works ? SELDOM_MS : null;
  };

  const turns = askInTurns(deps, run, {
    wanted: () => {
      const { chosen } = state;
      const wanted = chosen === null ? null : place();
      asksPart = wanted !== null;
      return chosen === null || wanted === null ? { want: 'outputs' } : { want: 'outputs', part: { number: chosen, place: wanted } };
    },
    take: (answer) => {
      if (answer.kind !== 'outputs') {
        set({ status: 'failed', says: null, readingOlder: false });
        return null;
      }
      const { outputs, part } = answer;
      const first = firstToShow(outputs)?.number ?? null;
      const chosen = chooses ? first : state.chosen ?? first;
      chooses = false;
      if (chosen !== state.chosen) {
        turnTo(chosen, { status: 'shown', says: null, outputs });
        return wait(false);
      }
      set({
        status: 'shown',
        says: null,
        outputs,
        held: part === null ? state.held : heldWith(state.held, part, isAbove ? Infinity : KEPT),
        isGone: asksPart && part === null,
        readingOlder: false,
      });
      return wait(part !== null && part.to > part.from);
    },
    fail: (status, says) => set({ status, says, readingOlder: false }),
  });

  return {
    run,

    /**
     * Shows an output of the run from now on.
     * @param {number | null} number `null` for the one that says most when somebody comes to look
     * @param {boolean} isAtWork whether the run may start other programs
     */
    show(number, isAtWork) {
      const isOther = number !== null && number !== state.chosen;
      const isLeft = number === null && isNamed;
      const isDue = rests || isLeft || (isAtWork && !works);
      chooses = number === null && (chooses || rests || isLeft);
      isNamed = number !== null;
      works = isAtWork;
      rests = false;
      if (isOther) {
        turnTo(number);
      }
      if (isOther || isDue) {
        turns.now();
      }
    },

    /** A person reads above the end of what is shown, or is at it again. @param {boolean} above */
    readsAbove(above) {
      isAbove = above;
      if (!above && state.held !== null && endsAt(state.held) < (shown()?.size ?? 0)) {
        turns.now();
      }
    },

    /** Reads what comes before what was read. */
    older() {
      if (state.held !== null && beginsAt(state.held) > 0) {
        set({ readingOlder: true });
        turns.now();
      }
    },

    /** Asks at once. */
    again: turns.now,

    /** Asks nothing until an output is to be shown again. */
    stop() {
      rests = true;
      isAbove = false;
      turns.stop();
    },
  };
}
