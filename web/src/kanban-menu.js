// @ts-check
/**
 * The menus of a card: what can be done with it, and where it can go — the same choices as dragging
 * it, for the keyboard, for a screen reader and for a finger. A place it cannot go is listed with
 * the reason.
 */

import { COLUMNS } from './kanban-columns.js';
import { DROP_IT, planMove } from './kanban-moves.js';
import { copyPick, partOfPick } from './kanban-new-item.js';
import { nextSteps } from './kanban-next-steps.js';
import { pathOf } from './kanban-paths.js';
import { ownRun } from './kanban-whose.js';
import { Menu } from './menu.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./menu.js').Entry} Entry */

/**
 * What a menu does to the board.
 * @typedef {object} MenuActions
 * @property {(ask: import('./kanban-requests.js').Ask, id: number | null, pick?: string) => void} ask
 * @property {(id: number, to: import('./kanban-cards.js').ColumnId) => void} move
 * @property {(link: import('./kanban-references.js').Link) => void} follow
 * @property {(() => void) | null} showMoves turns the menu into the one of the places it can go; `null`
 *   where no menu can open
 * @property {string | null} movesKey the key that shows those places too; `null` while it does something else
 * @property {(item: number, part?: import('./kanban-paths.js').RunPart | null) => void} copyLink of an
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
    const stepsHref = run === null ? null : pathOf({ item: card.id, part: { run: run.run, helper: null } });
    return [
      ...(actions.showMoves === null ? [] : [{ label: tr('Move…'), ...(actions.movesKey === null ? {} : { key: actions.movesKey }), run: actions.showMoves }]),
      ...steps.map((step) => ({
        label: step.label,
        run: () => ('request' in step ? actions.ask(step.request, card.id, step.pick) : actions.follow(step.link)),
      })),
      ...(stepsHref === null ? [] : [{ label: tr('What the agent did'), run: () => actions.follow({ href: stepsHref, outside: false }) }]),
      ...(open ? [{ label: tr('Hold it…'), run: () => actions.ask('hold', card.id) }] : []),
      ...(card.done === null ? [{ label: tr('Add a subtask…'), run: () => actions.ask('new', null, partOfPick(card.id)) }] : []),
      { label: tr('Duplicate it…'), run: () => actions.ask('new', null, copyPick(card.id)) },
      { label: tr('Copy link'), run: () => actions.copyLink(card.id) },
      ...(tracker === null
        ? []
        : [{ label: tr('Open in the tracker'), run: () => actions.follow({ href: tracker, outside: true }) }]),
      ...(drops ? [{ label: DROP_IT.label, run: () => actions.ask(DROP_IT.request, card.id) }] : []),
    ];
  },
  moves: (card, actions) => COLUMNS.map((column) => {
    const plan = planMove(card, column.id);
    return {
      label: column.id === card.column ? tr('{column}, where it is', { column: column.name }) : column.name,
      note: plan.ok ? plan.label : plan.why,
      refused: !plan.ok,
      run: () => actions.move(card.id, column.id),
    };
  }),
});

/** What can be done with a card, for whatever else offers the same. @param {import('./kanban-cards.js').Card} card @param {MenuActions} actions */
export const cardActions = (card, actions) => ENTRIES.actions(card, actions);

/**
 * An open menu of a card.
 * @param {{
 *   card: import('./kanban-cards.js').Card,
 *   kind: MenuKind,
 *   button: HTMLElement,
 *   actions: MenuActions,
 *   close: () => void,
 * }} props
 */
export const CardMenu = ({ card, kind, button, actions, close }) => h(Menu, {
  label: kind === 'moves' ? tr('Move {label}', { label: card.ticket.label }) : tr('Actions for {label}', { label: card.ticket.label }),
  titled: kind === 'moves',
  entries: ENTRIES[kind](card, actions),
  button,
  close,
});
