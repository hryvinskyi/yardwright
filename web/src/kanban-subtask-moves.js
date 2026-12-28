// @ts-check
/**
 * Where a subtask goes that a person moves among the others of its item. They stand in the order of the
 * queue, so a move among them is one in the queue: past the next that is not finished. Pure.
 */

/** @typedef {import('./kanban-item.js').Related} Related */
/** @typedef {'earlier' | 'later'} Way */

/**
 * @typedef {object} Move
 * @property {string} place where it goes, as a form names a place in the queue
 * @property {Related} past the one it goes past
 */

/**
 * What moving a subtask one way does; `null` when it is finished, or none that is not stands on that side.
 * @param {readonly Related[]} subtasks in the order of the queue
 * @param {number} id
 * @param {Way} way
 * @returns {Move | null}
 */
export function moveAmong(subtasks, id, way) {
  const open = subtasks.filter(({ finished }) => !finished);
  const at = open.findIndex((one) => one.id === id);
  const past = at < 0 ? undefined : open[way === 'earlier' ? at - 1 : at + 1];
  return past === undefined ? null : { place: `${way === 'earlier' ? 'before' : 'after'}:${past.id}`, past };
}
