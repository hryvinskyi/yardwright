// @ts-check
/**
 * What the board lets the search palette do: what can be done with the marked cards, while no window
 * lies over them; everything of the menu of the card at hand — the one in the open window, or else the
 * one that has the focus — and then what is done to the board. Nothing while a form is open, which
 * another would take the place of.
 */

import { NO_FILTER, narrows } from './kanban-filter.js';
import { focusedLink, itemOf, rowOf } from './kanban-focus.js';
import { cardActions } from './kanban-menu.js';
import { needsViewer } from './kanban-next-steps.js';
import { offered } from './kanban-together.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./palette-commands.js').Command} Command */

/**
 * @typedef {object} CommandBoard
 * @property {HTMLElement} root
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {boolean} writable
 * @property {import('./kanban-menu.js').MenuActions} actions
 * @property {(menu: import('./kanban-card-parts.js').OpenMenu) => void} openMenu
 */

/**
 * The card at hand, with the button its menus hang from; `null` for the button where none is drawn.
 * @param {CommandBoard} board
 * @returns {{ card: import('./kanban-cards.js').Card, row: string, button: HTMLElement | null } | null}
 */
function atHand({ root, kanban }) {
  const { opened } = kanban.state();
  const link = opened === null ? focusedLink() : null;
  const id = opened?.id ?? (link === null ? null : itemOf(link));
  const card = id === null ? null : kanban.card(id);
  const button = opened === null
    ? link?.closest('.card, .row')?.querySelector('.card__more')
    : root.querySelector('.sheet .acts [aria-haspopup="menu"]');
  return card === null
    ? null
    : { card, row: link === null ? '' : rowOf(link), button: button instanceof HTMLElement ? button : null };
}

/** @param {CommandBoard} board @returns {readonly Command[]} */
function ofCard(board) {
  const hand = board.writable ? atHand(board) : null;
  if (hand === null) {
    return [];
  }
  const { card, row, button } = hand;
  const showMoves = button === null ? null : () => board.openMenu({ id: card.id, row, kind: 'moves', button });
  return cardActions(card, { ...board.actions, showMoves }).map(({ label, key, run }) => ({
    label,
    about: `${card.ticket.label} · ${card.title}`,
    ...(key === undefined ? {} : { key: key.toLowerCase() }),
    run,
  }));
}

/** @param {CommandBoard} board @returns {readonly Command[]} */
function ofMarked({ kanban, writable }) {
  const state = kanban.state();
  return !writable || state.opened !== null ? [] : offered(state).map(({ act, count }) => ({
    label: act.label,
    about: trCount('1 marked card', '{count} marked cards', count),
    run: () => kanban.startTogether(act.id),
  }));
}

/** @param {CommandBoard} board @returns {readonly Command[]} */
export function boardCommands(board) {
  const { kanban, writable } = board;
  const { board: read, asked, together, filter, layout } = kanban.state();
  if (read === null || asked !== null || together !== null) {
    return [];
  }
  const waiting = read.cards.filter(needsViewer).length;
  return [
    ...ofMarked(board),
    ...ofCard(board),
    ...(writable ? [{ label: tr('New item'), key: 'n', run: () => kanban.ask('new', null) }] : []),
    ...(waiting === 0 || filter.who === 'needs' ? [] : [{ label: tr('Show only what needs you'), also: tr('filter'), run: () => kanban.narrow({ who: 'needs' }) }]),
    ...(narrows(filter) ? [{ label: tr('Clear the filters'), also: tr('reset all'), run: () => kanban.narrow(NO_FILTER) }] : []),
    layout.view === 'list'
      ? { label: tr('Show the board in columns'), also: tr('view'), run: () => kanban.arrange({ view: 'board' }) }
      : { label: tr('Show the board as a list'), also: tr('view'), run: () => kanban.arrange({ view: 'list' }) },
  ];
}
