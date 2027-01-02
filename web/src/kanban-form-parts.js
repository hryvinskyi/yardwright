// @ts-check
/**
 * The labelled fields that forms share, why one cannot be sent, and the box that sends something to the tracker as
 * well.
 */

import { itemMeant, offered } from './kanban-find-item.js';
import { h, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */

/** The id of what says why a form cannot be sent, for its button to name. */
export const STOPS_ID = 'kb-stops';

/**
 * Why a form cannot be sent as it is. Its place stays when nothing stands in the way, so a reason that
 * comes while the form is open is announced.
 * @param {{ why: string | null }} props
 */
export const Stops = ({ why }) => h('p', { id: STOPS_ID, class: 'form-stops', role: 'status' }, why);

/** The priorities an item can have. */
const PRIORITIES = ['0', '1', '2', '3', '4'];

/**
 * A labelled field.
 * @param {{ id: string, label: string, hint?: string, children: Children }} props
 */
export const Field = ({ id, label, hint, children }) => h(
  'div',
  { class: 'field' },
  h('label', { for: id }, label),
  children,
  hint === undefined ? null : h('p', { class: 'hint', id: `${id}-hint` }, hint),
);

/**
 * The item a person names in a form, picked from the cards of the board or by the number of any item
 * of the project, and why the form cannot be sent before it names one.
 * @param {{ board: import('./kanban-cards.js').Board, id: number | null }} props `id` is of the item the
 *   form is about, which is no choice
 * @returns {{ named: number | null, stops: string | null, field: Children }}
 */
export function useNamedItem({ board, id }) {
  const [typed, setTyped] = useState('');
  const others = board.cards.filter((one) => one.id !== id);
  const named = itemMeant(board.cards, typed);
  const shown = others.find((one) => one.id === named);
  const itself = named !== null && named === id;
  const stops = itself ? tr('That is this very item.') : named === null ? tr('Pick an item, or write its number, like #43.') : null;
  const field = [
    h(Field, {
      id: 'kb-item',
      label: tr('Which item'),
      hint: named === null || itself ? '' : shown === undefined ? tr('{item}, which is not on the board', { item: `#${named}` }) : offered(shown),
      children: [
        h('input', {
          class: 'input',
          id: 'kb-item',
          list: 'kb-items',
          autocomplete: 'off',
          'aria-describedby': 'kb-item-hint',
          value: typed,
          onInput: (/** @type {Event} */ { currentTarget }) => {
            if (currentTarget instanceof HTMLInputElement) {
              setTyped(currentTarget.value);
            }
          },
        }),
        h('datalist', { id: 'kb-items' }, others.map((one) => h('option', { key: one.id, value: offered(one) }))),
      ],
    }),
    h('input', { type: 'hidden', name: 'item', value: named === null ? '' : String(named) }),
  ];
  return { named, stops, field };
}

/**
 * Why somebody changes something, which the item's history keeps. A dialog may stand over the form of
 * an edit, so each names its field itself.
 * @param {{ id: string, value?: string }} props
 */
export const Why = ({ id, value = '' }) => h(Field, {
  id,
  label: tr('Why'),
  hint: tr('Everyone sees it in the history of the item.'),
  children: h('input', {
    class: 'input',
    id,
    name: 'reason',
    required: true,
    autocomplete: 'off',
    defaultValue: value,
    'aria-describedby': `${id}-hint`,
  }),
});

/**
 * A choice of one name out of a list; `none` words the empty choice, which is not sent where one is `required`.
 * @param {{
 *   id: string,
 *   name: string,
 *   label: string,
 *   names: readonly string[],
 *   value: string,
 *   none: string,
 *   required?: boolean,
 *   onPick?: (value: string) => void,
 * }} props
 */
export const Choice = ({ id, name, label, names, value, none, required = false, onPick }) => h(Field, {
  id,
  label,
  children: h(
    'select',
    {
      class: 'input',
      id,
      name,
      required,
      onChange: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLSelectElement) {
          onPick?.(currentTarget.value);
        }
      },
    },
    h('option', { value: '', selected: value === '' }, none),
    (names.includes(value) || value === '' ? names : [value, ...names])
      .map((one) => h('option', { key: one, value: one, selected: one === value }, one)),
  ),
});

/** The priority of an item; `''` has the person choose one. @param {{ id: string, value: string }} props */
export const PriorityChoice = ({ id, value }) => h(Field, {
  id,
  label: tr('Priority'),
  children: h(
    'select',
    { class: 'input', id, name: 'priority', required: true },
    value === '' ? h('option', { value: '', selected: true }, tr('Choose…')) : null,
    PRIORITIES.map((one) => h('option', { key: one, value: one, selected: one === value }, `P${one}`)),
  ),
});

/**
 * The fields that sort an item, those the project lists names for.
 * @param {{
 *   id: string,
 *   board: import('./kanban-cards.js').Board,
 *   value: (name: string) => string,
 *   onSeverity: (severity: string) => void,
 * }} props
 */
export const Sorting = ({ id, board: { choices }, value, onSeverity }) => h(
  'div',
  { class: 'fields' },
  h(PriorityChoice, { id: `${id}-priority`, value: value('priority') }),
  [
    { name: 'severity', label: tr('Severity'), names: choices.severities, onPick: onSeverity },
    { name: 'module', label: tr('Module'), names: choices.modules },
    { name: 'environment', label: tr('Environment'), names: choices.environments },
    { name: 'work_type', label: tr('Work type'), names: choices.workTypes },
  ]
    .filter(({ name, names }) => names.length > 0 || value(name) !== '')
    .map(({ name, ...choice }) => h(Choice, {
      key: name,
      id: `${id}-${name}`,
      name,
      value: value(name),
      none: tr('Not set'),
      ...choice,
    })),
);

/**
 * The box that sends something to the tracker as well. Where it goes there whatever a person ticks,
 * `because` says so in its place: the box is ticked and cannot be unticked, and what the person
 * ticked before is kept for when they can choose again.
 * @param {{ words: string, ticked: boolean, onTick: (ticked: boolean) => void, because?: string | null }} props
 */
export const Publish = ({ words, ticked, onTick, because = null }) => h(
  'label',
  { class: 'check' },
  h('input', {
    type: 'checkbox',
    name: 'publish',
    value: 'yes',
    checked: ticked || because !== null,
    disabled: because !== null,
    onInput: (/** @type {Event} */ { currentTarget }) => {
      if (currentTarget instanceof HTMLInputElement) {
        onTick(currentTarget.checked);
      }
    },
  }),
  because !== null && ticked ? h('input', { type: 'hidden', name: 'publish', value: 'yes' }) : null,
  because ?? words,
);

/**
 * What a person reads before their text goes to the tracker without the files beside it.
 * @param {{ goes: boolean, files: readonly unknown[] }} props `goes` is whether the text goes there
 */
export const FilesStay = ({ goes, files }) => h(
  'p',
  { class: 'form-stops', role: 'status' },
  goes && files.length > 0 ? tr('The files stay in yw. Only the text goes to the issue.') : null,
);
