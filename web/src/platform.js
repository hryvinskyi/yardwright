// @ts-check
/** Whose keyboard the page is used with: the names of the keys follow it. */

import { isMac } from './palette-keys.js';

/**
 * Whether the browser says it runs on a Mac.
 * @param {Window | null} view
 * @returns {boolean}
 */
export function onMac(view) {
  /** @type {(Navigator & { userAgentData?: { platform?: string } }) | undefined} */
  const navigator = view?.navigator;
  return isMac(navigator?.userAgentData?.platform ?? navigator?.platform ?? '');
}

/**
 * The name of the key that is held for what `⌘` does on a Mac, as that keyboard has it.
 * @param {Window | null} view
 * @returns {string}
 */
export const commandKeyOf = (view) => (onMac(view) ? '⌘' : 'Ctrl');
