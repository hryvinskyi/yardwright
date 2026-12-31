// @ts-check
/**
 * What people say about an item, in its window: each comment with what its reader can do about it —
 * quote it, react to it, and change or delete their own.
 */

import { SendButton } from './connection-view.js';
import { CommentText, EditNoteForm, LostChange, NoteForm } from './kanban-comment-forms.js';
import { isGone, withEdited } from './kanban-comment-order.js';
import { FileRow } from './kanban-files.js';
import { filledWith } from './kanban-filled.js';
import { entriesOf, pressSends } from './kanban-form-sending.js';
import { Avatar, Block, Hidden, When } from './kanban-parts.js';
import { withQuote } from './kanban-quote.js';
import { plain } from './kanban-references.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr, trCount, trWith } from './translate.js';

/** @typedef {import('./kanban-item.js').Note} Note */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/**
 * The reactions to a comment: those somebody gave, each with how many did, and the rest once the
 * person asks for them. A press gives the person's own, and another takes it back once the first is
 * answered.
 * @param {{ kanban: Kanban, item: import('./kanban-item.js').Item, note: Note, writable: boolean, all: boolean }} props
 */
const Reactions = ({ kanban, item, note, writable, all }) => note.reactions
  .filter(({ by }) => all || by.length > 0)
  .map(({ name, words, by, mine }) => {
    const pick = `${note.id} ${name}`;
    const shown = [
      words,
      by.length === 0 ? null : h('span', { class: 'react__n' }, ` ${by.length}`),
      by.length === 0 ? null : h(Hidden, { children: tr('given by {names}', { names: by.join(', ') }) }),
    ];
    const title = by.length === 0 ? undefined : by.join(', ');
    if (!writable) {
      return h('span', { class: 'react', key: name, title }, shown);
    }
    const subject = { id: item.id, label: item.ticket.label };
    return h(SendButton, {
      type: 'button',
      class: 'react',
      key: name,
      title,
      'aria-pressed': mine ? 'true' : 'false',
      ...pressSends({ kanban, ask: 'react', subject, pick }, [['note', String(note.id)], ['reaction', name], ['given', mine ? '' : 'yes']]),
    }, shown);
  });

/**
 * One comment. While its author changes it, the form stands where its words do.
 * @param {{
 *   kanban: Kanban,
 *   item: import('./kanban-item.js').Item,
 *   note: Note,
 *   writable: boolean,
 *   editing: boolean,
 *   gone: boolean,
 *   edit: (on: boolean) => void,
 *   quote: () => void,
 *   now: Date,
 * }} props
 */
function Comment({ kanban, item, note, writable, editing, gone, edit, quote, now }) {
  const [reacting, setReacting] = useState(false);
  const editButton = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const edited = useRef(false);
  useLayoutEffect(() => {
    if (edited.current && !editing && document.activeElement === document.body) {
      editButton.current?.focus();
    }
    edited.current = editing;
  }, [editing]);

  return h(
    'div',
    { class: 'msg' },
    h(Avatar, { person: note.author }),
    h(
      'div',
      { class: 'msg__in' },
      h('b', {}, note.trackerAuthor ?? note.author.handle),
      ' ',
      h('span', { class: 'faint' }, h(When, { at: note.at, now, age: true })),
      note.edited === null ? null : h('span', { class: 'faint' }, ' · ', trWith('edited {time}', { time: h(When, { at: note.edited, now }) })),
      note.published ? h('span', { class: 'tag' }, tr('on the issue')) : null,
      editing
        ? h(EditNoteForm, { kanban, item, note, gone, close: () => edit(false) })
        : h(CommentText, { text: note.text, open: kanban.open }),
      h(FileRow, { kanban, item: item.id, files: note.files, writable, now, small: true }),
      editing || (!writable && note.reactions.every(({ by }) => by.length === 0))
        ? null
        : h(
          'div',
          { class: 'msg__acts' },
          h(Reactions, { kanban, item, note, writable, all: writable && reacting }),
          writable
            ? h(
              'span',
              { class: 'msg__tools' },
              h('button', {
                type: 'button',
                class: 'mini',
                'aria-expanded': reacting ? 'true' : 'false',
                onClick: () => setReacting(!reacting),
              }, tr('React')),
              h('button', { type: 'button', class: 'mini', onClick: quote }, tr('Quote')),
              note.mayChange
                ? [
                  h('button', { ref: editButton, type: 'button', class: 'mini', onClick: () => edit(true) }, tr('Edit')),
                  h('button', { type: 'button', class: 'mini', onClick: () => kanban.ask('delete-note', item.id, String(note.id)) }, tr('Delete…')),
                ]
                : null,
            )
            : null,
        ),
    ),
  );
}

/**
 * The changes of comments that their author left unsaved, each with its comment, or `null` when the item
 * does not list that any more.
 * @param {Kanban} kanban
 * @param {import('./kanban-item.js').Item} item
 */
const leftChanges = (kanban, item) => kanban.unmade('edit-note', item.id).map((pick) => ({
  pick,
  text: filledWith(kanban.draft('edit-note', item.id, pick)).text('text'),
  note: item.notes.find(({ id }) => String(id) === pick) ?? null,
}));

/** Whether a comment says by now what it was to be changed to. @param {{ text: string, note: Note }} change */
const isSaved = ({ text, note }) => text === plain(note.text).trim();

/**
 * The comments, the newest first, under the form of the next one. One that its author is changing
 * stays, whatever becomes of it meanwhile, until they save or cancel.
 * @param {{
 *   kanban: Kanban,
 *   board: import('./kanban-cards.js').Board,
 *   item: import('./kanban-item.js').Item,
 *   now: Date,
 * }} props
 */
export function Comments({ kanban, board, item, now }) {
  const field = useRef(/** @type {HTMLTextAreaElement | null} */ (null));
  const [edits, setEdits] = useState(() => leftChanges(kanban, item)
    .flatMap(({ text, note }) => (note === null || isSaved({ text, note }) ? [] : [note])));
  const [, setPutAway] = useState(0);
  const closed = leftChanges(kanban, item).filter(({ pick }) => edits.every(({ id }) => String(id) !== pick));
  // A change whose answer was lost was made all the same: the next one begins from what the comment says.
  const saved = closed.filter(({ text, note }) => note !== null && isSaved({ text, note })).map(({ pick }) => pick);
  useLayoutEffect(() => {
    saved.forEach((pick) => kanban.forget('edit-note', item.id, pick));
  }, [saved.join(' ')]);
  const count = item.notes.length + item.notesLeftOut;

  /** @param {Note} note @param {boolean} on */
  const edit = (note, on) => setEdits((before) => [...before.filter(({ id }) => id !== note.id), ...(on ? [note] : [])]);

  /** @param {Note} note */
  const quote = (note) => {
    const { current: area } = field;
    if (area === null || area.form === null || kanban.progress('note', item.id).sending) {
      return;
    }
    const { text, caret } = withQuote(area.value, plain(note.text));
    area.value = text;
    area.focus();
    area.setSelectionRange(caret, caret);
    kanban.keep('note', item.id, entriesOf(area.form));
  };

  /** @param {string} pick */
  const putAway = (pick) => {
    kanban.forget('edit-note', item.id, pick);
    setPutAway((times) => times + 1);
  };

  return h(Block, {
    title: tr('Comments'),
    count: count === 0 ? null : String(count),
    children: [
      board.writable ? h(NoteForm, { kanban, board, item, field }) : null,
      closed.filter(({ note }) => note === null).map(({ pick, text }) => h(LostChange, {
        key: `lost ${pick}`, text, deleted: item.notesLeftOut === 0, putAway: () => putAway(pick),
      })),
      withEdited(item.notes, edits).map((note) => h(Comment, {
        key: note.id,
        kanban,
        item,
        note,
        writable: board.writable,
        editing: edits.some(({ id }) => id === note.id),
        gone: isGone(item, note),
        edit: (on) => edit(note, on),
        quote: () => quote(note),
        now,
      })),
      item.notesLeftOut === 0 ? null : h('p', { class: 'faint' }, trCount('1 older comment not shown.', '{count} older comments not shown.', item.notesLeftOut)),
    ],
  });
}
