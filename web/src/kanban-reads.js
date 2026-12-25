// @ts-check
/**
 * Reading what the board shows: the board, the item whose window is open, and the steps of the run a
 * person looks at in it.
 *
 * Several reads may be under way at once — one for an event, one after the person's own change — so
 * each is numbered, and an answer older than the one shown is dropped.
 */

import { openFeed } from './kanban-feed.js';

/** What the reads fill in. @typedef {Pick<import('./kanban-store.js').KanbanState, 'board' | 'failed' | 'opened' | 'feed'>} Shown */

/**
 * @template H
 * @typedef {object} ReadsDeps
 * @property {Pick<import('./kanban-gateway.js').KanbanGateway, 'board' | 'item' | 'steps'>} read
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

  /** Reads the steps of the run in the window, once the item says that the run is the viewer's. */
  const watch = () => {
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
        onChange: () => set({ feed: opening.state() }),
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

    /** Leaves the run whose steps are read. */
    leaveRun() {
      feed?.stop();
    },

    /** Stops every read under way. */
    stop() {
      stopped.abort();
      feed?.stop();
    },
  };
}
