// @ts-check
/** The part of the settings where a person keeps the texts they put into what they write. */

import { Field } from './kanban-form-parts.js';
import { h } from './preact.js';
import { nameAsKept } from './saved-texts.js';
import { keptPart } from './settings-kept.js';

/** @typedef {import('./saved-texts.js').SavedText} SavedText */

/** @type {import('./settings-kept.js').Kind<SavedText, SavedText>} */
const TEXTS = {
  id: 'text',
  part: {
    id: 'settings-texts',
    title: 'Saved texts',
    says: 'What you write often. In a comment, a message or any other field of several lines, type @ and the first letters of a name to put its text in. Kept on the server: no other member sees them here, but whoever runs the server can.',
  },
  words: {
    reading: 'Reading your texts…',
    failed: 'Your texts could not be read.',
    none: 'You have none yet.',
    add: 'Add a text',
    adding: 'A new text',
  },
  shown: ({ name, words }) => [h('h3', {}, name), h('p', { class: 'settings__words' }, words)],
  asks: ({ name }) => `Delete ${name}? What you wrote with it stays as it is.`,
  first: 'words',
  fields: ({ id, one }) => [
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
        defaultValue: one?.name ?? '',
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
        defaultValue: one?.words ?? '',
      }),
    }),
  ],
  filled: (filled) => ({ name: filled.text('name'), words: filled.text('words') }),
  named: nameAsKept,
};

export const SavedTexts = keptPart(TEXTS);
