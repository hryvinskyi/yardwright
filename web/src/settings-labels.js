// @ts-check
/** The part of the settings where the labels of the project are kept, for all its members. */

import { COLOUR_NAMES } from './colour-names.js';
import { Field } from './kanban-form-parts.js';
import { COLOURS, labelNamed } from './kanban-labels.js';
import { Label } from './kanban-label-view.js';
import { h } from './preact.js';
import { keptPart } from './settings-kept.js';
import { oneOf } from './shape.js';
import { tr, trCount } from './translate.js';

/** @type {import('./settings-kept.js').Kind<import('./kanban-labels.js').ProjectLabel, import('./kanban-labels.js').Label>} */
const LABELS = {
  id: 'label',
  part: {
    id: 'settings-labels',
    title: tr('Labels'),
    says: tr('What the items of this project are sorted by. Every member can add, change and delete them, and a change shows on every item that has the label. The labels of an issue in the tracker are its own.'),
  },
  words: {
    reading: tr('Reading the labels…'),
    failed: tr('The labels could not be read.'),
    none: tr('The project has none yet.'),
    add: tr('Add a label'),
    adding: tr('A new label'),
  },
  short: true,
  shown: (label) => [
    h('h3', {}, h(Label, { label })),
    h('span', { class: 'faint' }, label.items === 0 ? tr('On no item') : trCount('On 1 item', 'On {count} items', label.items)),
  ],
  asks: ({ name, items }) => (items === 0
    ? tr('Delete {name}? No item has it.', { name })
    : trCount(
      'Delete {name}? 1 item has it, and will not have it any more.',
      'Delete {name}? {count} items have it, and will not have it any more.',
      items,
      { name },
    )),
  first: 'name',
  fields: ({ id, one }) => [
    h(Field, {
      id: `${id}-name`,
      label: tr('Name'),
      hint: tr('Kept in small letters.'),
      children: h('input', {
        class: 'input',
        id: `${id}-name`,
        name: 'name',
        required: true,
        autocomplete: 'off',
        autocapitalize: 'none',
        defaultValue: one?.name ?? '',
        'aria-describedby': `${id}-name-hint`,
      }),
    }),
    h(
      'fieldset',
      { class: 'choices colours' },
      h('legend', {}, tr('Colour')),
      COLOURS.map((colour) => h(
        'label',
        { class: 'check', key: colour },
        h('input', { type: 'radio', name: 'colour', value: colour, defaultChecked: colour === (one?.colour ?? 'gray') }),
        h(Label, { label: { name: COLOUR_NAMES[colour], colour } }),
      )),
    ),
  ],
  filled: (filled) => ({ name: filled.text('name'), colour: oneOf(COLOURS)(filled.text('colour'), 'colour') }),
  named: labelNamed,
};

export const Labels = keptPart(LABELS);
