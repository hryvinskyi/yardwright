// @ts-check
/**
 * The two forms that stand inside an item's window: changing its description, and a comment. Both
 * keep what was typed when the window is closed, until it is made or cancelled.
 */

import { ChosenFiles, PickFiles, useDropZone } from './kanban-attach-view.js';
import { filledWith, formValues, touched } from './kanban-filled.js';
import { Field, FilesStay, Publish, Sorting, Why } from './kanban-form-parts.js';
import { Left, Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { opensIssue } from './kanban-publishing.js';
import { isReferenced } from './kanban-references.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').Board} Board */

/**
 * Whether giving an item this severity opens its issue in the tracker: the project's rule is asked
 * again then, and it opens one for any item somebody holds.
 * @param {Board} board
 * @param {import('./kanban-item.js').Item} item
 * @param {string} severity
 * @returns {boolean}
 */
const opensOnSave = ({ choices: { tracker } }, item, severity) => tracker !== null
  && !isReferenced(item.ticket)
  && (item.holding.kind === 'held' || opensIssue(tracker, severity));

/**
 * Changing an item's own words and fields, in its window.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   board: Board,
 *   item: import('./kanban-item.js').Item,
 *   close: () => void,
 * }} props
 */
export function EditForm({ kanban, board, item, close }) {
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const [opened] = useState({ fields: item.fields, draft: filledWith(kanban.draft('edit', item.id)) });
  const subject = { id: item.id, label: item.ticket.label, fields: opened.fields };
  const { busy, waits, why, onSubmit } = useSending({ kanban, ask: 'edit', subject }, close);
  const { fields, draft } = opened;
  const stored = formValues(fields);
  const [severity, setSeverity] = useState(draft.all('severity')[0] ?? stored.severity ?? '');
  const value = (/** @type {string} */ name) => draft.all(name)[0] ?? stored[name] ?? '';

  useLayoutEffect(() => {
    const first = form.current?.querySelector(':is(input, button):enabled');
    if (first instanceof HTMLElement) {
      first.focus();
    }
  }, []);

  return h(
    'form',
    {
      class: 'blk edit',
      ref: form,
      onSubmit,
      onInput: () => {
        if (form.current !== null) {
          kanban.keep('edit', item.id, touched(entriesOf(form.current), fields));
        }
      },
    },
    h(Lock, {
      busy,
      waits,
      children: [
        h(Field, {
          id: 'kb-edit-title',
          label: 'Title',
          children: h('input', {
            class: 'input',
            id: 'kb-edit-title',
            name: 'title',
            required: true,
            autocomplete: 'off',
            defaultValue: value('title'),
          }),
        }),
        h(Field, {
          id: 'kb-edit-summary',
          label: 'Description',
          children: h('textarea', {
            class: 'textarea',
            id: 'kb-edit-summary',
            name: 'summary',
            rows: 6,
            defaultValue: value('summary'),
          }),
        }),
        h(Sorting, { id: 'kb-edit', board, value, onSeverity: setSeverity }),
        severity !== stored.severity && opensOnSave(board, item, severity)
          ? h('p', { class: 'hint' }, 'Saving opens an issue in the tracker, with the title and description.')
          : null,
        h(Why, { id: 'kb-edit-reason', value: value('reason') }),
      ],
    }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'submit', class: 'btn btn--pri', disabled: busy }, 'Save'),
      h('button', {
        type: 'button',
        class: 'btn',
        onClick: () => {
          kanban.forget('edit', item.id);
          close();
        },
      }, 'Cancel'),
    ),
  );
}

/**
 * Writing a comment on an item. The field is ready for the next one once a comment is made; only the
 * comment it was ticked for goes to the issue too.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   board: Board,
 *   item: import('./kanban-item.js').Item,
 *   field: import('./preact.js').RefObject<HTMLTextAreaElement | null>,
 * }} props `field` is where it is typed, which a quote is put into from outside the form
 */
export function NoteForm({ kanban, board, item, field }) {
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const button = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const attaching = kanban.attaching('note', item.id);
  const { over, takes } = useDropZone(attaching);
  const [draft] = useState(() => filledWith(kanban.draft('note', item.id)));
  const [publish, setPublish] = useState(draft.text('publish') !== '');
  const { busy, why, left, onTyped, onSubmit } = useSending(
    { kanban, ask: 'note', subject: { id: item.id, label: item.ticket.label } },
    (focused) => {
      setPublish(false);
      if (field.current !== null) {
        field.current.value = '';
        if (focused) {
          field.current.focus();
        }
      }
    },
  );
  return h(
    'form',
    {
      class: `reply${over ? ' is-over' : ''}`,
      ref: form,
      ...takes,
      onSubmit,
      onInput: () => {
        if (form.current !== null) {
          kanban.keep('note', item.id, entriesOf(form.current));
          onTyped();
        }
      },
    },
    h(Lock, {
      busy,
      children: [
        h('textarea', {
          ref: field,
          class: 'textarea',
          name: 'text',
          rows: 2,
          required: true,
          'aria-label': 'Write a comment',
          'data-sends': true,
          placeholder: 'Write a comment',
          defaultValue: draft.text('text'),
        }),
        board.choices.tracker !== null && item.published !== null
          ? h(Publish, { words: 'Post it on the issue too', ticked: publish, onTick: setPublish })
          : null,
      ],
    }),
    h(ChosenFiles, { attaching, button }),
    h(FilesStay, { goes: publish, files: attaching.choice.files }),
    h(Left, { words: left }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'submit', class: 'btn', disabled: busy }, 'Comment'),
      h(PickFiles, { attaching, words: 'Attach files', button }),
      h('span', { class: 'faint' }, 'Agents read comments too. Leave out passwords.'),
    ),
  );
}
