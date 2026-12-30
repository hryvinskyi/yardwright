// @ts-check
/**
 * What the viewer keeps of a run of theirs, in the window of its item: the name they give it, which
 * everybody sees, and the names of its sessions and a note, which nobody else does.
 */

import { SendButton } from './connection-view.js';
import { filledWith, sessionPicked } from './kanban-filled.js';
import { Lock, Left, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { LONGEST_NOTE } from './run-marks.js';
import { RunNameField } from './run-name-field.js';
import { tr } from './translate.js';

/** @typedef {{ kanban: import('./kanban-store.js').Kanban, item: import('./kanban-item.js').Item, run: import('./kanban-item.js').Run }} KeptProps */

/**
 * The fields that name a run, which `pick` names.
 * @param {Pick<import('./kanban-dialog.js').BodyProps, 'item' | 'pick'>} props
 */
export const NameRun = ({ item, pick }) => [
  h('input', { type: 'hidden', name: 'run', value: pick }),
  h(RunNameField, { name: item?.runs.find(({ run }) => run === pick)?.name ?? null }),
];

/**
 * The fields that name a session of a run, which `pick` names.
 * @param {Pick<import('./kanban-dialog.js').BodyProps, 'item' | 'pick'>} props
 */
export function NameSession({ item, pick }) {
  const named = item?.runs.flatMap(({ run, sessions, sessionNames }) => sessions.map(({ number }) => ({ run, number, name: sessionNames.get(number) ?? null })))
    .find(({ run, number }) => sessionPicked(run, number) === pick);
  return [
    h('input', { type: 'hidden', name: 'run', value: named?.run ?? '' }),
    h('input', { type: 'hidden', name: 'session', value: named?.number ?? '' }),
    h(RunNameField, { name: named?.name ?? null, hint: tr('Only you see it. Without a name the session goes by its number.') }),
  ];
}

/**
 * Writing the note. What was typed stays when the window is closed, until it is saved or cancelled.
 * @param {KeptProps & { close: () => void }} props
 */
function NoteForm({ kanban, item, run: { run, note }, close }) {
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const field = useRef(/** @type {HTMLTextAreaElement | null} */ (null));
  const [draft] = useState(() => filledWith(kanban.draft('note-run', item.id, run)));
  const subject = { id: item.id, label: item.ticket.label };
  const { busy, waits, why, left, onTyped, onSubmit } = useSending({ kanban, ask: 'note-run', subject, pick: run }, close);
  const id = `kb-note-${run}`;

  useLayoutEffect(() => {
    // One that comes back with the window leaves the focus to its title.
    if (left === '') {
      field.current?.focus();
    }
  }, []);

  return h(
    'form',
    {
      class: 'reply',
      ref: form,
      onSubmit,
      onInput: () => {
        if (form.current !== null) {
          kanban.keep('note-run', item.id, entriesOf(form.current), run);
          onTyped();
        }
      },
    },
    h(Lock, {
      busy,
      waits,
      children: [
        h('input', { type: 'hidden', name: 'run', value: run }),
        h('textarea', {
          ref: field,
          class: 'textarea',
          name: 'text',
          rows: 3,
          maxLength: LONGEST_NOTE,
          'aria-label': tr('Your note about the run'),
          'aria-describedby': id,
          'data-sends': true,
          defaultValue: draft.all('text')[0] ?? note ?? '',
        }),
      ],
    }),
    h('p', { class: 'hint', id }, tr('Only you see it, and agents do not read it. Write a comment for what they should know.')),
    h(Left, { words: left }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h(SendButton, { type: 'submit', class: 'btn btn--pri', disabled: busy }, tr('Save')),
      h('button', {
        type: 'button',
        class: 'btn',
        onClick: () => {
          kanban.forget('note-run', item.id, run);
          close();
        },
      }, tr('Cancel')),
    ),
  );
}

/**
 * The note, and the ways to change it and the name, before what else can be done with the run. The focus of a
 * form that went is on the button that opens it.
 * @param {KeptProps & { writable: boolean, more: import('./kanban-parts.js').Children }} props
 */
export function RunKept({ writable, more, ...props }) {
  const { kanban, item, run: { run, note } } = props;
  const [writing, setWriting] = useState(() => kanban.draft('note-run', item.id, run).length > 0);
  const wrote = useRef(false);
  const opens = useRef(/** @type {HTMLButtonElement | null} */ (null));

  useLayoutEffect(() => {
    if (wrote.current && !writing && document.activeElement === document.body) {
      opens.current?.focus();
    }
    wrote.current = writing;
  }, [writing]);

  if (writing && writable) {
    return h(NoteForm, { ...props, close: () => setWriting(false) });
  }
  return [
    note === null ? null : h('div', { class: 'run__note' }, h('p', { class: 'prose' }, note), h('p', { class: 'faint' }, tr('Your note. Nobody else sees it.'))),
    writable
      ? h(
        'div',
        { class: 'acts' },
        h('button', { type: 'button', class: 'mini', onClick: () => kanban.ask('name-run', item.id, run) }, tr('Rename…')),
        h('button', { ref: opens, type: 'button', class: 'mini', onClick: () => setWriting(true) }, note === null ? tr('Write a note') : tr('Change the note')),
        more,
      )
      : null,
  ];
}
