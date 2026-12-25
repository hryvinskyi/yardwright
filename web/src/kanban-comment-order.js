// @ts-check
/**
 * The order of an item's comments. The server lists the newest first, by when each was written: a
 * comment read from the tracker can be older than one written here before it was read, so the ids do
 * not tell the order. Pure.
 */

/** What the order is told by. @typedef {Pick<import('./kanban-item.js').Note, 'id' | 'at'>} Placed */

/** Whether `one` stands under `other`. @param {Placed} one @param {Placed} other */
const isOlder = (one, other) => (one.at.getTime() - other.at.getTime() || one.id - other.id) < 0;

/**
 * The comments as the server lists them, and among them, each in its place, those that somebody is
 * still changing and the list no longer has.
 * @template {Placed} T
 * @param {readonly T[]} notes
 * @param {readonly T[]} edited
 * @returns {readonly T[]}
 */
export const withEdited = (notes, edited) => edited
  .filter((edit) => notes.every((note) => note.id !== edit.id))
  .reduce((shown, edit) => {
    const under = shown.findIndex((note) => isOlder(note, edit));
    return under === -1 ? [...shown, edit] : [...shown.slice(0, under), edit, ...shown.slice(under)];
  }, notes);

/**
 * Whether a comment that is not shown was deleted, and not only left out as too old to show.
 * @param {{ notes: readonly Placed[], notesLeftOut: number }} item
 * @param {Placed} edited
 * @returns {boolean}
 */
export const isGone = ({ notes, notesLeftOut }, edited) => notes.every((note) => note.id !== edited.id)
  && (notesLeftOut === 0 || notes.some((note) => isOlder(note, edited)));
