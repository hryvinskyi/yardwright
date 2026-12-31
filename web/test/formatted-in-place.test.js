import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatInPlace } from '../src/formatted-in-place.js';

/** A node of a box, as far as the module reads it. @param {string} nodeName @param {string} textContent */
const node = (nodeName, textContent) => ({ nodeName, textContent, matches: () => false });

/**
 * A box that asks for its text to be formatted, as far as the module reads and changes it. `shown` is
 * the names of the elements put in place of what it held, `null` while it holds what it held.
 * @param {ReturnType<typeof node>[]} childNodes
 */
function boxOf(childNodes) {
  let asks = true;
  const box = {
    childNodes,
    /** @type {string[] | null} */
    shown: null,
    /** @param {string} selector */
    matches: (selector) => asks && selector === '[data-formatted]',
    querySelectorAll: () => [],
    removeAttribute: () => {
      asks = false;
    },
    /** @param {{ name: string }[]} nodes */
    replaceChildren: (...nodes) => {
      box.shown = nodes.map(({ name }) => name);
    },
    ownerDocument: {
      /** @param {string} name */
      createElement: (name) => ({ name, setAttribute: () => {}, append: () => {} }),
    },
  };
  return box;
}

/** @param {ReturnType<typeof boxOf>} box */
const format = (box) => formatInPlace(/** @type {Element} */ (/** @type {unknown} */ (box)));

test('a box that holds more than typed text and links is left as it is', () => {
  const typed = boxOf([node('#text', '- a')]);
  const other = boxOf([node('#text', '- a'), node('IMG', '')]);
  format(typed);
  format(other);
  assert.deepEqual([typed.shown, other.shown], [['ul'], null]);
});

test('a text is formatted once, so that signs it shows as typed are not read again', () => {
  const box = boxOf([node('#text', '- a')]);
  format(box);
  box.shown = null;
  format(box);
  assert.equal(box.shown, null);
});
