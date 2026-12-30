// @ts-check
/**
 * A dialog over a secret that is shown once, such as a token just issued. Nothing but the person's own
 * word that they have it closes it: `Escape` asks for that word, and a press beside the dialog does
 * nothing. The secret is text of the dialog alone, in no attribute, and goes with it.
 */

import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { Secret } from './secret-text.js';
import { tr } from './translate.js';

/**
 * @param {{
 *   title: string,
 *   secret: string,
 *   copy: import('./secret-text.js').Copy | null,
 *   close: () => void,
 *   children: import('./preact.js').ComponentChildren,
 * }} props
 */
export function ShownOnce({ title, secret, copy, close, children }) {
  const box = useRef(/** @type {HTMLDialogElement | null} */ (null));
  const copying = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const having = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const [isAsked, setAsked] = useState(false);

  // Not the button that closes it: the `Enter` that asked for the secret may still be held.
  useLayoutEffect(() => {
    const element = box.current;
    element?.showModal();
    (copying.current ?? element)?.focus();
    return () => element?.close();
  }, []);
  useLayoutEffect(() => {
    if (isAsked) {
      having.current?.focus();
    }
  }, [isAsked]);

  /** @param {Event} event */
  const ask = (event) => {
    event.preventDefault();
    setAsked(true);
  };

  return h(
    'dialog',
    {
      ref: box,
      class: 'dlg',
      'aria-labelledby': 'shown-once-title',
      tabIndex: -1,
      onCancel: ask,
      // A browser closes a dialog on the second `Escape` in a row whatever the page says to its `cancel`.
      onKeyDown: (/** @type {KeyboardEvent} */ event) => {
        if (event.key === 'Escape') {
          ask(event);
        }
      },
    },
    h('div', { class: 'dlg__head' }, h('h2', { id: 'shown-once-title' }, title)),
    h(
      'div',
      { class: 'dlg__body' },
      h(Secret, { secret, copy, copying }),
      children,
      h('p', { class: 'form-stops', role: 'alert' }, isAsked ? tr('Do you have it? It is shown here once, and nobody can look it up later.') : null),
    ),
    h(
      'div',
      { class: 'dlg__foot' },
      isAsked ? h('button', { type: 'button', class: 'btn', onClick: () => { setAsked(false); (copying.current ?? box.current)?.focus(); } }, tr('Not yet')) : null,
      h('button', { type: 'button', class: 'btn btn--pri', key: 'have', ref: having, onClick: close }, tr('I have it')),
    ),
  );
}
