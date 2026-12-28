// @ts-check
/**
 * The cards a person marked, to do one thing with all of them: marking one, a range of those drawn one
 * after another, or all that are drawn. A card loses its mark when a filter leaves it out, when it or its
 * column is hidden and when somebody finishes it. On a folded shelf, or in a column a phone does not show now, it
 * keeps it: cards are gathered from all of them, and the form of an action names each one.
 */

import { filtered } from './kanban-filter.js';
import { shownColumns } from './kanban-hidden-columns.js';
import { withoutHidden } from './kanban-hidden-parts.js';
import { focusOn } from './kanban-place.js';

/**
 * Where a card is drawn: `key` tells apart the rows of an item that stands in several groups.
 * @typedef {{ key: string, id: number }} Place
 */

/**
 * The last range: the place it began at and the key of the one it reaches to, `null` when none was begun,
 * the items on it, and those of them that had no mark before.
 * @typedef {{ from: Place | null, to: string | null, along: ReadonlySet<number>, fresh: ReadonlySet<number> }} Range
 */

/** The items marked, with the last range of them. @typedef {Range & { ids: ReadonlySet<number> }} Marks */

/** @type {Range} */
const NO_RANGE = Object.freeze({ from: null, to: null, along: new Set(), fresh: new Set() });

/** A range of the card alone that it begins at. @param {Place} place @returns {Range} */
const beginning = (place) => ({ from: place, to: place.key, along: new Set([place.id]), fresh: new Set([place.id]) });

/** @type {Marks} */
export const NO_MARKS = Object.freeze({ ids: new Set(), ...NO_RANGE });

/**
 * The marks once one card was marked, or its mark taken away.
 * @param {Marks} marks
 * @param {Place} place
 * @returns {Marks}
 */
export function toggled({ ids }, place) {
  const others = [...ids].filter((one) => one !== place.id);
  return ids.has(place.id)
    ? { ids: new Set(others), ...NO_RANGE }
    : { ids: new Set([...others, place.id]), ...beginning(place) };
}

/**
 * The marks once a range goes on from `here` to `to`. It grows from the place it began at, and gets
 * shorter on the way back there, where it leaves the cards marked that were so before it came. It begins
 * anew where a person went elsewhere meanwhile: at `here`, or at `to` alone when `here` is none of the
 * places.
 * @param {Marks} marks
 * @param {readonly Place[]} places those drawn one after another
 * @param {string | null} here
 * @param {string} to
 * @returns {Marks}
 */
export function stretched({ ids, from: began, to: reached, fresh }, places, here, to) {
  const at = (/** @type {string | null} */ key) => places.findIndex((place) => place.key === key);
  const origin = at(began?.key ?? null);
  const goesOn = here === reached && origin >= 0 && at(here) >= 0;
  const start = goesOn ? origin : at(here) >= 0 ? at(here) : at(to);
  const between = (/** @type {number} */ one, /** @type {number} */ other) =>
    places.slice(Math.min(one, other), Math.max(one, other) + 1).map(({ id }) => id);
  const along = between(start, at(to));
  // A card of the range that is drawn elsewhere by now keeps its mark.
  const passed = new Set(goesOn ? between(start, at(here)).filter((id) => fresh.has(id)) : []);
  const others = new Set([...ids].filter((id) => !passed.has(id)));
  return {
    ids: new Set([...others, ...along]),
    from: places[start] ?? null,
    to,
    along: new Set(along),
    fresh: new Set(along.filter((id) => !others.has(id))),
  };
}

/** The marks once everything drawn is marked too. @param {Marks} marks @param {readonly Place[]} places @returns {Marks} */
export const allOf = ({ ids }, places) => ({ ids: new Set([...ids, ...places.map(({ id }) => id)]), ...NO_RANGE });

/** Whether a card can be marked: with a finished one there is nothing to do. @param {import('./kanban-cards.js').Card} card */
export const canBeMarked = (card) => card.done === null;

/** What of the board says which marks can stand. @typedef {Pick<import('./kanban-store.js').KanbanState, 'board' | 'filter' | 'layout' | 'hidden' | 'hiddenParts'>} Shown */

/**
 * Which of some items can be marked on a board as it is shown. A list shows the cards of every column.
 * @param {ReadonlySet<number>} ids
 * @param {Shown} shown
 * @returns {ReadonlySet<number>}
 */
function markable(ids, { board, filter, layout, hidden, hiddenParts }) {
  if (ids.size === 0 || board === null) {
    return ids;
  }
  const columns = new Set(shownColumns({ board, filter, hidden }).map(({ id }) => id));
  const seen = new Set(withoutHidden(filtered(board.cards, filter), filter, hiddenParts)
    .filter((card) => canBeMarked(card) && (layout.view === 'list' || columns.has(card.column)))
    .map(({ id }) => id));
  return new Set([...ids].filter((id) => seen.has(id)));
}

/**
 * The marks of those items alone. A range that lost one of its cards is over, as going on it would bring
 * that mark back. Shift and a click then reach from the card it began at, while that is marked, and Shift
 * and a key from the one in focus.
 * @param {Marks} marks
 * @param {ReadonlySet<number>} ids some of those marked
 * @returns {Marks}
 */
function only(marks, ids) {
  const { from, along } = marks;
  if ([...along].every((id) => ids.has(id))) {
    return { ...marks, ids };
  }
  return { ids, ...(from !== null && ids.has(from.id) ? beginning(from) : NO_RANGE) };
}

/** The marks that stay on a board as it is shown. @param {Shown & { marks: Marks }} state @returns {Marks} */
export const kept = ({ marks, ...shown }) => only(marks, markable(marks.ids, shown));

/**
 * Marking the cards of a board.
 * @param {object} deps
 * @param {() => import('./kanban-store.js').KanbanState} deps.state
 * @param {(change: Partial<import('./kanban-store.js').KanbanState>) => void} deps.set
 */
export function createMarks({ state, set }) {
  /** A range goes on past a card that cannot be marked. @param {Marks} marks */
  const to = (marks) => set({ marks: { ...marks, ids: markable(marks.ids, state()), along: markable(marks.along, state()) } });
  return {
    /** Marks a card, or takes its mark away. @param {Place} place */
    mark: (place) => to(toggled(state().marks, place)),

    /**
     * Marks the cards from where the last range reaches, or from `here`, to another.
     * @param {readonly Place[]} places
     * @param {string} last
     * @param {string | null} [here]
     */
    markTo: (places, last, here = state().marks.to) => to(stretched(state().marks, places, here, last)),

    /** @param {readonly Place[]} places */
    markAll: (places) => to(allOf(state().marks, places)),

    /** Takes the marks of some items away. @param {readonly number[]} items */
    unmark: (items) => {
      const { marks } = state();
      set({ marks: only(marks, new Set([...marks.ids].filter((id) => !items.includes(id)))) });
    },

    /** Takes every mark away and gives the focus to the card the range began at, or to the one marked last. */
    clearMarks: () => {
      const { ids, from } = state().marks;
      const back = from !== null && ids.has(from.id) ? from.id : [...ids].at(-1);
      set({ marks: NO_MARKS, ...(back === undefined ? {} : focusOn(state(), back)) });
    },
  };
}
