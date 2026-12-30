// @ts-check
/** A question in a dialog, before a change that a person asked for is made. */

import { FormDialog } from './kanban-form-dialog.js';
import { Refusal } from './kanban-form-sending.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/**
 * While the change is on its way the dialog stays: what it answers may be shown only once.
 * @param {{
 *   title: string,
 *   send: string,
 *   ends?: boolean,
 *   stops?: string | null,
 *   making: { busy: boolean, why: string },
 *   submit: (event: SubmitEvent) => void,
 *   close: () => void,
 *   children: import('./preact.js').ComponentChildren,
 * }} props
 */
export function AskFirst({ title, send, ends = false, stops = null, making: { busy, why }, submit, close, children }) {
  const leave = busy ? () => {} : close;
  return h(FormDialog, {
    title,
    send,
    ends,
    busy,
    stops,
    stays: busy,
    close: leave,
    putAway: { words: tr('Cancel'), run: leave },
    submit,
    children: [children, h(Refusal, { key: 'why', why })],
  });
}
