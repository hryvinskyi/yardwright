// @ts-check
/**
 * The menus of a card: what can be done with it, and where it can go — the same choices as dragging
 * it, for the keyboard, for a screen reader and for a finger. A place it cannot go is listed with
 * the reason.
 */

import { COLUMNS } from './kanban-columns.js';
import { pathOf } from './kanban-filter.js';
import { DROP_IT, planMove } from './kanban-moves.js';
import { copyPick, partOfPick } from './kanban-new-item.js';
import { nextSteps } from './kanban-next-steps.js';
import { Icon } from './kanban-parts.js';
import { ownRun } from './kanban-whose.js';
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
 * What a menu does to the board.
 * @typedef {object} MenuActions
 * @property {(ask: import('./kanban-requests.js').Ask, id: number | null, pick?: string) => void} ask
 * @property {(id: number, to: import('./kanban-cards.js').ColumnId) => void} move
 * @property {(link: import('./kanban-references.js').Link) => void} follow
 * @property {(() => void) | null} showMoves turns the menu into the one of the places it can go; `null`
 *   where no menu can open
 * @property {string | null} movesKey the key that shows those places too; `null` while it does something else
 * @property {(item: number, session?: import('./kanban-filter.js').Session | null) => void} copyLink of an
 *   item's window
 */

/** @typedef {'actions' | 'moves'} MenuKind */

/**
 * The entries of each menu.
 * @type {Readonly<Record<MenuKind, (card: import('./kanban-cards.js').Card, actions: MenuActions) => readonly Entry[]>>}
 */
const ENTRIES = Object.freeze({
  actions: (card, actions) => {
    const { out, main } = card.ticket;
    const tracker = out?.href ?? (main.outside ? main.href : null);
    const open = card.claim === null && card.done === null;
    const steps = nextSteps(card);
    // What is a next step already is not listed a second time among what can always be done.
    const drops = open && !steps.some(({ label }) => label === DROP_IT.label);
    const run = ownRun(card);
    const session = run === null ? null : pathOf({ item: card.id, session: { run: run.run, helper: null } });
    return [
      ...(actions.showMoves === null ? [] : [{ label: 'Move…', ...(actions.movesKey === null ? {} : { key: actions.movesKey }), run: actions.showMoves }]),
      ...steps.map((step) => ({
        label: step.label,
        run: () => ('request' in step ? actions.ask(step.request, card.id, step.pick) : actions.follow(step.link)),
      })),
      ...(session === null ? [] : [{ label: 'What the agent did', run: () => actions.follow({ href: session, outside: false }) }]),
      ...(open ? [{ label: 'Hold it…', run: () => actions.ask('hold', card.id) }] : []),
      ...(card.done === null ? [{ label: 'Add a subtask…', run: () => actions.ask('new', null, partOfPick(card.id)) }] : []),
      { label: 'Duplicate it…', run: () => actions.ask('new', null, copyPick(card.id)) },
      { label: 'Copy link', run: () => actions.copyLink(card.id) },
      ...(tracker === null
        ? []
        : [{ label: 'Open in the tracker', run: () => actions.follow({ href: tracker, outside: true }) }]),
      ...(drops ? [{ label: DROP_IT.label, run: () => actions.ask(DROP_IT.request, card.id) }] : []),
    ];
  },
  moves: (card, actions) => COLUMNS.map((column) => {
    const plan = planMove(card, column.id);
    return {
      label: column.id === card.column ? `${column.name}, where it is` : column.name,
      note: plan.ok ? plan.label : plan.why,
      refused: !plan.ok,
      run: () => actions.move(card.id, column.id),
    };
  }),
});

/** What can be done with a card, for whatever else offers the same. @param {import('./kanban-cards.js').Card} card @param {MenuActions} actions */
export const cardActions = (card, actions) => ENTRIES.actions(card, actions);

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
 * An open menu of a card. Choosing an entry closes it, and so do `Escape`, `Tab` and a press beside
 * it; closing without a choice gives the focus back to the button. The menu lies on a layer that
 * covers the page, so a press beside it reaches nothing else. The layer takes the focus when a press
 * falls on no entry, and when the board changes and the entry that had it goes: the keys go on working.
 * @param {{
 *   card: import('./kanban-cards.js').Card,
 *   kind: MenuKind,
 *   button: HTMLElement,
 *   actions: MenuActions,
 *   close: () => void,
 * }} props
 */
export function CardMenu({ card, kind, button, actions, close }) {
  const layer = useRef(/** @type {HTMLDivElement | null} */ (null));
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const label = kind === 'moves' ? `Move ${card.ticket.label}` : `Actions for ${card.ticket.label}`;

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
  }, [kind]);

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
      kind === 'moves' ? h('p', { class: 'menu__label', 'aria-hidden': 'true' }, label) : null,
      ENTRIES[kind](card, actions).map((entry) => h(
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
