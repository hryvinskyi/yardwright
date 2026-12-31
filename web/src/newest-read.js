// @ts-check
/**
 * Reading one thing again and again, where the read that was asked for last counts alone: what an earlier
 * one answers later is old by then.
 */

/**
 * @template T
 * @param {object} deps
 * @param {(signal: AbortSignal) => Promise<import('./server-door.js').ReadOutcome<T>>} deps.ask
 * @param {(outcome: Exclude<import('./server-door.js').ReadOutcome<T>, { kind: 'signed-out' }>) => void} deps.onAnswer
 *   told of the answer that counts
 * @param {() => void} deps.onSignedOut
 * @returns {() => Promise<void>} reads it; whoever waits for a read that does not count any more waits for the one that does
 */
export function newestRead({ ask, onAnswer, onSignedOut }) {
  let asked = 0;
  /** The read that was asked for last. */
  let newest = Promise.resolve();

  /** @param {number} turn how many reads were asked for with this one */
  const answered = async (turn) => {
    const outcome = await ask(new AbortController().signal);
    if (turn !== asked) {
      await newest;
      return;
    }
    if (outcome.kind === 'signed-out') {
      onSignedOut();
      return;
    }
    onAnswer(outcome);
  };

  return () => {
    asked += 1;
    newest = answered(asked);
    return newest;
  };
}
