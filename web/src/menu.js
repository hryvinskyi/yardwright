// @ts-check
/**
 * A menu that hangs from a button: its entries, one below the other, and the keys that go through them.
 */

import { Icon } from './kanban-parts.js';
import { h, useLayoutEffect, useRef } from './preact.js';

/** How far a menu stays from the edges of the window and from its button, in pixels. */
const GAP = 8;

/**
 * An entry of a menu.
 * @typedef {object} Entry
 * @property {string} label
 * @property {string} [note]
 * @property {string} [key] the key that does the same
 * @property {boolean} [refused] whether choosing it only tells why it cannot be done
 * @property {() => void} run
 */

/**
 * Puts a menu under its button, or above it when there is no room below, inside the window. The
 * stylesheet reads the place; on a phone it leaves it and shows the menu at the bottom.
 * @param {HTMLElement} menu
 * @param {Element} button
 * @returns {void}
 */
function placeBeside(menu, button) {
  const at = button.getBoundingClientRect();
  const { offsetWidth: width, offsetHeight: height } = menu;
  const below = at.bottom + GAP / 2;
  const top = below + height + GAP <= window.innerHeight ? below : Math.max(GAP, at.top - height - GAP / 2);
  const left = Math.max(GAP, Math.min(at.right - width, window.innerWidth - width - GAP));
  menu.style.setProperty('--menu-top', `${Math.round(top)}px`);
  menu.style.setProperty('--menu-left', `${Math.round(left)}px`);
}

/**
 * The step a key makes through a menu of `count` entries from the entry at `index`, or from none at
 * -1; `null` for a key that is not the menu's.
 * @param {string} key
 * @param {number} index
 * @param {number} count
 * @returns {number | null}
 */
export function menuStep(key, index, count) {
  /** @type {Readonly<Record<string, number>>} */
  const steps = { ArrowDown: (index + 1) % count, ArrowUp: (index <= 0 ? count : index) - 1, Home: 0, End: count - 1 };
  return Object.hasOwn(steps, key) ? steps[key] ?? null : null;
}

/**
 * An open menu. Choosing an entry closes it, and so do `Escape`, `Tab` and a press beside
 * it; closing without a choice gives the focus back to the button. The menu lies on a layer that
 * covers the page, so a press beside it reaches nothing else. The layer takes the focus when a press
 * falls on no entry, and when the board changes and the entry that had it goes: the keys go on working.
 * @param {{
 *   label: string,
 *   titled?: boolean,
 *   entries: readonly Entry[],
 *   button: HTMLElement,
 *   close: () => void,
 * }} props `label` names the menu, which is put in its place anew under another one, and `titled` shows
 *   it above the entries
 */
export function Menu({ label, titled = false, entries, button, close }) {
  const layer = useRef(/** @type {HTMLDivElement | null} */ (null));
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));

  useLayoutEffect(() => {
    const menu = box.current;
    if (menu === null || layer.current === null) {
      return;
    }
    if (!layer.current.matches(':popover-open')) {
      layer.current.showPopover();
    }
    placeBeside(menu, button);
    menu.querySelector('button')?.focus();
  }, [label]);

  useLayoutEffect(() => {
    if (layer.current?.contains(document.activeElement) === false) {
      layer.current.focus();
    }
  });

  const leave = () => {
    close();
    button.focus();
  };

  /** @param {MouseEvent} event */
  const beside = (event) => {
    if (event.target === event.currentTarget) {
      leave();
    }
  };

  /** @param {KeyboardEvent} event */
  const onKeyDown = (event) => {
    const buttons = Array.from(box.current?.querySelectorAll('button') ?? []);
    const at = buttons.findIndex((one) => one === document.activeElement);
    const to = menuStep(event.key, at, buttons.length);
    if (to !== null) {
      event.preventDefault();
      buttons[to]?.focus();
    } else if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      leave();
    }
    event.stopPropagation();
  };

  return h(
    'div',
    {
      ref: layer,
      class: 'menu-layer',
      popover: 'manual',
      tabIndex: -1,
      onClick: beside,
      onAuxClick: beside,
      onContextMenu: beside,
      onKeyDown,
    },
    h(
      'div',
      { ref: box, class: 'menu', role: 'menu', 'aria-label': label },
      titled ? h('p', { class: 'menu__label', 'aria-hidden': 'true' }, label) : null,
      entries.map((entry) => h(
        'button',
        {
          key: entry.label,
          type: 'button',
          role: 'menuitem',
          tabIndex: -1,
          class: entry.refused === true ? 'menu__no' : undefined,
          onClick: entry.run,
        },
        h('span', {}, entry.label, entry.note === undefined ? null : h('small', {}, entry.note)),
        entry.key === undefined ? null : h('kbd', { 'aria-hidden': 'true' }, entry.key),
        entry.refused === true ? h(Icon, { name: 'lock' }) : null,
      )),
    ),
  );
}
