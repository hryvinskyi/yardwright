// @ts-check
/** What the lists of rows in the forms of a machine have alike: the buttons of a row, the one that adds a row, and where the focus goes once rows come or go. */

import { Icon } from './kanban-parts.js';
import { idAt } from './machine-setup-fields.js';
import { h, useLayoutEffect, useRef } from './preact.js';

/** @typedef {import('./machine-setup-fields.js').Beside} Beside */

/**
 * Has the focus go on once the rows are drawn that a person changes.
 * @param {Pick<Beside, 'id'>} filling
 * @returns {(places: readonly string[]) => void} takes the places: the focus goes to the first that is there and can be used
 */
export function useNextFocus(filling) {
  const goesTo = useRef(/** @type {readonly string[]} */ ([]));
  useLayoutEffect(() => {
    const places = goesTo.current;
    goesTo.current = [];
    places.map((place) => document.getElementById(idAt(filling, place))).find((one) => one?.matches(':enabled'))?.focus();
  });
  return (places) => {
    goesTo.current = places;
  };
}

/**
 * The places where the focus goes on once a row is gone: the first field of the next one, or the button that adds one.
 * @param {string} list the place of the list
 * @param {readonly { key: string }[]} rows
 * @param {string} key the row that goes
 * @param {string} first the first field of a row
 */
export const afterRow = (list, rows, key, first) => {
  const next = rows[rows.findIndex((row) => row.key === key) + 1];
  return [...(next === undefined ? [] : [`${list}.${next.key}.${first}`]), `${list}.add`];
};

/** What a person does with a row. @param {{ filling: Beside, place: string, icon: import('./kanban-parts.js').IconName, words: string, disabled?: boolean, act: () => void }} props */
export const RowButton = ({ filling, place, icon, words, disabled = false, act }) => h(
  'button',
  { type: 'button', class: 'btn btn--icon', id: idAt(filling, place), 'aria-label': words, title: words, disabled, onClick: act },
  h(Icon, { name: icon }),
);

/**
 * The button that adds a row to a list.
 * @param {{ filling: Beside, list: string, words: string, full: string | null, add: () => void }} props `full` is why
 *   the list takes no more
 */
export const AddRow = ({ filling, list, words, full, add }) => {
  const id = idAt(filling, list);
  return h(
    'div',
    { class: 'acts' },
    h('button', {
      type: 'button',
      class: 'btn btn--small',
      id: idAt(filling, `${list}.add`),
      disabled: full !== null,
      'aria-describedby': full === null ? undefined : `${id}-full`,
      onClick: add,
    }, h(Icon, { name: 'plus' }), words),
    full === null ? null : h('span', { class: 'hint', id: `${id}-full` }, full),
  );
};
