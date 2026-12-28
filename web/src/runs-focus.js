// @ts-check
/** Where the focus goes when the list of the runs is drawn again and what had it stands elsewhere, or is gone. */

import { useLayoutEffect } from './preact.js';

/** The rows on the page, in their order. @param {ParentNode | null} at @returns {HTMLElement[]} */
const rowsIn = (at) => Array.from(at?.querySelectorAll('[data-run]') ?? []).filter((row) => row instanceof HTMLElement);

/** What stands in place of the rows, or beside them, and may go once it is pressed. */
const PASSING = '.agents__none, .agents-page > .note';

/**
 * Where the focus is in the list: with which run, or else at which of the rows it goes on once what has it
 * is gone; no row has the place -1. `null` when it is not in the list.
 * @returns {{ run: string | undefined, place: number, button: boolean } | null}
 */
function focusedPlace() {
  const at = document.activeElement;
  const row = at?.closest('[data-run]') ?? null;
  if (row instanceof HTMLElement) {
    return { run: row.dataset.run, place: rowsIn(document).indexOf(row), button: at?.matches('.card__more') === true };
  }
  if (at?.matches('.more')) {
    return { run: undefined, place: rowsIn(document).length, button: false };
  }
  return at?.closest(PASSING) ? { run: undefined, place: -1, button: false } : null;
}

/**
 * Keeps the focus with the run that had it when its row is drawn elsewhere, and gives it to the row in
 * its place when it left the list, or to the title of the page when there is none.
 */
export function useKeptRow() {
  const had = focusedPlace();
  useLayoutEffect(() => {
    if (had === null || document.activeElement !== document.body) {
      return;
    }
    const rows = rowsIn(document);
    const same = had.run === undefined ? undefined : rows.find((row) => row.dataset.run === had.run);
    const row = same ?? rows[Math.min(had.place, rows.length - 1)];
    const to = (same !== undefined && had.button ? same.querySelector('.card__more') : null)
      ?? row?.querySelector('a.row__t, .card__more')
      ?? document.querySelector('.agents-page h1');
    if (to instanceof HTMLElement) {
      to.focus();
    }
  });
}
