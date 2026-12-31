// @ts-check
/**
 * The form in an item's window that changes its own words and fields. It keeps what was typed when the
 * window is closed, until it is saved or cancelled.
 */

import { SendButton } from './connection-view.js';
import { filledWith, formValues, touched } from './kanban-filled.js';
import { Field, Sorting, Why } from './kanban-form-parts.js';
import { Left, Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { filesOfItem } from './kanban-item-files.js';
import { DESCRIBED_MEANWHILE } from './kanban-outcomes.js';
import { Formatted } from './kanban-parts.js';
import { opensIssue } from './kanban-publishing.js';
import { isReferenced } from './kanban-references.js';
import { LONGEST_DESCRIPTION } from './kanban-requests.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';
import { LongText } from './writing-bar.js';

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
  h('p', {}, h('b', {}, tr('It was changed meanwhile.')), ' ', text === null ? tr('Now it has no description.') : tr('Now it says:')),
  text === null
    ? null
    : h('div', { class: 'brief__text', role: 'group', 'aria-label': tr('What it says now'), tabIndex: 0 }, h(Formatted, { text, open })),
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
          label: tr('Title'),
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
          label: tr('Description'),
          rows: 6,
          value: value('summary'),
          maxLength: LONGEST_DESCRIPTION,
          files: filesOfItem(item),
          hint: item.published === null ? undefined : tr('The issue keeps its own title and text: yw does not change them.'),
        }),
        h(
          'div',
          { role: 'status' },
          !busy && says !== began && described !== from.trim() ? h(Meanwhile, { text: item.summary, open: kanban.open }) : null,
        ),
        h(Sorting, { id: 'kb-edit', board, value, onSeverity: setSeverity }),
        severity !== stored.severity && opensOnSave(board, item, severity)
          ? h('p', { class: 'hint' }, tr('Saving opens an issue in the tracker, with the title and description.'))
          : null,
        h(Why, { id: 'kb-edit-reason', value: value('reason') }),
      ],
    }),
    h(Left, { words: isUnsaved ? left : '' }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h(SendButton, { type: 'submit', class: 'btn btn--pri', disabled: busy }, tr('Save')),
      h('button', {
        type: 'button',
        class: 'btn',
        onClick: () => {
          kanban.forget('edit', item.id);
          close();
        },
      }, tr('Cancel')),
    ),
  );
}
