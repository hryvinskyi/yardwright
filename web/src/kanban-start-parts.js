// @ts-check
/**
 * What the forms share that choose among what a machine tells of: the words of others, a field a person types or
 * searches in and why it is refused, and how a question to the machine stands.
 */

import { withSignsShown } from './hidden-signs.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-starts.js').Look} Look */

/**
 * What a place to begin from is chosen with.
 * @typedef {object} PlaceProps
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {import('./kanban-starts.js').StartsKnown} known
 * @property {import('./kanban-control.js').Machine} on
 * @property {import('./kanban-start-point.js').Point} point
 * @property {(point: import('./kanban-start-point.js').Point) => void} setPoint
 */

/** What others wrote, as plain text that does not change the order of what is around it. @param {{ text: string }} props */
export const Theirs = ({ text }) => h('bdi', {}, withSignsShown(text));

/** The value of a field that a person types into. @param {(value: string) => void} take @returns {(event: Event) => void} */
export const typedInto = (take) => ({ currentTarget }) => {
  if (currentTarget instanceof HTMLInputElement) {
    take(currentTarget.value);
  }
};

/**
 * A search over a list of a form. `Enter` in a field of a form sends the form; whoever searches has not chosen yet.
 * @param {{ label: string, value: string, take: (value: string) => void }} props
 */
export const SearchField = ({ label, value, take }) => h('input', {
  type: 'search',
  class: 'input',
  'aria-label': label,
  placeholder: tr('Search'),
  autocomplete: 'off',
  maxLength: 200,
  value,
  onInput: typedInto(take),
  onKeyDown: (/** @type {KeyboardEvent} */ event) => {
    if (event.key === 'Enter') {
      event.preventDefault();
    }
  },
});

/** Why a field is refused. @param {{ id: string, why: string | null, children?: Children }} props */
export const FieldError = ({ id, why, children }) => (why === null ? null : h('p', { class: 'field-error', id, role: 'alert' }, withSignsShown(why), children));

/**
 * Asks the machine once more. The button goes with the press, so the focus moves to the field it is about, or
 * else to the place chosen.
 * @param {{ again: () => void }} props
 */
export const AskAgain = ({ again }) => h('button', {
  type: 'button',
  class: 'mini',
  onClick: (/** @type {Event} */ { currentTarget }) => {
    if (currentTarget instanceof HTMLElement) {
      const near = currentTarget.closest('.field, fieldset.choices')?.querySelector('input');
      (near ?? currentTarget.closest('form')?.querySelector('input[name="point"]:checked'))?.focus();
    }
    again();
  },
}, tr('Ask again'));

/**
 * How the question for a list stands; its place stays, so that the answer is announced.
 * @param {{ look: Look, asking: string, note: string | null, again: () => void }} props
 */
export const Standing = ({ look: { standing, why }, asking, note, again }) => h(
  'div',
  { class: 'hint', role: 'status', 'aria-busy': standing === 'asking' ? 'true' : undefined },
  { unasked: null, asking, told: note, failed: [withSignsShown(why ?? ''), ' ', h(AskAgain, { again })] }[standing],
);
