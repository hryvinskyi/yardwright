// @ts-check
/**
 * The forms of a comment's own author: changing it, where it stands, and the question before it is
 * deleted.
 */

import { filledWith } from './kanban-filled.js';
import { Left, Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { Hidden, Linked } from './kanban-parts.js';
import { parts, plainText } from './kanban-quote.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-item.js').Note} Note */

/**
 * What a comment says, its quotes told from its writer's own words.
 * @param {{ text: import('./kanban-references.js').LinkedText, open: import('./kanban-parts.js').Open }} props
 */
export const CommentText = ({ text, open }) => parts(text).map((part, at) => (part.quote
  ? h('blockquote', { class: 'quote', key: at }, h(Linked, { text: part.text, open }))
  : h('p', { class: 'msg__body', key: at }, h(Linked, { text: part.text, open }))));

/**
 * Changing a comment. It is changed from the text that stood there when the person began to type: when
 * it was changed in another tab since, the form shows what it says now, and only the save after that
 * puts the person's words in its place. A form nobody typed in follows the comment. Of a comment that
 * was deleted meanwhile the form keeps what was typed.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   item: import('./kanban-item.js').Item,
 *   note: Note,
 *   gone: boolean,
 *   close: () => void,
 * }} props
 */
export function EditNoteForm({ kanban, item, note, gone, close }) {
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const field = useRef(/** @type {HTMLTextAreaElement | null} */ (null));
  const pick = String(note.id);
  const says = plainText(note.text).trim();
  const [draft] = useState(() => filledWith(kanban.draft('edit-note', item.id, pick)));
  const [began, setBegan] = useState(() => draft.text('only_from'));
  const [read, setRead] = useState('');
  const { busy, waits, why, left, onTyped, onSubmit } = useSending(
    { kanban, ask: 'edit-note', subject: { id: item.id, label: item.ticket.label }, pick },
    close,
  );

  useLayoutEffect(() => {
    const { current: area } = field;
    area?.focus();
    area?.setSelectionRange(area.value.length, area.value.length);
  }, []);
  useLayoutEffect(() => {
    if (why !== '') {
      setRead(says);
    }
  }, [why, says]);

  return h(
    'form',
    {
      class: 'reply',
      ref: form,
      onSubmit,
      onInput: () => {
        if (form.current !== null) {
          kanban.keep('edit-note', item.id, entriesOf(form.current), pick);
          onTyped();
          setBegan((before) => before || says);
        }
      },
    },
    h(Lock, {
      busy,
      waits,
      children: [
        h('input', { type: 'hidden', name: 'note', value: pick }),
        h('input', { type: 'hidden', name: 'only_from', value: read || began || says }),
        h('textarea', {
          ref: field,
          class: 'textarea',
          name: 'text',
          rows: 3,
          required: true,
          'aria-label': 'Change the comment',
          'data-sends': gone ? undefined : true,
          defaultValue: draft.text('text') || says,
        }),
      ],
    }),
    h(
      'div',
      { role: 'status' },
      gone
        ? h('p', { class: 'hint' }, h('b', {}, 'This comment was deleted.'), ' What you typed stays here until you cancel.')
        : null,
      !gone && !busy && began !== '' && says !== began
        ? h(
          'div',
          { class: 'callout' },
          h('p', {}, h('b', {}, 'It was changed meanwhile.'), ' Now it says:'),
          h(CommentText, { text: note.text, open: kanban.open }),
        )
        : null,
    ),
    h(Left, { words: gone || draft.text('text') === says ? '' : left }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      gone ? null : h('button', { type: 'submit', class: 'btn btn--pri', disabled: busy }, 'Save'),
      h('button', {
        type: 'button',
        class: 'btn',
        onClick: () => {
          kanban.forget('edit-note', item.id, pick);
          close();
        },
      }, 'Cancel'),
    ),
  );
}

/**
 * What its author typed to change a comment that the item does not list any more.
 * @param {{ text: string, deleted: boolean, putAway: () => void }} props `deleted` is whether it is known
 *   to be gone, and not only too old to be shown
 */
export const LostChange = ({ text, deleted, putAway }) => h(
  'div',
  { class: 'reply', role: 'group', 'aria-label': 'An unsaved change of a comment' },
  h('p', { class: 'hint' }, h('b', {}, deleted ? 'The comment you were changing was deleted.' : 'The comment you were changing is not shown any more.'), ' You typed:'),
  h('p', { class: 'msg__body' }, text),
  h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: putAway }, 'Put it away')),
);

/** @param {import('./kanban-dialog.js').BodyProps} props */
export const DeleteNote = ({ item, pick }) => {
  const note = item?.notes.find((one) => String(one.id) === pick) ?? null;
  return [
    h('p', { class: 'dim' }, 'It goes for everybody, and so do the reactions to it and its files. The history keeps who deleted it and when, not what it said.'),
    note === null
      ? h('p', { class: 'dim' }, 'It is gone already.')
      : [
        h('input', { type: 'hidden', name: 'note', value: pick }),
        h('blockquote', { class: 'quote quote--whole' }, h(Hidden, { children: 'It says: ' }), plainText(note.text)),
      ],
  ];
};
