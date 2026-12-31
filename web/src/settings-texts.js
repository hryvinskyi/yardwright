// @ts-check
/** The part of the settings where a person keeps the texts they put into what they write. */

import { Field } from './kanban-form-parts.js';
import { h } from './preact.js';
import { nameAsKept } from './saved-texts.js';
import { keptPart } from './settings-kept.js';
import { tr, trOf } from './translate.js';

/** @typedef {import('./saved-texts.js').SavedText} SavedText */

/** @type {import('./settings-kept.js').Kind<SavedText, SavedText>} */
const TEXTS = {
  id: 'text',
  part: {
    id: 'settings-texts',
    title: tr('Saved texts'),
    says: tr('What you write often. In a comment, a message or any other field of several lines, type @ and the first letters of a name to put its text in. Kept on the server: no other member sees them here, but whoever runs the server can.'),
  },
  words: {
    reading: tr('Reading your texts…'),
    failed: tr('Your texts could not be read.'),
    none: tr('You have none yet.'),
    add: tr('Add a text'),
    adding: tr('A new text'),
  },
  shown: ({ name, words }) => [h('h3', {}, name), h('p', { class: 'settings__words' }, words)],
  asks: ({ name }) => tr('Delete {name}? What you wrote with it stays as it is.', { name }),
  first: 'words',
  fields: ({ id, one }) => [
    h(Field, {
      id: `${id}-name`,
      label: tr('Name'),
      hint: tr('Letters, digits, - and _. You call the text by @ and this name.'),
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
      label: trOf('a saved text', 'Words'),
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
