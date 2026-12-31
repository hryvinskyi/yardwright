// @ts-check
/**
 * The board as a list: its cards as rows, under headings that fold. A row does what a card does, but
 * is not dragged: where it stands follows from what the item is.
 */

import { ageText, isJustNow } from './age-text.js';
import { clockText } from './clock-text.js';
import { MarkBox, Meta, MoreButton, OpenCardMenu, PAGE, PartOf, ShowMore, TitleLink, counted } from './kanban-card-parts.js';
import { columnName } from './kanban-columns.js';
import { CardLabels } from './kanban-label-view.js';
import { AreaTag, Hidden, Icon, Priority, Reference } from './kanban-parts.js';
import { h, useState } from './preact.js';
import { tr, trOf } from './translate.js';

/** @typedef {import('./kanban-card-parts.js').CardDrawing} CardDrawing */
/** @typedef {import('./kanban-list.js').Group} Group */

/** How old an item is. @param {{ at: Date, now: Date }} props */
function Age({ at, now }) {
  const age = isJustNow(at, now) ? trOf('an item', 'new') : tr('{age} old', { age: ageText(at, now) });
  return h('span', { class: 'age', title: tr('Created {time}', { time: clockText(at, now) }) }, age);
}

/**
 * What the rows are drawn with.
 * @typedef {CardDrawing & {
 *   byColumn: boolean,
 *   onRow: (row: string) => void,
 * }} RowDrawing `byColumn` when the heading says the column already; `onRow` is told the row that a
 *   person is at
 */

/** @param {RowDrawing & { card: import('./kanban-cards.js').Card, group: string }} props */
function Row({ card, group, byColumn, onRow, ...drawing }) {
  const { kanban, opened, marked, now } = drawing;
  const row = `${group}/${card.id}`;
  const about = `row-${encodeURIComponent(row)}`;
  const labels = `${about}-labels`;
  const here = () => onRow(row);
  return h(
    'div',
    { class: `row row--queue${marked.has(card.id) ? ' is-marked' : ''}`, 'aria-current': opened === card.id ? 'true' : undefined, onFocusCapture: here, onClickCapture: here },
    h(Priority, { priority: card.priority }),
    h(
      'div',
      {},
      h(TitleLink, { card, kanban, row, about: `${labels} ${about}`, class: 'row__t', children: [h(Hidden, { children: `${card.ticket.label} ` }), card.title] }),
      h(
        'div',
        { class: 'row__m' },
        h(Reference, { named: card.ticket, open: kanban.open }),
        h(PartOf, { parent: card.parent, open: kanban.open }),
        h(CardLabels, { labels: card.labels, id: labels }),
        card.areas.map((area) => h(AreaTag, { key: area.full, area })),
      ),
    ),
    h(
      'div',
      { class: 'row__e' },
      h('div', { class: 'row__s', id: about }, byColumn ? null : h('span', {}, columnName(card.column)), h(Meta, { card, ...drawing })),
      h(Age, { at: card.created, now }),
      h(MarkBox, { card, row, ...drawing }),
      h(MoreButton, { card, row, ...drawing }),
    ),
    h(OpenCardMenu, { card, row, ...drawing }),
  );
}

/**
 * A group: its heading, which folds it, and its rows, as many as were asked for.
 * @param {RowDrawing & { group: Group, total: number, note: string, folded: boolean, fold: () => void }} props
 */
function GroupView({ group, total, note, folded, fold, ...drawing }) {
  const [limit, setLimit] = useState(PAGE);
  const { key, name, ticket, cards } = group;
  return h(
    'section',
    { 'aria-label': name },
    h(
      'h2',
      { class: 'grp' },
      h(
        'button',
        { type: 'button', class: 'grp__fold', 'aria-expanded': String(!folded), onClick: fold },
        h(Icon, { name: 'chevron' }),
        h('span', {}, name),
        h('span', { class: 'k' }, counted(cards, total)),
      ),
      ticket === null ? null : h(Reference, { named: ticket, open: drawing.kanban.open }),
    ),
    folded
      ? null
      : [
        note === '' ? null : h('p', { class: 'faint grp__note' }, note),
        cards.slice(0, limit).map((card) => h(Row, { key: card.id, card, group: key, ...drawing })),
        h(ShowMore, { shown: limit, of: cards.length, more: () => setLimit(limit + PAGE) }),
      ],
  );
}

/**
 * @param {RowDrawing & {
 *   groups: readonly Group[],
 *   totals: ReadonlyMap<string, number>,
 *   notes: Readonly<Record<string, string>>,
 *   folded: ReadonlySet<string>,
 *   setFolded: (folded: ReadonlySet<string>) => void,
 *   none: string,
 *   clear: (() => void) | null,
 * }} props `totals` and `notes` by the key of a group: how many cards it has without a filter, and
 *   what is worth saying above its rows; `none` is what a list without a row says, and `clear` takes the
 *   filters away, when there are some
 */
export function ListView({ groups, totals, notes, folded, setFolded, none, clear, ...drawing }) {
  const fold = (/** @type {string} */ key) => () => {
    const others = [...folded].filter((one) => one !== key);
    setFolded(new Set(folded.has(key) ? others : [...others, key]));
  };
  return h(
    'div',
    { class: 'list-rows', 'data-rows': 'true' },
    groups.length === 0
      ? h('p', { class: 'note' }, `${none} `, clear === null ? null : h('button', { type: 'button', class: 'mini', onClick: clear }, tr('Clear filters')))
      : groups.map((group) => h(GroupView, {
        key: group.key,
        group,
        total: totals.get(group.key) ?? group.cards.length,
        note: notes[group.key] ?? '',
        folded: folded.has(group.key),
        fold: fold(group.key),
        ...drawing,
      })),
  );
}
