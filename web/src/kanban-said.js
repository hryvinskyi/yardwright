// @ts-check
/** What the board says of the last thing done: it stands there for a moment and goes by itself. */

/** How long it stands, in milliseconds. */
const STANDS_MS = 5000;

/**
 * @template H
 * @param {object} deps
 * @param {import('./coalesce.js').Timer<H>} deps.timer
 * @param {(words: string) => void} deps.show shows the words in place of what stood there; `''` takes
 *   them away
 */
export function createSaid({ timer, show }) {
  /** @type {{ handle: H } | null} */
  let going = null;

  const stop = () => {
    if (going !== null) {
      timer.clear(going.handle);
    }
  };

  return {
    /** @param {string} words */
    say(words) {
      stop();
      going = { handle: timer.set(() => show(''), STANDS_MS) };
      show(words);
    },
    stop,
  };
}
