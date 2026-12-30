// @ts-check
/**
 * A list of things of which a person chooses one, each with a line or two about it. One that cannot be
 * chosen is out of reach and says why.
 */

import { h } from './preact.js';

/**
 * @typedef {object} ChoiceRow
 * @property {string} value
 * @property {string} title
 * @property {readonly string[]} says
 * @property {boolean} out whether it is out of reach
 * @property {boolean} on whether it is chosen
 * @property {() => void} choose
 */

/** @param {{ legend: string, name: string, rows: readonly ChoiceRow[], hint?: string | null }} props `hint` is said of all of them */
export const ChoiceRows = ({ legend, name, rows, hint = null }) => h(
  'fieldset',
  { class: 'choices', ...(hint === null ? {} : { 'aria-describedby': `kb-${name}-hint` }) },
  h('legend', {}, legend),
  hint === null ? null : h('p', { class: 'hint', id: `kb-${name}-hint` }, hint),
  rows.map(({ value, title, says, out, on, choose }) => h(
    'label',
    { class: 'choice', key: value },
    h('input', { type: 'radio', name, value, checked: on, disabled: out, onInput: choose }),
    h('span', {}, h('b', {}, title), says.map((line) => h('small', { key: line }, line))),
  )),
);
