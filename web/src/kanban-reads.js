// @ts-check
/**
 * Reading what the board shows: the board, the item whose window is open, the steps of the run a person
 * looks at in it, and, while they look at that, what the run changed and what its reviewers said.
 *
 * Several reads may be under way at once — one for an event, one after the person's own change — so
 * each is numbered, and an answer older than the one shown is dropped.
 */

import { NOTHING_READ, openLatest } from './kanban-changes-feed.js';
import { openFeed } from './kanban-feed.js';

/** What the reads fill in. @typedef {Pick<import('./kanban-store.js').KanbanState, 'board' | 'failed' | 'opened' | 'feed' | 'changes' | 'reviewers'>} Shown */

/**
 * @template H
 * @typedef {object} ReadsDeps
 * @property {Pick<import('./kanban-gateway.js').KanbanGateway, 'board' | 'item' | 'steps' | 'changes' | 'reviewers'>} read
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {() => Shown} state
 * @property {(change: Partial<Shown>) => void} set
 * @property {() => void} onSignedOut
 */

/**
 * @template H
 * @param {ReadsDeps<H>} deps
 */
export function createReads({ read, timer, hidden, state, set, onSignedOut }) {
  const stopped = new AbortController();
  /** @type {import('./kanban-feed.js').Feed | null} */
  let feed = null;
  /** What the run changed and what its reviewers said. @type {{ changes: import('./kanban-changes-feed.js').LatestFeed, reviewers: import('./kanban-changes-feed.js').LatestFeed } | null} */
  let looked = null;
  let looking = false;
  let asked = 0;
  let shown = { board: 0, item: 0 };

  /** @param {number} turn */
  const readBoard = async (turn) => {
    const answer = await read.board(stopped.signal);
    if (turn < shown.board) {
      return;
    }
    if (answer.kind === 'signed-out') {
      onSignedOut();
      return;
    }
    if (answer.kind === 'ok') {
      shown = { ...shown, board: turn };
      set({ board: answer.value, failed: false });
      return;
    }
    set({ failed: true });
  };

  /** @param {number} turn @param {number} id */
  const readItem = async (turn, id) => {
    const answer = await read.item(id, stopped.signal);
    const { opened } = state();
    if (opened === null || opened.id !== id || turn < shown.item) {
      return;
    }
    if (answer.kind === 'signed-out') {
      onSignedOut();
      return;
    }
    shown = { ...shown, item: turn };
    const { session, item } = opened;
    set({
      opened: answer.kind === 'ok'
        ? { id, session, status: 'shown', item: answer.value }
        : { id, session, status: answer.kind, item: answer.kind === 'missing' ? null : item },
    });
    const before = feed;
    watch();
    if (feed === before) {
      feed?.news();
    }
  };

  const leaveChanges = () => {
    looked?.changes.stop();
    looked?.reviewers.stop();
  };

  /**
   * Reads what the run in the window changed while it is looked at, as often as its steps say it was told.
   * What reviewers say is read at each look as well: they write while the run waits and tells nothing.
   */
  const watchChanges = () => {
    const run = feed?.whose.run ?? null;
    if (looked !== null && looked.changes.run !== run) {
      leaveChanges();
      looked = null;
      set({ changes: NOTHING_READ, reviewers: NOTHING_READ });
    }
    const told = feed?.state().changed ?? null;
    const isEntered = !looking;
    looking = run !== null && told !== null && state().opened?.session?.changes === true;
    if (!looking || run === null || told === null) {
      return;
    }
    looked ??= {
      changes: openLatest({ read: read.changes, onChange: (now) => set({ changes: now }), onSignedOut }, run),
      reviewers: openLatest({ read: read.reviewers, onChange: (now) => set({ reviewers: now }), onSignedOut }, run),
    };
    looked.changes.follow(told);
    looked.reviewers.follow(told, isEntered);
  };

  /** Reads what the window shows of a run, once the item says that the run is the viewer's. */
  const watch = () => {
    watchSteps();
    watchChanges();
  };

  const watchSteps = () => {
    const { opened } = state();
    const session = opened?.session ?? null;
    const own = opened?.item?.runs.some(({ run, mine }) => mine && run === session?.run) === true;
    const whose = own ? session : null;
    if (feed?.whose.run === whose?.run && feed?.whose.helper === whose?.helper) {
      return;
    }
    feed?.stop();
    feed = null;
    if (whose !== null) {
      const opening = openFeed({
        read: read.steps,
        timer,
        hidden,
        onChange: () => {
          set({ feed: opening.state() });
          watchChanges();
        },
        onSignedOut,
      }, whose);
      feed = opening;
    }
    set({ feed: feed?.state() ?? null });
  };

  /** Reads the board and the open item. */
  const all = async () => {
    asked += 1;
    const turn = asked;
    const { opened } = state();
    await Promise.all([readBoard(turn), ...(opened === null ? [] : [readItem(turn, opened.id)])]);
  };

  return {
    all,
    watch,

    /** Reads the item of the open window. @param {number} id */
    item(id) {
      asked += 1;
      return readItem(asked, id);
    },

    /** Reads the steps that come before the first one shown. */
    olderSteps() {
      feed?.readOlder();
    },

    /** Reads the steps that came since the last one shown, at once. */
    newSteps() {
      return feed?.news() ?? Promise.resolve();
    },

    /** Reads once more what the run changed. */
    changesAgain() {
      looked?.changes.again();
    },

    /** Reads once more what the reviewers of the run said. */
    reviewersAgain() {
      looked?.reviewers.again();
    },

    /** Leaves the run whose steps are read. */
    leaveRun() {
      feed?.stop();
      leaveChanges();
    },

    /** Stops every read under way. */
    stop() {
      stopped.abort();
      feed?.stop();
      leaveChanges();
    },
  };
}
