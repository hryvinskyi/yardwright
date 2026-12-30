// @ts-check
/**
 * The columns of the board with their cards, and the shelves under them. A card is dragged from
 * column to column; while it is, each column says what a drop there would ask for, or that it
 * cannot be put there by hand.
 */

import { MarkBox, Meta, MoreButton, OpenCardMenu, PAGE, PartOf, ShowMore, TitleLink, counted, menuOf } from './kanban-card-parts.js';
import { queuePlace } from './kanban-columns.js';
import { planMove } from './kanban-moves.js';
import { needsViewer } from './kanban-next-steps.js';
import { hiddenHere } from './kanban-hidden-parts.js';
import { CardLabels } from './kanban-label-view.js';
import { AreaTag, Icon, Priority, Reference } from './kanban-parts.js';
import { TO_CHOOSE } from './kanban-queue-forms.js';
import { h, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */
/** @typedef {import('./kanban-columns.js').Column} Column */

/** How many areas a card names. */
const CARD_AREAS = 2;

/**
 * The card being dragged, the column it is over, and the card it would stand before in the queue;
 * `null` below the last one shown.
 * @typedef {{ card: Card, over: ColumnId | null, before: number | null }} Drag
 */

/**
 * What every card and column is drawn with.
 * @typedef {import('./kanban-card-parts.js').CardDrawing & {
 *   drag: Drag | null,
 *   setDrag: (drag: Drag | null) => void,
 *   asQueued: boolean,
 * }} Drawing `asQueued` when the cards of Ready stand as the queue has them, so that a drop there says a
 *   place in it
 */

/** @param {Drawing & { card: Card }} props */
function CardView({ card, drag, setDrag, ...drawing }) {
  const { kanban, writable, opened, marked } = drawing;
  const about = `card-${card.id}-meta`;
  return h(
    'article',
    {
      class: `card${needsViewer(card) ? ' card--needs' : ''}${marked.has(card.id) ? ' is-marked' : ''}${drag?.card.id === card.id ? ' card--dragged' : ''}`,
      'aria-current': opened === card.id ? 'true' : undefined,
      draggable: writable && menuOf(card, '', drawing) === null,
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
      h(MarkBox, { card, ...drawing }),
      h(MoreButton, { card, ...drawing }),
    ),
    h(TitleLink, { card, kanban, about, class: 'card__t', children: card.title }),
    h(
      'div',
      { class: 'card__meta', id: about },
      h(CardLabels, { labels: card.labels }),
      h(Meta, { card, ...drawing }),
      h(PartOf, { parent: card.parent, open: kanban.open }),
      card.claim === null && card.done === null ? card.areas.slice(0, CARD_AREAS).map((area) => h(AreaTag, { key: area.full, area })) : null,
    ),
    h(OpenCardMenu, { card, ...drawing }),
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
 * What a column says that shows no card.
 * @param {{ column: Column, narrowed: boolean, left: number }} props `left` is how many subtasks it leaves out
 */
const none = ({ column, narrowed, left }) => (left > 0 ? hiddenHere(left) : narrowed ? tr('No card matches the filters.') : column.none);

/**
 * The cards of a column, as many as were asked for, with the line where a dragged one would stand.
 * @param {Drawing & { column: Column, cards: readonly Card[], narrowed: boolean, left: number, class?: string }} props
 */
function Cards({ column, cards, narrowed, left, class: more = '', ...drawing }) {
  const [limit, setLimit] = useState(PAGE);
  const { drag, asQueued } = drawing;
  const ordering = asQueued && drag !== null && drag.over === 'ready' && column.id === 'ready' && drag.card.column === 'ready';
  const line = h('div', { class: 'drop-line', key: 'drop-line' });
  return h(
    'div',
    { class: `col__cards${more}` },
    cards.length === 0 ? h('p', { class: 'col__none' }, none({ column, narrowed, left })) : null,
    cards.slice(0, limit).flatMap((card) => {
      const drawn = h(CardView, { key: card.id, card, ...drawing });
      return ordering && drag.before === card.id ? [line, drawn] : [drawn];
    }),
    ordering && drag.before === null ? line : null,
    h(ShowMore, { shown: limit, of: cards.length, more: () => setLimit(limit + PAGE) }),
  );
}

/**
 * What a column takes from a card dragged over it: how it is marked, what it says, and what a drop
 * on it asks for.
 * @param {Column} column
 * @param {Drawing} drawing
 */
function dropping(column, { kanban, drag, setDrag, asQueued }) {
  if (drag === null) {
    return { mark: '', hint: '', handlers: {} };
  }
  const plan = planMove(drag.card, column.id);
  const over = drag.over === column.id;
  const here = drag.card.column === column.id;
  const words = plan.ok ? plan.label.replace('…', '') : tr('Not by hand');
  return {
    mark: `${plan.ok ? ' can-drop' : ' no-drop'}${over ? ' over' : ''}`,
    hint: here && !plan.ok ? '' : words,
    handlers: {
      onDragOver: (/** @type {DragEvent} */ event) => {
        event.preventDefault();
        const before = event.currentTarget instanceof Element && column.id === 'ready' && asQueued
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
          const place = asQueued ? queuePlace(kanban.state().board?.cards ?? [], drag.card.id, { above: drag.before, shown }) : TO_CHOOSE;
          kanban.move(drag.card.id, column.id, place);
        }
      },
    },
  };
}

/**
 * @typedef {Drawing & {
 *   column: Column,
 *   cards: readonly Card[],
 *   total: number,
 *   narrowed: boolean,
 *   left: number,
 *   onPhone: boolean,
 * }} ColumnProps `left` is how many subtasks it leaves out
 */

/** @param {ColumnProps} props */
export function ColumnView({ column, cards, total, narrowed, left, onPhone, ...drawing }) {
  const { mark, hint, handlers } = dropping(column, drawing);
  const { kanban, writable } = drawing;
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
      // A new item is open and nobody's, so it stands in Ready and in no other column.
      column.id === 'ready' && writable
        ? h('button', { type: 'button', class: 'col__add', 'aria-label': tr('Add to {name}', { name: column.name }), onClick: () => kanban.ask('new', null) }, h(Icon, { name: 'plus' }))
        : null,
    ),
    h(Cards, { column, cards, narrowed, left, ...drawing }),
  );
}

/**
 * A shelf under the columns; `note` says which items it holds, when it holds any.
 * @param {ColumnProps & { note: string }} props
 */
export function Shelf({ column, cards, total, narrowed, left, onPhone, note, ...drawing }) {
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
    h(Cards, { column, cards, narrowed, left, class: ' shelf__cards', ...drawing }),
  );
}
