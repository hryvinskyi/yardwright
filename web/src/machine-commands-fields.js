// @ts-check
/** The parts of the form of the commands: each a list of rows that a person writes, puts in order and removes. */

import { PARTS } from './machine-commands.js';
import { BOUNDS, isFull, withMoved, withRow, withWords, withoutRow } from './machine-commands-form.js';
import { WORDS, fullSaid } from './machine-commands-words.js';
import { IN_FILE } from './machine-form-words.js';
import { AddRow, RowButton, afterRow, useNextFocus } from './machine-rows-view.js';
import { Notes, TextBox, told } from './machine-setup-fields.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-commands.js').Part} Part */
/** @typedef {import('./machine-commands-form.js').TypedRow} TypedRow */
/** @typedef {import('./machine-commands-form.js').TypedParts} TypedParts */

/**
 * The form of the commands, as it is filled.
 * @typedef {import('./machine-setup-fields.js').Beside & {
 *   form: import('./machine-commands-form.js').CommandsForm,
 *   type: (change: (typed: TypedParts) => TypedParts) => void,
 * }} Filling
 */

/** What a person does with a row besides writing it. @typedef {'up' | 'down' | 'remove'} Act */

/**
 * A text of a row, which a long one makes higher where the part lets it have lines.
 * @param {{ filling: Filling, place: string, label: string, hint: string, value: string, isLong: boolean, isMono: boolean, type: (value: string) => void }} props
 *   `hint` is what stands in the field while it is empty
 */
const Spot = ({ label, hint, ...spot }) => h(TextBox, { ...spot, named: { 'aria-label': label }, placeholder: hint });

/**
 * @param {{ filling: Filling, part: Part, row: TypedRow, at: number, isLast: boolean, act: (act: Act) => void }} props
 */
const Row = ({ filling, part, row, at, isLast, act }) => {
  const { key, name, text } = row;
  const place = `${part}.${key}`;
  const called = [name ?? text, text].find((one) => one.trim() !== '') ?? tr('row {at}', { at: at + 1 });
  const label = WORDS[part].text;
  /** @param {Act} kind @param {import('./kanban-parts.js').IconName} icon @param {string} words @param {boolean} disabled */
  const button = (kind, icon, words, disabled) => h(RowButton, { filling, place: `${place}.${kind}`, icon, words, disabled, act: () => act(kind) });
  return h(
    'li',
    { class: 'setup__row' },
    h(
      'div',
      { class: 'setup__words' },
      name === null ? null : h(Spot, {
        key: 'name',
        filling,
        place: `${place}.name`,
        label: tr('Name of row {at}', { at: at + 1 }),
        hint: tr('Name'),
        value: name,
        isLong: false,
        isMono: false,
        type: (value) => filling.type((typed) => withWords(typed, part, key, { name: value })),
      }),
      h(Spot, {
        key: 'text',
        filling,
        place: `${place}.text`,
        label: name === null ? `${label} ${at + 1}` : tr('{label} of row {at}', { label, at: at + 1 }),
        hint: label,
        value: text,
        isLong: BOUNDS[part].isNamed,
        isMono: true,
        type: (value) => filling.type((typed) => withWords(typed, part, key, { text: value })),
      }),
    ),
    h(
      'div',
      { class: 'setup__moves' },
      button('up', 'up', tr('Move {called} up', { called }), at === 0),
      button('down', 'down', tr('Move {called} down', { called }), isLast),
      button('remove', 'cross', tr('Remove {called}', { called }), false),
    ),
  );
};

/** One part. @param {{ filling: Filling, part: Part }} props */
function PartFields({ filling, part }) {
  const { form: { typed }, type } = filling;
  const { title, says, add } = WORDS[part];
  const rows = typed[part];
  const goTo = useNextFocus(filling);
  const first = BOUNDS[part].isNamed ? 'name' : 'text';

  /** @param {readonly TypedRow[]} all @param {number} at @returns {(act: Act) => void} */
  const actOn = (all, at) => (act) => {
    const key = all[at]?.key ?? '';
    if (act === 'remove') {
      goTo(afterRow(part, all, key, first));
      type((now) => withoutRow(now, part, key));
      return;
    }
    goTo([`${part}.${key}.${act}`, `${part}.${key}.${act === 'up' ? 'down' : 'up'}`]);
    type((now) => withMoved(now, part, key, act === 'up' ? -1 : 1));
  };
  const onAdd = () => {
    const next = withRow(typed, part);
    goTo([`${part}.${next[part]?.at(-1)?.key ?? ''}.${first}`]);
    type(() => next);
  };
  const { id, 'aria-describedby': notes } = told(filling, part, true);
  return h(
    'fieldset',
    { class: 'setup__part', id, tabIndex: -1, 'aria-describedby': notes },
    h('legend', {}, title),
    h('p', { class: 'hint', id: `${id}-hint` }, says),
    rows === null ? h('p', { class: 'setup__closed' }, IN_FILE) : null,
    rows === null || rows.length === 0 ? null : h('ol', { class: 'setup__rows' }, rows.map((row, at) => h(Row, {
      key: row.key,
      filling,
      part,
      row,
      at,
      isLast: at === rows.length - 1,
      act: actOn(rows, at),
    }))),
    h(Notes, { filling, place: part }),
    rows === null ? null : h(AddRow, { filling, list: part, words: add, full: isFull(part, rows.length) ? fullSaid(part) : null, add: onAdd }),
  );
}

/** All the parts, in the order a run comes to them. @param {{ filling: Filling }} props */
export const Commands = ({ filling }) => PARTS.map((part) => h(PartFields, { key: part, filling, part }));
