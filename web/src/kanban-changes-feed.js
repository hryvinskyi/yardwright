// @ts-check
/**
 * What is read of a run while somebody looks at its changes: once at first, and again whenever the
 * steps of the run say that its changes were told once more. What was read stays in sight until the
 * next is there.
 */

/**
 * @template T
 * @typedef {object} Latest
 * @property {'reading' | 'shown' | 'failed'} status how the last read went
 * @property {T | null} value as last read; `null` until then, and when nothing is kept of it
 * @property {number | null} told how many times the run had told its changes when that was read
 */

/**
 * @template T
 * @typedef {object} LatestDeps
 * @property {(run: string, signal: AbortSignal) => Promise<import('./kanban-gateway.js').ReadOutcome<T | null>>} read
 * @property {(state: Latest<T>) => void} onChange
 * @property {() => void} onSignedOut
 */

/** @type {Readonly<Latest<never>>} */
export const NOTHING_READ = Object.freeze({ status: 'reading', value: null, told: null });

/**
 * @template [T=unknown]
 * @typedef {object} LatestFeed
 * @property {string} run
 * @property {() => Latest<T>} state
 * @property {(told: number, anew?: boolean) => void} follow reads it as it is once the changes were told that
 *   many times, unless it was asked for; `anew` reads it all the same
 * @property {() => void} again reads it once more
 * @property {() => void} stop
 */

/**
 * @template T
 * @param {LatestDeps<T>} deps
 * @param {string} run
 * @returns {LatestFeed<T>}
 */
export function openLatest({ read, onChange, onSignedOut }, run) {
  /** @type {Latest<T>} */
  let state = NOTHING_READ;
  /** @type {number | null} */
  let asked = null;
  let reading = new AbortController();

  /** @param {Partial<Latest<T>>} change */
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
      set(answer.kind === 'ok' ? { status: 'shown', value: answer.value, told } : { status: 'failed' });
    } catch (error) {
      // A read that was given up says nothing.
      if (!signal.aborted) {
        console.error('yw: what is shown of a run could not be read', error);
        set({ status: 'failed' });
      }
    }
  };

  return {
    run,
    state: () => state,
    follow(told, anew = false) {
      if (anew || told !== asked) {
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
