// @ts-check
/**
 * What of the cards a person does without in this browser: the subtasks, and where a run stands. It is
 * how the board looks to them and no rule of the project. What waits for the viewer, or is searched for,
 * still shows.
 */

import { needsViewer } from './kanban-next-steps.js';
import { keptText } from './kept-choice.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {'subtasks' | 'runs'} Part */
/** @typedef {ReadonlySet<Part>} Hidden */

/** What can be hidden, each with the words a person picks it with. @type {readonly { id: Part, name: string }[]} */
export const PARTS = Object.freeze([
  { id: 'subtasks', name: tr('Subtasks') },
  { id: 'runs', name: tr('Run details') },
]);

/**
 * @typedef {object} HiddenParts
 * @property {() => Hidden} hidden
 * @property {(hidden: Hidden) => boolean} hide keeps the choice; answers whether the browser could
 * @property {(listener: () => void) => () => void} subscribe tells when it was chosen, in another tab too
 */

/** @param {Window} win @returns {HiddenParts} */
export function hiddenParts(win) {
  const { read, keep, subscribe } = keptText(win, 'yw.hidden-parts');
  return {
    hidden: () => {
      const names = new Set(read()?.split(' '));
      return new Set(PARTS.map(({ id }) => id).filter((id) => names.has(id)));
    },
    hide: (hidden) => keep([...hidden].join(' ')),
    subscribe,
  };
}

/**
 * The cards of those a filter let through that the board shows, in their order.
 * @param {readonly Card[]} cards
 * @param {import('./kanban-filter.js').Filter} filter
 * @param {Hidden} parts what the person does without
 * @returns {readonly Card[]}
 */
export const withoutHidden = (cards, filter, parts) => (!parts.has('subtasks') || filter.q.trim() !== ''
  ? cards
  : cards.filter((card) => card.parent === null || needsViewer(card)));

/** What stands where subtasks alone would, once they are hidden. @param {number} count */
export const hiddenHere = (count) => trCount('1 subtask is hidden here.', '{count} subtasks are hidden here.', count);
