// @ts-check
/**
 * The two forms that stand inside an item's window: changing its description, and a comment. Both
 * keep what was typed when the window is closed, until it is made or cancelled.
 */

import { ChosenFiles, PickFiles, useDropZone } from './kanban-attach-view.js';
import { filledWith, formValues, touched } from './kanban-filled.js';
import { Field, FilesStay, Publish, Sorting, Why } from './kanban-form-parts.js';
import { Left, Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { filesOfItem } from './kanban-item-files.js';
import { DESCRIBED_MEANWHILE } from './kanban-outcomes.js';
import { Formatted } from './kanban-parts.js';
import { opensIssue } from './kanban-publishing.js';
import { isReferenced } from './kanban-references.js';
import { LONGEST_DESCRIPTION } from './kanban-requests.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { LongText, WritingBar } from './writing-bar.js';

/** @typedef {import('./kanban-cards.js').Board} Board */

/**
 * Whether giving an item this severity opens its issue in the tracker: the project's rule is asked
 * again then, and it opens one for any item somebody holds. An item that has its issue gets no other.
 * @param {Board} board
 * @param {import('./kanban-item.js').Item} item
 * @param {string} severity
 * @returns {boolean}
 */
const opensOnSave = ({ choices: { tracker } }, item, severity) => tracker !== null
  && item.published === null
  && !isReferenced(item.ticket)
  && (item.holding.kind === 'held' || opensIssue(tracker, severity));

/** What a draft calls the description its person began from. */
const BEGUN_FROM = 'only_from_summary';

/**
 * How a form of an item opens: the fields of the item, what was typed into the form before, and the
 * description that was begun from, which may not be the item's any more. That one is taken as it is
 * stored: a form's words are trimmed.
 * @param {import('./kanban-item.js').Fields} fields
 * @param {import('./kanban-filled.js').Entries} typed
 */
const openedWith = (fields, typed) => ({
  fields,
  draft: filledWith(typed),
  began: typed.find(([name]) => name === BEGUN_FROM)?.[1] ?? fields.summary,
});

/**
 * What an item says to do by now, for a person who began from something else.
 * @param {{ text: import('./kanban-references.js').LinkedText | null, open: import('./kanban-parts.js').Open }} props
 */
const Meanwhile = ({ text, open }) => h(
  'div',
  { class: 'callout' },
  h('p', {}, h('b', {}, 'It was changed meanwhile.'), text === null ? ' Now it has no description.' : ' Now it says:'),
  text === null
    ? null
    : h('div', { class: 'brief__text', role: 'group', 'aria-label': 'What it says now', tabIndex: 0 }, h(Formatted, { text, open })),
);

/**
 * Changing an item's own words and fields, in its window. The description is changed from the one that
 * stood there when the form was opened: when somebody changed it since, the form shows what it says now,
 * and only the save after a refusal puts the person's words in place of what is shown. A person who leaves
 * the description alone is told nothing of that, and overwrites nothing.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   board: Board,
 *   item: import('./kanban-item.js').Item,
 *   close: () => void,
 * }} props
 */
export function EditForm({ kanban, board, item, close }) {
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const [{ fields, draft, began }] = useState(() => openedWith(item.fields, kanban.draft('edit', item.id)));
  const [read, setRead] = useState(/** @type {string | null} */ (null));
  const from = read ?? began;
  const subject = { id: item.id, label: item.ticket.label, fields, summaryBegunFrom: from };
  const { busy, waits, why, left, onTyped, onSubmit } = useSending({ kanban, ask: 'edit', subject }, close);
  const stored = formValues(fields);
  const { summary: says } = item.fields;
  const [severity, setSeverity] = useState(draft.all('severity')[0] ?? stored.severity ?? '');
  const value = (/** @type {string} */ name) => draft.all(name)[0] ?? stored[name] ?? '';
  const [described, setDescribed] = useState(value('summary').trim());
  const isUnsaved = Object.entries(stored).some(([name, now]) => value(name) !== now.trim());

  useLayoutEffect(() => {
    const first = form.current?.querySelector(':is(input, button):enabled');
    if (first instanceof HTMLElement) {
      first.focus();
    }
  }, []);
  // The refusal can come before the item is read again: what it says is taken as read once both are here.
  useLayoutEffect(() => {
    if (why === DESCRIBED_MEANWHILE) {
      setRead(says);
    }
  }, [why, says]);

  return h(
    'form',
    {
      class: 'blk edit',
      ref: form,
      onSubmit,
      onInput: () => {
        if (form.current !== null) {
          const entries = entriesOf(form.current);
          const typed = touched(entries, { ...fields, summary: from });
          const describes = typed.some(([name]) => name === 'summary');
          kanban.keep('edit', item.id, describes ? [...typed, [BEGUN_FROM, from]] : typed);
          setDescribed(filledWith(entries).text('summary'));
          onTyped();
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
        h(LongText, {
          id: 'kb-edit-summary',
          name: 'summary',
          label: 'Description',
          rows: 6,
          value: value('summary'),
          maxLength: LONGEST_DESCRIPTION,
          files: filesOfItem(item),
          hint: item.published === null ? undefined : 'The issue keeps its own title and text: yw does not change them.',
        }),
        h(
          'div',
          { role: 'status' },
          !busy && says !== began && described !== from.trim() ? h(Meanwhile, { text: item.summary, open: kanban.open }) : null,
        ),
        h(Sorting, { id: 'kb-edit', board, value, onSeverity: setSeverity }),
        severity !== stored.severity && opensOnSave(board, item, severity)
          ? h('p', { class: 'hint' }, 'Saving opens an issue in the tracker, with the title and description.')
          : null,
        h(Why, { id: 'kb-edit-reason', value: value('reason') }),
      ],
    }),
    h(Left, { words: isUnsaved ? left : '' }),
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
          ...filesOfItem(item),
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
      h(WritingBar, { field, disabled: busy }),
      h(PickFiles, { attaching, words: 'Attach files', button }),
      h('span', { class: 'faint' }, 'Agents read comments too. Leave out passwords.'),
    ),
  );
}
