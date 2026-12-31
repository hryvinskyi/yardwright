// @ts-check
/** The forms of an item's pull requests: recording one, and taking back one that was recorded by mistake. */

import { Field } from './kanban-form-parts.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-dialog.js').BodyProps} BodyProps */

export const RecordPull = () => [
  h(Field, {
    id: 'kb-pr',
    label: tr('Pull request'),
    hint: tr('Like acme/widgets#73, or its link. Its merge ends your claim. yw does not merge.'),
    children: h('input', {
      class: 'input',
      id: 'kb-pr',
      name: 'pr',
      required: true,
      autocomplete: 'off',
      'aria-describedby': 'kb-pr-hint',
    }),
  }),
  h(
    'label',
    { class: 'check' },
    h('input', { type: 'checkbox', name: 'more', value: 'yes' }),
    h('span', {}, tr('Another pull request follows, so the merge of this one does not end the claim')),
  ),
];

/** @param {BodyProps} props */
export const DropPull = ({ pick }) => [
  h('p', { class: 'dim' }, tr('{pick} itself stays as it is. Without another one recorded, the item goes back to work.', { pick })),
  h('input', { type: 'hidden', name: 'pr', value: pick }),
];
