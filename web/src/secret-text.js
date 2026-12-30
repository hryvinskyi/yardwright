// @ts-check
/** A secret that a page shows, as text alone, and the button that copies it. */

import { h, useState } from './preact.js';
import { tr } from './translate.js';

/**
 * Copies a text, and answers whether it was copied.
 * @typedef {(text: string) => Promise<boolean>} Copy
 */

/** What the person hears of a copy, by whether it was made. */
const COPIED = Object.freeze({ true: tr('Copied'), false: tr('It could not be copied. Select it and copy it yourself.') });

/**
 * The way a page copies; `null` where it may not, as without HTTPS.
 * @param {Clipboard | undefined} clipboard
 * @returns {Copy | null}
 */
export const copyingWith = (clipboard) => (clipboard === undefined
  ? null
  : (text) => clipboard.writeText(text).then(() => true, () => false));

/**
 * @param {{
 *   secret: string,
 *   copy: Copy | null,
 *   copying?: import('./preact.js').RefObject<HTMLButtonElement | null>,
 * }} props `copying` is given the button that copies
 */
export function Secret({ secret, copy, copying }) {
  const [said, setSaid] = useState('');
  return [
    h(
      'div',
      { class: 'secret', key: 'secret' },
      h('span', { class: 'mono run__command' }, secret),
      copy === null ? null : h('button', {
        type: 'button',
        class: 'btn btn--small',
        ref: copying,
        onClick: () => {
          copy(secret).then((isCopied) => setSaid(COPIED[`${isCopied}`]), () => setSaid(COPIED.false));
        },
      }, tr('Copy')),
    ),
    h('p', { class: 'form-stops', role: 'status', key: 'said' }, said),
  ];
}
