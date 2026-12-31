// @ts-check
/**
 * The rows of a list that a person fills in a form of a machine, beside those of its file. A row keeps its key
 * while others come and go, and knows the row of the file it is made of. When the file changed after the person
 * began, their rows are brought together with what it says now. Pure.
 */

/**
 * The words of a row with its key in the form, and the row of the file it is made of, from 0, `null` for a new
 * one.
 * @template {object} W
 * @typedef {W & { key: string, was: number | null }} Row
 */

/**
 * How the rows of a list are told from each other: in which ways one of the file is known again in what it says
 * now, the surest first; whether two say the same; and whether a row that the person added is the one that the
 * file got meanwhile.
 * @template W
 * @typedef {{
 *   knownBy: readonly ((one: W, other: W) => boolean)[],
 *   isSame: (one: W, other: W) => boolean,
 *   isAdded: (added: W, its: W) => boolean,
 * }} Likeness
 */

/** A key that no row of these has. @param {readonly { key: string }[]} rows */
const nextKey = (rows) => `r${Math.max(0, ...rows.map(({ key }) => Number(key.slice(1)))) + 1}`;

/**
 * The rows with one more, last.
 * @template {object} W
 * @param {readonly Row<W>[]} rows
 * @param {W & { was: number | null }} row
 * @param {readonly { key: string }[]} [gone] rows that are there no more, whose keys the new one does not get either
 * @returns {readonly Row<W>[]}
 */
export const withLast = (rows, row, gone = []) => [...rows, { ...row, key: nextKey([...rows, ...gone]) }];

/**
 * The rows of a list that nothing was typed into.
 * @template {object} W
 * @param {readonly W[]} rows
 * @returns {readonly Row<W>[]}
 */
export const untouched = (rows) => rows.map((words, was) => ({ ...words, key: `r${was + 1}`, was }));

/**
 * Where each row of a file is in what it says now; `null` for one that is there no more. No two are the
 * same row.
 * @template W
 * @param {Pick<Likeness<W>, 'knownBy'>} likeness
 * @param {readonly W[]} before
 * @param {readonly W[]} now
 * @returns {readonly (number | null)[]}
 */
export function whereNow({ knownBy }, before, now) {
  /** @type {Map<number, number>} */
  const found = new Map();
  for (const isKnown of knownBy) {
    before.forEach((row, was) => {
      const at = now.findIndex((one, index) => isKnown(row, one) && ![...found.values()].includes(index));
      if (!found.has(was) && at !== -1) {
        found.set(was, at);
      }
    });
  }
  return before.map((_, was) => found.get(was) ?? null);
}

/**
 * The rows as the person has them once the list changed. One they did not type into says what the file says
 * now, and is gone with it; one they did keeps their words. A row they added that the file got meanwhile is
 * that one, and any other new row of the file is there too, last. Its key is not that of a row that is gone, by
 * which other parts of the form may still name that one.
 * @template {object} W
 * @param {Likeness<W>} likeness
 * @param {readonly Row<W>[]} typed
 * @param {readonly W[]} before
 * @param {readonly W[]} now
 * @returns {readonly Row<W>[]}
 */
export function rowsMoved(likeness, typed, before, now) {
  const { isSame, isAdded } = likeness;
  const where = whereNow(likeness, before, now);
  const mine = typed.flatMap((row) => {
    const at = row.was === null ? null : where[row.was] ?? null;
    const origin = row.was === null ? undefined : before[row.was];
    if (origin === undefined || !isSame(row, origin)) {
      return [{ ...row, was: at }];
    }
    const next = at === null ? undefined : now[at];
    return next === undefined ? [] : [{ ...row, ...next, was: at }];
  });
  return now.reduce((rows, words, at) => {
    if (where.includes(at)) {
      return rows;
    }
    const added = rows.find((row) => row.was === null && isAdded(row, words));
    return added === undefined ? withLast(rows, { ...words, was: at }, typed) : rows.map((row) => (row === added ? { ...row, was: at } : row));
  }, /** @type {readonly Row<W>[]} */ (mine));
}
