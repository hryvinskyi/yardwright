// @ts-check
/**
 * The fields of a form that changes a file of a machine. Each says beside itself what the file says now,
 * where that is something else since the person began, and why it cannot be so.
 */

import { hasHiddenSigns } from './hidden-signs.js';
import { Field } from './kanban-form-parts.js';
import { HIDDEN_SIGNS } from './machine-form-words.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./machine-setup-form.js').Typed} Typed */

/**
 * What is said beside the fields of a form.
 * @typedef {object} Beside
 * @property {string} id what the ids of its elements begin with
 * @property {ReadonlyMap<string, string>} says what the file says now, by place
 * @property {{ place: string, why: string } | null} refused
 */

/**
 * The form of how runs work, as it is filled.
 * @typedef {Beside & {
 *   form: import('./machine-setup-form.js').SetupForm,
 *   type: (change: (typed: Typed) => Typed) => void,
 *   hasTools: boolean,
 * }} Filling `hasTools` is whether the page has a form for what the agents of that machine are given
 */

/** The id of what stands at a place. @param {Pick<Beside, 'id'>} filling @param {string} place */
export const idAt = ({ id }, place) => `${id}-${place.replaceAll('.', '-')}`;

/**
 * What is said beside a place, for a field or for a group of them.
 * @param {{ filling: Beside, place: string }} props
 */
export const Notes = ({ filling, place }) => {
  const id = idAt(filling, place);
  const says = filling.says.get(place);
  const why = filling.refused?.place === place ? filling.refused.why : null;
  return [
    says === undefined ? null : h('p', { key: 'file', class: 'setup__says', id: `${id}-file` }, tr('The file says now: {says}', { says })),
    why === null ? null : h('p', { key: 'why', class: 'field-error', id: `${id}-why` }, why),
  ];
};

/**
 * What names the notes of a place for whoever does not see them beside it.
 * @param {Beside} filling
 * @param {string} place
 * @param {boolean} [hinted] whether it has a hint too
 */
export const told = (filling, place, hinted = false) => {
  const id = idAt(filling, place);
  const isRefused = filling.refused?.place === place;
  const notes = [hinted ? `${id}-hint` : '', filling.says.has(place) ? `${id}-file` : '', isRefused ? `${id}-why` : ''];
  return { id, 'aria-invalid': isRefused ? /** @type {const} */ ('true') : undefined, 'aria-describedby': notes.filter((note) => note !== '').join(' ') || undefined };
};

/**
 * A box for a text that a machine executes, and what is said beside it: also that the text has signs which
 * nobody sees. A long one grows with its lines inside `.setup__words`.
 * @param {{
 *   filling: Beside,
 *   place: string,
 *   named?: Readonly<Record<string, string | undefined>>,
 *   hinted?: boolean,
 *   value: string,
 *   placeholder?: string | undefined,
 *   isLong: boolean,
 *   isMono: boolean,
 *   isFixed?: boolean,
 *   type: (value: string) => void,
 * }} props `named` are the attributes that tell of it what no label and no hint does, and `isFixed` is whether
 *   the text can be read alone
 */
export const TextBox = ({ filling, place, named = {}, hinted = false, value, placeholder, isLong, isMono, isFixed = false, type }) => {
  const { id, 'aria-describedby': notes, ...rest } = told(filling, place, hinted);
  const isHidden = hasHiddenSigns(value);
  return [
    h(isLong ? 'textarea' : 'input', {
      ...named,
      ...rest,
      id,
      key: 'field',
      'aria-describedby': [isHidden ? `${id}-hidden` : '', notes ?? ''].filter((note) => note !== '').join(' ') || undefined,
      class: `${isLong ? 'textarea' : 'input'}${isMono ? ' mono' : ''}`,
      rows: isLong ? 1 : undefined,
      autocomplete: 'off',
      autocapitalize: 'none',
      spellcheck: false,
      readOnly: isFixed,
      placeholder,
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

/** @typedef {{ filling: Beside, place: string, label: string, hint?: string }} Spot */

/**
 * A line of text.
 * @param {Spot & {
 *   value: string,
 *   placeholder?: string,
 *   offers?: readonly string[],
 *   type: (value: string) => void,
 * }} props `offers` are texts to pick from, beside which any other can be typed
 */
export const TextSpot = ({ filling, place, label, hint, value, placeholder, offers = [], type }) => h(Field, {
  id: idAt(filling, place),
  label,
  hint,
  children: [
    h('input', {
      ...told(filling, place, hint !== undefined),
      class: 'input',
      autocomplete: 'off',
      autocapitalize: 'none',
      spellcheck: false,
      value,
      placeholder,
      list: offers.length === 0 ? undefined : `${idAt(filling, place)}-offers`,
      onInput: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          type(currentTarget.value);
        }
      },
    }),
    offers.length === 0 ? null : h('datalist', { id: `${idAt(filling, place)}-offers` }, offers.map((one) => h('option', { key: one, value: one }))),
    h(Notes, { filling, place }),
  ],
});

/**
 * One of a few; a value that is not offered any more is there too, in the words of `lost`.
 * @param {Spot & {
 *   value: string,
 *   options: readonly { value: string, label: string, disabled?: boolean }[],
 *   lost?: (value: string) => string,
 *   disabled?: boolean,
 *   pick: (value: string) => void,
 * }} props
 */
export const PickSpot = ({ filling, place, label, hint, value, options, lost = String, disabled = false, pick }) => h(Field, {
  id: idAt(filling, place),
  label,
  hint,
  children: [
    h(
      'select',
      {
        ...told(filling, place, hint !== undefined),
        class: 'input',
        disabled,
        onInput: (/** @type {Event} */ { currentTarget }) => {
          if (currentTarget instanceof HTMLSelectElement) {
            pick(currentTarget.value);
          }
        },
      },
      (options.some((one) => one.value === value) ? options : [...options, { value, label: lost(value) }])
        .map((one) => h('option', { key: one.value, value: one.value, selected: one.value === value, disabled: one.disabled }, one.label)),
    ),
    h(Notes, { filling, place }),
  ],
});

/** A box to tick. @param {Spot & { ticked: boolean, tick: (ticked: boolean) => void }} props */
export const TickSpot = ({ filling, place, label, hint, ticked, tick }) => h(
  'div',
  { class: 'field' },
  h(
    'label',
    { class: 'check' },
    h('input', {
      ...told(filling, place, hint !== undefined),
      type: 'checkbox',
      checked: ticked,
      onInput: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          tick(currentTarget.checked);
        }
      },
    }),
    label,
  ),
  hint === undefined ? null : h('p', { class: 'hint', id: `${idAt(filling, place)}-hint` }, hint),
  h(Notes, { filling, place }),
);

/** Fields that belong together. @param {{ title: string, children?: Children }} props */
export const Group = ({ title, children }) => h('section', { class: 'setup__group' }, h('h4', {}, title), children);
