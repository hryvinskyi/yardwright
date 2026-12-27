// @ts-check
/** Reading the board, for each page that shows something of it. */

import { inOrder } from './in-order.js';

/**
 * @param {object} deps
 * @param {import('./kanban-gateway.js').KanbanGateway['board']} deps.read
 * @param {(board: import('./kanban-cards.js').Board) => void} deps.onRead
 * @param {() => void} deps.onFailed
 * @param {() => void} deps.onSignedOut
 */
export function openBoardRead({ read, onRead, onFailed, onSignedOut }) {
  const stopped = new AbortController();
  const order = inOrder();
  return {
    /** Reads the board, at once also while another read of it is under way. */
    async again() {
      const turn = order.begin();
      const answer = await read(stopped.signal);
      if (turn.isLate()) {
        return;
      }
      if (answer.kind === 'signed-out') {
        onSignedOut();
      } else if (answer.kind === 'ok') {
        turn.isShown();
        onRead(answer.value);
      } else {
        onFailed();
      }
    },

    /** Stops every read under way. */
    stop() {
      stopped.abort();
    },
  };
}
