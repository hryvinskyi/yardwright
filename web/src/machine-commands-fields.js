// @ts-check
/** The parts of the form of the commands: each a list of rows that a person writes, puts in order and removes. */

import { hasHiddenSigns } from './hidden-signs.js';
import { Icon } from './kanban-parts.js';
import { PARTS } from './machine-commands.js';
import { BOUNDS, isFull, withMoved, withRow, withWords, withoutRow } from './machine-commands-form.js';
import { HIDDEN_SIGNS, IN_FILE, WORDS, fullSaid } from './machine-commands-words.js';
import { Notes, idAt, told } from './machine-setup-fields.js';
import { h, useLayoutEffect, useRef } from './preact.js';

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
 * @param {{ filling: Filling, place: string, label: string, hint?: string, value: string, isLong: boolean, isMono: boolean, type: (value: string) => void }} props
 *   `hint` is what stands in the field while it is empty
 */
const Spot = ({ filling, place, label, hint, value, isLong, isMono, type }) => {
  const { id, 'aria-describedby': notes, ...rest } = told(filling, place);
  const isHidden = hasHiddenSigns(value);
  return [
    h(isLong ? 'textarea' : 'input', {
      ...rest,
      id,
      key: 'field',
      'aria-describedby': [isHidden ? `${id}-hidden` : '', notes ?? ''].filter((note) => note !== '').join(' ') || undefined,
      'aria-label': label,
      class: `${isLong ? 'textarea' : 'input'}${isMono ? ' mono' : ''}`,
      rows: isLong ? 1 : undefined,
      autocomplete: 'off',
      autocapitalize: 'none',
      spellcheck: false,
      placeholder: hint,
      value,
      onInput: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement || currentTarget instanceof HTMLTextAreaElement) {
          type(currentTarget.value);
        }
      },
    }),
    isHidden ? h('p', { key: 'hidden', class: 'setup__says', id: `${id}-hidden` }, HIDDEN_SIGNS) : null,
    h(Notes, { key: 'notes', filling, place }),
  ];
};

/**
 * @param {{ filling: Filling, part: Part, row: TypedRow, at: number, isLast: boolean, act: (act: Act) => void }} props
 */
const Row = ({ filling, part, row, at, isLast, act }) => {
  const { key, name, text } = row;
  const place = `${part}.${key}`;
  const called = [name ?? text, text].find((one) => one.trim() !== '') ?? `row ${at + 1}`;
  const label = WORDS[part].text;
  /** @param {Act} kind @param {import('./kanban-parts.js').IconName} icon @param {string} words @param {boolean} disabled */
  const button = (kind, icon, words, disabled) => h(
    'button',
    { type: 'button', class: 'btn btn--icon', id: idAt(filling, `${place}.${kind}`), 'aria-label': words, title: words, disabled, onClick: () => act(kind) },
    h(Icon, { name: icon }),
  );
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
        label: `Name of row ${at + 1}`,
        hint: 'Name',
        value: name,
        isLong: false,
        isMono: false,
        type: (value) => filling.type((typed) => withWords(typed, part, key, { name: value })),
      }),
      h(Spot, {
        key: 'text',
        filling,
        place: `${place}.text`,
        label: name === null ? `${label} ${at + 1}` : `${label} of row ${at + 1}`,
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
      button('up', 'up', `Move ${called} up`, at === 0),
      button('down', 'down', `Move ${called} down`, isLast),
      button('remove', 'cross', `Remove ${called}`, false),
    ),
  );
};

/** One part. @param {{ filling: Filling, part: Part }} props */
function PartFields({ filling, part }) {
  const { form: { typed }, type } = filling;
  const { title, says, add } = WORDS[part];
  const rows = typed[part];
  /** Where the focus goes once the rows are drawn: to the first of these that is there and can be pressed. @type {{ current: readonly string[] }} */
  const goesTo = useRef([]);
  useLayoutEffect(() => {
    const spots = goesTo.current;
    goesTo.current = [];
    spots.map((spot) => document.getElementById(idAt(filling, `${part}.${spot}`))).find((one) => one?.matches(':enabled'))?.focus();
  });
  const first = BOUNDS[part].isNamed ? 'name' : 'text';

  /** @param {readonly TypedRow[]} all @param {number} at @returns {(act: Act) => void} */
  const actOn = (all, at) => (act) => {
    const key = all[at]?.key ?? '';
    if (act === 'remove') {
      const next = all[at + 1];
      goesTo.current = [...(next === undefined ? [] : [`${next.key}.${first}`]), 'add'];
      type((now) => withoutRow(now, part, key));
      return;
    }
    goesTo.current = [`${key}.${act}`, `${key}.${act === 'up' ? 'down' : 'up'}`];
    type((now) => withMoved(now, part, key, act === 'up' ? -1 : 1));
  };
  const onAdd = () => {
    const next = withRow(typed, part);
    goesTo.current = [`${next[part]?.at(-1)?.key ?? ''}.${first}`];
    type(() => next);
  };
  const full = rows !== null && isFull(part, rows.length);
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
    rows === null ? null : h(
      'div',
      { class: 'acts' },
      h('button', {
        type: 'button',
        class: 'btn btn--small',
        id: idAt(filling, `${part}.add`),
        disabled: full,
        'aria-describedby': full ? `${id}-full` : undefined,
        onClick: onAdd,
      }, h(Icon, { name: 'plus' }), add),
      full ? h('span', { class: 'hint', id: `${id}-full` }, fullSaid(part)) : null,
    ),
  );
}

/** All the parts, in the order a run comes to them. @param {{ filling: Filling }} props */
export const Commands = ({ filling }) => PARTS.map((part) => h(PartFields, { key: part, filling, part }));
