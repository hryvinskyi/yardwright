// @ts-check
/**
 * The names of keys that the server prints for a Mac's keyboard. On another one each is written over
 * with the name its `data-kbd-other` holds, also in what comes into the page later.
 */

import { onMac } from './platform.js';

/** @param {ParentNode} scope @returns {void} */
function relabel(scope) {
  scope.querySelectorAll('kbd[data-kbd-other]').forEach((kbd) => {
    const other = kbd.getAttribute('data-kbd-other');
    if (other !== null && kbd.textContent !== other) {
      kbd.textContent = other;
    }
  });
}

/**
 * @param {Document} doc
 * @param {Element} app the `.app` element, whose regions are swapped while the page is open
 * @returns {void}
 */
export function mountKeyLabels(doc, app) {
  if (onMac(doc.defaultView)) {
    return;
  }
  relabel(doc);
  new MutationObserver(() => relabel(app)).observe(app, { childList: true, subtree: true });
}
