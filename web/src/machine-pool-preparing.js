// @ts-check
/**
 * Asking machines how far the worktrees of their pools are, again and again while a person waits for that. A
 * machine is asked seldom, once at a time, and never while nobody sees the page.
 */

/** How long after an answer the machine is asked again, in milliseconds. */
const EVERY_MS = 10_000;

/**
 * A machine that is asked on: what ends it, and the wait for the next ask, `null` while an ask is under way
 * or nobody sees the page.
 * @template H
 * @typedef {{ ends: AbortController, wait: { handle: H } | null, isAsking: boolean }} Followed
 */

/**
 * @template H
 * @param {{
 *   ask: (listener: string, signal: AbortSignal) => Promise<boolean>,
 *   timer: import('./coalesce.js').Timer<H>,
 *   hidden: () => boolean,
 * }} deps `ask` asks a machine once, and says whether it is to be asked again
 */
export function followPreparing({ ask, timer, hidden }) {
  /** @type {Map<string, Followed<H>>} */
  const followed = new Map();

  /** @param {string} listener @param {Followed<H>} one */
  const later = (listener, one) => {
    one.wait = { handle: timer.set(() => {
      one.wait = null;
      now(listener, one);
    }, EVERY_MS) };
  };

  /** @param {string} listener @param {Followed<H>} one */
  const now = (listener, one) => {
    if (hidden()) {
      return;
    }
    one.isAsking = true;
    ask(listener, one.ends.signal).catch((error) => {
      console.error('yw: a machine could not be asked how far its worktrees are', error);
      return false;
    }).then((goesOn) => {
      one.isAsking = false;
      if (one.ends.signal.aborted) {
        return;
      }
      if (goesOn) {
        later(listener, one);
      } else {
        followed.delete(listener);
      }
    });
  };

  /** @param {string} listener */
  const leave = (listener) => {
    const one = followed.get(listener);
    if (one !== undefined) {
      one.ends.abort();
      if (one.wait !== null) {
        timer.clear(one.wait.handle);
      }
      followed.delete(listener);
    }
  };

  return {
    /** Asks a machine on, from a while after now. @param {string} listener */
    follow(listener) {
      if (!followed.has(listener)) {
        /** @type {Followed<H>} */
        const one = { ends: new AbortController(), wait: null, isAsking: false };
        followed.set(listener, one);
        later(listener, one);
      }
    },

    leave,

    /** Asks those whose time came while nobody saw the page. */
    wake() {
      for (const [listener, one] of followed) {
        if (one.wait === null && !one.isAsking) {
          now(listener, one);
        }
      }
    },

    stop() {
      for (const listener of [...followed.keys()]) {
        leave(listener);
      }
    },
  };
}
