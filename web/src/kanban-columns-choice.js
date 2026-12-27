// @ts-check
/**
 * Which columns the board shows: a button above it with a list to tick them in, that says how many are
 * hidden.
 */

import { COLUMNS } from './kanban-columns.js';
import { Icon } from './kanban-parts.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */
/** @typedef {import('./kanban-hidden-columns.js').Hidden} Hidden */

/**
 * Closes what hangs from a button on `Escape`, which gives the focus back to the button, and once a
 * person goes elsewhere. It hears the key before the board does, which has a use of its own for it.
 * @param {{ current: HTMLElement | null }} box the button and what hangs from it
 * @param {boolean} open
 * @param {() => void} close
 * @returns {void}
 */
function useClosing(box, open, close) {
  useLayoutEffect(() => {
    if (!open) {
      return undefined;
    }
    const controller = new AbortController();
    const heard = { capture: true, signal: controller.signal };
    const onElsewhere = (/** @type {Event} */ { target }) => {
      if (target instanceof Node && box.current?.contains(target) !== true) {
        close();
      }
    };
    document.addEventListener('pointerdown', onElsewhere, heard);
    document.addEventListener('focusin', onElsewhere, heard);
    document.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        close();
        box.current?.querySelector('button')?.focus();
      }
    }, heard);
    return () => controller.abort();
  }, [open]);
}

/**
 * @param {{ hidden: Hidden, hide: (hidden: Hidden) => boolean, say: (words: string) => void }} props `hide`
 *   answers whether the browser keeps the choice
 */
export function ColumnsChoice({ hidden, hide, say }) {
  const [open, setOpen] = useState(false);
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  useClosing(box, open, () => setOpen(false));
  const put = (/** @type {Hidden} */ next) => {
    if (!hide(next)) {
      say('This browser keeps nothing for this page, so the columns stay as they are.');
    }
  };
  const turn = (/** @type {ColumnId} */ id) => () => {
    const others = [...hidden].filter((one) => one !== id);
    put(new Set(hidden.has(id) ? others : [...others, id]));
  };
  const isLast = hidden.size === COLUMNS.length - 1;
  return h(
    'div',
    { class: 'columns-choice', ref: box },
    h(
      'button',
      { type: 'button', class: `btn${hidden.size === 0 ? '' : ' btn--on'}`, 'aria-expanded': String(open), onClick: () => setOpen(!open) },
      hidden.size === 0 ? 'Columns' : `Columns · ${hidden.size} hidden`,
      h(Icon, { name: 'down' }),
    ),
    !open ? null : h(
      'div',
      { class: 'columns-choice__list', role: 'group', 'aria-label': 'Columns on the board' },
      COLUMNS.map(({ id, name }) => h('label', { key: id, class: 'check' }, h('input', {
        type: 'checkbox',
        checked: !hidden.has(id),
        disabled: isLast && !hidden.has(id),
        onChange: turn(id),
      }), name)),
      hidden.size === 0 ? null : h('button', {
        type: 'button',
        class: 'mini',
        onClick: () => {
          put(new Set());
          box.current?.querySelector('button')?.focus();
        },
      }, 'Show all'),
    ),
  );
}
