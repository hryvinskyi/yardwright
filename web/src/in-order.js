// @ts-check
/**
 * Reads of one thing that may be under way at once, as one for an event beside one after the person's
 * own change: an answer older than the one that is shown is told by the order in which they began.
 */

/** A read that began. @typedef {{ isLate: () => boolean, isShown: () => void }} Turn */

/** Numbers the reads of one thing. @returns {{ begin: () => Turn }} */
export function inOrder() {
  let begun = 0;
  let shown = 0;
  return {
    begin() {
      begun += 1;
      const turn = begun;
      return {
        isLate: () => turn < shown,
        isShown: () => {
          shown = turn;
        },
      };
    },
  };
}
