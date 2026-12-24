// @ts-check
/**
 * The dialog of a request about a card, or of a new item: one for each request, with the words of its
 * title and of its button and the body it asks with. A new item takes more than a line, so its
 * dialog keeps what was typed when it is closed, until it is made or cancelled. A form that cannot be
 * sent as it is says why, and its button names the reason and does nothing.
 */

import { useClaim } from './kanban-claim-form.js';
import { STOPS_ID, Why } from './kanban-form-parts.js';
import { Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { NewItem } from './kanban-new-form.js';
import { useCloseBeside } from './kanban-parts.js';
import { HoldItem, LiftHold, Reorder } from './kanban-queue-forms.js';
import { aboutRun } from './kanban-run-forms.js';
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
 * @property {string} pick where in the queue a dragged card was dropped, which hold to lift, or which
 *   run is meant
 * @property {import('./kanban-control.js').Known} control what the viewer's machines do for the board
 * @property {boolean} looked whether the machines were read since the form asked for them
 * @property {import('./kanban-brief.js').Brief} brief what the item of a claim says to do
 * @property {Entries} draft what was typed before the form was closed unsent
 * @property {readonly import('./kanban-requests.js').Similar[]} similar the items to answer about
 */

/**
 * What a dialog asks with, why it cannot be sent as it is filled, `null` when it can, and the title of
 * its item when that is another than the card's.
 * @typedef {{ fields: Children, stops: string | null, title?: string }} Fields
 */

/**
 * The fields of a form that can always be sent.
 * @param {(props: BodyProps) => Children} Body
 * @returns {(props: BodyProps) => Fields}
 */
const always = (Body) => (props) => ({ fields: h(Body, props), stops: null });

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
 * @property {boolean} [ends] whether it ends the item or its run
 * @property {boolean} [wide]
 * @property {boolean} [keeps] whether it keeps what was typed when it is closed
 * @property {(props: BodyProps) => Fields} useFields a hook, called on every draw of its dialog
 */

/** The requests that open a dialog. @typedef {Exclude<Ask, 'edit' | 'note' | 'withdraw'>} Asking */

/** @type {Readonly<Record<Asking, Dialog>>} */
const DIALOGS = Object.freeze({
  new: { title: () => 'New item', send: 'Create', wide: true, keeps: true, useFields: always(NewItem) },
  claim: { title: (label) => `Claim ${label}`, send: 'Claim', useFields: useClaim },
  stop: { title: (label) => `Stop the run of ${label}`, send: 'Stop the run', ends: true, useFields: aboutRun('stop') },
  resume: { title: (label) => `Have the run of ${label} go on`, send: 'Have it go on', useFields: aboutRun('resume') },
  hold: { title: (label) => `Hold ${label}`, send: 'Hold', useFields: always(HoldItem) },
  lift: { title: (label) => `Lift the hold of ${label}`, send: 'Lift the hold', useFields: always(LiftHold) },
  release: {
    title: (label) => `Release ${label}`,
    send: 'Release',
    useFields: always(() => h('p', { class: 'dim' }, 'Others can take the item and its areas. Work you have not pushed stays in your checkout.')),
  },
  reorder: { title: (label) => `Move ${label} in the queue`, send: 'Move', useFields: always(Reorder) },
  'to-qa': {
    title: (label) => `Hand ${label} to QA`,
    send: 'Hand it over',
    useFields: always(explained('Its areas become free. Whoever holds the item keeps it until it is checked.')),
  },
  'from-qa': {
    title: (label) => `Take ${label} back from QA`,
    send: 'Take it back',
    useFields: always(explained('It holds no areas any more. Its holder takes them again before changing files.')),
  },
  'to-work': { title: (label) => `Take ${label} back to work`, send: 'Take it back', useFields: always(explained()) },
  drop: {
    title: (label) => `Drop ${label}`,
    send: 'Drop',
    ends: true,
    useFields: always(DropItem),
  },
});

/**
 * The dialog of what a person asked for. `Escape`, its close button and a press beside it close it;
 * Cancel also forgets what was typed. It stays about the item it was opened for, also when that item
 * leaves the board meanwhile: the server then says what became of it.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   board: Board,
 *   control: import('./kanban-control.js').Known,
 *   looked: boolean,
 *   brief: import('./kanban-brief.js').Brief,
 *   ask: Asking,
 *   id: number | null,
 *   pick: string,
 * }} props
 */
export function RequestDialog({ kanban, board, control, looked, brief, ask, id, pick }) {
  const box = useRef(/** @type {HTMLDialogElement | null} */ (null));
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const dialog = DIALOGS[ask];
  const card = id === null ? null : kanban.card(id);
  const [subject] = useState(() => (id === null ? null : { id, label: card?.ticket.label ?? `#${id}` }));
  const [draft] = useState(() => kanban.draft(ask, id));
  const { busy, waits, why, similar, onSubmit } = useSending({ kanban, ask, subject, pick });
  const { fields, stops, title = card?.title } = dialog.useFields({ board, card, pick, control, looked, brief, draft, similar });
  const beside = useCloseBeside(kanban.dismiss);

  useLayoutEffect(() => {
    const element = box.current;
    element?.showModal();
    const first = element?.querySelector('.dlg__body input[type="radio"]:checked:not(:disabled)')
      ?? element?.querySelector('.dlg__body :is(input:not([type="hidden"]):not(:disabled), select, textarea)');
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
        onSubmit: (/** @type {SubmitEvent} */ event) => {
          if (stops === null) {
            onSubmit(event);
          } else {
            event.preventDefault();
          }
        },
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
        title === undefined ? null : h('p', { class: 'dlg__item' }, title),
        h(Lock, { busy, waits, children: fields }),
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
        h('button', {
          type: 'submit',
          class: `btn ${dialog.ends === true ? 'btn--bad' : 'btn--pri'}`,
          disabled: busy,
          ...(stops === null ? {} : { 'aria-disabled': 'true', 'aria-describedby': STOPS_ID }),
        }, dialog.send),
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
