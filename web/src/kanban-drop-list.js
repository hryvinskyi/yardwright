// @ts-check
/**
 * A button with a list that hangs from it. The list closes on `Escape`, which gives the focus back to the
 * button, and once the person goes elsewhere. The button takes the focus too when what had it in the list
 * is gone.
 */

import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */

/**
 * Closes what hangs from a button. It hears the key before the board does, which has a use of its own
 * for it.
 * @param {{ current: HTMLElement | null }} box the button and what hangs from it
 * @param {boolean} open
 * @param {() => void} close
 * @returns {void}
 */
function useClosing(box, open, close) {
  useLayoutEffect(() => {
    if (!open) {
      return undefined;
    }
    const controller = new AbortController();
    const heard = { capture: true, signal: controller.signal };
    const onElsewhere = (/** @type {Event} */ { target }) => {
      if (target instanceof Node && box.current?.contains(target) !== true) {
        close();
      }
    };
    document.addEventListener('pointerdown', onElsewhere, heard);
    document.addEventListener('focusin', onElsewhere, heard);
    document.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        close();
        box.current?.querySelector('button')?.focus();
      }
    }, heard);
    return () => controller.abort();
  }, [open]);
}

/**
 * Gives the focus to the button when what had it in the open list is not drawn any more.
 * @param {{ current: HTMLElement | null }} box the button and what hangs from it
 * @param {boolean} open
 * @returns {void}
 */
function useFocusOfGone(box, open) {
  const had = open && box.current?.contains(document.activeElement) === true;
  useLayoutEffect(() => {
    if (had && document.activeElement === document.body) {
      box.current?.querySelector('button')?.focus();
    }
  });
}

/**
 * @param {{ class: string, words: Children, children: (toButton: () => void) => Children }} props `words`
 *   are on the button; what the list holds is drawn while it is open, and `toButton` gives the button the
 *   focus
 */
export function DropList({ class: drawn, words, children }) {
  const [open, setOpen] = useState(false);
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  useClosing(box, open, () => setOpen(false));
  useFocusOfGone(box, open);
  return h(
    'div',
    { class: 'drop-list', ref: box },
    h('button', { type: 'button', class: drawn, 'aria-expanded': String(open), onClick: () => setOpen(!open) }, words),
    open ? h('div', { class: 'drop-list__in' }, children(() => box.current?.querySelector('button')?.focus())) : null,
  );
}
