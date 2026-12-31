// @ts-check
/**
 * Reads the screen again from time to time while a region on it says, by `data-moving`, that what it shows
 * changes without an event: a process went silent, or a time is over. While the person uses a form in such a
 * region the page waits, since nothing tells that anything changed at all.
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
 * Keeps the moving regions of `app` current for as long as the page stands.
 * @template H
 * @param {Element} app the `.app` element
 * @param {MovingDeps<H>} deps
 * @returns {void}
 */
export function followMovingRegions(app, { refresh, timer }) {
  const look = () => {
    const moving = Array.from(app.querySelectorAll('[data-region][data-moving]'));
    if (moving.length > 0 && !moving.some((region) => focusInForm(region) || hasEdits(region))) {
      refresh();
    }
    timer.set(look, STANDS_MS);
  };
  timer.set(look, STANDS_MS);
}
