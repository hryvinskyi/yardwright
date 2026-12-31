// @ts-check
/**
 * The forms of a comment: writing one, and, for its own author, changing it where it stands and the question
 * before it is deleted.
 */

import { SendButton } from './connection-view.js';
import { ChosenFiles, PickFiles, useDropZone } from './kanban-attach-view.js';
import { filledWith } from './kanban-filled.js';
import { FilesStay, Publish } from './kanban-form-parts.js';
import { Left, Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { filesOfItem } from './kanban-item-files.js';
import { Formatted, Hidden } from './kanban-parts.js';
import { plain } from './kanban-references.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';
import { WritingBar } from './writing-bar.js';

/** @typedef {import('./kanban-item.js').Note} Note */

/**
 * What a comment says.
 * @param {{ text: import('./kanban-references.js').LinkedText, open: import('./kanban-parts.js').Open }} props
 */
export const CommentText = ({ text, open }) => h(Formatted, { text, open, class: 'msg__body' });

/**
 * Writing a comment on an item. The field is ready for the next one once a comment is made; only the
 * comment it was ticked for goes to the issue too.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   board: import('./kanban-cards.js').Board,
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
          'aria-label': tr('Write a comment'),
          'data-sends': true,
          ...filesOfItem(item),
          placeholder: tr('Write a comment'),
          defaultValue: draft.text('text'),
        }),
        board.choices.tracker !== null && item.published !== null
          ? h(Publish, { words: tr('Post it on the issue too'), ticked: publish, onTick: setPublish })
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
      h(SendButton, { type: 'submit', class: 'btn', disabled: busy }, tr('Comment')),
      h(WritingBar, { field, disabled: busy }),
      h(PickFiles, { attaching, words: tr('Attach files'), button }),
      h('span', { class: 'faint' }, tr('Agents read comments too. Leave out passwords.')),
    ),
  );
}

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
  const says = plain(note.text).trim();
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
          'aria-label': tr('Change the comment'),
          'data-sends': gone ? undefined : true,
          ...filesOfItem(item),
          defaultValue: draft.text('text') || says,
        }),
      ],
    }),
    h(
      'div',
      { role: 'status' },
      gone
        ? h('p', { class: 'hint' }, h('b', {}, tr('This comment was deleted.')), ` ${tr('What you typed stays here until you cancel.')}`)
        : null,
      !gone && !busy && began !== '' && says !== began
        ? h(
          'div',
          { class: 'callout' },
          h('p', {}, h('b', {}, tr('It was changed meanwhile.')), ` ${tr('Now it says:')}`),
          h(CommentText, { text: note.text, open: kanban.open }),
        )
        : null,
    ),
    h(Left, { words: gone || draft.text('text') === says ? '' : left }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      gone ? null : h(SendButton, { type: 'submit', class: 'btn btn--pri', disabled: busy }, tr('Save')),
      h('button', {
        type: 'button',
        class: 'btn',
        onClick: () => {
          kanban.forget('edit-note', item.id, pick);
          close();
        },
      }, tr('Cancel')),
      h(WritingBar, { field, disabled: busy }),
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
  { class: 'reply', role: 'group', 'aria-label': tr('An unsaved change of a comment') },
  h('p', { class: 'hint' }, h('b', {}, deleted ? tr('The comment you were changing was deleted.') : tr('The comment you were changing is not shown any more.')), ` ${tr('You typed:')}`),
  h('p', { class: 'msg__body' }, text),
  h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: putAway }, tr('Put it away'))),
);

/** @param {import('./kanban-dialog.js').BodyProps} props */
export const DeleteNote = ({ item, pick }) => {
  const note = item?.notes.find((one) => String(one.id) === pick) ?? null;
  return [
    h('p', { class: 'dim' }, tr('It goes for everybody, and so do the reactions to it and its files. The history keeps who deleted it and when, not what it said.')),
    note === null
      ? h('p', { class: 'dim' }, tr('It is gone already.'))
      : [
        h('input', { type: 'hidden', name: 'note', value: pick }),
        h('blockquote', { class: 'quote quote--whole' }, h(Hidden, { children: `${tr('It says:')} ` }), plain(note.text)),
      ],
  ];
};
