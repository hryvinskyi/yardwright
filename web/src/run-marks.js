// @ts-check
/**
 * What a member keeps of a run of theirs, as the server answers it, parsed. The server tells it to them
 * alone.
 */

import { count, flag, record } from './shape.js';
import { tr } from './translate.js';

/**
 * @typedef {object} RunMarks
 * @property {number} turned the number of how the run stands now, which a page names once it showed that
 * @property {boolean} isNew whether the run began to wait for its member, or was over, after they last
 *   looked
 * @property {boolean} pinned whether it stays at the top of their runs
 * @property {boolean} archived whether they put it into the archive
 */

/** The longest name of a run or of a session of it, in characters. */
export const LONGEST_NAME = 80;

/** The longest note about a run, in characters. */
export const LONGEST_NOTE = 4000;

/** @type {import('./shape.js').Parse<RunMarks>} */
export const runMarks = (value, path) => {
  const raw = record(value, path);
  return {
    turned: count(raw.turned, `${path}.turned`),
    isNew: flag(raw.new, `${path}.new`),
    pinned: flag(raw.pinned, `${path}.pinned`),
    archived: flag(raw.archived, `${path}.archived`),
  };
};

/**
 * The path of what a member keeps of a run, under the door of the board.
 * @param {string} run
 * @returns {string}
 */
export const marksPath = (run) => `/runs/${encodeURIComponent(run)}`;

/** What is said once a run got its name, or lost it. @param {string} name @returns {string} */
export const nameSaid = (name) => (name === '' ? tr('The run goes by its item again.') : tr('The run is called “{name}” now.', { name }));

/** What is said once a session of a run got its name, or lost it. @param {string} name @returns {string} */
export const sessionNameSaid = (name) => (name === '' ? tr('The session goes by its number again.') : tr('The session is called “{name}” now.', { name }));
