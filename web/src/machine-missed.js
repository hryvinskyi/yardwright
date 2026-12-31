// @ts-check
/**
 * The machines that were asked to listen no more and did not, for whoever closed the window of that meanwhile. That
 * nobody listens on one is said for as long as it is so.
 */

/** @typedef {import('./machine-form-desk.js').Unheard} Unheard */

/** Such a machine, and why it did not. @typedef {{ machine: import('./kanban-control.js').Machine, why: Unheard }} Missed */

/**
 * @param {object} deps
 * @param {() => import('./kanban-control.js').Known} deps.known which machines listen
 * @param {() => Promise<boolean>} deps.newer answers once a list was read that is newer than the call, and says whether one was
 */
export function missedMachines({ known, newer }) {
  /** By the checkout. @type {Map<string, Missed>} */
  const missed = new Map();
  /** Those of them that a list was without since. @type {Set<string>} */
  const gone = new Set();

  /** Whether a checkout is in the list that was read last. @param {string} listener */
  const isListed = (listener) => known().machines.some((machine) => machine.listener === listener);

  /** Forgets what is said of a machine. @param {string} listener */
  const forget = (listener) => {
    missed.delete(listener);
    gone.delete(listener);
  };

  return {
    /** Why a machine did not end; `null` when there is nothing to say of it. @param {string} listener */
    why: (listener) => missed.get(listener)?.why ?? null,

    /** All there is to say something of. @returns {readonly Missed[]} */
    all: () => [...missed.values()].filter(({ machine, why }) => why !== 'nobody' || known().status !== 'shown' || !isListed(machine.listener)),

    /** @param {Missed} one */
    add(one) {
      missed.set(one.machine.listener, one);
    },

    forget,

    /**
     * Something new is known of which machines listen. That nobody listens on one is over once it listens again. A
     * list from before that was said can still name it, so one that does counts only after one without the machine.
     */
    heard() {
      if (known().status !== 'shown') {
        return;
      }
      for (const { machine: { listener }, why } of missed.values()) {
        if (!isListed(listener)) {
          gone.add(listener);
        } else if (why === 'nobody' && gone.has(listener)) {
          forget(listener);
        }
      }
    },

    /**
     * Has the first list that is newer than what is said of a machine settle whether it listens again.
     * @param {Missed} one
     * @param {boolean} isRead whether the list that is known is such a one
     */
    async settle(one, isRead) {
      const { machine: { listener }, why } = one;
      const stands = () => why === 'nobody' && missed.get(listener) === one;
      if (!stands() || !(isRead || await newer()) || !stands()) {
        return;
      }
      if (isListed(listener)) {
        forget(listener);
      } else {
        gone.add(listener);
      }
    },
  };
}
