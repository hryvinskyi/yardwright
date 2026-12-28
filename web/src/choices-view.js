// @ts-check
/** The choices that stand above what a page shows: a few side by side, and one of a list. */

import { isPlainClick } from './inspect-input.js';
import { h } from './preact.js';

/**
 * A choice of a few, each with an address of its own. Its words may change while it stands there.
 * @param {{ label: string, choices: readonly { words: string, href: string, on: boolean, pick: () => void }[] }} props
 */
export const Segment = ({ label, choices }) => h('nav', { class: 'seg', 'aria-label': label }, choices.map(({ words, href, on, pick }, at) => h('a', {
  key: at,
  href,
  'aria-current': on ? 'true' : undefined,
  onClick: (/** @type {MouseEvent} */ event) => {
    if (isPlainClick(event)) {
      event.preventDefault();
      pick();
    }
  },
}, words)));

/**
 * One of a list.
 * @template {string} T
 * @param {{ label: string, value: T, options: readonly T[], words: (option: T) => string, on: boolean, pick: (value: T) => void }} props
 *   `on` when what is chosen is not what stands there at first
 */
export const oneOfList = ({ label, value, options, words, on, pick }) => h(
  'select',
  {
    class: `input pick${on ? ' pick--on' : ''}`,
    'aria-label': label,
    onChange: (/** @type {Event} */ event) => {
      const { currentTarget } = event;
      const chosen = options.find((one) => currentTarget instanceof HTMLSelectElement && one === currentTarget.value);
      if (chosen !== undefined) {
        pick(chosen);
      }
    },
  },
  options.map((one) => h('option', { key: one, value: one, selected: one === value }, words(one))),
);
