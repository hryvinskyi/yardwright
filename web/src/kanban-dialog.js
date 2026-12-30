// @ts-check
/**
 * The dialog of a request about a card, or of a new item: one for each request, with the words of its
 * title and of its button and the body it asks with. One that takes more than a line keeps what was
 * typed or sent when it is closed, until it is made or cancelled, and says so when it is opened again. A
 * form that cannot be sent as it is says why, and its button names the reason and does nothing.
 */

import { useAskReview } from './kanban-ask-review.js';
import { THEN } from './kanban-asked.js';
import { useClaim } from './kanban-claim-form.js';
import { DeleteNote } from './kanban-comment-forms.js';
import { useDropZone } from './kanban-attach-view.js';
import { RemoveFile } from './kanban-files.js';
import { placeOfRunIn } from './kanban-filled.js';
import { FormDialog } from './kanban-form-dialog.js';
import { Why } from './kanban-form-parts.js';
import { Left, Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { useGoBack } from './kanban-go-back.js';
import { useNewItem } from './kanban-new-form.js';
import { titleOfNew } from './kanban-new-item.js';
import { HoldItem, LiftHold, Reorder } from './kanban-queue-forms.js';
import { apart, unlink, useLink, usePartOf, useWait, waitNoMore } from './kanban-relation-forms.js';
import { DropPull, RecordPull } from './kanban-review-forms.js';
import { aboutRun } from './kanban-run-forms.js';
import { useGoOnFrom, useRetarget } from './kanban-pull-forms.js';
import { NameRun, NameSession } from './kanban-run-kept.js';
import { WriteTo } from './kanban-write-form.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').Board} Board */
/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-filled.js').Entries} Entries */

/**
 * What the body of a dialog is drawn from.
 * @typedef {object} BodyProps
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {Board} board
 * @property {number | null} id of the item it is about; none for a new one
 * @property {Card | null} card its card; none when the board does not show it
 * @property {import('./kanban-item.js').Item | null} item the one whose window is open under the dialog
 * @property {string} pick where in the queue a dragged card was dropped, or which hold, run, link or
 *   other item is meant
 * @property {import('./kanban-control.js').Known} control what the viewer's machines do for the board
 * @property {boolean} looked whether the machines were read since the form asked for them
 * @property {import('./kanban-brief.js').Brief} brief what the item of a claim says to do
 * @property {import('./kanban-start-point.js').StartsKnown} starts what a machine says a run can begin from
 * @property {{ field: string, why: string } | null} refused the field the server did not take, by its name in the request, and why
 * @property {Entries} draft what was typed before the form was closed unsent
 * @property {readonly import('./kanban-requests.js').Similar[]} similar the items to answer about
 * @property {import('./kanban-uploads.js').Attaching} attaching the files that go with it
 * @property {Date} now
 */

/**
 * What a dialog asks with, why it cannot be sent as it is filled, `null` when it can, the title of
 * its item when that is another than the card's, the words on its button when those are others, and the fields,
 * by their names in the request, beside which it says itself why they were refused.
 * @typedef {{ fields: Children, stops: string | null, title?: string, send?: string, says?: readonly string[] }} Fields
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
 * @property {(label: string, pick: string, cards: readonly import('./kanban-cards.js').Card[]) => string} title
 * @property {string} send the words on its button
 * @property {boolean} [ends] whether it ends the item or its run
 * @property {boolean} [wide]
 * @property {boolean} [keeps] whether it keeps what was typed when it is closed
 * @property {boolean} [attaches] whether files can go with it
 * @property {string} [made] what is said once its request is there and the one that follows it was refused
 * @property {(props: BodyProps) => Fields} useFields a hook, called on every draw of its dialog
 */

/** The requests that open a dialog. @typedef {Exclude<Ask, 'edit' | 'note' | 'edit-note' | 'react' | 'follow' | 'unfollow' | 'label' | 'make-label' | 'withdraw' | 'tell' | 'untell' | 'remark' | 'note-run'>} Asking */

/** @type {Readonly<Record<Asking, Dialog>>} */
const DIALOGS = Object.freeze({
  new: { title: (_, pick, cards) => titleOfNew(pick, cards), send: 'Create', wide: true, keeps: true, attaches: true, useFields: useNewItem },
  claim: { title: (label) => `Claim ${label}`, send: 'Claim', useFields: useClaim },
  stop: { title: (label) => `Stop the run of ${label}`, send: 'Stop the run', ends: true, useFields: aboutRun('stop') },
  resume: { title: (label) => `Have the run of ${label} go on`, send: 'Have it go on', useFields: aboutRun('resume') },
  'ask-review': {
    title: (label) => `Ask for a review of ${label}`,
    send: 'Ask for it',
    keeps: true,
    made: 'Your request is there, and the run did not go on yet.',
    useFields: useAskReview,
  },
  'go-back': {
    title: (label) => `Go back in the run of ${label}`,
    send: 'Go back',
    keeps: true,
    made: 'Your request is there, and the run did not go on yet.',
    useFields: useGoBack,
  },
  'bring-in-base': { title: (label) => `Bring the base into the branch of ${label}`, send: 'Bring it in', useFields: aboutRun('bring_in_base') },
  publish: { title: (label) => `Publish what the run of ${label} left`, send: 'Publish it', useFields: aboutRun('publish') },
  retarget: { title: (label) => `Change the target of ${label}`, send: 'Change it', useFields: useRetarget },
  'go-on-from': { title: (label) => `Go on from new commits of ${label}`, send: 'Go on from it', useFields: useGoOnFrom },
  'name-run': { title: (label) => `Rename the run of ${label}`, send: 'Save', useFields: always(NameRun) },
  'name-session': { title: () => 'Name this session', send: 'Save', useFields: always(NameSession) },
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
  'part-of': { title: (label) => `Make ${label} part of another item`, send: 'Make it part', useFields: usePartOf },
  apart: { title: (label) => `Take ${label} out`, send: 'Take it out', useFields: apart },
  wait: { title: (label) => `Say what ${label} waits for`, send: 'Add it', useFields: useWait },
  'wait-no-more': { title: () => 'Stop waiting', send: 'Stop waiting', useFields: waitNoMore },
  link: { title: (label) => `Link ${label} to another item`, send: 'Link them', useFields: useLink },
  'record-pr': { title: (label) => `Record a pull request of ${label}`, send: 'Record', useFields: always(RecordPull) },
  'drop-pr': { title: () => 'Take back a pull request', send: 'Take it back', useFields: always(DropPull) },
  write: { title: (_, pick) => `Write to ${pick}`, send: 'Send', keeps: true, useFields: always(WriteTo) },
  'delete-note': { title: () => 'Delete a comment', send: 'Delete', ends: true, useFields: always(DeleteNote) },
  'remove-file': { title: () => 'Remove a file', send: 'Remove', ends: true, useFields: always(RemoveFile) },
  unlink: { title: () => 'Take back a link', send: 'Take it back', useFields: unlink },
});

/**
 * How far a dialog is whose request another one follows. Once the first is there and the second was
 * refused, only the second is left to send. That one is about the run alone, whatever else was picked.
 * @param {Pick<import('./kanban-store.js').Kanban, 'progress'>} kanban
 * @param {Asking} ask
 * @param {number | null} id
 * @param {string} pick
 * @returns {{ asks: Asking, isBetween: boolean }} the request that the dialog sends now, and whether one that
 *   follows is on its way or about to be
 */
function useWhatIsLeft(kanban, ask, id, pick) {
  const next = THEN[ask];
  const { run } = placeOfRunIn(pick);
  const { done } = kanban.progress(ask, id, pick);
  const refusal = next === undefined ? null : kanban.progress(next, id, run).refusal;
  const [opened] = useState({ done, refusal });
  const isLeft = useRef(false);
  const isMade = next !== undefined && done !== opened.done;
  isLeft.current ||= isMade && refusal !== null && refusal !== opened.refusal;
  return { asks: next !== undefined && isLeft.current ? next : ask, isBetween: isMade && !isLeft.current };
}

/**
 * The dialog of what a person asked for. `Escape`, its close button and a press beside it close it;
 * Cancel also forgets what was typed. It stays about the item it was opened for, also when that item
 * leaves the board meanwhile: the server then says what became of it.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   board: Board,
 *   item: import('./kanban-item.js').Item | null,
 *   control: import('./kanban-control.js').Known,
 *   looked: boolean,
 *   brief: import('./kanban-brief.js').Brief,
 *   starts: import('./kanban-start-point.js').StartsKnown,
 *   ask: Asking,
 *   id: number | null,
 *   pick: string,
 *   now: Date,
 * }} props
 */
export function RequestDialog({ kanban, board, item, control, looked, brief, starts, ask, id, pick, now }) {
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const dialog = DIALOGS[ask];
  const card = id === null ? null : kanban.card(id);
  const [subject] = useState(() => (id === null ? null : { id, label: card?.ticket.label ?? `#${id}` }));
  const [draft] = useState(() => kanban.draft(ask, id, pick));
  const { asks, isBetween } = useWhatIsLeft(kanban, ask, id, pick);
  const isMade = asks !== ask;
  const { run } = placeOfRunIn(pick);
  const { busy: sending, waits, why, field, left, similar, onTyped, onSubmit } = useSending({ kanban, ask: asks, subject, pick: isMade ? run : pick });
  const busy = sending || isBetween;
  const attaching = kanban.attaching(ask, id, pick);
  const props = { kanban, board, id, card, item, pick, control, looked, brief, starts, refused: field === null ? null : { field, why }, draft, similar, attaching, now };
  const first = dialog.useFields(props);
  const next = THEN[ask];
  const second = next === undefined ? first : DIALOGS[next].useFields({ ...props, pick: run });
  const { fields, stops, title = card?.title, send = DIALOGS[asks].send, says = [] } = isMade ? second : first;
  const { over, takes } = useDropZone(dialog.attaches === true ? attaching : null);

  /** Keeps what the form says now; the locked fields of a request on its way say nothing. */
  const keep = () => {
    if (dialog.keeps === true && !isMade && form.current !== null && !busy) {
      kanban.keep(ask, id, entriesOf(form.current), pick);
    }
  };

  // The fields go with the request they made, and the focus with them: the button that is left takes it.
  useLayoutEffect(() => {
    if (isMade && !busy && form.current?.contains(document.activeElement) === false) {
      const send = form.current.querySelector('button[type="submit"]');
      if (send instanceof HTMLElement) {
        send.focus();
      }
    }
  }, [isMade, busy]);

  return h(
    FormDialog,
    {
      title: dialog.title(subject?.label ?? '', pick, board.cards),
      wide: dialog.wide,
      send,
      ends: dialog.ends,
      busy,
      stops,
      close: kanban.dismiss,
      putAway: {
        words: isMade ? 'Not now' : 'Cancel',
        run: () => {
          kanban.forget(ask, id, pick);
          kanban.dismiss();
        },
      },
      submit: (event) => {
        keep();
        onSubmit(event);
      },
      form: {
        ref: form,
        class: over ? 'is-over' : undefined,
        ...takes,
        onInput: () => {
          keep();
          onTyped();
        },
      },
      children: [
        title === undefined ? null : h('p', { class: 'dlg__item' }, title),
        isMade && dialog.made !== undefined ? h('p', { role: 'status' }, dialog.made) : null,
        h(Lock, { key: asks, busy, waits, children: fields }),
        h(Left, { words: left }),
        h(Refusal, { why: field !== null && says.includes(field) ? '' : why }),
      ],
    },
  );
}

/**
 * Whether a request opens a dialog.
 * @param {Ask} ask
 * @returns {ask is Asking}
 */
export const hasDialog = (ask) => Object.hasOwn(DIALOGS, ask);
