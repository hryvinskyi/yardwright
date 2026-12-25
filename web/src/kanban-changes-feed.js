// @ts-check
/**
 * What a run changed, read while somebody looks at it: once at first, and again whenever the steps of
 * the run say that it was told once more. What was read stays in sight until the next is there.
 */

/** @typedef {import('./kanban-changes.js').Changes} Changes */

/**
 * @typedef {object} ChangesState
 * @property {'reading' | 'shown' | 'failed'} status how the last read went
 * @property {Changes | null} changes as last read; `null` when nothing is kept of them
 * @property {number | null} told how many times the run had told its changes when those were read
 */

/**
 * @typedef {object} ChangesDeps
 * @property {(run: string, signal: AbortSignal) => Promise<import('./kanban-gateway.js').ReadOutcome<Changes | null>>} read
 * @property {(state: ChangesState) => void} onChange
 * @property {() => void} onSignedOut
 */

/** @type {Readonly<ChangesState>} */
export const CHANGES_UNREAD = Object.freeze({ status: 'reading', changes: null, told: null });

/**
 * @typedef {object} ChangesFeed
 * @property {string} run
 * @property {(told: number) => void} follow reads the changes as they were told for that time, unless they
 *   were asked for
 * @property {() => void} again reads them once more, after a read that failed
 * @property {() => void} stop
 */

/**
 * @param {ChangesDeps} deps
 * @param {string} run
 * @returns {ChangesFeed}
 */
export function openChanges({ read, onChange, onSignedOut }, run) {
  /** @type {ChangesState} */
  let state = CHANGES_UNREAD;
  /** @type {number | null} */
  let asked = null;
  let reading = new AbortController();

  /** @param {Partial<ChangesState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    onChange(state);
  };

  const ask = async () => {
    reading.abort();
    reading = new AbortController();
    const { signal } = reading;
    const told = asked;
    set({ status: 'reading' });
    try {
      const answer = await read(run, signal);
      if (signal.aborted) {
        return;
      }
      if (answer.kind === 'signed-out') {
        onSignedOut();
        return;
      }
      set(answer.kind === 'ok' ? { status: 'shown', changes: answer.value, told } : { status: 'failed' });
    } catch (error) {
      // A read that was given up says nothing.
      if (!signal.aborted) {
        console.error('yw: what a run changed could not be read', error);
        set({ status: 'failed' });
      }
    }
  };

  return {
    run,
    follow(told) {
      if (told !== asked) {
        asked = told;
        ask();
      }
    },
    again: () => {
      ask();
    },
    stop: () => reading.abort(),
  };
}
