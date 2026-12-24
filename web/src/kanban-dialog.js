// @ts-check
/**
 * The dialog of a request about a card, or of a new item: one for each request, with the words of its
 * title and of its button and the body it asks with. A new item takes more than a line, so its
 * dialog keeps what was typed when it is closed, until it is made or cancelled.
 */

import { ClaimItem } from './kanban-claim-form.js';
import { Why } from './kanban-form-parts.js';
import { Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { NewItem } from './kanban-new-form.js';
import { useCloseBeside } from './kanban-parts.js';
import { HoldItem, LiftHold, Reorder } from './kanban-queue-forms.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').Board} Board */
/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-filled.js').Entries} Entries */

/**
 * What the body of a dialog is drawn from.
 * @typedef {object} BodyProps
 * @property {Board} board
 * @property {Card | null} card the item it is about; none for a new one
 * @property {string} pick where in the queue a dragged card was dropped, or which hold to lift
 * @property {Entries} draft what was typed before the form was closed unsent
 * @property {readonly import('./kanban-requests.js').Similar[]} similar the items to answer about
 */

/** @param {BodyProps} props */
const DropItem = ({ board }) => [
  h(
    'p',
    { class: 'dim' },
    'Nobody will do it. The item and its history stay readable.',
    board.choices.tracker !== null ? ' If it has an issue in the tracker, the issue closes as not planned.' : null,
  ),
  h(Why, { id: 'kb-reason' }),
];

/**
 * A dialog that says one thing and asks why.
 * @param {string} [words]
 * @returns {(props: BodyProps) => Children}
 */
const explained = (words) => () => [words === undefined ? null : h('p', { class: 'dim' }, words), h(Why, { id: 'kb-reason' })];

/**
 * A dialog of a request.
 * @typedef {object} Dialog
 * @property {(label: string) => string} title
 * @property {string} send the words on its button
 * @property {boolean} [ends] whether it ends the item
 * @property {boolean} [wide]
 * @property {boolean} [keeps] whether it keeps what was typed when it is closed
 * @property {(props: BodyProps) => Children} body
 */

/** The requests that open a dialog. @typedef {Exclude<Ask, 'edit' | 'note'>} Asking */

/** @type {Readonly<Record<Asking, Dialog>>} */
const DIALOGS = Object.freeze({
  new: { title: () => 'New item', send: 'Create', wide: true, keeps: true, body: NewItem },
  claim: { title: (label) => `Claim ${label}`, send: 'Claim', body: ClaimItem },
  hold: { title: (label) => `Hold ${label}`, send: 'Hold', body: HoldItem },
  lift: { title: (label) => `Lift the hold of ${label}`, send: 'Lift the hold', body: LiftHold },
  release: {
    title: (label) => `Release ${label}`,
    send: 'Release',
    body: () => h('p', { class: 'dim' }, 'Others can take the item and its areas. Work you have not pushed stays in your checkout.'),
  },
  reorder: { title: (label) => `Move ${label} in the queue`, send: 'Move', body: Reorder },
  'to-qa': {
    title: (label) => `Hand ${label} to QA`,
    send: 'Hand it over',
    body: explained('Its areas become free. Whoever holds the item keeps it until it is checked.'),
  },
  'from-qa': {
    title: (label) => `Take ${label} back from QA`,
    send: 'Take it back',
    body: explained('It holds no areas any more. Its holder takes them again before changing files.'),
  },
  'to-work': { title: (label) => `Take ${label} back to work`, send: 'Take it back', body: explained() },
  drop: {
    title: (label) => `Drop ${label}`,
    send: 'Drop',
    ends: true,
    body: DropItem,
  },
});

/**
 * The dialog of what a person asked for. `Escape`, its close button and a press beside it close it;
 * Cancel also forgets what was typed. It stays about the item it was opened for, also when that item
 * leaves the board meanwhile: the server then says what became of it.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   board: Board,
 *   ask: Asking,
 *   id: number | null,
 *   pick: string,
 * }} props
 */
export function RequestDialog({ kanban, board, ask, id, pick }) {
  const box = useRef(/** @type {HTMLDialogElement | null} */ (null));
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const dialog = DIALOGS[ask];
  const card = id === null ? null : kanban.card(id);
  const [subject] = useState(() => (id === null ? null : { id, label: card?.ticket.label ?? `#${id}` }));
  const [draft] = useState(() => kanban.draft(ask, id));
  const { busy, waits, why, similar, onSubmit } = useSending({ kanban, ask, subject, pick });
  const beside = useCloseBeside(kanban.dismiss);

  useLayoutEffect(() => {
    const element = box.current;
    element?.showModal();
    const first = element?.querySelector('.dlg__body :is(input:not([type="hidden"]):not(:disabled), select, textarea)');
    if (first instanceof HTMLElement) {
      first.focus();
    }
    return () => element?.close();
  }, []);

  return h(
    'dialog',
    {
      ref: box,
      class: `dlg${dialog.wide === true ? ' dlg--wide' : ''}`,
      'aria-labelledby': 'kb-dialog-title',
      onCancel: (/** @type {Event} */ event) => {
        event.preventDefault();
        kanban.dismiss();
      },
      ...beside,
    },
    h(
      'form',
      {
        ref: form,
        onSubmit,
        onInput: () => {
          if (dialog.keeps === true && form.current !== null) {
            kanban.keep(ask, id, entriesOf(form.current));
          }
        },
      },
      h(
        'div',
        { class: 'dlg__head' },
        h('h2', { id: 'kb-dialog-title' }, dialog.title(subject?.label ?? '')),
        h('button', { type: 'button', class: 'x', 'aria-label': 'Close', onClick: kanban.dismiss }, '×'),
      ),
      h(
        'div',
        { class: 'dlg__body' },
        card === null ? null : h('p', { class: 'dlg__item' }, card.title),
        h(Lock, { busy, waits, children: h(dialog.body, { board, card, pick, draft, similar }) }),
        h(Refusal, { why }),
      ),
      h(
        'div',
        { class: 'dlg__foot' },
        h('button', {
          type: 'button',
          class: 'btn',
          onClick: () => {
            kanban.forget(ask, id);
            kanban.dismiss();
          },
        }, 'Cancel'),
        h('button', { type: 'submit', class: `btn ${dialog.ends === true ? 'btn--bad' : 'btn--pri'}`, disabled: busy }, dialog.send),
      ),
    ),
  );
}

/**
 * Whether a request opens a dialog.
 * @param {Ask} ask
 * @returns {ask is Asking}
 */
export const hasDialog = (ask) => Object.hasOwn(DIALOGS, ask);
