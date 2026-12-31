// @ts-check
/** How the settings show a choice of one among a few, and that the browser did not keep a choice. */

import { h } from './preact.js';
import { tr } from './translate.js';

/**
 * One of a few.
 * @template {string} T
 * @param {{ legend: string, name: string, value: T, options: readonly { value: T, label: string, lang?: string, says?: string }[], pick: (value: T) => void }} props
 */
export const oneOf = ({ legend, name, value, options, pick }) => h(
  'fieldset',
  { class: 'choices' },
  h('legend', {}, legend),
  options.map((option) => h(
    'label',
    { class: 'choice', key: option.value },
    h('input', { type: 'radio', name, value: option.value, checked: option.value === value, onChange: () => pick(option.value) }),
    h('span', {}, h('b', { lang: option.lang }, option.label), option.says === undefined ? null : h('small', {}, option.says)),
  )),
);

/** What is said when the browser refused to keep a choice. */
export const NotKept = () => h('p', { class: 'field-error', role: 'alert' }, tr('This browser keeps nothing for yw, so the choice was not made.'));
