// @ts-check
/**
 * Reading what the viewer's machines do for the board, again and again while it matters: while a
 * request of theirs is open, while a form is open that chooses a machine, and after a read that
 * failed, when neither is known. Such changes are told to nobody else, so no event of the project says
 * when to read them. It is asked soon after some news and more and more seldom without any. While a run
 * of the viewer is at work and nothing else is awaited, it is asked seldom: its process may end without
 * a word, and only its machine tells of that. One read is under way at a time, so no answer of an older
 * one replaces a newer one; none is made while the page is hidden.
 */

import { NOT_KNOWN, isOpen } from './kanban-control.js';

/** @typedef {import('./kanban-control.js').Control} Control */
/** @typedef {import('./kanban-control.js').Known} Known */

/** How long after a read with something new the next is made, in milliseconds. */
const SOON_MS = 3000;

/** The longest wait between two reads, in milliseconds. */
const SELDOM_MS = 10_000;

/** How much longer each wait is than the one before, while nothing is new. */
const SLOWER = 1.5;

/**
 * @template H
 * @typedef {object} ControlFeedDeps
 * @property {(signal: AbortSignal) => Promise<import('./kanban-gateway.js').ReadOutcome<Control>>} read
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {() => boolean} held whether a form is open that chooses a machine
 * @property {() => boolean} works whether the board shows a run of the viewer at work
 * @property {() => void} onChange
 * @property {() => void} onSignedOut
 */

/**
 * @typedef {object} ControlFeed
 * @property {() => Known} state
 * @property {() => Promise<boolean>} news reads at once; it answers when a read that began after the call
 *   has ended, or at once when none is made, and says whether one was
 * @property {() => Promise<boolean>} newer asks for no read; it answers `true` when one that began after the call
 *   gave a list, and `false` when the feed ended before
 * @property {() => void} wake goes on reading when there is something to read for by now
 * @property {() => void} stop
 */

/**
 * @template H
 * @param {ControlFeedDeps<H>} deps
 * @returns {ControlFeed}
 */
export function openControlFeed({ read, timer, hidden, held, works, onChange, onSignedOut }) {
  const stopped = new AbortController();
  const { signal } = stopped;
  /** @type {Known} */
  let state = NOT_KNOWN;
  /** @type {{ handle: H } | null} */
  let next = null;
  let wait = SOON_MS;
  let asking = false;
  /** Those who wait for a read that has not begun yet, told whether one was made. @type {((isMade: boolean) => void)[]} */
  let waiting = [];
  /** Those who wait for a list that such a read gives, told whether one did. @type {((isRead: boolean) => void)[]} */
  let expecting = [];

  /** Tells those who wait for a list that there will be none. */
  const end = () => {
    const told = expecting;
    expecting = [];
    told.forEach((tell) => tell(false));
  };

  /** @param {Known} known */
  const set = (known) => {
    state = known;
    onChange();
  };

  const isAwaited = () => held() || state.status === 'failed' || state.orders.some(isOpen);

  const goesOn = () => isAwaited() || works();

  /** Reads once, and says whether something new came of it. @returns {Promise<boolean>} */
  const readOnce = async () => {
    const answer = await read(signal);
    if (signal.aborted) {
      return false;
    }
    if (answer.kind === 'signed-out') {
      stopped.abort();
      onSignedOut();
      return false;
    }
    if (answer.kind !== 'ok') {
      if (state.status !== 'failed') {
        set({ ...state, status: 'failed' });
      }
      return false;
    }
    const { machines, orders } = answer.value;
    const isNew = state.status === 'reading'
      || JSON.stringify([machines, orders]) !== JSON.stringify([state.machines, state.orders]);
    if (isNew || state.status !== 'shown') {
      set({ status: 'shown', machines, orders });
    }
    return isNew;
  };

  const later = () => {
    next = { handle: timer.set(() => {
      next = null;
      if (goesOn()) {
        ask();
      }
    }, isAwaited() ? wait : SELDOM_MS) };
    wait = Math.min(wait * SLOWER, SELDOM_MS);
  };

  /** Reads unless a read is under way, or nobody can see what comes of it. */
  const ask = () => {
    if (asking || signal.aborted || hidden()) {
      return;
    }
    asking = true;
    const told = waiting;
    waiting = [];
    const expected = expecting;
    expecting = [];
    readOnce().catch(onStopped).then((isNew) => {
      asking = false;
      told.forEach((tell) => tell(true));
      if (state.status === 'shown' && !signal.aborted) {
        expected.forEach((tell) => tell(true));
      } else {
        expecting.push(...expected);
      }
      if (signal.aborted) {
        waiting.forEach((tell) => tell(false));
        end();
        return;
      }
      if (isNew) {
        wait = SOON_MS;
      }
      if (waiting.length > 0) {
        ask();
      } else if (goesOn()) {
        later();
      }
    });
  };

  /** A read that was given up says nothing; any other fault is the page's own. @param {unknown} error @returns {boolean} */
  const onStopped = (error) => {
    if (!signal.aborted) {
      throw error;
    }
    return false;
  };

  return {
    state: () => state,
    news() {
      if (next !== null) {
        timer.clear(next.handle);
        next = null;
      }
      wait = SOON_MS;
      if (signal.aborted || hidden()) {
        return Promise.resolve(false);
      }
      return new Promise((resolve) => {
        waiting.push(resolve);
        ask();
      });
    },
    newer: () => (signal.aborted ? Promise.resolve(false) : new Promise((resolve) => {
      expecting.push(resolve);
    })),
    wake() {
      if (next === null && !asking && !signal.aborted && goesOn()) {
        later();
      }
    },
    stop() {
      stopped.abort();
      if (next !== null) {
        timer.clear(next.handle);
      }
      end();
    },
  };
}
