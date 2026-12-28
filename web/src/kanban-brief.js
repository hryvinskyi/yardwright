// @ts-check
/**
 * What an item says, for the person who gives it to their agents or copies it: its title, its
 * description, how it is sorted, its labels and its areas. It is read when the form of a claim or of a copy opens
 * and stays as it was read, whatever becomes of the item meanwhile: a start names what the person has
 * before them, and the server refuses it when the item says something else by then.
 */

/** @typedef {import('./kanban-item.js').Item} Item */

/**
 * @typedef {object} Brief
 * @property {'reading' | 'shown' | 'missing' | 'failed'} status
 * @property {Pick<Item, 'digest' | 'title' | 'summary' | 'areas' | 'fields' | 'labels' | 'parent' | 'files'> | null} item as it was read
 */

/** @type {Readonly<Brief>} */
export const UNREAD = Object.freeze({ status: 'reading', item: null });

/**
 * @typedef {object} BriefDeps
 * @property {(id: number, signal: AbortSignal) => Promise<import('./kanban-gateway.js').ReadOutcome<Item>>} read
 * @property {(brief: Brief) => void} onChange
 * @property {() => void} onSignedOut
 */

/** @param {BriefDeps} deps */
export function createBrief({ read, onChange, onSignedOut }) {
  const stopped = new AbortController();
  const { signal } = stopped;
  /** @type {number | null} */
  let last = null;
  let turn = 0;

  /** @param {number} id @param {number} asked */
  const readOnce = async (id, asked) => {
    const answer = await read(id, signal);
    if (asked !== turn) {
      return;
    }
    if (answer.kind === 'signed-out') {
      onSignedOut();
      return;
    }
    onChange(answer.kind === 'ok' ? { status: 'shown', item: answer.value } : { status: answer.kind, item: null });
  };

  /** Reads an item; an answer about one asked for before says nothing any more. @param {number} id */
  const open = (id) => {
    last = id;
    turn += 1;
    onChange(UNREAD);
    readOnce(id, turn).catch((error) => {
      if (!signal.aborted) {
        throw error;
      }
    });
  };

  return {
    open,

    /** Reads the same item again. */
    again() {
      if (last !== null) {
        open(last);
      }
    },

    stop() {
      stopped.abort();
    },
  };
}
