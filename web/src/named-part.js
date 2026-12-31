// @ts-check
/**
 * The part of a page that its address names, for a page whose parts a script draws: the browser looked for it
 * before it was there.
 */

/** What a person does to move over a page. */
const MOVES = Object.freeze(['wheel', 'touchmove', 'pointerdown', 'keydown']);

/**
 * Shows the part, and shows it again once `filled` is over: what was read for the page by then has made it longer. A
 * person who moved over the page meanwhile stays where they are.
 * @param {Window} win
 * @param {Promise<unknown>} filled
 * @returns {Promise<void>}
 */
export async function showNamedPart(win, filled) {
  const show = () => win.document.getElementById(win.location.hash.slice(1))?.scrollIntoView();
  const moved = new AbortController();
  for (const move of MOVES) {
    win.addEventListener(move, () => moved.abort(), { capture: true, passive: true, signal: moved.signal });
  }
  show();
  await Promise.allSettled([filled]);
  if (!moved.signal.aborted) {
    moved.abort();
    show();
  }
}
