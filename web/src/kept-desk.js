// @ts-check
/**
 * What the server keeps a list of, where a person adds, changes and deletes one: what the server has, and
 * what each change came to. After a change the list is read again, so what is shown is what the server
 * kept. A change that got no answer reads nothing: it may have been made, and sent again as it is it is
 * made once.
 */

import { SESSION_ENDED, refusalText } from './kanban-outcomes.js';
import { newestRead } from './newest-read.js';

/**
 * What is known of the list; `failed`: it could not be read the last time, and `kept` is what was known
 * before.
 * @template T
 * @typedef {{ status: 'reading' | 'shown' | 'failed', kept: readonly T[] }} Known
 */

/**
 * @template T
 * @typedef {object} KeptDeps
 * @property {(signal: AbortSignal) => Promise<import('./kanban-gateway.js').ReadOutcome<readonly T[]>>} ask reads the list
 * @property {import('./kanban-gateway.js').KanbanGateway['send']} send
 * @property {() => void} onChange
 * @property {() => void} onSignedOut
 */

/**
 * @template T
 * @param {KeptDeps<T>} deps
 */
export function keptDesk({ ask, send, onChange, onSignedOut }) {
  /** @type {Known<T>} */
  let state = { status: 'reading', kept: [] };
  const read = newestRead({
    ask,
    onAnswer: (outcome) => {
      state = outcome.kind === 'ok' ? { status: 'shown', kept: outcome.value } : { ...state, status: 'failed' };
      onChange();
    },
    onSignedOut,
  });

  return {
    state: () => state,
    /** Reads what the server has. */
    read,

    /**
     * Sends a change.
     * @param {import('./kanban-gateway.js').Change} change
     * @param {string} unanswered what is said when no answer came
     * @returns {Promise<string>} why it was not made; empty when it was
     */
    async make(change, unanswered) {
      const outcome = await send(change);
      switch (outcome.kind) {
        case 'ok':
          await read();
          return '';
        case 'signed-out':
          onSignedOut();
          return SESSION_ENDED;
        case 'refused':
          return refusalText(outcome);
        default:
          return unanswered;
      }
    },
  };
}
