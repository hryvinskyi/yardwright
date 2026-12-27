// @ts-check
/**
 * The part of the settings where a person keeps the texts they put into what they write. Each text is
 * changed in its own row, and several can be open at once. A form stays as it was filled until its text
 * is saved or the person cancels, also when the text itself is gone by then.
 */

import { filledWith } from './kanban-filled.js';
import { Field } from './kanban-form-parts.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { nameAsKept } from './saved-texts.js';
import { Part } from './settings-part.js';

/** @typedef {import('./saved-texts.js').SavedText} SavedText */
/** @typedef {import('./text-desk.js').TextDesk} TextDesk */

/** The button that adds a text. */
const ADD_ID = 'text-add';

/** What the ids in the form of a new text begin with. */
const NEW_ID = 'text-new';

/** Where a person goes on when what they were at is gone: to adding a text, or to the one they add already. */
const GOES_ON = Object.freeze([ADD_ID, `${NEW_ID}-name`]);

/** @param {'change' | 'delete'} act @param {string} name */
const buttonId = (act, name) => `text-${act}-${name}`;

/** Whether nothing of the page has the focus. */
const isFocusLost = () => (document.activeElement ?? document.body) === document.body;

/**
 * A change on its way, and why the last one was not made. What had the focus is locked meanwhile and
 * loses it: it comes back with an answer that leaves the form open.
 * @param {() => void} onMade
 */
function useMaking(onMade) {
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState('');
  const from = useRef(/** @type {Element | null} */ (null));
  useLayoutEffect(() => {
    if (!busy && from.current instanceof HTMLElement && isFocusLost()) {
      from.current.focus();
    }
  }, [busy]);
  /** @param {() => Promise<string>} change */
  const make = async (change) => {
    from.current = document.activeElement;
    setBusy(true);
    setWhy('');
    const refused = await change();
    setBusy(false);
    setWhy(refused);
    if (refused === '') {
      onMade();
    }
  };
  return { busy, why, make };
}

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: a saved text could not be changed', error);

/**
 * The form of a text.
 * @param {{ desk: TextDesk, text: SavedText | null, onSaved: (name: string) => void, onCancel: () => void }} props
 *   `text` is the one that is changed; none for a new one
 */
function TextForm({ desk, text, onSaved, onCancel }) {
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const named = useRef('');
  const { busy, why, make } = useMaking(() => onSaved(named.current));
  const id = text === null ? NEW_ID : `text-of-${text.name}`;

  useLayoutEffect(() => {
    const first = form.current?.elements.namedItem(text === null ? 'name' : 'words');
    if (first instanceof HTMLElement) {
      first.focus();
    }
  }, []);

  /** @param {SubmitEvent} event */
  const onSubmit = (event) => {
    event.preventDefault();
    if (busy || form.current === null) {
      return;
    }
    const filled = filledWith(entriesOf(form.current));
    const name = filled.text('name');
    named.current = nameAsKept(name);
    make(() => desk.save({ name, words: filled.text('words') }, text?.name ?? null)).catch(broken);
  };

  return h(
    'form',
    { class: 'settings__form', ref: form, onSubmit, 'aria-label': text === null ? 'A new text' : `Change ${text.name}` },
    h(Lock, {
      busy,
      children: [
        h(Field, {
          id: `${id}-name`,
          label: 'Name',
          hint: 'Letters, digits, - and _. You call the text by @ and this name.',
          children: h('input', {
            class: 'input',
            id: `${id}-name`,
            name: 'name',
            required: true,
            autocomplete: 'off',
            autocapitalize: 'none',
            spellcheck: false,
            defaultValue: text?.name ?? '',
            'aria-describedby': `${id}-name-hint`,
          }),
        }),
        h(Field, {
          id: `${id}-words`,
          label: 'Words',
          children: h('textarea', {
            class: 'textarea',
            id: `${id}-words`,
            name: 'words',
            rows: 5,
            required: true,
            'data-no-texts': true,
            defaultValue: text?.words ?? '',
          }),
        }),
      ],
    }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'submit', class: 'btn btn--pri', disabled: busy }, 'Save'),
      h('button', { type: 'button', class: 'btn', disabled: busy, onClick: onCancel }, 'Cancel'),
    ),
  );
}

/**
 * The question before a text is deleted.
 * @param {{ desk: TextDesk, name: string, onDeleted: () => void, onCancel: () => void }} props
 */
function DeleteText({ desk, name, onDeleted, onCancel }) {
  const cancel = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const { busy, why, make } = useMaking(onDeleted);
  useLayoutEffect(() => cancel.current?.focus(), []);
  return h(
    'div',
    { class: 'settings__form', role: 'group', 'aria-label': `Delete ${name}?` },
    h('p', {}, `Delete ${name}? What you wrote with it stays as it is.`),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'button', class: 'btn btn--bad', disabled: busy, onClick: () => { make(() => desk.forget(name)).catch(broken); } }, 'Delete'),
      h('button', { type: 'button', class: 'btn', ref: cancel, disabled: busy, onClick: onCancel }, 'Cancel'),
    ),
  );
}

/**
 * What a row is open for, with its text as it was when it was opened.
 * @typedef {{ act: 'change' | 'delete', text: SavedText }} Open
 */

/** @param {{ text: SavedText, open: (act: Open['act']) => void }} props */
const TextRow = ({ text: { name, words }, open }) => [
  h('h3', {}, name),
  h('p', { class: 'settings__words' }, words),
  h(
    'div',
    { class: 'acts' },
    h('button', { type: 'button', class: 'btn btn--small', id: buttonId('change', name), 'aria-label': `Change ${name}`, onClick: () => open('change') }, 'Change'),
    h('button', { type: 'button', class: 'btn btn--small', id: buttonId('delete', name), 'aria-label': `Delete ${name}`, onClick: () => open('delete') }, 'Delete'),
  ),
];

/** @type {Readonly<Record<import('./text-desk.js').KnownTexts['status'], string | null>>} */
const READ = Object.freeze({ reading: 'Reading your texts…', failed: 'Your texts could not be read.', shown: null });

/** @param {{ desk: TextDesk }} props */
export function SavedTexts({ desk }) {
  const { status, texts } = desk.state();
  const [adding, setAdding] = useState(false);
  const [opened, setOpened] = useState(/** @type {readonly Open[]} */ ([]));
  const next = useRef(/** @type {readonly string[]} */ ([]));
  const looksAgain = useRef(false);

  // A question about a text that is gone is gone with it, and is none about a text saved later by its name.
  useLayoutEffect(() => {
    const stands = opened.filter(({ act, text }) => act === 'change' || texts.some(({ name }) => name === text.name));
    if (stands.length !== opened.length) {
      next.current = GOES_ON;
      setOpened(stands);
    }
  });
  // What had the focus is gone with its form, or with the button that had the texts read again: the focus
  // goes on to what the person can do next, unless they took it elsewhere.
  useLayoutEffect(() => {
    const [to] = (looksAgain.current && status === 'shown' ? GOES_ON : next.current).flatMap((id) => document.getElementById(id) ?? []);
    if (to !== undefined && isFocusLost()) {
      to.focus();
    }
    next.current = [];
  });
  const lookAgain = () => {
    looksAgain.current = true;
    desk.read().catch(broken).finally(() => {
      looksAgain.current = false;
    });
  };

  /** @param {string} name @param {string} [button] what takes the focus */
  const close = (name, button = ADD_ID) => {
    next.current = [button, ...GOES_ON];
    setOpened((all) => all.filter(({ text }) => text.name !== name));
  };
  /** @param {string} button */
  const closeNew = (button) => {
    next.current = [button];
    setAdding(false);
  };

  const gone = opened.filter(({ act, text }) => act === 'change' && texts.every(({ name }) => name !== text.name));
  const rows = [...texts, ...gone.map(({ text }) => text)].sort((one, other) => one.name.localeCompare(other.name));
  const read = READ[status];

  return h(
    Part,
    {
      id: 'settings-texts',
      title: 'Saved texts',
      says: 'What you write often. In a comment, a message or any other field of several lines, type @ and the first letters of a name to put its text in. Kept on the server: no other member sees them here, but whoever runs the server can.',
    },
    read === null ? null : h(
      'p',
      { role: 'status' },
      read,
      status === 'failed' ? [' ', h('button', { type: 'button', class: 'btn btn--small', key: 'again', onClick: lookAgain }, 'Look again')] : null,
    ),
    status === 'shown' && rows.length === 0 && !adding ? h('p', {}, 'You have none yet.') : null,
    rows.length === 0 ? null : h('ul', { class: 'settings__texts' }, rows.map((text) => {
      const open = opened.find((one) => one.text.name === text.name);
      return h(
        'li',
        { class: 'settings__text', key: text.name },
        open === undefined
          ? h(TextRow, { text, open: (act) => setOpened((all) => [...all, { act, text }]) })
          : open.act === 'change'
            ? h(TextForm, {
              desk,
              text: open.text,
              onSaved: (name) => close(text.name, buttonId('change', name)),
              onCancel: () => close(text.name, buttonId('change', text.name)),
            })
            : h(DeleteText, {
              desk,
              name: text.name,
              onDeleted: () => close(text.name),
              onCancel: () => close(text.name, buttonId('delete', text.name)),
            }),
      );
    })),
    adding
      ? h('div', { class: 'settings__text' }, h(TextForm, { desk, text: null, onSaved: () => closeNew(ADD_ID), onCancel: () => closeNew(ADD_ID) }))
      : h('button', { type: 'button', class: 'btn', id: ADD_ID, onClick: () => setAdding(true) }, 'Add a text'),
  );
}
