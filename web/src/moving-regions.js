// @ts-check
/**
 * Reads the screen again from time to time while a region on it says, by `data-moving`, that what it shows
 * changes without an event: a process went silent, or a time is over. While the person uses a form on the
 * screen, or has words of it marked, the page waits: nothing tells that anything changed at all.
 */

import { focusInForm, hasEdits } from './form-use.js';

/** How long such a region stands before it is read again, in milliseconds. */
const STANDS_MS = 20_000;

/**
 * @template H
 * @typedef {object} MovingDeps
 * @property {() => void} refresh reads the regions of the screen again
 * @property {import('./coalesce.js').Timer<H>} timer
 */

/**
 * Whether words of one of the `regions` are marked, to be copied or read out.
 * @param {readonly Element[]} regions
 * @param {Document} doc
 * @returns {boolean}
 */
function hasMarkedWords(regions, doc) {
  const marked = doc.getSelection();
  const from = marked === null || marked.isCollapsed ? null : marked.anchorNode;
  return from !== null && regions.some((region) => region.contains(from));
}

/**
 * Keeps the moving regions of `app` current for as long as the page stands.
 * @template H
 * @param {Element} app the `.app` element
 * @param {MovingDeps<H>} deps
 * @returns {void}
 */
export function followMovingRegions(app, { refresh, timer }) {
  const look = () => {
    const regions = Array.from(app.querySelectorAll('[data-region]'));
    const isMoving = regions.some((region) => region.hasAttribute('data-moving'));
    const isInUse = regions.some((region) => focusInForm(region) || hasEdits(region)) || hasMarkedWords(regions, app.ownerDocument);
    if (isMoving && !isInUse) {
      refresh();
    }
    timer.set(look, STANDS_MS);
  };
  timer.set(look, STANDS_MS);
}
