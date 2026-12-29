// @ts-check
/** What the parts of the form of what agents are given have alike: the form as it is filled, and a row of two texts. */

import { RowButton } from './machine-rows-view.js';
import { TextBox, told } from './machine-setup-fields.js';
import { h } from './preact.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./machine-tools-form.js').TypedTools} TypedTools */

/**
 * The form, as it is filled.
 * @typedef {import('./machine-setup-fields.js').Beside & {
 *   form: import('./machine-tools-form.js').ToolsForm,
 *   type: (change: (typed: TypedTools) => TypedTools) => void,
 * }} Filling
 */

/** What tells a list, or what stands in it, from the others where the focus can go to it as a whole. @param {Filling} filling @param {string} place @param {boolean} [hinted] */
export const whole = (filling, place, hinted) => {
  const { id, 'aria-describedby': notes } = told(filling, place, hinted);
  return { id, tabIndex: -1, 'aria-describedby': notes };
};

/** What a person calls something, or what stands for that while it has no name. @param {string} name @param {string} other */
export const called = (name, other) => (name.trim() === '' ? other : name);

/**
 * A row of two texts and the button that removes it.
 * @param {{ remove: { filling: Filling, place: string, words: string, act: () => void }, children?: Children }} props
 */
export const Pair = ({ remove, children }) => h(
  'li',
  { class: 'setup__row setup__row--pair' },
  h('div', { class: 'setup__pair' }, children),
  h('div', { class: 'setup__moves' }, h(RowButton, { ...remove, icon: 'cross' })),
);

/** What keeps the list of the person's saved texts away: an @ in an address or a password asks for none. */
export const NO_TEXTS = Object.freeze({ 'data-no-texts': '' });

/** One text of a row, named for whoever does not see its list. @param {Omit<Parameters<typeof TextBox>[0], 'named' | 'isMono'> & { label: string }} props */
export const Cell = ({ label, ...box }) => h('div', { class: 'setup__words' }, h(TextBox, { ...box, named: { ...NO_TEXTS, 'aria-label': label }, isMono: true }));
