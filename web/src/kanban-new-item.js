// @ts-check
/**
 * What a new item is started from, as its form is asked for with it: nothing, the item it will be part
 * of, or the item it is a copy of. Pure.
 */

import { formValues } from './kanban-filled.js';
import { nameIn } from './kanban-find-item.js';
import { tr } from './translate.js';

/** The pick of a new item that is part of another. @param {number} id @returns {string} */
export const partOfPick = (id) => `part-of:${id}`;

/** The id of the item that a pick makes a new one part of; `''` when it names none. @param {string} pick @returns {string} */
export const parentPicked = (pick) => /^part-of:(\d+)$/.exec(pick)?.[1] ?? '';

/** The pick of a new item that is filled in from another. @param {number} id @returns {string} */
export const copyPick = (id) => `copy:${id}`;

/** The id of the item that a pick fills a new one in from; `null` when it names none. @param {string} pick @returns {number | null} */
export function copyPicked(pick) {
  const id = /^copy:(\d+)$/.exec(pick)?.[1];
  return id === undefined ? null : Number(id);
}

/**
 * The id of the item that a new one is started from, whichever way; `null` when it is from none.
 * @param {string} pick
 * @returns {number | null}
 */
export const startedFrom = (pick) => copyPicked(pick) ?? (parentPicked(pick) === '' ? null : Number(parentPicked(pick)));

/**
 * What the form of a new item is filled with when it is a copy of another.
 * @param {Pick<import('./kanban-item.js').Item, 'fields' | 'labels' | 'parent'>} item
 * @returns {import('./kanban-filled.js').Entries}
 */
export const copyOf = ({ fields, labels, parent }) => [
  ...Object.entries(formValues(fields)),
  ...labels.map(({ name }) => /** @type {const} */ (['label', name])),
  ...(parent === null ? [] : [/** @type {const} */ (['parent', String(parent.id)])]),
];

/**
 * The title of the form of a new item.
 * @param {string} pick
 * @param {readonly import('./kanban-cards.js').Card[]} cards
 * @returns {string}
 */
export function titleOfNew(pick, cards) {
  const from = copyPicked(pick);
  if (from !== null) {
    return tr('New item like {item}', { item: nameIn(cards, String(from)) });
  }
  return parentPicked(pick) === '' ? tr('New item') : tr('New subtask');
}
