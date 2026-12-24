// @ts-check
/**
 * The columns of the board with their cards, and the shelves under them. A card is dragged from
 * column to column; while it is, each column says what a drop there would ask for, or that it
 * cannot be put there by hand.
 */

import { ageText } from './age-text.js';
import { addressOf } from './kanban-filter.js';
import { orderLine, orderOn } from './kanban-orders.js';
import { CardMenu } from './kanban-menu.js';
import { needsViewer, planMove, queuePlace, reasonText } from './kanban-moves.js';
import { AreaTag, Avatar, Icon, Priority, Reference, RunLine, StateLabel } from './kanban-parts.js';
import { isPlainClick } from './inspect-input.js';
import { isHeldUp } from './kanban-runs.js';
import { h, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */
/** @typedef {import('./kanban-moves.js').Column} Column */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** How many cards a column shows at first, and how many more each press adds. */
const PAGE = 20;

/** How many areas a card names. */
const CARD_AREAS = 2;

/**
 * The menu open, by the item it is about and the button it hangs from.
 * @typedef {{ id: number, kind: import('./kanban-menu.js').MenuKind, button: HTMLElement }} OpenMenu
 */

/**
 * The card being dragged, the column it is over, and the card it would stand before in the queue;
 * `null` below the last one shown.
 * @typedef {{ card: Card, over: ColumnId | null, before: number | null }} Drag
 */

/**
 * What a card says under its title, by what matters most where it stands.
 * @param {{ card: Card, control: import('./kanban-control.js').Known, now: Date }} props
 */
function Meta({ card, control, now }) {
  const { claim, done, run } = card;
  const order = orderOn(card, control);
  const holder = claim?.holder ?? run?.runner?.holder ?? null;
  const asked = run !== null && run.standing.state === 'waiting_for_answer' && !isHeldUp(run.standing);
  const first = card.reasons.find((reason) => !(asked && reason.kind === 'hold' && reason.question));
  return [
    card.question ? h('span', { class: 'tag tag--warn' }, 'Waits for your answer') : null,
    claim?.silent === true
      ? h('span', { class: 'state' }, h('i', { class: 's s--stale' }), 'Silent')
      : null,
    run === null && claim?.byRun === true
      ? h('span', { class: 'state' }, h('i', { class: 's s--working' }), 'Agents at work')
      : null,
    run === null || (asked && card.question) ? null : h(RunLine, { run: run.standing, tended: run.tended }),
    order === null ? null : h(StateLabel, { label: orderLine(order, control).label }),
    card.closedInTracker ? h('span', { class: 'tag tag--bad' }, 'Closed in the tracker') : null,
    first === undefined || card.question ? null : h('span', { class: 'card__why' }, `It ${reasonText(first)}`),
    claim === null && done === null ? card.areas.slice(0, CARD_AREAS).map((area) => h(AreaTag, { key: area.full, area })) : null,
    holder === null
      ? null
      : h('span', { class: 'card__who' }, h(Avatar, { person: holder }), holder.handle, claim === null ? null : ` · ${ageText(claim.since, now)}`),
    done === null
      ? null
      : h('span', { class: 'card__who' }, h(Avatar, { person: done.by }), done.by.handle, ` · ${ageText(done.at, now)}`),
  ];
}

/**
 * What every card and column is drawn with.
 * @typedef {object} Drawing
 * @property {Kanban} kanban
 * @property {boolean} writable
 * @property {import('./kanban-control.js').Known} control
 * @property {number | null} opened the item whose window is open
 * @property {OpenMenu | null} menu
 * @property {(menu: OpenMenu | null) => void} setMenu
 * @property {import('./kanban-menu.js').MenuActions} actions
 * @property {Drag | null} drag
 * @property {(drag: Drag | null) => void} setDrag
 * @property {Date} now
 */

/** @param {Drawing & { card: Card }} props */
function CardView({ card, kanban, writable, control, opened, menu, setMenu, actions, drag, setDrag, now }) {
  const about = `card-${card.id}-meta`;
  const mine = menu?.id === card.id && opened === null ? menu : null;
  return h(
    'article',
    {
      class: `card${needsViewer(card) ? ' card--needs' : ''}${drag?.card.id === card.id ? ' card--dragged' : ''}`,
      'aria-current': opened === card.id ? 'true' : undefined,
      draggable: writable && mine === null,
      onDragStart: (/** @type {DragEvent} */ event) => {
        if (event.dataTransfer !== null) {
          event.dataTransfer.effectAllowed = 'move';
          event.dataTransfer.setData('text/plain', `${card.ticket.label} ${card.title}`);
        }
        requestAnimationFrame(() => setDrag({ card, over: null, before: null }));
      },
      onDragEnd: () => setDrag(null),
    },
    h(
      'div',
      { class: 'card__top' },
      h(Reference, { named: card.ticket, open: kanban.open }),
      h(Priority, { priority: card.priority }),
      writable
        ? h('button', {
          type: 'button',
          class: 'card__more',
          'aria-label': `Actions for ${card.ticket.label}`,
          'aria-haspopup': 'menu',
          'aria-expanded': String(mine !== null),
          onClick: (/** @type {MouseEvent} */ event) => {
            if (event.currentTarget instanceof HTMLElement) {
              setMenu(mine === null ? { id: card.id, kind: 'actions', button: event.currentTarget } : null);
            }
          },
        }, h(Icon, { name: 'more' }))
        : null,
    ),
    h('a', {
      class: 'card__t',
      href: addressOf({ filter: kanban.state().filter, spot: { item: card.id, session: null } }),
      'data-card': card.id,
      'aria-describedby': about,
      draggable: false,
      onClick: (/** @type {MouseEvent} */ event) => {
        if (isPlainClick(event)) {
          event.preventDefault();
          kanban.open(card.id);
        }
      },
    }, card.title),
    h('div', { class: 'card__meta', id: about }, h(Meta, { card, control, now })),
    mine === null
      ? null
      : h(CardMenu, { card, kind: mine.kind, button: mine.button, actions, close: () => setMenu(null) }),
  );
}

/**
 * The cards an element shows, in their order.
 * @param {Element} list
 * @returns {number[]}
 */
const shownIn = (list) => Array.from(list.querySelectorAll('[data-card]'), (link) => Number(link.getAttribute('data-card')));

/**
 * The card a pointer at `y` stands above, among the cards of a list other than the one dragged;
 * `null` below the last.
 * @param {Element} list
 * @param {number} y
 * @param {number} dragged
 * @returns {number | null}
 */
function above(list, y, dragged) {
  for (const link of Array.from(list.querySelectorAll('[data-card]'))) {
    const id = Number(link.getAttribute('data-card'));
    const box = link.closest('.card')?.getBoundingClientRect();
    if (id !== dragged && box !== undefined && y < box.top + box.height / 2) {
      return id;
    }
  }
  return null;
}

/**
 * The cards of a column, as many as were asked for, with the line where a dragged one would stand.
 * @param {Drawing & { column: Column, cards: readonly Card[], narrowed: boolean, class?: string }} props
 */
function Cards({ column, cards, narrowed, class: more = '', ...drawing }) {
  const [limit, setLimit] = useState(PAGE);
  const { drag } = drawing;
  const ordering = drag !== null && drag.over === 'ready' && column.id === 'ready' && drag.card.column === 'ready';
  const line = h('div', { class: 'drop-line', key: 'drop-line' });
  const rest = cards.length - limit;
  return h(
    'div',
    { class: `col__cards${more}` },
    cards.length === 0 ? h('p', { class: 'col__none' }, narrowed ? 'No card matches the filters.' : column.none) : null,
    cards.slice(0, limit).flatMap((card) => {
      const drawn = h(CardView, { key: card.id, card, ...drawing });
      return ordering && drag.before === card.id ? [line, drawn] : [drawn];
    }),
    ordering && drag.before === null ? line : null,
    rest > 0
      ? h('button', { type: 'button', class: 'more col__more', onClick: () => setLimit(limit + PAGE) }, `Show ${Math.min(PAGE, rest)} more of ${cards.length}`)
      : null,
  );
}

/**
 * What a column takes from a card dragged over it: how it is marked, what it says, and what a drop
 * on it asks for.
 * @param {Column} column
 * @param {Drawing} drawing
 */
function dropping(column, { kanban, drag, setDrag }) {
  if (drag === null) {
    return { mark: '', hint: '', handlers: {} };
  }
  const plan = planMove(drag.card, column.id);
  const over = drag.over === column.id;
  const here = drag.card.column === column.id;
  const words = plan.ok ? plan.label.replace('…', '') : 'Not by hand';
  return {
    mark: `${plan.ok ? ' can-drop' : ' no-drop'}${over ? ' over' : ''}`,
    hint: here && !plan.ok ? '' : words,
    handlers: {
      onDragOver: (/** @type {DragEvent} */ event) => {
        event.preventDefault();
        const before = event.currentTarget instanceof Element && column.id === 'ready'
          ? above(event.currentTarget, event.clientY, drag.card.id)
          : null;
        if (!over || before !== drag.before) {
          setDrag({ ...drag, over: column.id, before });
        }
      },
      onDragLeave: (/** @type {DragEvent} */ event) => {
        const inside = event.currentTarget instanceof Element
          && event.relatedTarget instanceof Node
          && event.currentTarget.contains(event.relatedTarget);
        if (over && !inside) {
          setDrag({ ...drag, over: null, before: null });
        }
      },
      onDrop: (/** @type {DragEvent} */ event) => {
        event.preventDefault();
        setDrag(null);
        if (!here || plan.ok) {
          const shown = event.currentTarget instanceof Element ? shownIn(event.currentTarget) : [];
          const place = queuePlace(kanban.state().board?.cards ?? [], drag.card.id, { above: drag.before, shown });
          kanban.move(drag.card.id, column.id, place);
        }
      },
    },
  };
}

/**
 * How many cards a column has; with a filter, how many of them it left.
 * @param {readonly Card[]} cards
 * @param {number} total
 * @returns {string}
 */
export const counted = (cards, total) => (cards.length === total ? String(total) : `${cards.length} of ${total}`);

/** @typedef {Drawing & { column: Column, cards: readonly Card[], total: number, narrowed: boolean, onPhone: boolean }} ColumnProps */

/** @param {ColumnProps} props */
export function ColumnView({ column, cards, total, narrowed, onPhone, ...drawing }) {
  const { mark, hint, handlers } = dropping(column, drawing);
  const hot = column.id === 'needs_you' && cards.length > 0;
  return h(
    'section',
    { class: `col${mark}`, 'aria-labelledby': `col-${column.id}`, 'data-column': column.id, 'data-phone': onPhone ? 'true' : undefined, ...handlers },
    h(
      'header',
      { class: 'col__head' },
      h('h2', { id: `col-${column.id}`, tabIndex: -1 }, column.name),
      h('span', { class: `k${hot ? ' k--hot' : ''}` }, counted(cards, total)),
      h('span', { class: 'col__hint', 'aria-hidden': 'true' }, hint),
    ),
    h(Cards, { column, cards, narrowed, ...drawing }),
  );
}

/**
 * A shelf under the columns; `note` says which items it holds, when it holds any.
 * @param {ColumnProps & { note: string }} props
 */
export function Shelf({ column, cards, total, narrowed, onPhone, note, ...drawing }) {
  const [open, setOpen] = useState(false);
  const { mark, hint, handlers } = dropping(column, drawing);
  return h(
    'section',
    {
      class: `shelf${mark}`,
      'aria-labelledby': `col-${column.id}`,
      'data-column': column.id,
      'data-open': open ? 'true' : undefined,
      'data-phone': onPhone ? 'true' : undefined,
      ...handlers,
    },
    h('h2', {}, h(
      'button',
      { type: 'button', class: 'shelf__head', id: `col-${column.id}`, 'aria-expanded': String(open), onClick: () => setOpen(!open) },
      h(Icon, { name: 'chevron' }),
      column.name,
      h('span', { class: 'k' }, counted(cards, total)),
      h('span', { class: 'col__hint', 'aria-hidden': 'true' }, hint),
    )),
    total > 0 && note !== '' ? h('p', { class: 'faint shelf__note' }, note) : null,
    h(Cards, { column, cards, narrowed, class: ' shelf__cards', ...drawing }),
  );
}
