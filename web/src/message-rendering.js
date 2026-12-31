// @ts-check
/** The messages of a conversation in the form the server renders them in, and putting one of them in the page. */

import { formatInPlace } from './formatted-in-place.js';
import { localizeTimes } from './local-times.js';
import { messageOfAnchor } from './message-anchors.js';

/** The region of a page that shows its conversation. */
export const CONVERSATION_REGION = 'inspector';

/**
 * The messages of a rendered conversation by id, in the order they are shown.
 * @param {Element} region
 * @returns {Map<number, Element>}
 */
export function renderedMessages(region) {
  /** @type {Map<number, Element>} */
  const found = new Map();
  region.querySelectorAll('[id]').forEach((element) => {
    const id = messageOfAnchor(element.id);
    if (id !== null && !found.has(id)) {
      found.set(id, element);
    }
  });
  return found;
}

/**
 * A copy of a rendered message for the page, with its marks drawn and its times in the viewer's zone.
 * @param {Document} doc
 * @param {Element} rendered
 * @param {{ now(): Date }} clock
 * @returns {Element}
 */
export function forPage(doc, rendered, clock) {
  const copy = doc.importNode(rendered, true);
  formatInPlace(copy);
  localizeTimes(copy, clock);
  return copy;
}
