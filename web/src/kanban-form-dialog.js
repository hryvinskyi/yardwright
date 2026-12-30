// @ts-check
/**
 * The frame of a form that stands over the board: its title, its buttons, and how it goes. `Escape`, its
 * close button and a press beside it all close it. A form that cannot be sent as it is says why in its
 * body, and its button names that reason and does nothing. One that stays for now when it is closed, as
 * one that is sent item by item does, takes no press beside it, which could be a slip.
 */

import { SendButton } from './connection-view.js';
import { useCloseBeside } from './kanban-beside.js';
import { STOPS_ID } from './kanban-form-parts.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr } from './translate.js';

/** What of a form takes the focus as it opens: the choice that is made in it, or else its first field. */
const FIRST = [
  '.dlg__body input[type="radio"]:checked:not(:disabled)',
  '.dlg__body :is(input:not([type="hidden"]):not(:disabled), select, textarea)',
];

/**
 * @param {{
 *   title: string,
 *   wide?: boolean,
 *   send: string,
 *   ends?: boolean,
 *   ofMarked?: boolean,
 *   busy: boolean,
 *   stops: string | null,
 *   stays?: boolean,
 *   close: () => void,
 *   putAway: { words: string, run: () => void },
 *   submit: (event: SubmitEvent) => void,
 *   form?: Readonly<Record<string, unknown>>,
 *   children: import('./kanban-parts.js').Children,
 * }} props `send` are the words on its button, `ends` whether it ends something, `ofMarked` whether it is
 *   about the marked cards, `stops` why it cannot be sent, `stays` whether closing it does not put it away
 *   now, `putAway` the button beside the one that sends it, and `form` what else the form element takes
 */
export function FormDialog({ title, wide = false, send, ends = false, ofMarked = false, busy, stops, stays = false, close, putAway, submit, form = {}, children }) {
  const box = useRef(/** @type {HTMLDialogElement | null} */ (null));
  const beside = useCloseBeside(close);

  useLayoutEffect(() => {
    const element = box.current;
    element?.showModal();
    return () => element?.close();
  }, []);
  // While it stays, its fields are locked: the dialog itself has the focus then, so that it hears `Escape`.
  useLayoutEffect(() => {
    const [first] = stays ? [box.current] : FIRST.flatMap((selector) => box.current?.querySelector(selector) ?? []);
    if (first instanceof HTMLElement) {
      first.focus();
    }
  }, [stays]);

  /**
   * A browser closes a dialog on the second `Escape` in a row whatever the page says to its `cancel`, so
   * one that stays hears the key itself.
   * @param {KeyboardEvent} event
   */
  const takeEscape = (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    }
  };

  return h(
    'dialog',
    {
      ref: box,
      class: `dlg${wide ? ' dlg--wide' : ''}`,
      'aria-labelledby': 'kb-dialog-title',
      'data-of-marked': ofMarked ? '' : undefined,
      tabIndex: -1,
      onCancel: (/** @type {Event} */ event) => {
        event.preventDefault();
        close();
      },
      ...(stays ? { onKeyDown: takeEscape } : beside),
    },
    h(
      'form',
      {
        ...form,
        onSubmit: (/** @type {SubmitEvent} */ event) => {
          event.preventDefault();
          if (stops === null) {
            submit(event);
          }
        },
      },
      h(
        'div',
        { class: 'dlg__head' },
        h('h2', { id: 'kb-dialog-title' }, title),
        h('button', { type: 'button', class: 'x', 'aria-label': stays ? putAway.words : tr('Close'), onClick: close }, '×'),
      ),
      h('div', { class: 'dlg__body' }, children),
      h(
        'div',
        { class: 'dlg__foot' },
        h('button', { type: 'button', class: 'btn', onClick: putAway.run }, putAway.words),
        h(SendButton, {
          type: 'submit',
          class: `btn ${ends ? 'btn--bad' : 'btn--pri'}`,
          disabled: busy,
          ...(stops === null ? {} : { 'aria-disabled': 'true', 'aria-describedby': STOPS_ID }),
        }, send),
      ),
    ),
  );
}
