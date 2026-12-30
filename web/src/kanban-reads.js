// @ts-check
/** Reading what the board shows: the board, the item whose window is open, and a run a person looks at in it. */

import { inOrder } from './in-order.js';
import { openBoardRead } from './kanban-board-read.js';
import { createRunReads } from './kanban-run-reads.js';

/** What the reads fill in. @typedef {Pick<import('./kanban-state.js').KanbanState, 'board' | 'failed' | 'opened'> & import('./kanban-run-reads.js').Shown} Shown */

/**
 * @template H
 * @typedef {object} ReadsDeps
 * @property {import('./kanban-run-reads.js').RunReadsDeps<H>['read'] & Pick<import('./kanban-gateway.js').KanbanGateway, 'board' | 'item'>} read
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {(machine: string | null) => boolean} opensFiles whether the person opens the files on a machine of
 *   that id in an editor from here
 * @property {(run: string) => boolean} isRemarkedOn whether the person remarks on the story of a run
 * @property {(run: string, commit: string) => void} onCommit told the last commit that a run told of
 * @property {() => Pick<Shown, 'board' | 'opened'>} state
 * @property {(change: Partial<Shown>) => void} set
 * @property {(isRead: boolean) => void} onRead told whether the board shown could be read
 * @property {() => void} onSignedOut
 */

/**
 * @template H
 * @param {ReadsDeps<H>} deps
 */
export function createReads({ read, timer, hidden, opensFiles, isRemarkedOn, onCommit, state, set, onRead, onSignedOut }) {
  const stopped = new AbortController();
  const order = inOrder();
  const board = openBoardRead({
    read: read.board,
    onRead: (now) => {
      set({ board: now, failed: false });
      onRead(true);
    },
    onFailed: () => {
      set({ failed: true });
      if (state().board !== null) {
        onRead(false);
      }
    },
    onSignedOut,
  });
  const run = createRunReads({ read, timer, hidden, opensFiles, isRemarkedOn, onCommit, opened: () => state().opened, set, onSignedOut });

  /** @param {number} id */
  const readItem = async (id) => {
    const turn = order.begin();
    const answer = await read.item(id, stopped.signal);
    const { opened } = state();
    if (opened === null || opened.id !== id || turn.isLate()) {
      return;
    }
    if (answer.kind === 'signed-out') {
      onSignedOut();
      return;
    }
    turn.isShown();
    const { part, item } = opened;
    set({
      opened: answer.kind === 'ok'
        ? { id, part, status: 'shown', item: answer.value }
        : { id, part, status: answer.kind, item: answer.kind === 'missing' ? null : item },
    });
    const before = run.feed();
    run.watch();
    if (run.feed() === before) {
      before?.news();
    }
  };

  return {
    /** Reads the board and the open item. */
    async all() {
      const { opened } = state();
      await Promise.all([board.again(), ...(opened === null ? [] : [readItem(opened.id)])]);
    },

    /** Reads the item of the open window. @param {number} id */
    item: readItem,

    /** What is read of the run in the window. */
    run,

    /** Stops every read under way. */
    stop() {
      stopped.abort();
      board.stop();
      run.stop();
    },
  };
}
