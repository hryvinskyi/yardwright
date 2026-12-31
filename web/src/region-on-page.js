// @ts-check
/**
 * The named regions (`[data-region]`) of the page shown: finding one, and putting the one of the same
 * name from an answer in its place, with its texts formatted.
 *
 * What the scripts set on rendered markup that the server does not render survives a swap: the
 * rail's collapsed state and the open `<details>` the old region and the new one share by `id`.
 */

import { formatInPlace } from './formatted-in-place.js';

/** The attributes a script sets on a region element, carried from the old region to the new one. */
const CARRIED_ATTRIBUTES = Object.freeze(['data-collapsible', 'data-open']);

/**
 * The region of a name inside `scope`, matched by the attribute's value, never by a selector built
 * from it.
 * @param {ParentNode} scope
 * @param {string} name
 * @returns {Element | null}
 */
export function findRegion(scope, name) {
  return Array.from(scope.querySelectorAll('[data-region]')).find((node) => node.getAttribute('data-region') === name)
    ?? null;
}

/**
 * What a region shows that the scripts set: the values of its element's attributes (`null` for
 * one it lacks) and the ids of its open `<details>`.
 * @typedef {{ attrs: Record<string, string | null>, openDetails: string[] }} RegionState
 */

/**
 * What a swap carries from the old region to the new one: the attributes the scripts set on a
 * region element, each with the old region's value or `null` for absent, and the ids of the open
 * `<details>`, once each.
 * @param {RegionState} old
 * @returns {RegionState}
 */
export function carriedState(old) {
  /** @type {Record<string, string | null>} */
  const attrs = {};
  for (const name of CARRIED_ATTRIBUTES) {
    attrs[name] = old.attrs[name] ?? null;
  }
  return { attrs, openDetails: [...new Set(old.openDetails.filter((id) => id !== ''))] };
}

/**
 * Reads what a region shows that the scripts set.
 * @param {Element} region
 * @returns {RegionState}
 */
function readState(region) {
  /** @type {Record<string, string | null>} */
  const attrs = {};
  for (const name of region.getAttributeNames()) {
    attrs[name] = region.getAttribute(name);
  }
  const openDetails = Array.from(region.querySelectorAll('details[id]'))
    .filter((details) => details instanceof HTMLDetailsElement && details.open)
    .map((details) => details.id);
  return { attrs, openDetails };
}

/**
 * Applies a carried state to a region.
 * @param {Element} region
 * @param {RegionState} state
 * @returns {void}
 */
function applyState(region, state) {
  for (const [name, value] of Object.entries(state.attrs)) {
    if (value === null) {
      region.removeAttribute(name);
    } else {
      region.setAttribute(name, value);
    }
  }
  const open = new Set(state.openDetails);
  region.querySelectorAll('details[id]').forEach((details) => {
    if (details instanceof HTMLDetailsElement && open.has(details.id)) {
      details.open = true;
    }
  });
}

/**
 * Replaces `current` with a copy of `incoming` adopted into `current`'s document, carrying over
 * what the scripts set on the rendered markup; returns the new element. Its texts are formatted before it
 * is in the page: whoever keeps the person's place measures and focuses what they will see.
 * @param {Element} current
 * @param {Element} incoming
 * @returns {Element}
 */
export function swapRegion(current, incoming) {
  const next = current.ownerDocument.importNode(incoming, true);
  applyState(next, carriedState(readState(current)));
  formatInPlace(next);
  current.replaceWith(next);
  return next;
}
