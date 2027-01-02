// @ts-check
/**
 * Asking a machine for its pull requests, its branches and its runs, while a form that chooses among them is open: the
 * pull requests that are listed there, and the one a person typed. What comes for another machine, for another search or for a
 * form that was closed is not taken.
 */

import { NOT_ASKED, lookAfter } from './kanban-starts.js';
import { askMachine, pause } from './machine-ask.js';

/** @typedef {import('./kanban-starts.js').StartsKnown} StartsKnown */
/** @typedef {import('./kanban-starts.js').Of} Of */
/** @typedef {Pick<import('./kanban-control.js').Machine, 'listener' | 'host'>} Asked */

/** How long the machine is not asked while a person may type on, in milliseconds. */
const TYPING_MS = 500;

/**
 * @template H
 * @param {object} deps
 * @param {import('./kanban-gateway.js').KanbanGateway['send']} deps.send
 * @param {import('./kanban-gateway.js').KanbanGateway['starts']} deps.read
 * @param {import('./coalesce.js').Timer<H>} deps.timer
 * @param {() => void} deps.onChange
 * @param {() => void} deps.onSignedOut
 */
export function createStartsDesk({ send, read, timer, onChange, onSignedOut }) {
  let known = /** @type {StartsKnown} */ (NOT_ASKED);
  /** @type {Asked | null} */
  let on = null;
  /** What ends the question under way, by what is asked for. @type {Partial<Record<Of, AbortController>>} */
  const asking = {};

  /** @param {Partial<StartsKnown>} change */
  const set = (change) => {
    known = { ...known, ...change };
    onChange();
  };

  /** Turns to a machine, or to none, and gives up what another was asked. @param {Asked | null} machine */
  const turnTo = (machine) => {
    if (machine?.listener !== on?.listener) {
      asking.list?.abort();
      asking.one?.abort();
      known = { ...NOT_ASKED, listener: machine?.listener ?? null };
    }
    on = machine;
  };

  /**
   * @param {Of} of
   * @param {Asked} machine
   * @param {string} sought
   * @param {boolean} waits whether the person may type on
   */
  const ask = async (of, { listener, host }, sought, waits) => {
    asking[of]?.abort();
    const { signal } = asking[of] = new AbortController();
    // The pull requests of the search before stay in sight, so that the list does not jump at every letter.
    set({ [of]: { ...known[of], ...(of === 'one' ? { pulls: [] } : {}), sought, standing: 'asking', why: null } });
    if (waits) {
      await pause(timer, TYPING_MS, signal);
    }
    if (signal.aborted) {
      return;
    }
    const heard = await askMachine({
      make: () => send({
        method: 'POST',
        path: `/run-listeners/${encodeURIComponent(listener)}/asks`,
        body: { want: 'starts', ...(sought === '' ? {} : { search: sought }) },
      }),
      read: (made, reading) => read(listener, made, reading),
      timer,
      leaves: () => false,
    }, signal);
    if (signal.aborted) {
      return;
    }
    const { look, told } = lookAfter(heard, { of, sought, host });
    set({ [of]: look, ...(told === null ? {} : { told }) });
    if (heard.kind === 'signed-out') {
      onSignedOut();
    }
  };

  /** @param {Of} of @param {Asked} machine @param {string} sought @param {boolean} waits */
  const start = (of, machine, sought, waits) => {
    ask(of, machine, sought, waits).catch((error) => console.error('yw: a machine could not be asked what a run can begin from', error));
  };

  return {
    known: () => known,

    /**
     * Has a machine list the pull requests that a search finds, `''` for all that are open, and tell what
     * else a run can begin from. What it was asked already is not asked again.
     * @param {Asked} machine
     * @param {string} sought
     */
    look(machine, sought) {
      turnTo(machine);
      const { standing, sought: before } = known.list;
      if (standing === 'unasked' || before !== sought) {
        start('list', machine, sought, standing !== 'unasked');
      }
    },

    /**
     * Has a machine look for one pull request; `''` for none.
     * @param {Asked} machine
     * @param {string} named by its number or its address
     */
    find(machine, named) {
      turnTo(machine);
      const { standing, sought } = known.one;
      if (named === '') {
        if (standing !== 'unasked') {
          asking.one?.abort();
          set({ one: NOT_ASKED.one });
        }
      } else if (standing === 'unasked' || sought !== named) {
        start('one', machine, named, true);
      }
    },

    /** Asks once more for what did not come. @param {Of} of */
    again(of) {
      if (on !== null && known[of].standing === 'failed') {
        start(of, on, known[of].sought, false);
      }
    },

    /** Forgets everything: the form that asked is gone. */
    leave() {
      turnTo(null);
      onChange();
    },
  };
}
