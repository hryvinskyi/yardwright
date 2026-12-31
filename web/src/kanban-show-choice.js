// @ts-check
/**
 * What the board shows: a button above it with the columns to tick, and what of the cards a person may
 * do without. It says how much is hidden. A list has no columns to hide.
 */

import { COLUMNS } from './kanban-columns.js';
import { PARTS } from './kanban-hidden-parts.js';
import { TickList } from './kanban-tick-list.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-hidden-columns.js').Hidden} HiddenColumns */
/** @typedef {import('./kanban-hidden-parts.js').Hidden} HiddenParts */

/**
 * A set with one thing in it that was not, or without one that was.
 * @template T
 * @param {ReadonlySet<T>} all
 * @param {T} one
 * @returns {ReadonlySet<T>}
 */
const turned = (all, one) => (all.has(one) ? new Set([...all].filter((other) => other !== one)) : new Set([...all, one]));

/**
 * @param {{
 *   asList: boolean,
 *   columns: HiddenColumns,
 *   parts: HiddenParts,
 *   page: Pick<import('./kanban-on-page.js').PagePorts, 'hideColumns' | 'hideParts'>,
 *   say: (words: string) => void,
 * }} props `columns` and `parts` are those hidden now
 */
export function ShowChoice({ asList, columns, parts, page, say }) {
  const told = (/** @type {boolean} */ isKept) => {
    if (!isKept) {
      say(tr('This browser keeps nothing for this page, so all stays as it is.'));
    }
  };
  const isLast = columns.size === COLUMNS.length - 1;
  const ofColumns = {
    name: tr('Columns on the board'),
    ticks: COLUMNS.map(({ id, name }) => ({
      id,
      name,
      on: !columns.has(id),
      fixed: isLast && !columns.has(id),
      turn: () => told(page.hideColumns(turned(columns, id))),
    })),
  };
  const ofCards = {
    name: tr('On the cards'),
    ticks: PARTS.map(({ id, name }) => ({ id, name, on: !parts.has(id), turn: () => told(page.hideParts(turned(parts, id))) })),
  };
  const hidden = parts.size + (asList ? 0 : columns.size);
  return h(TickList, {
    words: hidden === 0 ? tr('Show') : tr('Show · {hidden} hidden', { hidden }),
    on: hidden > 0,
    groups: asList ? [ofCards] : [ofColumns, ofCards],
    reset: hidden === 0
      ? null
      : {
        words: tr('Show all'),
        pick: () => told(page.hideParts(new Set()) && (asList || page.hideColumns(new Set()))),
      },
  });
}
