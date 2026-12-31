// @ts-check
/**
 * Finding words in what is read of an output: where they are, the one of those places a person went to,
 * and the ways between them. What is printed last says most, so the search begins there and goes back.
 */

import { Icon } from './kanban-parts.js';
import { placesOf } from './kanban-printed.js';
import { h, useLayoutEffect, useMemo, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-printed.js').Piece} Piece */
/** @typedef {import('./kanban-printed.js').Place} Place */

/** @param {Place} place */
const keyOf = ({ piece, from }) => `${piece} ${from}`;

/**
 * @typedef {object} Search
 * @property {string} words
 * @property {ReturnType<typeof placesOf>} found
 * @property {number} at the place gone to, among those found; -1 for none
 * @property {string | null} wentTo the same by its name
 * @property {(words: string) => void} look
 * @property {(by: number) => void} go goes that many places on, or back when it is less than none
 */

/**
 * @param {readonly Piece[]} pieces
 * @param {{ current: HTMLElement | null }} box where the pieces are drawn
 * @param {() => void} stay has the place in sight stay while more is printed
 * @returns {Search}
 */
export function useSearch(pieces, box, stay) {
  const [words, setWords] = useState('');
  const [wentTo, goTo] = useState(/** @type {string | null} */ (null));
  const found = useMemo(() => placesOf(pieces, words), [pieces, words]);
  const at = found.places.findIndex((place) => keyOf(place) === wentTo);

  /** @param {readonly Place[]} places @param {number} index */
  const goAt = (places, index) => {
    const place = places.at(index);
    if (place !== undefined) {
      stay();
    }
    goTo(place === undefined ? null : keyOf(place));
  };
  useLayoutEffect(() => {
    if (wentTo !== null) {
      box.current?.querySelector('mark[aria-current]')?.scrollIntoView({ block: 'center', inline: 'nearest' });
    }
  }, [wentTo]);

  return {
    words,
    found,
    at,
    wentTo,
    look: (now) => {
      setWords(now);
      goAt(placesOf(pieces, now).places, -1);
    },
    go: (by) => {
      if (found.places.length > 0) {
        goAt(found.places, at === -1 ? Math.min(by, 0) : (at + by) % found.places.length);
      }
    },
  };
}

/**
 * The text of a piece, with the words that are looked for marked.
 * @param {{ piece: Piece, search: Search }} props
 */
export function Marked({ piece: { from: own, text }, search: { found, wentTo } }) {
  let read = 0;
  const parts = found.places.filter(({ piece }) => piece === own).map((place) => {
    const before = text.slice(read, place.from);
    read = place.to;
    const key = keyOf(place);
    return [before, h('mark', { key, ...(key === wentTo ? { 'aria-current': 'true' } : {}) }, text.slice(place.from, place.to))];
  });
  return h('pre', { class: 'mono' }, parts, text.slice(read));
}

/**
 * The field for words to find, how many places they stand at, and the ways between those.
 * @param {{ search: Search }} props
 */
export function Finding({ search: { words, look, found: { places, more }, at, go } }) {
  const count = `${places.length}${more ? '+' : ''}`;
  return h(
    'div',
    { class: 'printed__find', role: 'group', 'aria-label': tr('Find in the output') },
    h('input', {
      class: 'input',
      type: 'search',
      placeholder: tr('Find in the output'),
      'aria-label': tr('Find in the output'),
      value: words,
      onInput: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          look(currentTarget.value);
        }
      },
      onKeyDown: (/** @type {KeyboardEvent} */ event) => {
        if (event.key === 'Enter') {
          event.preventDefault();
          go(event.shiftKey ? 1 : -1);
        }
      },
    }),
    words === '' ? null : h('span', { class: 'faint', role: 'status' }, places.length === 0 ? tr('None') : at === -1 ? String(count) : tr('{here} of {count}', { here: at + 1, count })),
    places.length === 0 ? null : [
      h('button', { type: 'button', 'aria-label': tr('The one before'), title: tr('The one before (Enter)'), onClick: () => go(-1) }, h(Icon, { name: 'up' })),
      h('button', { type: 'button', 'aria-label': tr('The next one'), title: tr('The next one (Shift+Enter)'), onClick: () => go(1) }, h(Icon, { name: 'down' })),
    ],
  );
}
