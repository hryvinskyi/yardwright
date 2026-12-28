// @ts-check
/**
 * A button above the board with a list to tick things in. The list closes on `Escape`, which gives the
 * focus back to the button, and once the person goes elsewhere. The button takes the focus too when what
 * had it in the list is gone.
 */

import { Hidden, Icon } from './kanban-parts.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/**
 * A box of the list. One that is `fixed` cannot be turned.
 * @typedef {{ id: string, name: string, on: boolean, fixed?: boolean, turn: () => void }} Tick
 */

/**
 * Closes what hangs from a button. It hears the key before the board does, which has a use of its own
 * for it.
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
 * Gives the focus to the button when what had it in the open list is not drawn any more.
 * @param {{ current: HTMLElement | null }} box the button and what hangs from it
 * @param {boolean} open
 * @returns {void}
 */
function useFocusOfGone(box, open) {
  const had = open && box.current?.contains(document.activeElement) === true;
  useLayoutEffect(() => {
    if (had && document.activeElement === document.body) {
      box.current?.querySelector('button')?.focus();
    }
  });
}

/**
 * @param {{
 *   about?: string,
 *   words: string,
 *   on: boolean,
 *   groups: readonly { name: string, ticks: readonly Tick[] }[],
 *   reset: { words: string, pick: () => void } | null,
 * }} props `words` are on the button, after `about`, which only a screen reader says; `on` when what is
 *   ticked is not what is at first, and `reset` brings that back
 */
export function TickList({ about = '', words, on, groups, reset }) {
  const [open, setOpen] = useState(false);
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  useClosing(box, open, () => setOpen(false));
  useFocusOfGone(box, open);
  return h(
    'div',
    { class: 'columns-choice', ref: box },
    h(
      'button',
      { type: 'button', class: `btn${on ? ' btn--on' : ''}`, 'aria-expanded': String(open), onClick: () => setOpen(!open) },
      about === '' ? null : h(Hidden, { children: `${about} ` }),
      h('span', { class: 'columns-choice__words' }, words),
      h(Icon, { name: 'down' }),
    ),
    !open ? null : h(
      'div',
      { class: 'columns-choice__list' },
      groups.map(({ name, ticks }) => h(
        'div',
        { key: name, class: 'columns-choice__group', role: 'group', 'aria-label': name },
        ticks.map((tick) => h(
          'label',
          { key: tick.id, class: 'check' },
          h('input', { type: 'checkbox', checked: tick.on, disabled: tick.fixed === true, onChange: tick.turn }),
          tick.name,
        )),
      )),
      reset === null ? null : h('button', {
        type: 'button',
        class: 'mini',
        onClick: () => {
          reset.pick();
          box.current?.querySelector('button')?.focus();
        },
      }, reset.words),
    ),
  );
}
