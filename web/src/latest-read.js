// @ts-check
/**
 * Reads of which only the latest counts: asking once more gives up the read under way, and an answer
 * that was given up is never told.
 */

/**
 * @template T
 * @typedef {import('./kanban-gateway.js').ReadOutcome<T>} ReadOutcome
 */

/**
 * @typedef {object} LatestRead
 * @property {<T>(read: (signal: AbortSignal) => Promise<ReadOutcome<T>>) => Promise<ReadOutcome<T> | null>} ask
 *   what the read came to; `null` when it was given up for a newer one
 * @property {() => void} stop
 */

/** @param {string} what what is read, for the console when the page itself fails at it @returns {LatestRead} */
export function latestRead(what) {
  let reading = new AbortController();
  return {
    async ask(read) {
      reading.abort();
      reading = new AbortController();
      const { signal } = reading;
      try {
        const answer = await read(signal);
        return signal.aborted ? null : answer;
      } catch (error) {
        // A read that was given up says nothing.
        if (signal.aborted) {
          return null;
        }
        console.error(`yw: ${what} could not be read`, error);
        return { kind: 'failed' };
      }
    },
    stop: () => reading.abort(),
  };
}
