// @ts-check
/**
 * Reads the screen again from time to time while a region on it says, by `data-moving`, that what it shows
 * changes without an event: a process went silent, or a time is over. While the person uses a form on the
 * screen, or has words of it marked, the page stays as it is: nothing tells that anything changed at all.
 */

import { focusInForm, hasEdits } from './form-use.js';

/** How long such a region stands before it is read again, in milliseconds. */
const STANDS_MS = 20_000;

/**
 * @template H
 * @typedef {object} MovingDeps
 * @property {(isInUse: () => boolean) => void} readUnless reads the regions of the screen again, and leaves
 *   them as they are when `isInUse` says so once the answer is there
 * @property {import('./coalesce.js').Timer<H>} timer
 */

/**
 * Whether words of one of the `regions` are marked, to be copied or read out.
 * @param {readonly Element[]} regions
 * @param {Document} doc
 * @returns {boolean}
 */
function hasMarkedWords(regions, doc) {
  const selection = doc.getSelection();
  if (selection === null || selection.isCollapsed) {
    return false;
  }
  const marked = selection.getRangeAt(0);
  return regions.some((region) => marked.intersectsNode(region));
}

/**
 * Keeps the moving regions of `app` current for as long as the page stands.
 * @template H
 * @param {Element} app the `.app` element
 * @param {MovingDeps<H>} deps
 * @returns {void}
 */
export function followMovingRegions(app, { readUnless, timer }) {
  const isInUse = () => {
    const regions = Array.from(app.querySelectorAll('[data-region]'));
    return regions.some((region) => focusInForm(region) || hasEdits(region)) || hasMarkedWords(regions, app.ownerDocument);
  };
  const look = () => {
    if (app.querySelector('[data-region][data-moving]') !== null && !isInUse()) {
      readUnless(isInUse);
    }
    timer.set(look, STANDS_MS);
  };
  timer.set(look, STANDS_MS);
}
